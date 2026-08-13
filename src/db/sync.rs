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
use serde_json::Value;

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
    Ok(())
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

/// Highest sync_log id currently in this database -- used as the
/// starting point when a brand-new peer first connects.
pub fn latest_event_id(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COALESCE(MAX(id), 0) FROM sync_log", [], |row| {
        row.get(0)
    })
}
