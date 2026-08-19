//! Tag CRUD operations
//!
//! Tags support hierarchical naming using `/` or `.` as separators.
//! For example, `school/art/images` creates tags: `school`, `school/art`, and `school/art/images`.
//! Each component tag can have its own description.

use rusqlite::{Connection, Result};
use serde_json::json;

use crate::db::sync::current_timestamp;

/// A stable identifier for a new tag -- device_id (globally unique)
/// plus nanosecond timestamp, so it's unique across devices without
/// needing a real UUID library dependency.
fn generate_tag_uuid(conn: &Connection) -> String {
    let device_id = crate::db::sync::get_or_create_device_id(conn).unwrap_or_default();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", device_id, nanos)
}

/// Parse a tag path into its component parts.
/// Handles both `/` and `.` as separators.
/// e.g., "school/art/images" -> ["school", "art", "images"]
/// e.g., "school.art.images" -> ["school", "art", "images"]
/// e.g., "school" -> ["school"]
pub fn parse_tag_path(path: &str) -> Vec<&str> {
    if path.contains('/') {
        path.split('/').filter(|s| !s.is_empty()).collect()
    } else if path.contains('.') {
        path.split('.').filter(|s| !s.is_empty()).collect()
    } else {
        vec![path]
    }
}

/// Check if a tag with the exact name exists (case-insensitive)
pub fn tag_exists(conn: &Connection, name: &str) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM tags WHERE name = ?1 COLLATE NOCASE",
        [name],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Create a new tag (does not create parent component tags)
/// Create a tag without logging a sync event. Used when replaying an
/// event that ALREADY came from a peer (see apply_event) -- logging
/// it again here would create a new local event out of a replayed
/// one, which is exactly what caused the event count to explode into
/// a runaway feedback loop (pull an event, apply it, that logs a new
/// event, push it, peer applies it, that logs another new event on
/// their side, pull it again, forever).
pub(crate) fn create_tag_raw(conn: &Connection, name: &str, description: &str, uuid: Option<&str>) -> Result<i64> {
    let owned_uuid;
    let uuid_to_use = match uuid {
        Some(u) => u,
        None => {
            owned_uuid = generate_tag_uuid(conn);
            &owned_uuid
        }
    };
    let now = current_timestamp();
    conn.execute(
        "INSERT OR IGNORE INTO tags (name, description, uuid, last_modified) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![name, description, uuid_to_use, now],
    )?;
    crate::db::sync::bump_fs_version(conn);
    conn.query_row(
        "SELECT id FROM tags WHERE name = ?1",
        [name],
        |row| row.get(0),
    )
}

pub fn create_tag(conn: &Connection, name: &str, description: &str) -> Result<i64> {
    let id = create_tag_raw(conn, name, description, None)?;
    let uuid: String = conn.query_row("SELECT uuid FROM tags WHERE id = ?1", [id], |row| row.get(0))?;
    let _ = crate::db::sync::log_event(
        conn,
        "create_tag",
        &json!({ "uuid": uuid, "name": name, "description": description }),
    );
    Ok(id)
}

/// Get or create a single tag, returning its ID.
/// Does NOT create parent component tags.
pub fn get_or_create_tag(conn: &Connection, name: &str, description: &str) -> Result<i64> {
    if let Some((id, _, existing_desc)) = get_tag_by_name(conn, name)? {
        if existing_desc.is_empty() && !description.is_empty() {
            update_tag(conn, id, name, description)?;
        }
        return Ok(id);
    }
    create_tag(conn, name, description)
}

/// Same as get_or_create_tag but without logging a sync event -- see
/// create_tag_raw for why this matters (apply_event uses this).
pub(crate) fn get_or_create_tag_raw(conn: &Connection, name: &str, description: &str) -> Result<i64> {
    if let Some((id, _, existing_desc)) = get_tag_by_name(conn, name)? {
        if existing_desc.is_empty() && !description.is_empty() {
            update_tag_raw(conn, id, name, description, None)?;
        }
        return Ok(id);
    }
    create_tag_raw(conn, name, description, None)
}

/// Create a tag with all its parent component tags.
/// For "school/art/images" with descriptions ["School", "Art class", "Images"]:
///   - Creates "school" with "School" if not exists
///   - Creates "school/art" with "Art class" if not exists
///   - Creates "school/art/images" with "Images" if not exists
/// Returns the ID of the full path tag.
///
/// # Arguments
/// * `conn` - Database connection
/// * `full_path` - The full tag path (e.g., "school/art/images")
/// * `descriptions` - Descriptions for each level; if shorter than the number of
///   components, remaining levels use the last provided description
///
/// # Returns
/// The ID of the created (or existing) full path tag
pub fn create_tag_with_parents(
    conn: &Connection,
    full_path: &str,
    descriptions: &[&str],
) -> Result<i64> {
    let components = parse_tag_path(full_path);
    if components.is_empty() {
        return create_tag(conn, full_path, "");
    }

    let mut current_path = String::new();
    let mut last_desc = "";

    for (i, component) in components.iter().enumerate() {
        if !current_path.is_empty() {
            current_path.push('/');
        }
        current_path.push_str(component);

        let desc = descriptions.get(i).copied().unwrap_or(last_desc);
        last_desc = desc;

        get_or_create_tag(conn, &current_path, desc)?;
    }

    get_tag_by_name(conn, full_path).map(|opt| opt.map(|(id, _, _)| id).unwrap_or(0))
}

/// Create a tag with all its parent component tags, using a single description for all levels.
/// Convenience function when all levels share the same description.
pub fn create_tag_with_parents_single_desc(
    conn: &Connection,
    full_path: &str,
    description: &str,
) -> Result<i64> {
    let components = parse_tag_path(full_path);
    if components.is_empty() {
        return create_tag(conn, full_path, description);
    }

    let mut current_path = String::new();

    for component in components.iter() {
        if !current_path.is_empty() {
            current_path.push('/');
        }
        current_path.push_str(component);

        get_or_create_tag(conn, &current_path, description)?;
    }

    get_tag_by_name(conn, full_path).map(|opt| opt.map(|(id, _, _)| id).unwrap_or(0))
}

/// Get all tags
pub fn get_all_tags(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags ORDER BY name")?;
    let tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}

/// Tags whose name is exactly `prefix` or starts with `prefix/` --
/// filtered at the SQL level via LIKE, so listing a tag's children
/// (potentially thousands of descendants at scale) doesn't require
/// fetching every tag in the database and filtering in Rust.
pub(crate) fn get_tags_with_prefix(conn: &Connection, prefix: &str) -> Result<Vec<(i64, String, String)>> {
    let like_pattern = format!("{}/%", prefix.replace('%', "\\%").replace('_', "\\_"));
    let mut stmt = conn.prepare(
        "SELECT id, name, description FROM tags WHERE name = ?1 OR name LIKE ?2 ESCAPE '\\' ORDER BY name"
    )?;
    let tags = stmt
        .query_map(rusqlite::params![prefix, like_pattern], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}

/// Fast id lookup by exact name, using the UNIQUE index on
/// tags(name) -- an O(log n) lookup instead of fetching every tag
/// and scanning in Rust.
pub(crate) fn find_tag_id_fast(conn: &Connection, name: &str) -> Result<Option<i64>> {
    match conn.query_row("SELECT id FROM tags WHERE name = ?1", [name], |row| row.get(0)) {
        Ok(id) => Ok(Some(id)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Top-level tags only (no slash in the name) -- filtered at the SQL
/// level, so listing the mount's root doesn't need to fetch every
/// deeply-nested tag in the database just to discard almost all of
/// them in Rust.
pub(crate) fn get_top_level_tags(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, description FROM tags WHERE name NOT LIKE '%/%' ORDER BY name"
    )?;
    let tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}

/// Update a tag's name and description
/// Update a tag without logging a sync event -- see create_tag_raw
/// for why this matters (apply_event uses this to avoid the
/// replay-feedback-loop bug).
pub(crate) fn update_tag_raw(conn: &Connection, tag_id: i64, name: &str, description: &str, timestamp: Option<i64>) -> Result<()> {
    let ts = timestamp.unwrap_or_else(current_timestamp);
    conn.execute(
        "UPDATE tags SET name = ?1, description = ?2, last_modified = ?3 WHERE id = ?4",
        rusqlite::params![name, description, ts, tag_id],
    )?;
    crate::db::sync::bump_fs_version(conn);
    Ok(())
}

pub fn update_tag(conn: &Connection, tag_id: i64, name: &str, description: &str) -> Result<()> {
    // Capture the pre-change name AND uuid for the sync payload --
    // old_name lets a peer that hasn't seen this tag's uuid yet
    // (pre-migration data) still find it by name as a fallback; uuid
    // is the real, rename-proof identity used for conflict resolution.
    let existing: Option<(String, String)> = conn
        .query_row("SELECT name, uuid FROM tags WHERE id = ?1", [tag_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .ok();
    let old_name = existing.as_ref().map(|(n, _)| n.clone());
    let uuid = existing.as_ref().map(|(_, u)| u.clone());

    update_tag_raw(conn, tag_id, name, description, None)?;
    let _ = crate::db::sync::log_event(
        conn,
        "update_tag",
        &json!({ "uuid": uuid, "old_name": old_name, "new_name": name, "description": description }),
    );
    Ok(())
}

/// Delete a tag without logging a sync event -- see create_tag_raw
/// for why this matters.
/// Delete a tag without logging a sync event -- see create_tag_raw
/// for why this matters. Records a tombstone (uuid + deletion time)
/// so a later-arriving event for the same uuid (e.g. a tag_file event
/// from a peer that tagged a file into this tag before learning it
/// was deleted) can be compared against when the deletion actually
/// happened, rather than silently resurrecting a deliberately-removed
/// tag. The upsert only moves deleted_at forward, never backward, so
/// replaying an old delete_tag event can't stomp a newer tombstone.
pub(crate) fn delete_tag_raw(conn: &Connection, name: &str, timestamp: Option<i64>) -> Result<()> {
    if let Some((tag_id, _, _)) = get_tag_by_name(conn, name)? {
        let uuid: Option<String> = conn
            .query_row("SELECT uuid FROM tags WHERE id = ?1", [tag_id], |row| row.get(0))
            .ok();
        let ts = timestamp.unwrap_or_else(current_timestamp);
        conn.execute(
            "DELETE FROM file_tags WHERE tag_id = ?1",
            [&tag_id.to_string()],
        )?;
        conn.execute(
            "DELETE FROM tags WHERE id = ?1",
            [&tag_id.to_string()],
        )?;
        if let Some(u) = uuid {
            conn.execute(
                "INSERT INTO deleted_tags (uuid, name, deleted_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(uuid) DO UPDATE SET deleted_at = excluded.deleted_at, name = excluded.name
                 WHERE excluded.deleted_at > deleted_tags.deleted_at",
                rusqlite::params![u, name, ts],
            )?;
        }
        crate::db::sync::bump_fs_version(conn);
    }
    Ok(())
}

/// Delete a tag and all its file associations
pub fn delete_tag(conn: &Connection, name: &str) -> Result<()> {
    let existing = get_tag_by_name(conn, name)?;
    let uuid: Option<String> = existing.as_ref().and_then(|(id, _, _)| {
        conn.query_row("SELECT uuid FROM tags WHERE id = ?1", [id], |row| row.get(0)).ok()
    });
    let existed = existing.is_some();
    delete_tag_raw(conn, name, None)?;
    if existed {
        let _ = crate::db::sync::log_event(conn, "delete_tag", &json!({ "uuid": uuid, "name": name }));
    }
    Ok(())
}

/// Get a tag by its ID
#[cfg(test)]
pub fn get_tag_by_id(conn: &Connection, tag_id: i64) -> Result<Option<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags WHERE id = ?1")?;
    let mut rows = stmt.query([tag_id])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?)))
    } else {
        Ok(None)
    }
}

/// Get a tag by its name (case-insensitive)
pub fn get_tag_by_name(conn: &Connection, name: &str) -> Result<Option<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags WHERE name = ?1 COLLATE NOCASE")?;
    let mut rows = stmt.query([name])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?)))
    } else {
        Ok(None)
    }
}

/// Find a tag by its stable, rename-proof identity rather than its
/// current name. Returns (id, name, description, last_modified).
pub(crate) fn get_tag_by_uuid(conn: &Connection, uuid: &str) -> Result<Option<(i64, String, String, i64)>> {
    let mut stmt = conn.prepare("SELECT id, name, description, last_modified FROM tags WHERE uuid = ?1")?;
    let mut rows = stmt.query([uuid])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
    } else {
        Ok(None)
    }
}

/// Check whether a tag with this uuid has a deletion tombstone, and
/// if so, when it was deleted -- used to decide whether a later
/// tag_file event should resurrect it (event is newer than the
/// deletion) or be discarded (event is older, the deletion wins).
pub(crate) fn get_tombstone(conn: &Connection, uuid: &str) -> Result<Option<i64>> {
    match conn.query_row(
        "SELECT deleted_at FROM deleted_tags WHERE uuid = ?1",
        [uuid],
        |row| row.get(0),
    ) {
        Ok(ts) => Ok(Some(ts)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Same as get_tombstone but looked up by name -- used for tag_file
/// events, which reference a tag by name rather than uuid.
pub(crate) fn get_tombstone_by_name(conn: &Connection, name: &str) -> Result<Option<i64>> {
    match conn.query_row(
        "SELECT deleted_at FROM deleted_tags WHERE name = ?1 ORDER BY deleted_at DESC LIMIT 1",
        [name],
        |row| row.get(0),
    ) {
        Ok(ts) => Ok(Some(ts)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Helper to create an in-memory DB with schema
    fn create_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::schema::init_schema(&conn).unwrap();
        conn
    }

    // ============================================================
    // CREATE_TAG TESTS
    // ============================================================

    #[test]
    fn test_create_tag_success() {
        let conn = create_test_db();

        let id = create_tag(&conn, "work", "Work related files").unwrap();

        // Verify the tag was created
        let mut stmt = conn.prepare("SELECT id, name, description FROM tags WHERE id = ?1").unwrap();
        let (tag_id, name, description): (i64, String, String) = stmt.query_row([id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        }).unwrap();

        assert_eq!(tag_id, id);
        assert_eq!(name, "work");
        assert_eq!(description, "Work related files");
    }

    #[test]
    fn test_create_tag_duplicate_name() {
        let conn = create_test_db();

        // Create first tag
        let id1 = create_tag(&conn, "work", "Work").unwrap();

        // Try to create duplicate - should return existing tag id
        let id2 = create_tag(&conn, "work", "Different description").unwrap();

        assert_eq!(id1, id2);

        // Verify only one tag exists
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM tags", [], |row| row.get(0)).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_create_tag_empty_description() {
        let conn = create_test_db();

        let id = create_tag(&conn, "minimal", "").unwrap();

        let mut stmt = conn.prepare("SELECT description FROM tags WHERE id = ?1").unwrap();
        let description: String = stmt.query_row([id], |row| row.get(0)).unwrap();

        assert_eq!(description, "");
    }

    #[test]
    fn test_create_tag_special_characters_in_name() {
        let conn = create_test_db();

        let id = create_tag(&conn, "work-notes", "Hyphenated tag").unwrap();

        let mut stmt = conn.prepare("SELECT name FROM tags WHERE id = ?1").unwrap();
        let name: String = stmt.query_row([id], |row| row.get(0)).unwrap();

        assert_eq!(name, "work-notes");
    }

    // ============================================================
    // GET_ALL_TAGS TESTS
    // ============================================================

    #[test]
    fn test_get_all_tags_empty() {
        let conn = create_test_db();

        let tags = get_all_tags(&conn).unwrap();

        assert!(tags.is_empty());
    }

    #[test]
    fn test_get_all_tags_single() {
        let conn = create_test_db();
        create_tag(&conn, "work", "Work").unwrap();

        let tags = get_all_tags(&conn).unwrap();

        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].1, "work");
    }

    #[test]
    fn test_get_all_tags_multiple() {
        let conn = create_test_db();
        create_tag(&conn, "work", "Work").unwrap();
        create_tag(&conn, "personal", "Personal").unwrap();
        create_tag(&conn, "important", "Important").unwrap();

        let tags = get_all_tags(&conn).unwrap();

        assert_eq!(tags.len(), 3);
        // Should be ordered by name
        assert_eq!(tags[0].1, "important");
        assert_eq!(tags[1].1, "personal");
        assert_eq!(tags[2].1, "work");
    }

    // ============================================================
    // UPDATE_TAG TESTS
    // ============================================================

    #[test]
    fn test_update_tag_success() {
        let conn = create_test_db();
        let id = create_tag(&conn, "work", "Old description").unwrap();

        update_tag(&conn, id, "work-updated", "New description").unwrap();

        let tag = get_tag_by_id(&conn, id).unwrap().unwrap();
        assert_eq!(tag.1, "work-updated");
        assert_eq!(tag.2, "New description");
    }

    #[test]
    fn test_update_tag_name_only() {
        let conn = create_test_db();
        let id = create_tag(&conn, "work", "Original description").unwrap();

        update_tag(&conn, id, "renamed", "Original description").unwrap();

        let tag = get_tag_by_id(&conn, id).unwrap().unwrap();
        assert_eq!(tag.1, "renamed");
        assert_eq!(tag.2, "Original description");
    }

    #[test]
    fn test_update_tag_description_only() {
        let conn = create_test_db();
        let id = create_tag(&conn, "work", "Original description").unwrap();

        update_tag(&conn, id, "work", "Updated description").unwrap();

        let tag = get_tag_by_id(&conn, id).unwrap().unwrap();
        assert_eq!(tag.1, "work");
        assert_eq!(tag.2, "Updated description");
    }

    #[test]
    fn test_update_tag_nonexistent() {
        let conn = create_test_db();

        // Update should succeed even if tag doesn't exist (no rows affected)
        let result = update_tag(&conn, 999, "nonexistent", "Description");

        // UPDATE doesn't error on missing rows, it just affects 0 rows
        assert!(result.is_ok());
    }

    // ============================================================
    // GET_TAG_BY_ID TESTS
    // ============================================================

    #[test]
    fn test_get_tag_by_id_exists() {
        let conn = create_test_db();
        let id = create_tag(&conn, "work", "Work").unwrap();

        let tag = get_tag_by_id(&conn, id).unwrap().unwrap();

        assert_eq!(tag.0, id);
        assert_eq!(tag.1, "work");
        assert_eq!(tag.2, "Work");
    }

    #[test]
    fn test_get_tag_by_id_not_exists() {
        let conn = create_test_db();

        let tag = get_tag_by_id(&conn, 999).unwrap();

        assert!(tag.is_none());
    }

    // ============================================================
    // GET_TAG_BY_NAME TESTS
    // ============================================================

    #[test]
    fn test_get_tag_by_name_exists() {
        let conn = create_test_db();
        create_tag(&conn, "work", "Work").unwrap();

        let tag = get_tag_by_name(&conn, "work").unwrap().unwrap();

        assert_eq!(tag.1, "work");
        assert_eq!(tag.2, "Work");
    }

    #[test]
    fn test_get_tag_by_name_case_insensitive() {
        let conn = create_test_db();
        create_tag(&conn, "work", "Work").unwrap();

        let tag = get_tag_by_name(&conn, "WORK").unwrap().unwrap();

        assert_eq!(tag.1, "work");
    }

    #[test]
    fn test_get_tag_by_name_mixed_case() {
        let conn = create_test_db();
        create_tag(&conn, "WorkRelated", "Work").unwrap();

        let tag = get_tag_by_name(&conn, "wORKrELATED").unwrap().unwrap();

        assert_eq!(tag.1, "WorkRelated");
    }

    #[test]
    fn test_get_tag_by_name_not_exists() {
        let conn = create_test_db();

        let tag = get_tag_by_name(&conn, "nonexistent").unwrap();

        assert!(tag.is_none());
    }

    #[test]
    fn test_get_tag_by_name_empty_string() {
        let conn = create_test_db();

        let tag = get_tag_by_name(&conn, "").unwrap();

        assert!(tag.is_none());
    }
}
