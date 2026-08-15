//! Beams sync log: the change journal that makes cross-device sync
//! possible.
//!
//! Every tag/file mutation gets recorded here as a device-independent
//! JSON event (files referenced by content hash, not local path,
//! since the same file lives at a different real path on each
//! machine). A peer syncs by pulling events it hasn't seen yet and
//! replaying them locally.
//!
//! This module currently covers the write side (logging + device
//! identity) and reading back unsynced events. The network push/pull
//! protocol and the "apply a remote event, fetching bytes on demand
//! if we don't have this content yet" logic are the next layer, built
//! on top of this.

use rusqlite::{Connection, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Current unix timestamp in seconds. Shared helper so tag and file
/// mutation code has one consistent way to stamp local changes,
/// matching the timestamps already carried by sync events.
pub(crate) fn current_timestamp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncEvent {
    pub id: i64,
    pub device_id: String,
    pub operation: String,
    pub payload: Value,
    pub timestamp: i64,
}

/// Get this device's stable identity, generating and persisting one
/// on first use. Stored in the DB's own config table (not
/// config.toml) so it travels with the database if it's ever copied
/// or backed up, rather than needing to stay in sync with a separate
/// file.
pub fn get_or_create_device_id(conn: &Connection) -> Result<String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT value FROM config WHERE key = 'device_id'",
            [],
            |row| row.get(0),
        )
        .ok();
    if let Some(id) = existing {
        return Ok(id);
    }

    let new_id = generate_device_id();
    conn.execute(
        "INSERT INTO config (key, value) VALUES ('device_id', ?1)",
        [&new_id],
    )?;
    Ok(new_id)
}

/// Generate a random device identifier. Uses /dev/urandom directly
/// rather than pulling in a UUID crate for one random ID -- this is
/// Linux-only, which matches the rest of Corten's platform scope.
fn generate_device_id() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut bytes);
    } else {
        // Extremely unlikely fallback: time-based, still unique
        // enough for this purpose (identifying one device, not
        // cryptographic security).
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        bytes.copy_from_slice(&nanos.to_le_bytes()[..16.min(nanos.to_le_bytes().len())]);
    }
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Record a mutation in the sync log. Called internally by the
/// tag/file mutation functions in db::tags and db::files, so every
/// caller (9P server, Patina, MCP tools) gets sync logging for free
/// without needing to know about it.
/// Bump the global filesystem version counter -- signals to the
/// kernel's 9P client that directory contents have changed, so it
/// knows to invalidate its cached readdir results instead of serving
/// stale ones forever. Deliberately called from every _raw mutation
/// function (not just the logging wrappers), so this covers BOTH
/// locally-made changes AND changes that arrive via Beams sync
/// replay (which uses the _raw functions specifically to avoid the
/// feedback loop -- see apply_event). Without this on the replay
/// path too, a file pulled in from a peer would silently not refresh
/// the kernel's cached view of the directory it landed in.
pub fn bump_fs_version(conn: &Connection) {
    let current = get_cursor(conn, "fs_version");
    let _ = set_cursor(conn, "fs_version", current + 1);
}

/// Current filesystem version -- used as the QID version for
/// directories, so the kernel's 9P client can tell when a cached
/// listing is stale.
pub fn current_fs_version(conn: &Connection) -> u64 {
    get_cursor(conn, "fs_version").max(1) as u64
}

pub fn log_event(conn: &Connection, operation: &str, payload: &Value) -> Result<()> {
    let device_id = get_or_create_device_id(conn)?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    conn.execute(
        "INSERT INTO sync_log (device_id, operation, payload, timestamp) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![device_id, operation, payload.to_string(), timestamp],
    )?;
    maybe_trigger_threshold_sync(conn, &device_id);
    Ok(())
}

/// Trigger an immediate background sync once enough unsynced local
/// events have piled up, rather than waiting for the periodic timer.
/// Debounced with a cooldown so a burst of activity (e.g. backfill,
/// or tagging a folder full of files) doesn't spawn a redundant sync
/// process per event -- only the first event to cross the threshold
/// within a cooldown window actually spawns one.
fn maybe_trigger_threshold_sync(conn: &Connection, device_id: &str) {
    let config = crate::ai::config::load_beams_config();
    if config.peer_url.is_empty() || config.sync_event_threshold == 0 {
        return;
    }

    let pushed_cursor = get_cursor(conn, "beams_pushed_cursor");
    let unsynced = get_own_events_since(conn, pushed_cursor, device_id)
        .map(|v| v.len())
        .unwrap_or(0);
    if unsynced < config.sync_event_threshold as usize {
        return;
    }

    let cooldown_secs = if config.sync_cooldown_seconds == 0 { 30 } else { config.sync_cooldown_seconds as i64 };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let last_trigger = get_cursor(conn, "beams_last_threshold_trigger");
    if now - last_trigger < cooldown_secs {
        return;
    }
    let _ = set_cursor(conn, "beams_last_threshold_trigger", now);

    // Fire and forget -- same detached-process pattern as
    // commands::spawn_background_sync, duplicated here rather than
    // called cross-module to keep db::sync self-contained.
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe)
            .args(["beams", "sync"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

/// Where uploaded/downloaded blobs land before being tagged --
/// matches the same convention used by the 9P server's managed
/// storage and beams's upload/download handlers.
/// Where superseded file versions get archived when a content
/// conflict resolves -- content-addressed by hash, same convention
/// as staging_dir, so identical old versions from different
/// conflicts aren't duplicated on disk.
fn versions_dir() -> std::path::PathBuf {
    let root = if let Ok(r) = std::env::var("CORTEN_STORAGE_ROOT") {
        std::path::PathBuf::from(r)
    } else {
        crate::ai::config::get_real_home_dir().join(".local/share/corten/files")
    };
    root.join("_versions")
}

/// Archive a superseded file version before it's replaced, so a
/// content conflict's "losing" version is demoted rather than
/// destroyed -- it can be listed and restored later via
/// corten file-history / corten restore-version. Best-effort: if
/// archiving fails (e.g. the source file vanished), that's logged
/// but doesn't block the conflict resolution itself from proceeding.
fn archive_file_version(
    conn: &Connection,
    tag_name: &str,
    file_name: &str,
    content_hash: &str,
    device_id: &str,
    timestamp: i64,
    current_path: &std::path::Path,
) {
    let dir = versions_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let archived_path = dir.join(content_hash);
    if !archived_path.exists() && std::fs::copy(current_path, &archived_path).is_err() {
        return; // couldn't archive the bytes; don't record a version pointing at nothing
    }
    let _ = conn.execute(
        "INSERT INTO file_versions (tag_name, file_name, content_hash, device_id, timestamp, archived_path) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![tag_name, file_name, content_hash, device_id, timestamp, archived_path.to_string_lossy()],
    );
}

fn staging_dir() -> std::path::PathBuf {
    let root = if let Ok(r) = std::env::var("CORTEN_STORAGE_ROOT") {
        std::path::PathBuf::from(r)
    } else {
        crate::ai::config::get_real_home_dir().join(".local/share/corten/files")
    };
    root.join("_synced")
}

/// Get sync log entries after `since_id`, excluding events that
/// originated from `exclude_device_id` (so a peer doesn't get handed
/// back its own events when pulling). Used by the sync push/pull
/// protocol's pull side.
pub fn get_events_since(
    conn: &Connection,
    since_id: i64,
    exclude_device_id: &str,
) -> Result<Vec<SyncEvent>> {
    let mut stmt = conn.prepare(
        "SELECT id, device_id, operation, payload, timestamp FROM sync_log \
         WHERE id > ?1 AND device_id != ?2 ORDER BY id ASC",
    )?;
    let events = stmt
        .query_map(rusqlite::params![since_id, exclude_device_id], |row| {
            let payload_str: String = row.get(3)?;
            let payload: Value = serde_json::from_str(&payload_str).unwrap_or(Value::Null);
            Ok(SyncEvent {
                id: row.get(0)?,
                device_id: row.get(1)?,
                operation: row.get(2)?,
                payload,
                timestamp: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(events)
}

/// Result of attempting to apply an incoming sync event.
pub enum ApplyResult {
    /// Applied successfully.
    Applied,
    /// This is a tag_file event for content we don't have locally yet.
    /// The caller should fetch the blob (by content_hash) from the
    /// peer and call apply again once it's saved locally -- db::sync
    /// has no business making network calls itself.
    NeedsContent { content_hash: String, file_name: String },
    /// Event type/payload we don't recognize or can't apply; skipped
    /// rather than failing the whole sync batch.
    Skipped,
}

/// Replay one incoming sync event against the local database. This
/// is what makes a peer's changes take effect locally. Uses the
/// _raw variants of db::tags/db::files functions (create_tag_raw,
/// tag_file_raw, etc.) deliberately -- calling the normal logging
/// versions here would log a NEW local event every time a REPLAYED
/// event gets applied, which two peers syncing back and forth turns
/// into an unbounded feedback loop: pull an event, apply it, that
/// logs a new event, push it, the peer applies it, that logs another
/// new event on their side, pull it again, forever, multiplying the
/// event count every cycle. (This is exactly what happened before
/// this fix -- a few hundred real events exploded into 150,000+.)
pub fn apply_event(conn: &Connection, event: &SyncEvent) -> ApplyResult {
    match event.operation.as_str() {
        "create_tag" => {
            let (Some(name), Some(description)) = (
                event.payload.get("name").and_then(|v| v.as_str()),
                event.payload.get("description").and_then(|v| v.as_str()),
            ) else {
                return ApplyResult::Skipped;
            };
            let uuid = event.payload.get("uuid").and_then(|v| v.as_str());
            match crate::db::tags::create_tag_raw(conn, name, description, uuid) {
                Ok(_) => ApplyResult::Applied,
                Err(_) => ApplyResult::Skipped,
            }
        }
        "delete_tag" => {
            let Some(name) = event.payload.get("name").and_then(|v| v.as_str()) else {
                return ApplyResult::Skipped;
            };
            let uuid = event.payload.get("uuid").and_then(|v| v.as_str());

            // Find the local tag by its stable identity first (survives
            // renames); fall back to name lookup for events logged
            // before this migration existed.
            let local = uuid
                .and_then(|u| crate::db::tags::get_tag_by_uuid(conn, u).ok().flatten())
                .or_else(|| {
                    crate::db::tags::get_tag_by_name(conn, name)
                        .ok()
                        .flatten()
                        .map(|(id, n, d)| (id, n, d, 0i64))
                });

            match local {
                Some((_, current_name, _, last_modified)) => {
                    // Only apply if this delete is actually newer than
                    // whatever last touched the tag -- an older delete
                    // arriving late shouldn't undo a newer rename/edit.
                    if event.timestamp >= last_modified {
                        match crate::db::tags::delete_tag_raw(conn, &current_name, Some(event.timestamp)) {
                            Ok(_) => ApplyResult::Applied,
                            Err(_) => ApplyResult::Skipped,
                        }
                    } else {
                        ApplyResult::Skipped
                    }
                }
                None => ApplyResult::Skipped, // don't know this tag locally; nothing to delete
            }
        }
        "update_tag" => {
            let old_name = event.payload.get("old_name").and_then(|v| v.as_str());
            let (Some(new_name), Some(description)) = (
                event.payload.get("new_name").and_then(|v| v.as_str()),
                event.payload.get("description").and_then(|v| v.as_str()),
            ) else {
                return ApplyResult::Skipped;
            };
            let uuid = event.payload.get("uuid").and_then(|v| v.as_str());

            // Look up by stable uuid first -- this is what makes
            // rename conflicts resolvable at all. Looking up by
            // old_name alone breaks the moment the tag has already
            // been renamed locally (by an earlier-arriving event or
            // a local change), since that name no longer exists.
            let local_tag = uuid
                .and_then(|u| crate::db::tags::get_tag_by_uuid(conn, u).ok().flatten())
                .or_else(|| {
                    let lookup_name = old_name.unwrap_or(new_name);
                    crate::db::tags::get_tag_by_name(conn, lookup_name)
                        .ok()
                        .flatten()
                        .map(|(id, n, d)| (id, n, d, 0i64))
                });

            match local_tag {
                Some((local_id, _, _, last_modified)) => {
                    // Only apply if this rename is actually newer than
                    // whatever last touched the tag locally -- two
                    // devices renaming the same tag differently while
                    // both offline now resolves by timestamp instead
                    // of by whichever event happens to sync first.
                    if event.timestamp >= last_modified {
                        match crate::db::tags::update_tag_raw(conn, local_id, new_name, description, Some(event.timestamp)) {
                            Ok(_) => ApplyResult::Applied,
                            Err(_) => ApplyResult::Skipped,
                        }
                    } else {
                        ApplyResult::Skipped
                    }
                }
                None => ApplyResult::Skipped, // don't know this tag locally; nothing to update
            }
        }
        "tag_file" | "untag_file" => {
            let (Some(content_hash), Some(tag_name)) = (
                event.payload.get("content_hash").and_then(|v| v.as_str()),
                event.payload.get("tag_name").and_then(|v| v.as_str()),
            ) else {
                return ApplyResult::Skipped;
            };

            let local_path = crate::db::files::find_file_by_content_hash(conn, content_hash)
                .ok()
                .flatten()
                .or_else(|| {
                    // Not tagged anywhere yet, but might already be
                    // sitting in the sync staging area from a prior
                    // upload/download in this same sync run (upload_blob
                    // and download_and_save both only write bytes, they
                    // don't create a file_tags row -- that only happens
                    // here, once we know which tag to attach it to).
                    let file_name = event.payload.get("file_name").and_then(|v| v.as_str())?;
                    let staged = staging_dir().join(file_name);
                    if crate::db::hash::hash_file_content(&staged).as_deref() == Some(content_hash) {
                        Some(staged.to_string_lossy().to_string())
                    } else {
                        None
                    }
                });

            match (event.operation.as_str(), local_path) {
                ("untag_file", Some(path)) => {
                    match crate::db::files::untag_file_raw(conn, &path, tag_name) {
                        Ok(_) => ApplyResult::Applied,
                        Err(_) => ApplyResult::Skipped,
                    }
                }
                ("untag_file", None) => ApplyResult::Skipped, // don't have it, nothing to untag
                ("tag_file", Some(path)) => {
                    // Delete-vs-use conflict: if this tag was deleted
                    // more recently than this tag_file event happened,
                    // the deletion wins -- don't let an unrelated,
                    // older tagging action silently resurrect a tag
                    // someone deliberately removed.
                    let tombstoned_after = crate::db::tags::get_tombstone_by_name(conn, tag_name)
                        .ok()
                        .flatten()
                        .map(|deleted_at| deleted_at > event.timestamp)
                        .unwrap_or(false);
                    if tombstoned_after {
                        return ApplyResult::Skipped;
                    }
                    let tag_id = crate::db::tags::get_or_create_tag_raw(conn, tag_name, "").ok();
                    match tag_id {
                        Some(id) => {
                            // Content conflict check: is there already a
                            // DIFFERENT file tagged here under the same
                            // name? If so, two devices edited "the same"
                            // logical document differently while offline.
                            let file_name = event.payload.get("file_name").and_then(|v| v.as_str());
                            if let Some(fname) = file_name {
                                if let Ok(Some((existing_path, existing_hash, existing_modified))) =
                                    crate::db::files::find_existing_version(conn, id, fname)
                                {
                                    if existing_hash != content_hash {
                                        if event.timestamp >= existing_modified {
                                            // Incoming is newer: archive the
                                            // OLD version before it's
                                            // replaced, then untag its path
                                            // so the new one takes over.
                                            archive_file_version(
                                                conn, tag_name, fname, &existing_hash,
                                                "local", existing_modified,
                                                std::path::Path::new(&existing_path),
                                            );
                                            let _ = crate::db::files::untag_file_raw(conn, &existing_path, tag_name);
                                        } else {
                                            // Incoming is OLDER: archive IT
                                            // instead so it's never lost,
                                            // but don't apply it -- the
                                            // existing, newer version stays
                                            // active.
                                            archive_file_version(
                                                conn, tag_name, fname, content_hash,
                                                &event.device_id, event.timestamp,
                                                std::path::Path::new(&path),
                                            );
                                            return ApplyResult::Skipped;
                                        }
                                    }
                                }
                            }
                            match crate::db::files::tag_file_raw(conn, &path, id, Some(event.timestamp)) {
                                Ok(_) => ApplyResult::Applied,
                                Err(_) => ApplyResult::Skipped,
                            }
                        }
                        None => ApplyResult::Skipped,
                    }
                }
                ("tag_file", None) => {
                    let file_name = event
                        .payload
                        .get("file_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .to_string();
                    ApplyResult::NeedsContent {
                        content_hash: content_hash.to_string(),
                        file_name,
                    }
                }
                _ => ApplyResult::Skipped,
            }
        }
        "rename_file" => {
            let (Some(content_hash), Some(new_name)) = (
                event.payload.get("content_hash").and_then(|v| v.as_str()),
                event.payload.get("new_name").and_then(|v| v.as_str()),
            ) else {
                return ApplyResult::Skipped;
            };

            let local_path = crate::db::files::find_file_by_content_hash(conn, content_hash)
                .ok()
                .flatten();

            // If we don't have this file locally yet, there's nothing
            // to rename -- skip rather than treating it as needing
            // content, since a rename event carries no bytes to fetch.
            // In normal operation the file's original tag_file event
            // will have already been processed earlier in the same
            // batch (events replay in chronological order), so this
            // should only skip in genuinely out-of-order edge cases.
            let Some(old_path) = local_path else {
                return ApplyResult::Skipped;
            };

            let old = std::path::Path::new(&old_path);
            let Some(dir) = old.parent() else {
                return ApplyResult::Skipped;
            };
            let new_path = dir.join(new_name);

            if std::fs::rename(old, &new_path).is_err() {
                return ApplyResult::Skipped;
            }
            let new_path_str = new_path.to_string_lossy().to_string();

            // One physical file can carry multiple tags (multiple
            // file_tags rows sharing this file_path) -- all of them
            // need to follow the rename together.
            match conn.execute(
                "UPDATE file_tags SET file_path = ?1 WHERE file_path = ?2",
                rusqlite::params![new_path_str, old_path],
            ) {
                Ok(_) => ApplyResult::Applied,
                Err(_) => ApplyResult::Skipped,
            }
        }
        _ => ApplyResult::Skipped,
    }
}

/// Get our own sync log entries after `since_id` -- the push side's
/// query (opposite filter from get_events_since, which is for
/// pulling a peer's events).
pub fn get_own_events_since(conn: &Connection, since_id: i64, device_id: &str) -> Result<Vec<SyncEvent>> {
    let mut stmt = conn.prepare(
        "SELECT id, device_id, operation, payload, timestamp FROM sync_log \
         WHERE id > ?1 AND device_id = ?2 ORDER BY id ASC",
    )?;
    let events = stmt
        .query_map(rusqlite::params![since_id, device_id], |row| {
            let payload_str: String = row.get(3)?;
            let payload: Value = serde_json::from_str(&payload_str).unwrap_or(Value::Null);
            Ok(SyncEvent {
                id: row.get(0)?,
                device_id: row.get(1)?,
                operation: row.get(2)?,
                payload,
                timestamp: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(events)
}

/// Get a named sync cursor (how far we've pushed or pulled), stored
/// in the same config table as device_id. Defaults to 0 (meaning
/// "everything") if never set.
pub fn get_cursor(conn: &Connection, key: &str) -> i64 {
    conn.query_row(
        "SELECT value FROM config WHERE key = ?1",
        [key],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|v| v.parse().ok())
    .unwrap_or(0)
}

pub fn set_cursor(conn: &Connection, key: &str, value: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO config (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value.to_string()],
    )?;
    Ok(())
}

/// Retroactively log every currently-existing tag and file_tag as a
/// sync event. Needed because sync logging only started capturing
/// changes from when this feature was added -- anything created
/// before that (which is most of a real tag library) has no
/// sync_log entry at all, so ordinary push/pull has nothing to
/// exchange for it. Run once on each device, then a normal `corten
/// beams sync` reconciles both sides via the usual mechanism (these
/// are the same idempotent create_tag/tag_file operations, so
/// there's no special-casing needed on the receiving end).
pub fn backfill(conn: &Connection) -> Result<(usize, usize)> {
    let tags = crate::db::tags::get_all_tags(conn)?;
    let mut tag_count = 0;
    for (_, name, description) in &tags {
        if log_event(conn, "create_tag", &json!({ "name": name, "description": description })).is_ok() {
            tag_count += 1;
        }
    }

    let file_tags = crate::db::files::get_all_file_tags(conn)?;
    let mut file_count = 0;
    for (file_path, tag_id, tag_name, _) in &file_tags {
        let stored_hash: Option<String> = conn
            .query_row(
                "SELECT content_hash FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
                rusqlite::params![file_path, tag_id],
                |row| row.get(0),
            )
            .ok()
            .flatten();

        // Rows created before the content_hash column/migration
        // existed have no stored hash -- which is nearly everything
        // except files tagged during live testing tonight. Compute
        // it now from the real file, and cache it back so future
        // lookups don't need to re-hash.
        let hash = match stored_hash {
            Some(h) => h,
            None => match crate::db::hash::hash_file_content(std::path::Path::new(file_path)) {
                Some(h) => {
                    let _ = conn.execute(
                        "UPDATE file_tags SET content_hash = ?1 WHERE file_path = ?2 AND tag_id = ?3",
                        rusqlite::params![h, file_path, tag_id],
                    );
                    h
                }
                // File genuinely doesn't exist on disk anymore --
                // nothing to hash, nothing to sync for this row.
                None => continue,
            },
        };
        let file_name = std::path::Path::new(file_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);

        if log_event(
            conn,
            "tag_file",
            &json!({ "content_hash": hash, "tag_name": tag_name, "file_name": file_name, "size": size }),
        )
        .is_ok()
        {
            file_count += 1;
        }
    }

    Ok((tag_count, file_count))
}

/// Highest sync_log id currently in this database -- used as the
/// starting point when a brand-new peer first connects.
pub fn latest_event_id(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COALESCE(MAX(id), 0) FROM sync_log", [], |row| {
        row.get(0)
    })
}
