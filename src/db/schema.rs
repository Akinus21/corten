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
    migrate_add_content_hash(conn)?;
    migrate_add_tag_conflict_resolution(conn)?;
    migrate_add_file_versioning(conn)?;
    Ok(())
}

/// Migration: add file version history. When a content conflict
/// resolves (two devices edited the same logical file -- matched by
/// tag name + filename, since paths differ across devices -- while
/// both offline), the losing version's bytes get archived here
/// before being overwritten, rather than discarded. tag_name +
/// file_name identify "the same logical document" across devices;
/// content_hash identifies this specific version's bytes.
fn migrate_add_file_versioning(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(file_tags)")?;
    let has_last_modified = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .any(|name| name == "last_modified");
    drop(stmt);
    if !has_last_modified {
        conn.execute("ALTER TABLE file_tags ADD COLUMN last_modified INTEGER NOT NULL DEFAULT 0", [])?;
    }

    conn.execute(
        r#"
        CREATE TABLE IF NOT EXISTS file_versions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            tag_name TEXT NOT NULL,
            file_name TEXT NOT NULL,
            content_hash TEXT NOT NULL,
            device_id TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            archived_path TEXT NOT NULL
        )
        "#,
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_versions_lookup ON file_versions(tag_name, file_name, timestamp)",
        [],
    )?;
    Ok(())
}

/// Migration: add conflict-resolution support to tags.
///   - uuid: a stable identifier that survives renames, so a sync
///     event can say "this is about tag X" even after X's name has
///     changed on the device that sent it. The local autoincrement
///     `id` can't do this -- it's per-device and has no meaning to a
///     peer.
///   - last_modified: a timestamp updated on every change, so when a
///     sync event arrives for a tag that's already been modified
///     since, we can tell whether the incoming change is actually
///     newer (apply it) or older (a stale/conflicting write that
///     lost the race -- discard it) rather than blindly applying
///     whatever arrives.
///   - deleted_tags: a small tombstone table recording (uuid,
///     deleted_at) for tags that have been deleted. Without this, a
///     file-tag event that's actually OLDER than a delete would
///     silently resurrect a tag the user deliberately removed, since
///     there'd be nothing left to compare its timestamp against.
fn migrate_add_tag_conflict_resolution(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(tags)")?;
    let columns: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .collect();
    drop(stmt);

    if !columns.iter().any(|c| c == "uuid") {
        conn.execute("ALTER TABLE tags ADD COLUMN uuid TEXT", [])?;
        conn.execute("CREATE UNIQUE INDEX IF NOT EXISTS idx_tags_uuid ON tags(uuid)", [])?;
    }
    if !columns.iter().any(|c| c == "last_modified") {
        conn.execute("ALTER TABLE tags ADD COLUMN last_modified INTEGER NOT NULL DEFAULT 0", [])?;
    }

    conn.execute(
        r#"
        CREATE TABLE IF NOT EXISTS deleted_tags (
            uuid TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            deleted_at INTEGER NOT NULL
        )
        "#,
        [],
    )?;

    // Backfill uuid/last_modified for any tags created before this
    // migration existed (uuid IS NULL after the ALTER TABLE above).
    let device_id = crate::db::sync::get_or_create_device_id(conn).unwrap_or_default();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut stmt = conn.prepare("SELECT id FROM tags WHERE uuid IS NULL")?;
    let ids: Vec<i64> = stmt
        .query_map([], |row| row.get(0))?
        .filter_map(|r| r.ok())
        .collect();
    drop(stmt);
    for id in ids {
        let uuid = format!("{}-{}-{}", device_id, id, now);
        conn.execute(
            "UPDATE tags SET uuid = ?1, last_modified = ?2 WHERE id = ?3",
            rusqlite::params![uuid, now, id],
        )?;
    }

    Ok(())
}

/// Migration: add a content_hash column to file_tags, populated at
/// tag_file time. This turns "find the local file for this content
/// hash" (needed by Beams sync and blob transfer) from a full re-hash
/// scan of every tagged file into an indexed lookup. Safe to run
/// repeatedly -- checks whether the column already exists first,
/// since SQLite has no ADD COLUMN IF NOT EXISTS.
fn migrate_add_content_hash(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(file_tags)")?;
    let has_column = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .any(|name| name == "content_hash");
    drop(stmt);

    if !has_column {
        conn.execute("ALTER TABLE file_tags ADD COLUMN content_hash TEXT", [])?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_file_tags_content_hash ON file_tags(content_hash)",
            [],
        )?;
    }

    // tag_id and file_path are the columns every hot-path lookup
    // filters on (directory listings by tag_id, orphan/conflict
    // checks by file_path) -- without these, even a properly
    // filtered WHERE clause still means a full table scan.
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_tags_tag_id ON file_tags(tag_id)",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_tags_file_path ON file_tags(file_path)",
        [],
    )?;
    Ok(())
}