//! `corten fsck`: find and fix orphaned tag references -- file_tags
//! rows whose real path no longer exists, because the file was moved
//! or deleted outside of Corten's own move/rename operations (or
//! left over from earlier testing/bugs).
//!
//! For each orphaned row, in order of confidence:
//!   1. Content-hash match: search the same indexed directories used
//!      for dedup (~/Documents and ~/Downloads on the desktop,
//!      CORTEN_STORAGE_ROOT on a server) for a file whose content
//!      matches the stored hash. This is the strongest signal --
//!      it finds the file even if it was also renamed, since content
//!      doesn't change. If found, repair in place.
//!   2. Filename match: if no hash match (older rows may not have a
//!      stored hash, or the file's content genuinely changed), look
//!      for exactly one file anywhere in those directories with the
//!      same basename. Only auto-repairs when the match is
//!      unambiguous (exactly one candidate) -- multiple matches get
//!      flagged for manual resolution rather than guessed at.
//!   3. Neither: the file is genuinely gone. Remove the orphaned row.
//!
//! This is a local, per-device maintenance operation -- repairs
//! don't generate sync events, since each device already tracks its
//! own real paths independently (that's the point of content-hash
//! identity), so a peer doesn't need to know this device's local
//! path changed.

use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub struct FsckReport {
    pub repaired: Vec<(String, String)>, // (old_path, new_path)
    pub removed: Vec<String>,
    pub ambiguous: Vec<(String, Vec<String>)>, // (old_path, candidate matches)
}

/// Directories to search for orphan repair candidates -- same
/// convention as the content-hash dedup index.
fn search_dirs() -> Vec<PathBuf> {
    if let Ok(root) = std::env::var("CORTEN_STORAGE_ROOT") {
        vec![PathBuf::from(root)]
    } else {
        let home = crate::ai::config::get_real_home_dir();
        vec![home.join("Documents"), home.join("Downloads")]
    }
}

/// The hash of zero bytes -- computed once so hash-matching can
/// refuse to treat it as meaningful. A stored content_hash equal to
/// this means the file was empty (or unreadable in a way that
/// produced no bytes) at the moment it was hashed, which happens for
/// incomplete downloads or failed writes left as 0-byte stubs. Since
/// every empty file on the system shares this same hash, matching
/// against it would "find" arbitrary unrelated files rather than the
/// real one.
fn empty_content_hash() -> Option<String> {
    static EMPTY_HASH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    EMPTY_HASH
        .get_or_init(|| {
            let tmp = std::env::temp_dir().join(format!("corten-fsck-empty-{}", std::process::id()));
            std::fs::write(&tmp, b"").ok()?;
            let hash = crate::db::hash::hash_file_content(&tmp);
            let _ = std::fs::remove_file(&tmp);
            hash
        })
        .clone()
}

fn find_by_hash(target_hash: &str, dirs: &[PathBuf]) -> Vec<PathBuf> {
    // A hash of empty content matches every empty file on the
    // system and identifies nothing -- don't even search.
    if empty_content_hash().as_deref() == Some(target_hash) {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for dir in dirs {
        walk_and_check(dir, &mut |path| {
            if crate::db::hash::hash_file_content(path).as_deref() == Some(target_hash) {
                matches.push(path.to_path_buf());
            }
        });
    }
    matches
}

fn find_by_filename(target_name: &str, dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut matches = Vec::new();
    for dir in dirs {
        walk_and_check(dir, &mut |path| {
            if path.file_name().map(|n| n.to_string_lossy().to_string()).as_deref() == Some(target_name) {
                matches.push(path.to_path_buf());
            }
        });
    }
    matches
}

fn walk_and_check(dir: &Path, check: &mut impl FnMut(&Path)) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk_and_check(&path, check);
        } else {
            check(&path);
        }
    }
}

pub fn run(conn: &Connection) -> rusqlite::Result<FsckReport> {
    let mut report = FsckReport {
        repaired: Vec::new(),
        removed: Vec::new(),
        ambiguous: Vec::new(),
    };

    let mut stmt = conn.prepare("SELECT DISTINCT file_path, content_hash FROM file_tags")?;
    let rows: Vec<(String, Option<String>)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    let dirs = search_dirs();

    for (file_path, content_hash) in rows {
        if Path::new(&file_path).exists() {
            continue; // not orphaned
        }

        // 1. Content-hash match -- strongest signal, survives renames.
        if let Some(hash) = &content_hash {
            let matches = find_by_hash(hash, &dirs);
            if matches.len() == 1 {
                let new_path = matches[0].to_string_lossy().to_string();
                conn.execute(
                    "UPDATE file_tags SET file_path = ?1 WHERE file_path = ?2",
                    rusqlite::params![new_path, file_path],
                )?;
                report.repaired.push((file_path.clone(), new_path));
                continue;
            } else if matches.len() > 1 {
                report.ambiguous.push((
                    file_path.clone(),
                    matches.into_iter().map(|p| p.to_string_lossy().to_string()).collect(),
                ));
                continue;
            }
        }

        // 2. Filename match -- weaker, only auto-repair if unambiguous.
        let file_name = Path::new(&file_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string());
        if let Some(name) = file_name {
            let matches = find_by_filename(&name, &dirs);
            if matches.len() == 1 {
                let new_path = matches[0].to_string_lossy().to_string();
                conn.execute(
                    "UPDATE file_tags SET file_path = ?1 WHERE file_path = ?2",
                    rusqlite::params![new_path, file_path],
                )?;
                report.repaired.push((file_path.clone(), new_path));
                continue;
            } else if matches.len() > 1 {
                report.ambiguous.push((
                    file_path.clone(),
                    matches.into_iter().map(|p| p.to_string_lossy().to_string()).collect(),
                ));
                continue;
            }
        }

        // 3. No match anywhere -- genuinely gone, remove the orphaned row.
        conn.execute("DELETE FROM file_tags WHERE file_path = ?1", [&file_path])?;
        report.removed.push(file_path);
    }

    Ok(report)
}
