//! File registration and tag associations

use rusqlite::{Connection, Result};
use serde_json::json;

use crate::db::tags::{get_or_create_tag, parse_tag_path, tag_exists};

/// Associate a file with a tag
/// Associate a file with a tag without logging a sync event -- see
/// db::tags::create_tag_raw for why this matters. Returns the
/// computed content hash so callers that also need to log don't have
/// to hash the file a second time.
pub(crate) fn tag_file_raw(conn: &Connection, file_path: &str, tag_id: i64, timestamp: Option<i64>) -> Result<Option<String>> {
    let content_hash = crate::db::hash::hash_file_content(std::path::Path::new(file_path));
    let ts = timestamp.unwrap_or_else(crate::db::sync::current_timestamp);
    conn.execute(
        "INSERT OR IGNORE INTO file_tags (file_path, tag_id, content_hash, last_modified) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![file_path, tag_id, content_hash, ts],
    )?;
    // If the row already existed (INSERT OR IGNORE no-op'd) but
    // didn't have a hash yet -- e.g. rows created before this column
    // existed -- backfill it now.
    if let Some(ref hash) = content_hash {
        conn.execute(
            "UPDATE file_tags SET content_hash = ?1 WHERE file_path = ?2 AND tag_id = ?3 AND content_hash IS NULL",
            rusqlite::params![hash, file_path, tag_id],
        )?;
    }
    crate::db::sync::bump_fs_version(conn);
    Ok(content_hash)
}

/// Associate a file with a tag
pub fn tag_file(conn: &Connection, file_path: &str, tag_id: i64) -> Result<()> {
    let content_hash = tag_file_raw(conn, file_path, tag_id, None)?;
    log_file_tag_event(conn, "tag_file", file_path, tag_id, content_hash.as_deref());
    Ok(())
}

/// Look up the local real path of a file by its content hash, using
/// the indexed content_hash column -- an O(1) lookup rather than
/// re-hashing every tagged file. Used by Beams sync (to check "do we
/// already have this content locally before fetching it") and blob
/// transfer (to serve a requested hash's bytes).
pub fn find_file_by_content_hash(conn: &Connection, content_hash: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT file_path FROM file_tags WHERE content_hash = ?1 LIMIT 1",
        [content_hash],
        |row| row.get(0),
    )
    .ok()
    .map(Ok)
    .transpose()
}

/// Find an existing tagged file under the same tag whose basename
/// matches -- used to detect content conflicts. Paths differ across
/// devices, so (tag, filename) is the practical stand-in for "same
/// logical document" rather than an exact path match. Returns
/// (file_path, content_hash, last_modified) for whatever's currently
/// tagged there, if anything.
pub(crate) fn find_existing_version(
    conn: &Connection,
    tag_id: i64,
    file_name: &str,
) -> Result<Option<(String, String, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT file_path, content_hash, last_modified FROM file_tags WHERE tag_id = ?1 AND content_hash IS NOT NULL",
    )?;
    let rows: Vec<(String, String, i64)> = stmt
        .query_map([tag_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .filter_map(|r| r.ok())
        .collect();
    drop(stmt);
    Ok(rows.into_iter().find(|(path, _, _)| {
        std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).as_deref() == Some(file_name)
    }))
}

/// Log a tag_file/untag_file sync event, identifying the file by
/// content hash (stable across devices) plus enough metadata (name,
/// size) that a peer without this content yet knows what it would be
/// fetching. Best-effort: if hashing fails (file already gone, etc.)
/// the sync event is just skipped rather than failing the whole
/// tag/untag operation.
fn log_file_tag_event(conn: &Connection, operation: &str, file_path: &str, tag_id: i64, precomputed_hash: Option<&str>) {
    let tag_name = conn
        .query_row("SELECT name FROM tags WHERE id = ?1", [tag_id], |row| row.get::<_, String>(0))
        .ok();
    let Some(tag_name) = tag_name else { return };

    let path = std::path::Path::new(file_path);
    let content_hash = match precomputed_hash {
        Some(h) => h.to_string(),
        None => match crate::db::hash::hash_file_content(path) {
            Some(h) => h,
            None => return,
        },
    };
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);

    let _ = crate::db::sync::log_event(
        conn,
        operation,
        &json!({
            "content_hash": content_hash,
            "tag_name": tag_name,
            "file_name": file_name,
            "size": size,
        }),
    );
}

/// Tag a file with a hierarchical tag and all its parent component tags.
/// For example, tagging with "school/art/images" will tag the file with:
/// - school
/// - art
/// - images
/// - school/art
/// - school/art/images
///
/// This ensures that querying for any component tag will find the file.
pub fn tag_file_with_parents(conn: &Connection, file_path: &str, tag_name: &str) -> Result<()> {
    let components = parse_tag_path(tag_name);

    if components.is_empty() {
        return Ok(());
    }

    // Only create the exact tag, not parent tags
    // Parent tags must be created separately if needed
    if !tag_exists(conn, tag_name)? {
        get_or_create_tag(conn, tag_name, "")?;
    }

    let tag_id = conn.query_row(
        "SELECT id FROM tags WHERE name = ?1",
        [tag_name],
        |row| row.get(0),
    )?;

    tag_file(conn, file_path, tag_id)?;

    Ok(())
}

/// Get all tag IDs that are components (ancestors) of a given tag path.
/// For "school/art/images", returns IDs for: school, art, images, school/art, school/art/images
pub fn get_all_component_tag_ids(conn: &Connection, tag_name: &str) -> Result<Vec<i64>> {
    let components = parse_tag_path(tag_name);
    let mut ids = Vec::new();

    let mut current_path = String::new();

    for component in components.iter() {
        if !current_path.is_empty() {
            current_path.push('/');
        }
        current_path.push_str(component);

        if let Some((id, _, _)) = crate::db::tags::get_tag_by_name(conn, &current_path)? {
            ids.push(id);
        }
    }

    Ok(ids)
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

/// Get just the tag names for a file
pub fn get_file_tags(conn: &Connection, file_path: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT t.name
         FROM tags t
         JOIN file_tags ft ON t.id = ft.tag_id
         WHERE ft.file_path = ?1
         ORDER BY t.name"
    )?;
    let tags = stmt
        .query_map([file_path], |row| row.get(0))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}

/// Remove a tag from a file
/// Remove a tag from a file without logging a sync event -- see
/// db::tags::create_tag_raw for why this matters.
pub(crate) fn untag_file_raw(conn: &Connection, file_path: &str, tag_name: &str) -> Result<()> {
    let tag_id: Option<i64> = conn.query_row(
        "SELECT id FROM tags WHERE name = ?1",
        [tag_name],
        |row| row.get(0),
    ).ok();
    if let Some(tag_id) = tag_id {
        conn.execute(
            "DELETE FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
            [file_path, &tag_id.to_string()],
        )?;
        crate::db::sync::bump_fs_version(conn);
    }
    Ok(())
}

/// Remove a tag from a file
pub fn untag_file(conn: &Connection, file_path: &str, tag_name: &str) -> Result<()> {
    let tag_id: Option<i64> = conn.query_row(
        "SELECT id FROM tags WHERE name = ?1",
        [tag_name],
        |row| row.get(0),
    ).ok();
    
    if let Some(tag_id) = tag_id {
        let stored_hash: Option<String> = conn
            .query_row(
                "SELECT content_hash FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
                [file_path, &tag_id.to_string()],
                |row| row.get(0),
            )
            .ok()
            .flatten();
        conn.execute(
            "DELETE FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
            [file_path, &tag_id.to_string()],
        )?;
        log_file_tag_event(conn, "untag_file", file_path, tag_id, stored_hash.as_deref());
    }
    
    Ok(())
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

/// Files tagged with one specific tag -- filtered at the SQL level
/// via the tag_id index, rather than fetching every file_tags row in
/// the database and filtering in Rust. This is the query hot paths
/// (directory listings, rename checks) should use instead of
/// get_all_file_tags whenever they only care about one tag.
pub fn get_file_tags_for_tag(conn: &Connection, tag_id: i64) -> Result<Vec<(String, Option<String>)>> {
    let mut stmt = conn.prepare(
        "SELECT file_path, content_hash FROM file_tags WHERE tag_id = ?1 ORDER BY file_path"
    )?;
    let rows = stmt
        .query_map([tag_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tags::create_tag;

    // Helper to create an in-memory DB with schema
    fn create_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::schema::init_schema(&conn).unwrap();
        conn
    }

    // ============================================================
    // TAG_FILE TESTS
    // ============================================================

    #[test]
    fn test_tag_file_success() {
        let conn = create_test_db();
        let tag_id = create_tag(&conn, "work", "Work related").unwrap();

        tag_file(&conn, "/path/to/file.txt", tag_id).unwrap();

        // Verify the association exists
        let mut stmt = conn.prepare(
            "SELECT file_path, tag_id FROM file_tags WHERE file_path = ?1"
        ).unwrap();
        let (file_path, retrieved_tag_id): (String, i64) = stmt.query_row(
            ["/path/to/file.txt"],
            |row| Ok((row.get(0)?, row.get(1)?))
        ).unwrap();

        assert_eq!(file_path, "/path/to/file.txt");
        assert_eq!(retrieved_tag_id, tag_id);
    }

    #[test]
    fn test_tag_file_duplicate_association() {
        let conn = create_test_db();
        let tag_id = create_tag(&conn, "work", "Work related").unwrap();

        // Tag the same file twice
        tag_file(&conn, "/path/to/file.txt", tag_id).unwrap();
        tag_file(&conn, "/path/to/file.txt", tag_id).unwrap();

        // Should still only have one association
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
            ["/path/to/file.txt", &tag_id.to_string()],
            |row| row.get(0)
        ).unwrap();

        assert_eq!(count, 1);
    }

    #[test]
    fn test_tag_file_multiple_tags() {
        let conn = create_test_db();
        let tag1 = create_tag(&conn, "work", "Work").unwrap();
        let tag2 = create_tag(&conn, "important", "Important").unwrap();

        tag_file(&conn, "/path/to/file.txt", tag1).unwrap();
        tag_file(&conn, "/path/to/file.txt", tag2).unwrap();

        let tags = get_tags_for_file(&conn, "/path/to/file.txt").unwrap();
        assert_eq!(tags.len(), 2);
    }

    #[test]
    fn test_tag_file_multiple_files_same_tag() {
        let conn = create_test_db();
        let tag_id = create_tag(&conn, "work", "Work").unwrap();

        tag_file(&conn, "/path/file1.txt", tag_id).unwrap();
        tag_file(&conn, "/path/file2.txt", tag_id).unwrap();

        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_tags WHERE tag_id = ?1",
            [&tag_id.to_string()],
            |row| row.get(0)
        ).unwrap();

        assert_eq!(count, 2);
    }

    // ============================================================
    // GET_TAGS_FOR_FILE TESTS
    // ============================================================

    #[test]
    fn test_get_tags_for_file_with_tags() {
        let conn = create_test_db();
        let tag1 = create_tag(&conn, "work", "Work").unwrap();
        let tag2 = create_tag(&conn, "important", "Important").unwrap();

        tag_file(&conn, "/path/to/file.txt", tag1).unwrap();
        tag_file(&conn, "/path/to/file.txt", tag2).unwrap();

        let tags = get_tags_for_file(&conn, "/path/to/file.txt").unwrap();

        assert_eq!(tags.len(), 2);
        // Should be ordered by name
        assert_eq!(tags[0].1, "important");
        assert_eq!(tags[1].1, "work");
    }

    #[test]
    fn test_get_tags_for_file_no_tags() {
        let conn = create_test_db();
        create_tag(&conn, "work", "Work").unwrap();

        let tags = get_tags_for_file(&conn, "/path/to/file.txt").unwrap();

        assert!(tags.is_empty());
    }

    #[test]
    fn test_get_tags_for_file_not_in_db() {
        let conn = create_test_db();

        let tags = get_tags_for_file(&conn, "/nonexistent/file.txt").unwrap();

        assert!(tags.is_empty());
    }

    #[test]
    fn test_get_tags_for_file_special_characters_in_path() {
        let conn = create_test_db();
        let tag_id = create_tag(&conn, "work", "Work").unwrap();

        tag_file(&conn, "/path/with spaces/file.txt", tag_id).unwrap();

        let tags = get_tags_for_file(&conn, "/path/with spaces/file.txt").unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].1, "work");
    }

    // ============================================================
    // GET_ALL_FILE_TAGS TESTS
    // ============================================================

    #[test]
    fn test_get_all_file_tags_empty() {
        let conn = create_test_db();

        let file_tags = get_all_file_tags(&conn).unwrap();

        assert!(file_tags.is_empty());
    }

    #[test]
    fn test_get_all_file_tags_single_file_multiple_tags() {
        let conn = create_test_db();
        let tag1 = create_tag(&conn, "work", "Work").unwrap();
        let tag2 = create_tag(&conn, "important", "Important").unwrap();

        tag_file(&conn, "/path/to/file.txt", tag1).unwrap();
        tag_file(&conn, "/path/to/file.txt", tag2).unwrap();

        let file_tags = get_all_file_tags(&conn).unwrap();

        assert_eq!(file_tags.len(), 2);
        // Should be ordered by file_path, then tag name
        assert_eq!(file_tags[0].0, "/path/to/file.txt");
        assert_eq!(file_tags[1].0, "/path/to/file.txt");
    }

    #[test]
    fn test_get_all_file_tags_multiple_files() {
        let conn = create_test_db();
        let tag1 = create_tag(&conn, "work", "Work").unwrap();
        let tag2 = create_tag(&conn, "personal", "Personal").unwrap();

        tag_file(&conn, "/path/file1.txt", tag1).unwrap();
        tag_file(&conn, "/path/file2.txt", tag2).unwrap();

        let file_tags = get_all_file_tags(&conn).unwrap();

        assert_eq!(file_tags.len(), 2);
        // Ordered by file_path
        assert!(file_tags[0].0.contains("file1"));
        assert!(file_tags[1].0.contains("file2"));
    }

    #[test]
    fn test_get_all_file_tags_correct_data() {
        let conn = create_test_db();
        let tag_id = create_tag(&conn, "work", "Work related").unwrap();

        tag_file(&conn, "/test/file.txt", tag_id).unwrap();

        let file_tags = get_all_file_tags(&conn).unwrap();

        assert_eq!(file_tags.len(), 1);
        assert_eq!(file_tags[0].0, "/test/file.txt");
        assert_eq!(file_tags[0].2, "work");
        assert_eq!(file_tags[0].3, "Work related");
    }
}
