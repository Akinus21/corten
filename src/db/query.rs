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

        let chars: Vec<char> = query.chars().collect();
        let mut i = 0;

        while i < chars.len() {
            let ch = chars[i];

            match ch {
                '(' => {
                    if !current.is_empty() {
                        tokens.push(Self::process_token(&current));
                        current.clear();
                    }
                    tokens.push("(".to_string());
                    in_parens += 1;
                    i += 1;
                }
                ')' => {
                    if !current.is_empty() {
                        tokens.push(Self::process_token(&current));
                        current.clear();
                    }
                    tokens.push(")".to_string());
                    in_parens -= 1;
                    i += 1;
                }
                ' ' | '\t' | '\n' => {
                    if !current.is_empty() {
                        tokens.push(Self::process_token(&current));
                        current.clear();
                    }
                    i += 1;
                }
                ',' => {
                    if !current.is_empty() {
                        tokens.push(Self::process_token(&current));
                        current.clear();
                    }
                    tokens.push(",".to_string());
                    i += 1;
                }
                '|' => {
                    if !current.is_empty() {
                        tokens.push(Self::process_token(&current));
                        current.clear();
                    }
                    tokens.push("|".to_string());
                    i += 1;
                }
                '/' => {
                    // "/" is AND only when it's a standalone token (surrounded by whitespace)
                    // "art/images" is a single tag, but "art / images" is art AND images
                    // Check if this "/" is surrounded by non-whitespace (then it's part of a token)
                    let prev_is_whitespace = i == 0 || chars[i-1] == ' ' || chars[i-1] == '\t' || chars[i-1] == '\n';
                    let next_is_whitespace = i + 1 >= chars.len() || chars[i+1] == ' ' || chars[i+1] == '\t' || chars[i+1] == '\n';

                    if prev_is_whitespace && next_is_whitespace {
                        // Standalone "/" - it's an AND operator
                        if !current.is_empty() {
                            tokens.push(Self::process_token(&current));
                            current.clear();
                        }
                        tokens.push("/".to_string());
                    } else {
                        // "/" is part of a token (like "art/images")
                        current.push(ch);
                    }
                    i += 1;
                }
                _ => {
                    current.push(ch);
                    i += 1;
                }
            }
        }

        if !current.is_empty() {
            tokens.push(Self::process_token(&current));
        }

        // Convert operators
        tokens.into_iter()
            .map(|t| match t.as_str() {
                "/" | "," => "AND".to_string(),
                "|" => "OR".to_string(),
                _ => t,
            })
            .collect()
    }

    fn process_token(s: &str) -> String {
        let upper = s.to_uppercase();
        match upper.as_str() {
            "AND" | "OR" | "NOT" => upper,
            _ => s.to_string(),
        }
    }

    fn parse_or(tokens: &[String], pos: &mut usize) -> Result<Self, String> {
        let mut left = Self::parse_and(tokens, pos)?;

        loop {
            if *pos >= tokens.len() {
                return Ok(left);
            }

            let next = tokens[*pos].to_uppercase();
            if next == "OR" {
                *pos += 1;
                let right = Self::parse_and(tokens, pos)?;
                // Left associative: (left OR right) continues
                let new_left = Self::Or(Box::new(left), Box::new(right));
                left = new_left;
            } else {
                return Ok(left);
            }
        }
    }

    fn parse_and(tokens: &[String], pos: &mut usize) -> Result<Self, String> {
        let mut left = Self::parse_not(tokens, pos)?;

        loop {
            if *pos >= tokens.len() {
                return Ok(left);
            }

            let next = tokens[*pos].to_uppercase();
            if next == "AND" {
                *pos += 1;
                let right = Self::parse_not(tokens, pos)?;
                // Left associative: (left AND right) continues
                let new_left = Self::And(Box::new(left), Box::new(right));
                left = new_left;
            } else {
                return Ok(left);
            }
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
            // Before parsing a primary, check if we're at an AND or OR operator
            // If so, return error so parse_and's loop can handle it
            let upper = tokens[*pos].to_uppercase();
            if upper == "AND" || upper == "OR" {
                return Err("Unexpected operator".to_string());
            }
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
                let safe_name = name.replace('\'', "''");

                // Check if the name contains "/" - if so, it's a hierarchical path search
                // e.g., "art/images" should only match tags that CONTAIN "art/images" in order
                // e.g., "school/art" should only match tags containing "school/art" in order
                if name.contains('/') {
                    // Hierarchical path search - match tags that contain this path
                    let path_pattern = format!("%{}%", name);
                    let tag_exists: bool = conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM tags WHERE name LIKE ?1)",
                        [&path_pattern],
                        |row| row.get(0),
                    ).map_err(|e| format!("DB error: {}", e))?;

                    if tag_exists {
                        return Ok(format!(
                            "SELECT DISTINCT ft.file_path FROM file_tags ft
                             JOIN tags t ON ft.tag_id = t.id
                             WHERE t.name LIKE '%{}%'",
                            safe_name
                        ));
                    } else {
                        return Ok("SELECT file_path FROM file_tags WHERE 1=0".to_string());
                    }
                }

                // Check if tag with exact name exists
                let exact_exists: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM tags WHERE name = ?1)",
                    [name],
                    |row| row.get(0),
                ).map_err(|e| format!("DB error: {}", e))?;

                if exact_exists {
                    // Match tags that are either exact or contain this as a component
                    Ok(format!(
                        "SELECT DISTINCT ft.file_path FROM file_tags ft
                         JOIN tags t ON ft.tag_id = t.id
                         WHERE t.name = '{}'
                            OR t.name LIKE '%/{}'",
                        safe_name, safe_name
                    ))
                } else {
                    // Tag doesn't exist exactly - check if any tag contains this as a component
                    let like_pattern1 = format!("%/{}", name);
                    let like_pattern2 = format!("{}%", name);
                    let like_pattern3 = format!("%{}%", name);
                    let component_match_exists: bool = conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM tags WHERE name LIKE ?1 OR name LIKE ?2 OR name LIKE ?3)",
                        [&like_pattern1, &like_pattern2, &like_pattern3],
                        |row| row.get(0),
                    ).map_err(|e| format!("DB error: {}", e))?;

                    if component_match_exists {
                        Ok(format!(
                            "SELECT DISTINCT ft.file_path FROM file_tags ft
                             JOIN tags t ON ft.tag_id = t.id
                             WHERE t.name LIKE '%/{}'
                                OR t.name LIKE '{}%'
                                OR t.name LIKE '%/{}%'",
                            safe_name, safe_name, safe_name
                        ))
                    } else {
                        Ok("SELECT file_path FROM file_tags WHERE 1=0".to_string())
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::{CREATE_TAGS_TABLE, CREATE_FILE_TAGS_TABLE};

    // Helper to create an in-memory DB with schema for testing to_sql
    fn create_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(CREATE_TAGS_TABLE, []).unwrap();
        conn.execute(CREATE_FILE_TAGS_TABLE, []).unwrap();
        // Insert test tags
        conn.execute("INSERT INTO tags (name, description) VALUES ('work', '')", []).unwrap();
        conn.execute("INSERT INTO tags (name, description) VALUES ('important', '')", []).unwrap();
        conn.execute("INSERT INTO tags (name, description) VALUES ('archived', '')", []).unwrap();
        conn.execute("INSERT INTO tags (name, description) VALUES ('personal', '')", []).unwrap();
        conn
    }

    // ============================================================
    // TOKENIZE TESTS
    // ============================================================

    #[test]
    fn test_tokenize_basic() {
        let tokens = QueryExpr::tokenize("work and important");
        assert_eq!(tokens, vec!["work", "AND", "important"]);
    }

    #[test]
    fn test_tokenize_empty_string() {
        let tokens = QueryExpr::tokenize("");
        assert!(tokens.is_empty());
    }

    #[test]
    fn test_tokenize_single_tag() {
        let tokens = QueryExpr::tokenize("work");
        assert_eq!(tokens, vec!["work"]);
    }

    #[test]
    fn test_tokenize_with_whitespace() {
        let tokens = QueryExpr::tokenize("  work   and   important  ");
        assert_eq!(tokens, vec!["work", "AND", "important"]);
    }

    #[test]
    fn test_tokenize_with_tabs_and_newlines() {
        let tokens = QueryExpr::tokenize("work\tand\nimportant");
        assert_eq!(tokens, vec!["work", "AND", "important"]);
    }

    #[test]
    fn test_tokenize_parentheses() {
        let tokens = QueryExpr::tokenize("(work and important)");
        assert_eq!(tokens, vec!["(", "work", "AND", "important", ")"]);
    }

    #[test]
    fn test_tokenize_nested_parentheses() {
        let tokens = QueryExpr::tokenize("(work or personal) and important");
        assert_eq!(tokens, vec!["(", "work", "OR", "personal", ")", "AND", "important"]);
    }

    #[test]
    fn test_tokenize_multiple_parentheses() {
        let tokens = QueryExpr::tokenize("((work))");
        assert_eq!(tokens, vec!["(", "(", "work", ")", ")"]);
    }

    #[test]
    fn test_tokenize_preserves_text_in_parentheses() {
        let tokens = QueryExpr::tokenize("(work important)");
        assert_eq!(tokens, vec!["(", "work", "important", ")"]);
    }

    // ============================================================
    // PARSE TESTS - Simple Tags
    // ============================================================

    #[test]
    fn test_parse_single_tag() {
        let result = QueryExpr::parse("work").unwrap();
        assert_eq!(result, QueryExpr::Tag("work".to_string()));
    }

    #[test]
    fn test_parse_single_tag_case_insensitive() {
        let result = QueryExpr::parse("WORK").unwrap();
        assert_eq!(result, QueryExpr::Tag("work".to_string()));
    }

    #[test]
    fn test_parse_single_tag_mixed_case() {
        let result = QueryExpr::parse("WoRk").unwrap();
        assert_eq!(result, QueryExpr::Tag("work".to_string()));
    }

    #[test]
    fn test_parse_empty_query() {
        let result = QueryExpr::parse("");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_whitespace_only() {
        let result = QueryExpr::parse("   ");
        assert!(result.is_err());
    }

    // ============================================================
    // PARSE TESTS - AND
    // ============================================================

    #[test]
    fn test_parse_and_basic() {
        let result = QueryExpr::parse("work and important").unwrap();
        assert_eq!(
            result,
            QueryExpr::And(
                Box::new(QueryExpr::Tag("work".to_string())),
                Box::new(QueryExpr::Tag("important".to_string()))
            )
        );
    }

    #[test]
    fn test_parse_and_case_insensitive() {
        let result = QueryExpr::parse("work AND important").unwrap();
        assert_eq!(
            result,
            QueryExpr::And(
                Box::new(QueryExpr::Tag("work".to_string())),
                Box::new(QueryExpr::Tag("important".to_string()))
            )
        );
    }

    #[test]
    fn test_parse_multiple_and() {
        let result = QueryExpr::parse("work and important and archived").unwrap();
        // Left associative: (work and important) and archived
        assert_eq!(
            result,
            QueryExpr::And(
                Box::new(QueryExpr::And(
                    Box::new(QueryExpr::Tag("work".to_string())),
                    Box::new(QueryExpr::Tag("important".to_string()))
                )),
                Box::new(QueryExpr::Tag("archived".to_string()))
            )
        );
    }

    // ============================================================
    // PARSE TESTS - OR
    // ============================================================

    #[test]
    fn test_parse_or_basic() {
        let result = QueryExpr::parse("work or personal").unwrap();
        assert_eq!(
            result,
            QueryExpr::Or(
                Box::new(QueryExpr::Tag("work".to_string())),
                Box::new(QueryExpr::Tag("personal".to_string()))
            )
        );
    }

    #[test]
    fn test_parse_or_case_insensitive() {
        let result = QueryExpr::parse("work OR personal").unwrap();
        assert_eq!(
            result,
            QueryExpr::Or(
                Box::new(QueryExpr::Tag("work".to_string())),
                Box::new(QueryExpr::Tag("personal".to_string()))
            )
        );
    }

    #[test]
    fn test_parse_multiple_or() {
        let result = QueryExpr::parse("work or personal or archived").unwrap();
        // Left associative: (work or personal) or archived
        assert_eq!(
            result,
            QueryExpr::Or(
                Box::new(QueryExpr::Or(
                    Box::new(QueryExpr::Tag("work".to_string())),
                    Box::new(QueryExpr::Tag("personal".to_string()))
                )),
                Box::new(QueryExpr::Tag("archived".to_string()))
            )
        );
    }

    // ============================================================
    // PARSE TESTS - NOT
    // ============================================================

    #[test]
    fn test_parse_not_basic() {
        let result = QueryExpr::parse("not archived").unwrap();
        assert_eq!(
            result,
            QueryExpr::Not(Box::new(QueryExpr::Tag("archived".to_string())))
        );
    }

    #[test]
    fn test_parse_not_case_insensitive() {
        let result = QueryExpr::parse("NOT archived").unwrap();
        assert_eq!(
            result,
            QueryExpr::Not(Box::new(QueryExpr::Tag("archived".to_string())))
        );
    }

    #[test]
    fn test_parse_double_not() {
        let result = QueryExpr::parse("not not work").unwrap();
        assert_eq!(
            result,
            QueryExpr::Not(Box::new(QueryExpr::Not(Box::new(QueryExpr::Tag("work".to_string())))))
        );
    }

    // ============================================================
    // PARSE TESTS - Operator Precedence
    // ============================================================

    #[test]
    fn test_parse_precedence_and_before_or() {
        // AND has higher precedence than OR, so "work or personal and archived"
        // parses as: work OR (personal AND archived)
        let result = QueryExpr::parse("work or personal and archived").unwrap();
        assert_eq!(
            result,
            QueryExpr::Or(
                Box::new(QueryExpr::Tag("work".to_string())),
                Box::new(QueryExpr::And(
                    Box::new(QueryExpr::Tag("personal".to_string())),
                    Box::new(QueryExpr::Tag("archived".to_string()))
                ))
            )
        );
    }

    #[test]
    fn test_parse_precedence_not_before_and() {
        // NOT has highest precedence, so "work and not archived"
        // parses as: work AND (NOT archived)
        let result = QueryExpr::parse("work and not archived").unwrap();
        assert_eq!(
            result,
            QueryExpr::And(
                Box::new(QueryExpr::Tag("work".to_string())),
                Box::new(QueryExpr::Not(Box::new(QueryExpr::Tag("archived".to_string()))))
            )
        );
    }

    #[test]
    fn test_parse_precedence_not_before_or() {
        // NOT has highest precedence, so "work or not archived"
        // parses as: work OR (NOT archived)
        let result = QueryExpr::parse("work or not archived").unwrap();
        assert_eq!(
            result,
            QueryExpr::Or(
                Box::new(QueryExpr::Tag("work".to_string())),
                Box::new(QueryExpr::Not(Box::new(QueryExpr::Tag("archived".to_string()))))
            )
        );
    }

    // ============================================================
    // PARSE TESTS - Parentheses
    // ============================================================

    #[test]
    fn test_parse_parentheses_or_before_and() {
        // Parentheses override precedence: "(work or personal) and archived"
        let result = QueryExpr::parse("(work or personal) and archived").unwrap();
        assert_eq!(
            result,
            QueryExpr::And(
                Box::new(QueryExpr::Or(
                    Box::new(QueryExpr::Tag("work".to_string())),
                    Box::new(QueryExpr::Tag("personal".to_string()))
                )),
                Box::new(QueryExpr::Tag("archived".to_string()))
            )
        );
    }

    #[test]
    fn test_parse_nested_parentheses() {
        let result = QueryExpr::parse("((work))").unwrap();
        assert_eq!(result, QueryExpr::Tag("work".to_string()));
    }

    #[test]
    fn test_parse_complex_nested() {
        let result = QueryExpr::parse("(work and not personal) or archived").unwrap();
        assert_eq!(
            result,
            QueryExpr::Or(
                Box::new(QueryExpr::And(
                    Box::new(QueryExpr::Tag("work".to_string())),
                    Box::new(QueryExpr::Not(Box::new(QueryExpr::Tag("personal".to_string()))))
                )),
                Box::new(QueryExpr::Tag("archived".to_string()))
            )
        );
    }

    #[test]
    fn test_parse_missing_closing_parenthesis() {
        let result = QueryExpr::parse("(work and important");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Missing closing parenthesis"));
    }

    #[test]
    fn test_parse_extra_closing_parenthesis() {
        // Extra closing parenthesis will be treated as a tag name
        let result = QueryExpr::parse("work)");
        let parsed = result.unwrap();
        assert_eq!(parsed, QueryExpr::Tag("work)".to_string()));
    }

    // ============================================================
    // TO_SQL TESTS
    // ============================================================

    #[test]
    fn test_to_sql_single_tag() {
        let conn = create_test_db();
        let expr = QueryExpr::Tag("work".to_string());
        let sql = expr.to_sql(&conn).unwrap();
        assert!(sql.contains("SELECT file_path FROM file_tags"));
        assert!(sql.contains("WHERE name = 'work'"));
    }

    #[test]
    fn test_to_sql_and() {
        let conn = create_test_db();
        let expr = QueryExpr::And(
            Box::new(QueryExpr::Tag("work".to_string())),
            Box::new(QueryExpr::Tag("important".to_string())),
        );
        let sql = expr.to_sql(&conn).unwrap();
        assert!(sql.contains("INTERSECT"));
    }

    #[test]
    fn test_to_sql_or() {
        let conn = create_test_db();
        let expr = QueryExpr::Or(
            Box::new(QueryExpr::Tag("work".to_string())),
            Box::new(QueryExpr::Tag("personal".to_string())),
        );
        let sql = expr.to_sql(&conn).unwrap();
        assert!(sql.contains("UNION"));
    }

    #[test]
    fn test_to_sql_not() {
        let conn = create_test_db();
        let expr = QueryExpr::Not(Box::new(QueryExpr::Tag("archived".to_string())));
        let sql = expr.to_sql(&conn).unwrap();
        assert!(sql.contains("NOT IN"));
    }

    #[test]
    fn test_to_sql_nonexistent_tag() {
        let conn = create_test_db();
        let expr = QueryExpr::Tag("nonexistent".to_string());
        let result = expr.to_sql(&conn);
        // Returns valid SQL that returns no rows (not an error)
        assert!(result.is_ok());
        let sql = result.unwrap();
        assert!(sql.contains("1=0"));
    }

    // ============================================================
    // ERROR CASES
    // ============================================================

    #[test]
    fn test_parse_empty_string_error() {
        let result = QueryExpr::parse("");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_unexpected_end_in_not() {
        // "not" followed by nothing
        let result = QueryExpr::parse("not");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_unexpected_end_in_primary() {
        // Just a closing paren without opening
        let result = QueryExpr::parse(")");
        // This parses as Tag(")") since ) outside parens is treated as text
        let parsed = result.unwrap();
        assert_eq!(parsed, QueryExpr::Tag(")".to_string()));
    }

    #[test]
    fn test_parse_tag_with_sql_injection_attempt() {
        // Tag names with quotes should be handled safely
        let conn = create_test_db();
        let expr = QueryExpr::Tag("work' OR '1'='1".to_string());
        let sql = expr.to_sql(&conn);
        // SQL is valid but returns no rows since the tag doesn't exist
        assert!(sql.is_ok());
    }

    // ============================================================
    // INTEGRATION TESTS
    // ============================================================

    #[test]
    fn test_query_files_empty_result() {
        let conn = create_test_db();
        // Create a file tag association
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/file.txt', 1)",
            [],
        ).unwrap();

        let result = query_files(&conn, "nonexistent");
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn test_query_files_simple_tag() {
        let conn = create_test_db();
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/work.txt', 1)",
            [],
        ).unwrap();

        let result = query_files(&conn, "work").unwrap();
        assert_eq!(result, vec!["/test/work.txt"]);
    }

    #[test]
    fn test_query_files_and() {
        let conn = create_test_db();
        // Create two tags for same file
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/file.txt', 1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/file.txt', 2)",
            [],
        ).unwrap();

        let result = query_files(&conn, "work and important").unwrap();
        assert_eq!(result, vec!["/test/file.txt"]);
    }

    #[test]
    fn test_query_files_or() {
        let conn = create_test_db();
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/work.txt', 1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/personal.txt', 4)",
            [],
        ).unwrap();

        let result = query_files(&conn, "work or personal").unwrap();
        assert!(result.contains(&"/test/work.txt".to_string()));
        assert!(result.contains(&"/test/personal.txt".to_string()));
    }

    #[test]
    fn test_query_files_not() {
        let conn = create_test_db();
        // Create files with work tag, some archived some not
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/active.txt', 1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/archived.txt', 1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO file_tags (file_path, tag_id) VALUES ('/test/archived.txt', 3)",
            [],
        ).unwrap();

        let result = query_files(&conn, "work and not archived").unwrap();
        assert_eq!(result, vec!["/test/active.txt"]);
    }
}
