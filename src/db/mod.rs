//! SQLite database layer
//!
//! # Module Structure
//! - `schema` - Table creation SQL and schema initialization
//! - `tags` - Tag CRUD operations
//! - `files` - File registration and tag associations
//! - `query` - Boolean tag query support

pub mod files;
pub mod fsck;
pub mod hash;
pub mod query;
pub mod schema;
pub mod sync;
pub mod tags;

use rusqlite::{Connection, Result};
use std::path::PathBuf;

#[allow(unused_imports)]
pub use files::{get_all_file_tags, get_file_tags, get_file_tags_for_tag, get_tags_for_file, tag_file, tag_file_with_parents, untag_file};
pub use query::query_files;
pub use sync::{get_events_since, get_own_events_since, get_or_create_device_id, get_cursor, set_cursor, latest_event_id, log_event, apply_event, backfill, bump_fs_version, current_fs_version, ApplyResult, SyncEvent};
pub use tags::{
    create_tag, create_tag_with_parents, create_tag_with_parents_single_desc,
    delete_tag, get_all_tags, get_or_create_tag, get_tag_by_name, parse_tag_path, tag_exists, update_tag,
};

/// Get the database file path
pub fn get_db_path() -> PathBuf {
    if let Some(path) = std::env::var_os("CORTEN_DB_PATH") {
        return PathBuf::from(path);
    }
    let home = crate::ai::config::get_real_home_dir();
    let mut path = home;
    path.push(".local");
    path.push("share");
    path.push("corten");
    std::fs::create_dir_all(&path).ok();
    path.push("corten.db");
    path
}

/// Initialize the database connection and create tables
pub fn init_db() -> Result<Connection> {
    let db_path = get_db_path();
    let conn = Connection::open(&db_path)?;
    // Multiple corten processes can legitimately touch the same DB at
    // once now (the 9P server, a manual `corten beams sync`, and the
    // periodic Beams sync timer can all overlap) -- without these,
    // SQLite fails immediately with "database is locked" on any
    // concurrent write rather than waiting for the other one to finish.
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    schema::init_schema(&conn)?;
    Ok(conn)
}