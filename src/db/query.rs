//! Boolean tag query support

use rusqlite::{Connection, Result};

/// Represents a parsed boolean query expression
#[derive(Debug, Clone, PartialEq)]
pub enum QueryExpr {
    Tag(String),
    And(Box<QueryExpr>, Box<QueryExpr>),
    Or(Box<QueryExpr>, Box<QueryExpr>),
    Not(Box<QueryExpr>),
}

impl QueryExpr {
    fn parse(query: &str) -> Result<Self, String> {
        let tokens = Self::tokenize(query);
        Self::parse_or(&tokens, &mut 0)
    }

    fn tokenize(query: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let mut current = String::new();
        let mut in_parens = 0;

        for ch in query.chars() {
            match ch {
                '(' => {
                    if !current.is_empty() {
                        tokens.push(current.clone());
                        current.clear();
                    }
                    tokens.push("(".to_string());
                    in_parens += 1;
                }
                ')' => {
                    if !current.is_empty() {
                        tokens.push(current.clone());
                        current.clear();
                    }
                    tokens.push(")".to_string());
                    in_parens -= 1;
                }
                ' ' | '\t' | '\n' if in_parens == 0 => {
                    if !current.is_empty() {
                        tokens.push(current.clone());
                        current.clear();
                    }
                }
                _ => current.push(ch),
            }
        }

        if !current.is_empty() {
            tokens.push(current);
        }

        tokens
    }

    fn parse_or(tokens: &[String], pos: &mut usize) -> Result<Self, String> {
        let left = Self::parse_and(tokens, pos)?;

        if *pos >= tokens.len() {
            return Ok(left);
        }

        let next = tokens[*pos].to_uppercase();
        if next == "OR" {
            *pos += 1;
            let right = Self::parse_and(tokens, pos)?;
            Ok(Self::Or(Box::new(left), Box::new(right)))
        } else {
            Ok(left)
        }
    }

    fn parse_and(tokens: &[String], pos: &mut usize) -> Result<Self, String> {
        let left = Self::parse_not(tokens, pos)?;

        if *pos >= tokens.len() {
            return Ok(left);
        }

        let next = tokens[*pos].to_uppercase();
        if next == "AND" {
            *pos += 1;
            let right = Self::parse_not(tokens, pos)?;
            Ok(Self::And(Box::new(left), Box::new(right)))
        } else if next == "OR" {
            Ok(left)
        } else if next == "NOT" {
            Ok(left)
        } else {
            Ok(left)
        }
    }

    fn parse_not(tokens: &[String], pos: &mut usize) -> Result<Self, String> {
        if *pos >= tokens.len() {
            return Err("Unexpected end of query".to_string());
        }

        if tokens[*pos].to_uppercase() == "NOT" {
            *pos += 1;
            let inner = Self::parse_not(tokens, pos)?;
            Ok(Self::Not(Box::new(inner)))
        } else {
            Self::parse_primary(tokens, pos)
        }
    }

    fn parse_primary(tokens: &[String], pos: &mut usize) -> Result<Self, String> {
        if *pos >= tokens.len() {
            return Err("Unexpected end of query".to_string());
        }

        let token = &tokens[*pos];
        if token == "(" {
            *pos += 1;
            let expr = Self::parse_or(tokens, pos)?;
            if *pos >= tokens.len() || tokens[*pos] != ")" {
                return Err("Missing closing parenthesis".to_string());
            }
            *pos += 1;
            Ok(expr)
        } else {
            let tag_name = token.to_lowercase();
            if tag_name.is_empty() {
                return Err("Unexpected empty tag name".to_string());
            }
            *pos += 1;
            Ok(Self::Tag(tag_name))
        }
    }

    fn to_sql(&self, conn: &Connection) -> Result<String, String> {
        match self {
            Self::Tag(name) => {
                let tag_exists: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM tags WHERE name = ?1)",
                    [name],
                    |row| row.get(0),
                ).map_err(|e| format!("DB error: {}", e))?;

                if !tag_exists {
                    return Err(format!("Tag '{}' does not exist", name));
                }

                Ok(format!(
                    "SELECT file_path FROM file_tags WHERE tag_id = (SELECT id FROM tags WHERE name = '{}')",
                    name.replace('\'', "''")
                ))
            }
            Self::And(left, right) => {
                let left_sql = left.to_sql(conn)?;
                let right_sql = right.to_sql(conn)?;
                Ok(format!(
                    "SELECT file_path FROM ({}) INTERSECT SELECT file_path FROM ({})",
                    left_sql, right_sql
                ))
            }
            Self::Or(left, right) => {
                let left_sql = left.to_sql(conn)?;
                let right_sql = right.to_sql(conn)?;
                Ok(format!(
                    "SELECT file_path FROM ({}) UNION SELECT file_path FROM ({})",
                    left_sql, right_sql
                ))
            }
            Self::Not(inner) => {
                let inner_sql = inner.to_sql(conn)?;
                Ok(format!(
                    "SELECT DISTINCT ft.file_path FROM file_tags ft WHERE ft.file_path NOT IN ({})",
                    inner_sql
                ))
            }
        }
    }
}

/// Query files by boolean tag expression.
/// Supports AND, OR, NOT operators with precedence: NOT > AND > OR
///
/// # Examples
/// - `"work and important"` - files with BOTH tags
/// - `"work or personal"` - files with EITHER tag
/// - `"work and not archived"` - files with tag1 but NOT tag2
pub fn query_files(conn: &Connection, query: &str) -> Result<Vec<String>, String> {
    let expr = QueryExpr::parse(query)?;
    let sql = expr.to_sql(conn)?;

    let mut stmt = conn.prepare(&sql).map_err(|e| format!("SQL error: {}", e))?;

    let files = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| format!("Query error: {}", e))?
        .collect::<Result<Vec<String>, _>>()
        .map_err(|e| format!("Row error: {}", e))?;

    Ok(files)
}