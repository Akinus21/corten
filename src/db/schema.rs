//! Database schema initialization and table creation SQL

/// SQL for creating the tags table
pub const CREATE_TAGS_TABLE: &str = r#"
    CREATE TABLE IF NOT EXISTS tags (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE,
        description TEXT NOT NULL DEFAULT ''
    )
"#;

/// SQL for creating the file_tags table
pub const CREATE_FILE_TAGS_TABLE: &str = r#"
    CREATE TABLE IF NOT EXISTS file_tags (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_path TEXT NOT NULL,
        tag_id INTEGER NOT NULL,
        FOREIGN KEY (tag_id) REFERENCES tags(id),
        UNIQUE(file_path, tag_id)
    )
"#;

/// SQL for creating the config table
pub const CREATE_CONFIG_TABLE: &str = r#"
    CREATE TABLE IF NOT EXISTS config (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    )
"#;

/// Initialize all database tables
pub fn init_schema(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute(CREATE_TAGS_TABLE, [])?;
    conn.execute(CREATE_FILE_TAGS_TABLE, [])?;
    conn.execute(CREATE_CONFIG_TABLE, [])?;
    Ok(())
}