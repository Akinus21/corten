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

/// SQL for creating the sync_log table (Beams change journal).
/// Every tag/file mutation gets logged here so it can be replayed on
/// a peer device. device_id identifies which device originated the
/// change (so a device can skip replaying its own events back to
/// itself); payload is a JSON blob describing the operation in a
/// device-independent way (files referenced by content hash, not
/// local path, since the same file lives at different paths on
/// different machines).
pub const CREATE_SYNC_LOG_TABLE: &str = r#"
    CREATE TABLE IF NOT EXISTS sync_log (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        device_id TEXT NOT NULL,
        operation TEXT NOT NULL,
        payload TEXT NOT NULL,
        timestamp INTEGER NOT NULL
    )
"#;

/// Initialize all database tables
pub fn init_schema(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute(CREATE_TAGS_TABLE, [])?;
    conn.execute(CREATE_FILE_TAGS_TABLE, [])?;
    conn.execute(CREATE_CONFIG_TABLE, [])?;
    conn.execute(CREATE_SYNC_LOG_TABLE, [])?;
    Ok(())
}