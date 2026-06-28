use rusqlite::{Connection, Result};
use std::path::PathBuf;

pub fn get_db_path() -> PathBuf {
    let mut path = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push("corten");
    std::fs::create_dir_all(&path).ok();
    path.push("corten.db");
    path
}

pub fn init_db() -> Result<Connection> {
    let db_path = get_db_path();
    let conn = Connection::open(&db_path)?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            description TEXT NOT NULL DEFAULT ''
        )",
        [],
    )?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS file_tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_path TEXT NOT NULL,
            tag_id INTEGER NOT NULL,
            FOREIGN KEY (tag_id) REFERENCES tags(id),
            UNIQUE(file_path, tag_id)
        )",
        [],
    )?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS config (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        )",
        [],
    )?;

    Ok(conn)
}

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

pub fn get_all_tags(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags ORDER BY name")?;
    let tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}

pub fn tag_file(conn: &Connection, file_path: &str, tag_id: i64) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO file_tags (file_path, tag_id) VALUES (?1, ?2)",
        [file_path, &tag_id.to_string()],
    )?;
    Ok(())
}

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

pub fn update_tag(conn: &Connection, tag_id: i64, name: &str, description: &str) -> Result<()> {
    conn.execute(
        "UPDATE tags SET name = ?1, description = ?2 WHERE id = ?3",
        [name, description, &tag_id.to_string()],
    )?;
    Ok(())
}

pub fn get_tag_by_id(conn: &Connection, tag_id: i64) -> Result<Option<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags WHERE id = ?1")?;
    let mut rows = stmt.query([tag_id])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?)))
    } else {
        Ok(None)
    }
}

pub fn get_tag_by_name(conn: &Connection, name: &str) -> Result<Option<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags WHERE name = ?1")?;
    let mut rows = stmt.query([name])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?)))
    } else {
        Ok(None)
    }
}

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
