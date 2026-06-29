//! File registration and tag associations

use rusqlite::{Connection, Result};

/// Associate a file with a tag
pub fn tag_file(conn: &Connection, file_path: &str, tag_id: i64) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO file_tags (file_path, tag_id) VALUES (?1, ?2)",
        [file_path, &tag_id.to_string()],
    )?;
    Ok(())
}

/// Get all tags for a file
pub fn get_tags_for_file(conn: &Connection, file_path: &str) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.description
         FROM tags t
         JOIN file_tags ft ON t.id = ft.tag_id
         WHERE ft.file_path = ?1
         ORDER BY t.name"
    )?;
    let tags = stmt
        .query_map([file_path], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}

/// Get all file-tag associations
pub fn get_all_file_tags(conn: &Connection) -> Result<Vec<(String, i64, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT ft.file_path, t.id, t.name, t.description
         FROM file_tags ft
         JOIN tags t ON t.id = ft.tag_id
         ORDER BY ft.file_path, t.name"
    )?;
    let file_tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(file_tags)
}