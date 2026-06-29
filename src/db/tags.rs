//! Tag CRUD operations

use rusqlite::{Connection, Result};

/// Create a new tag
pub fn create_tag(conn: &Connection, name: &str, description: &str) -> Result<i64> {
    conn.execute(
        "INSERT OR IGNORE INTO tags (name, description) VALUES (?1, ?2)",
        [name, description],
    )?;
    let id = conn.query_row(
        "SELECT id FROM tags WHERE name = ?1",
        [name],
        |row| row.get(0),
    )?;
    Ok(id)
}

/// Get all tags
pub fn get_all_tags(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags ORDER BY name")?;
    let tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}

/// Update a tag's name and description
pub fn update_tag(conn: &Connection, tag_id: i64, name: &str, description: &str) -> Result<()> {
    conn.execute(
        "UPDATE tags SET name = ?1, description = ?2 WHERE id = ?3",
        [name, description, &tag_id.to_string()],
    )?;
    Ok(())
}

/// Get a tag by its ID
pub fn get_tag_by_id(conn: &Connection, tag_id: i64) -> Result<Option<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags WHERE id = ?1")?;
    let mut rows = stmt.query([tag_id])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?)))
    } else {
        Ok(None)
    }
}

/// Get a tag by its name
pub fn get_tag_by_name(conn: &Connection, name: &str) -> Result<Option<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags WHERE name = ?1")?;
    let mut rows = stmt.query([name])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?)))
    } else {
        Ok(None)
    }
}