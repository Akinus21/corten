#![cfg(feature = "ninep")]

use crate::db;
use rs9p::fcall::{FCall, QId, QIdType, Stat, Data, DirEntry, DirEntryData, GetAttrMask, SetAttrMask, SetAttr};
use rs9p::srv::{Filesystem, FId};
use rs9p::{Result, errno::{ENOENT, ENOTEMPTY, EPERM, EEXIST}, Error};
use std::collections::HashMap;
use std::future::Future;
use std::hash::Hasher;
use std::io::Read;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

const ROOT_QID: QId = QId {
    typ: QIdType::DIR,
    version: 1,
    path: 1,
};

/// Current filesystem version for a directory's QID -- signals to
/// the kernel's 9P client when to invalidate cached readdir results,
/// instead of serving stale directory listings forever (which is
/// exactly what was happening before this: every directory QID used
/// a hardcoded version that never changed, so the kernel never knew
/// to refresh, regardless of which program was reading through the
/// mount). Opens its own DB connection so it's a simple drop-in
/// replacement for the old `version: 1` at each call site.
fn dir_version() -> u32 {
    db::init_db()
        .ok()
        .map(|conn| crate::db::sync::current_fs_version(&conn) as u32)
        .unwrap_or(1)
}

use crate::commands::NINEP_PORT;

pub type NinepFid = Arc<Mutex<PathBuf>>;

/// Stable qid.path for a file, derived from its on-disk path. Tag
/// directories use `100 + tag_id` (small numbers); this uses a much
/// higher range via a simple FNV-1a hash so files can never collide
/// with a tag's qid.path.
fn file_qid_path(file_path: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in file_path.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    // Keep well clear of the 100+tag_id range used by directories.
    1_000_000_000 + (hash % 1_000_000_000)
}

/// Find the real on-disk path of a file tagged with `parent_tag_name`
/// whose basename matches `basename`. `parent_tag_name` is the full
/// hierarchical tag name of the directory being looked in (e.g.
/// "school/SE5346-Sys-Arch-and-Des"), matching how tags are actually
/// stored -- not just the directory's own last path component.
fn find_file_in_tag(parent_tag_name: &str, basename: &str) -> Option<String> {
    let conn = db::init_db().ok()?;
    let tag_id = db::tags::find_tag_id_fast(&conn, parent_tag_name).ok().flatten()?;
    let file_tags = db::get_file_tags_for_tag(&conn, tag_id).ok()?;
    for (file_path, _) in file_tags {
        let this_basename = std::path::Path::new(&file_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string());
        if this_basename.as_deref() == Some(basename) {
            return Some(file_path);
        }
    }
    None
}

/// Given a full resolved path like "/school/SomeFile.pdf", split it
/// into the parent's full hierarchical tag name ("school") and the
/// file's basename ("SomeFile.pdf"), then look it up. Returns the
/// real on-disk path if `path` refers to an actual tagged file.
fn find_file_for_path(path: &PathBuf) -> Option<String> {
    let parent = path.parent()?;
    let basename = path.file_name()?.to_string_lossy().to_string();
    let parent_tag_name = parent
        .strip_prefix("/")
        .unwrap_or(parent)
        .to_string_lossy()
        .to_string();
    find_file_in_tag(&parent_tag_name, &basename)
}

/// Look up a tag's id by its full hierarchical name (e.g.
/// "school/SE5346-Sys-Arch-and-Des").
fn find_tag_id(full_tag_name: &str) -> Option<i64> {
    let conn = db::init_db().ok()?;
    db::tags::find_tag_id_fast(&conn, full_tag_name).ok().flatten()
}

/// Move a tag and its entire nested subtree to a new path in one
/// atomic operation -- e.g. moving "school" (with "school/Classes",
/// "school/References", etc.) under "documents" so they become
/// "documents/school", "documents/school/Classes", and so on. Tags
/// are identified purely by their path-like name string (there's no
/// separate parent-pointer structure), so a "move" is really a
/// rename of every affected tag's name, all sharing the same prefix
/// swap. Returns an error string on collision (something already
/// exists at the destination) or if nothing needs moving.
pub(crate) fn move_tag_subtree(old_path: &str, new_path: &str) -> std::result::Result<(), String> {
    let conn = db::init_db().map_err(|e| e.to_string())?;

    let affected: Vec<(i64, String, String)> = db::tags::get_tags_with_prefix(&conn, old_path)
        .map_err(|e| e.to_string())?;
    if affected.is_empty() {
        return Err("nothing to move".to_string());
    }

    // Refuse if anything already exists at the destination -- don't
    // silently merge or overwrite an existing tag tree.
    let collides = !db::tags::get_tags_with_prefix(&conn, new_path)
        .map_err(|e| e.to_string())?
        .is_empty();
    if collides {
        return Err(format!("destination tag path '{}' already exists", new_path));
    }

    for (id, name, description) in &affected {
        let new_name = if name == old_path {
            new_path.to_string()
        } else {
            format!("{}{}", new_path, &name[old_path.len()..])
        };
        // The logging version -- this is a genuine new local action
        // (a real move the user just performed), not a replay, so it
        // should be logged and propagate through Beams like any
        // other rename.
        db::tags::update_tag(&conn, *id, &new_name, description).map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// Directory that holds the actual bytes for files created through
/// the 9P mount (e.g. `cp somefile.pdf /mnt/corten/school/`). The 9P
/// create+write flow gives us no way to know a source file's original
/// path -- the kernel just streams bytes for a brand-new file -- so
/// new files created this way get real, managed storage here.
///
/// This is deliberately a *staging* location, not final storage: once
/// the file is fully written (on TClunk), we hash its content and
/// either (a) discard this copy and tag an existing matching file
/// instead, or (b) relocate it into ~/Documents and index it, so a
/// duplicate is never left sitting here.
fn managed_storage_dir(tag_id: i64) -> PathBuf {
    managed_storage_root().join(tag_id.to_string())
}

/// Root of the managed storage tree, used to recognize "this real
/// path is one we just staged" vs. an already-indexed real file.
/// Overridable via CORTEN_STORAGE_ROOT (same env var Patina uses) for
/// the server deployment, where storage should be the mounted bulk
/// volume rather than a path next to the small DB file.
fn managed_storage_root() -> PathBuf {
    if let Ok(root) = std::env::var("CORTEN_STORAGE_ROOT") {
        return PathBuf::from(root).join("files");
    }
    db::get_db_path()
        .parent()
        .unwrap_or(&PathBuf::from("."))
        .join("files")
}

/// Hash a file's full content. Not cryptographic -- this is purely
/// for content-addressed dedup at personal-library scale, so a fast
/// std-only hash (no new crate dependency) is enough.
fn hash_file_content(path: &std::path::Path) -> Option<u64> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.write(&buf[..n]);
    }
    Some(hasher.finish())
}

/// Recursively scan a directory (non-hidden entries only, to skip
/// things like .git) and hash every regular file found, for the
/// startup content index.
fn scan_and_hash_dir(dir: &std::path::Path, index: &mut HashMap<u64, String>) {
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
            scan_and_hash_dir(&path, index);
        } else if let Some(hash) = hash_file_content(&path) {
            index.insert(hash, path.to_string_lossy().to_string());
        }
    }
}

/// Build the startup content-hash index. On the desktop this scans
/// ~/Documents and ~/Downloads (letting a `cp` into the mount
/// recognize "this content already exists" instead of duplicating).
/// When CORTEN_STORAGE_ROOT is set (server deployment), it indexes
/// that whole tree instead, since that's where all real files live
/// there -- there's no meaningful ~/Documents on a server.
fn build_hash_index() -> HashMap<u64, String> {
    let mut index = HashMap::new();
    if let Ok(root) = std::env::var("CORTEN_STORAGE_ROOT") {
        scan_and_hash_dir(&PathBuf::from(root), &mut index);
    } else {
        let home = crate::ai::config::get_real_home_dir();
        scan_and_hash_dir(&home.join("Documents"), &mut index);
        scan_and_hash_dir(&home.join("Downloads"), &mut index);
    }
    index
}

/// After a file finishes being written through the mount (on
/// TClunk), decide what to do with it:
/// - If its content matches something already in the hash index,
///   discard this staged copy and tag the *existing* matching file
///   instead -- this is the "one file, many tags" case for content
///   that already exists somewhere Corten knows about.
/// - If it's genuinely new content, relocate it into ~/Documents
///   (never leave it sitting in managed storage), retag it at its
///   new real location, and add it to the index so future copies of
///   the same content get deduped against it too.
fn finalize_staged_file(staged_path: &str, tag_id: i64, hash_index: &Arc<Mutex<HashMap<u64, String>>>) {
    let hash = match hash_file_content(std::path::Path::new(staged_path)) {
        Some(h) => h,
        None => return,
    };

    let existing_match = {
        let index = hash_index.lock().unwrap();
        index.get(&hash).cloned()
    };

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(_) => return,
    };

    if let Some(matched_path) = existing_match {
        if matched_path != staged_path {
            // Duplicate of an already-known file: drop every tag
            // association pointing at the staged copy, tag the real
            // existing file instead, then delete the staged duplicate.
            let _ = conn.execute(
                "DELETE FROM file_tags WHERE file_path = ?1",
                [staged_path],
            );
            let _ = db::tag_file(&conn, &matched_path, tag_id);
            let _ = std::fs::remove_file(staged_path);
            return;
        }
    }

    // Genuinely new content: relocate out of managed storage so
    // nothing is left duplicated in staging, and index it so future
    // copies of this same content get deduped. Desktop: ~/Documents.
    // Server (CORTEN_STORAGE_ROOT set): <root>/uploads, since there's
    // no meaningful ~/Documents there.
    let documents_dir = if let Ok(root) = std::env::var("CORTEN_STORAGE_ROOT") {
        PathBuf::from(root).join("uploads")
    } else {
        crate::ai::config::get_real_home_dir().join("Documents")
    };
    if std::fs::create_dir_all(&documents_dir).is_err() {
        return;
    }
    let file_name = std::path::Path::new(staged_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());

    let mut target = documents_dir.join(&file_name);
    if target.exists() {
        let stem = std::path::Path::new(&file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| file_name.clone());
        let ext = std::path::Path::new(&file_name)
            .extension()
            .map(|e| e.to_string_lossy().to_string());
        let mut n = 1;
        loop {
            let candidate_name = match &ext {
                Some(e) => format!("{} ({}).{}", stem, n, e),
                None => format!("{} ({})", stem, n),
            };
            let candidate = documents_dir.join(&candidate_name);
            if !candidate.exists() {
                target = candidate;
                break;
            }
            n += 1;
        }
    }

    if std::fs::rename(staged_path, &target).is_err() {
        // Cross-device or other rename failure: fall back to copy+delete.
        if std::fs::copy(staged_path, &target).is_err() {
            return;
        }
        let _ = std::fs::remove_file(staged_path);
    }

    let target_str = target.to_string_lossy().to_string();
    let _ = conn.execute(
        "UPDATE file_tags SET file_path = ?1 WHERE file_path = ?2",
        [&target_str, &staged_path.to_string()],
    );
    hash_index.lock().unwrap().insert(hash, target_str);
}

#[derive(Clone)]
pub struct NinepServer {
    hash_index: Arc<Mutex<HashMap<u64, String>>>,
}

impl NinepServer {
    pub fn new() -> Self {
        let hash_index: Arc<Mutex<HashMap<u64, String>>> = Arc::new(Mutex::new(HashMap::new()));
        let index_for_task = hash_index.clone();
        tokio::spawn(async move {
            eprintln!("Building content hash index from ~/Documents and ~/Downloads...");
            let index = tokio::task::spawn_blocking(build_hash_index)
                .await
                .unwrap_or_default();
            let count = index.len();
            *index_for_task.lock().unwrap() = index;
            eprintln!("Indexed {} files for dedup", count);
        });
        Self { hash_index }
    }

    fn list_root_entries_sync() -> Vec<DirEntry> {
        let mut entries = Vec::new();
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 1,
            typ: 4,
            name: ".".to_string(),
        });
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 2,
            typ: 4,
            name: "..".to_string(),
        });

        if let Ok(conn) = db::init_db() {
            let fs_ver = crate::db::sync::current_fs_version(&conn) as u32;
            if let Ok(tags) = db::tags::get_top_level_tags(&conn) {
                for (i, (id, tag_name, _)) in tags.iter().enumerate() {
                    entries.push(DirEntry {
                        qid: QId {
                            typ: QIdType::DIR,
                            version: fs_ver,
                            path: 100 + (*id as u64),
                        },
                        offset: (i + 3) as u64,
                        typ: 4,
                        name: tag_name.clone(),
                    });
                }
            }
        }
        entries
    }

    fn list_tag_entries_sync(tag_name: &str) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 1,
            typ: 4,
            name: ".".to_string(),
        });
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 2,
            typ: 4,
            name: "..".to_string(),
        });

        if let Ok(conn) = db::init_db() {
            let fs_ver = crate::db::sync::current_fs_version(&conn) as u32;
            if let Ok(Some(tag_id)) = db::tags::find_tag_id_fast(&conn, tag_name) {
                if let Ok(file_tags) = db::get_file_tags_for_tag(&conn, tag_id) {
                    for (path, _) in file_tags {
                        let file_name = std::path::Path::new(&path)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.clone());
                        entries.push(DirEntry {
                            qid: QId {
                                typ: QIdType::FILE,
                                version: 1,
                                path: file_qid_path(&path),
                            },
                            offset: (entries.len() + 1) as u64,
                            typ: 8,
                            name: file_name,
                        });
                    }
                }
            }
            if let Ok(tags) = db::tags::get_tags_with_prefix(&conn, tag_name) {
                let prefix = format!("{}/", tag_name);
                for (child_id, child_name, _) in tags {
                    if let Some(child_short_name) = child_name.strip_prefix(&prefix) {
                        // Only direct children -- a deeper descendant
                        // (e.g. "MATLAB/Examples" when listing
                        // "documents") still has a slash in what's
                        // left after stripping the prefix, and gets
                        // skipped here. It'll show up on its own when
                        // the client walks into "MATLAB" separately.
                        // This is what keeps any single directory's
                        // listing small regardless of how large the
                        // whole subtree is -- the kernel doesn't
                        // reliably request continuation pages, so the
                        // real fix is never needing them in the first
                        // place, not tuning how aggressively we
                        // truncate.
                        if child_short_name.contains('/') {
                            continue;
                        }
                        entries.push(DirEntry {
                            qid: QId {
                                typ: QIdType::DIR,
                                version: fs_ver,
                                path: 100 + (child_id as u64),
                            },
                            offset: (entries.len() + 1) as u64,
                            typ: 4,
                            name: child_short_name.to_string(),
                        });
                    }
                }
            }
        }
        entries
    }
}

impl Filesystem for NinepServer {
    type FId = NinepFid;

    fn rversion<'life0, 'life1, 'async_trait>(
        &'life0 self,
        msize: u32,
        ver: &'life1 str,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        Box::pin(async move {
            Ok(FCall::RVersion {
                msize,
                version: "9P2000.L".to_string(),
            })
        })
    }

    fn rauth<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        _fid: &'life1 FId<Self::FId>,
        _uname: &'life2 str,
        _aname: &'life3 str,
        _n_uname: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
    {
        Box::pin(async move { Err(Error::No(ENOENT)) })
    }

    fn rattach<'life0, 'life1, 'life2, 'life3, 'life4, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        _afid: Option<&'life2 FId<Self::FId>>,
        _uname: &'life3 str,
        _aname: &'life4 str,
        _n_uname: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        'life4: 'async_trait,
    {
        let path = PathBuf::from("/");
        Box::pin(async move {
            *fid.aux.lock().unwrap() = path;
            Ok(FCall::RAttach { qid: ROOT_QID })
        })
    }

    fn rwalk<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        newfid: &'life2 FId<Self::FId>,
        wnames: &'life3 [String],
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        let wnames = wnames.to_vec();
        Box::pin(async move {
            let mut path = path;
            let mut wqids = Vec::new();

            for name in &wnames {
                let (new_path, qid) = resolve_one(&path, name)?;
                path = new_path;
                wqids.push(qid);
            }

            *newfid.aux.lock().unwrap() = path;
            Ok(FCall::RWalk { wqids })
        })
    }

    fn rlookup<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        newfid: &'life2 FId<Self::FId>,
        name: &'life3 str,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        let name = name.to_string();
        Box::pin(async move {
            let (new_path, qid) = resolve_one(&path, &name)?;
            *newfid.aux.lock().unwrap() = new_path;
            Ok(FCall::RLookup { qid })
        })
    }

    fn rclunk<'life0, 'life1, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        let hash_index = self.hash_index.clone();
        Box::pin(async move {
            if let Some(real_path) = find_file_for_path(&path) {
                if std::path::Path::new(&real_path).starts_with(managed_storage_root()) {
                    let has_content = std::fs::metadata(&real_path)
                        .map(|m| m.len() > 0)
                        .unwrap_or(false);
                    if has_content {
                        if let Some(parent) = path.parent() {
                            let parent_tag_name = parent
                                .strip_prefix("/")
                                .unwrap_or(parent)
                                .to_string_lossy()
                                .to_string();
                            if let Some(tag_id) = find_tag_id(&parent_tag_name) {
                                finalize_staged_file(&real_path, tag_id, &hash_index);
                            }
                        }
                    }
                }
            }
            *fid.aux.lock().unwrap() = PathBuf::new();
            Ok(FCall::RClunk)
        })
    }

    fn rremove<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _fid: &'life1 FId<Self::FId>,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        Box::pin(async move { Err(Error::No(ENOENT)) })
    }

    fn rgetattr<'life0, 'life1, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        _req_mask: GetAttrMask,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        Box::pin(async move {
            // Check for a real tagged file first. A file's path always
            // contains a "/" too (it's nested under a tag), so relying
            // on "contains a slash" to mean "directory" previously
            // misclassified every file as a directory and then failed
            // tag lookup with ENOENT -- this is why individual files
            // never worked.
            if let Some(real_path) = find_file_for_path(&path) {
                let meta = match std::fs::metadata(&real_path) {
                    Ok(m) => m,
                    // Tagged in the DB, but the real file is gone --
                    // return ENOENT rather than fabricating zeroed
                    // stats, which was misleading callers into
                    // thinking a broken reference was a real empty
                    // file.
                    Err(_) => return Err(Error::No(ENOENT)),
                };
                let size = meta.len();
                let mtime_secs = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);

                let qid = QId {
                    typ: QIdType::FILE,
                    version: 1,
                    path: file_qid_path(&real_path),
                };
                let stat = Stat {
                    mode: 0o666 | 0o100000,
                    uid: 65534,
                    gid: 65534,
                    nlink: 1,
                    rdev: 0,
                    size,
                    blksize: 4096,
                    blocks: (size + 511) / 512,
                    atime: rs9p::fcall::Time { sec: mtime_secs, nsec: 0 },
                    mtime: rs9p::fcall::Time { sec: mtime_secs, nsec: 0 },
                    ctime: rs9p::fcall::Time { sec: mtime_secs, nsec: 0 },
                    btime_sec: mtime_secs,
                    btime_nsec: 0,
                    gen: 0,
                    data_version: 0,
                };
                return Ok(FCall::RGetAttr {
                    valid: GetAttrMask::ALL,
                    qid,
                    stat,
                });
            }

            let is_dir = path == PathBuf::from("/") || path.to_string_lossy().contains("/");

            let path_value = if is_dir {
                if path == PathBuf::from("/") {
                    ROOT_QID.path
                } else {
                    let last = path
                        .strip_prefix("/")
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .to_string();

                    let mut result = 0u64;
                    if let Ok(conn) = db::init_db() {
                        if let Ok(Some(id)) = db::tags::find_tag_id_fast(&conn, &last) {
                            result = 100 + (id as u64);
                        }
                    }
                    if result == 0 {
                        // No matching tag. Return ENOENT to the kernel so
                        // it knows the path doesn't exist, instead of
                        // fabricating a fake qid that would mislead
                        // later operations.
                        return Err(Error::No(ENOENT));
                    }
                    result
                }
            } else {
                0u64
            };

            let qid = QId {
                typ: if is_dir { QIdType::DIR } else { QIdType::FILE },
                version: if is_dir { dir_version() } else { 1 },
                path: path_value,
            };

            let (nlink, size) = if is_dir {
                if path == PathBuf::from("/") {
                    let entries = Self::list_root_entries_sync();
                    let child_count = entries.len().saturating_sub(2);
                    ((child_count + 3).max(4) as u64, 0u64)
                } else {
                    (2u64, 0u64)
                }
            } else {
                (1u64, 0u64)
            };
            
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);

            let stat = Stat {
                mode: if is_dir { 0o777 | 0o40000 } else { 0o666 | 0o100000 },
                uid: 65534,
                gid: 65534,
                nlink,
                rdev: 0,
                size,
                blksize: 4096,
                blocks: 0,
                atime: rs9p::fcall::Time { sec: now_secs, nsec: 0 },
                mtime: rs9p::fcall::Time { sec: now_secs, nsec: 0 },
                ctime: rs9p::fcall::Time { sec: now_secs, nsec: 0 },
                btime_sec: now_secs,
                btime_nsec: 0,
                gen: 0,
                data_version: 0,
            };
            Ok(FCall::RGetAttr {
                valid: GetAttrMask::MODE
                    .union(GetAttrMask::NLINK)
                    .union(GetAttrMask::UID)
                    .union(GetAttrMask::GID)
                    .union(GetAttrMask::RDEV)
                    .union(GetAttrMask::ATIME)
                    .union(GetAttrMask::MTIME)
                    .union(GetAttrMask::CTIME)
                    .union(GetAttrMask::INO)
                    .union(GetAttrMask::SIZE)
                    .union(GetAttrMask::BLOCKS)
                    .union(GetAttrMask::BTIME)
                    .union(GetAttrMask::GEN)
                    .union(GetAttrMask::DATA_VERSION),
                qid,
                stat,
            })
        })
    }

    /// Set file attributes (9P2000.L). `cp`, `touch`, and similar
    /// tools call this after create/open (e.g. to truncate to a
    /// known size or set timestamps) and treat a hard failure here as
    /// fatal -- even if the preceding TlCreate succeeded. Previously
    /// this had no override at all and defaulted to EOPNOTSUPP,
    /// which silently broke every `cp` into the mount even though
    /// file creation itself worked.
    ///
    /// We honor SIZE (truncate the real file) since that's the one
    /// that actually matters for correctness; mode/uid/gid/timestamps
    /// are accepted as a no-op rather than rejected, since this is a
    /// virtual tag filesystem with placeholder ownership, not a real
    /// POSIX filesystem with meaningful per-file permissions.
    fn rsetattr<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        valid: SetAttrMask,
        stat: &'life2 SetAttr,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        let size = stat.size;
        Box::pin(async move {
            if valid.contains(SetAttrMask::SIZE) {
                if let Some(real_path) = find_file_for_path(&path) {
                    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&real_path) {
                        let _ = file.set_len(size);
                    }
                }
            }
            Ok(FCall::RSetAttr)
        })
    }

    fn rlopen<'life0, 'life1, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        _flags: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        Box::pin(async move {
            // Determine the qid for this fid. Only return a qid if the
            // path actually exists -- either as a real tagged file or
            // in the tag tree. Anything else (including ".Trash") gets
            // ENOENT.
            let qid = if let Some(real_path) = find_file_for_path(&path) {
                QId {
                    typ: QIdType::FILE,
                    version: 1,
                    path: file_qid_path(&real_path),
                }
            } else if path == PathBuf::from("/") {
                ROOT_QID
            } else {
                let last = path
                    .strip_prefix("/")
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .to_string();
                let mut found: Option<u64> = None;
                if let Ok(conn) = db::init_db() {
                    if let Ok(Some(id)) = db::tags::find_tag_id_fast(&conn, &last) {
                        found = Some(100 + (id as u64));
                    }
                }
                match found {
                    Some(id) => QId { typ: QIdType::DIR, version: dir_version(), path: id },
                    None => return Err(Error::No(ENOENT)),
                }
            };
            Ok(FCall::RlOpen {
                qid,
                iounit: 65536,
            })
        })
    }

    fn rlcreate<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        name: &'life2 str,
        _flags: u32,
        _mode: u32,
        _gid: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        let name = name.to_string();
        Box::pin(async move {
            if path == PathBuf::from("/") {
                // Files must belong to a tag; root only holds tag
                // directories themselves.
                return Err(Error::No(EPERM));
            }
            let parent_tag_name = path
                .strip_prefix("/")
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            let tag_id = match find_tag_id(&parent_tag_name) {
                Some(id) => id,
                None => return Err(Error::No(ENOENT)),
            };

            let storage_dir = managed_storage_dir(tag_id);
            if let Err(_) = std::fs::create_dir_all(&storage_dir) {
                return Err(Error::No(EPERM));
            }
            let real_path = storage_dir.join(&name);
            if let Err(_) = std::fs::File::create(&real_path) {
                return Err(Error::No(EPERM));
            }
            let real_path_str = real_path.to_string_lossy().to_string();

            if let Ok(conn) = db::init_db() {
                let _ = db::tag_file(&conn, &real_path_str, tag_id);
            }

            *fid.aux.lock().unwrap() = path.join(&name);

            Ok(FCall::RlCreate {
                qid: QId {
                    typ: QIdType::FILE,
                    version: 1,
                    path: file_qid_path(&real_path_str),
                },
                iounit: 65536,
            })
        })
    }

    fn rread<'life0, 'life1, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        offset: u64,
        count: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        Box::pin(async move {
            if path == PathBuf::from("/") {
                return Ok(FCall::RRead { data: Data(vec![]) });
            }
            if let Some(real_path) = find_file_for_path(&path) {
                match std::fs::read(&real_path) {
                    Ok(content) => {
                        let start = offset as usize;
                        let end = (offset as usize + count as usize).min(content.len());
                        if start >= content.len() {
                            return Ok(FCall::RRead { data: Data(vec![]) });
                        }
                        return Ok(FCall::RRead {
                            data: Data(content[start..end].to_vec()),
                        });
                    }
                    Err(_) => return Ok(FCall::RRead { data: Data(vec![]) }),
                }
            }
            Ok(FCall::RRead { data: Data(vec![]) })
        })
    }

    fn rwrite<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        offset: u64,
        data: &'life2 Data,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        let bytes = data.0.clone();
        Box::pin(async move {
            let real_path = match find_file_for_path(&path) {
                Some(p) => p,
                None => return Err(Error::No(ENOENT)),
            };
            use std::io::{Seek, SeekFrom, Write};
            let mut file = match std::fs::OpenOptions::new().write(true).open(&real_path) {
                Ok(f) => f,
                Err(_) => return Err(Error::No(EPERM)),
            };
            if file.seek(SeekFrom::Start(offset)).is_err() {
                return Err(Error::No(EPERM));
            }
            if file.write_all(&bytes).is_err() {
                return Err(Error::No(EPERM));
            }
            Ok(FCall::RWrite { count: bytes.len() as u32 })
        })
    }

    fn rreaddir<'life0, 'life1, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
        offset: u64,
        count: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        let entries = if path == PathBuf::from("/") {
            Self::list_root_entries_sync()
        } else {
            // For any non-root path, look up the tag by name. We do NOT
            // synthesize entries for `.Trash` or any other special
            // path - doing so gave the kernel a directory it couldn't
            // populate, and it marked the mount as broken. If the tag
            // doesn't exist, return an empty listing.
            let last = path
                .strip_prefix("/")
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();

            // Verify the tag actually exists in the database before
            // listing its file tags.
            let tag_exists = if let Ok(conn) = db::init_db() {
                db::tags::find_tag_id_fast(&conn, &last).map(|r| r.is_some()).unwrap_or(false)
            } else {
                false
            };

            if tag_exists {
                Self::list_tag_entries_sync(&last)
            } else {
                Vec::new()
            }
        };
        Box::pin(async move {
            let mut dir_data = DirEntryData::new();
            let mut total: u32 = 0;
            let mut entry_count: u32 = 0;
            // Hard cap on entry count, independent of the byte-size
            // check below. The size-based margin alone wasn't
            // reliably limiting responses in practice (a directory
            // with hundreds of long, deeply-nested names still came
            // back in one oversized response) -- this is a much more
            // conservative, unambiguous safeguard that forces the
            // kernel into a real continuation sequence for any large
            // directory, regardless of how the byte math works out.
            const MAX_ENTRIES_PER_RESPONSE: u32 = 200;
            for entry in entries {
                if entry.offset <= offset {
                    continue;
                }
                if entry_count >= MAX_ENTRIES_PER_RESPONSE {
                    break;
                }
                let entry_size = entry.size();
                // Leave real headroom below the requested count rather
                // than filling right up to it -- protects against any
                // framing/header overhead in the full RReadDir message
                // that this per-entry calculation can't see. Filling to
                // the exact limit risks a response that's actually
                // oversized on the wire, which the kernel may silently
                // treat as "complete" rather than requesting a
                // continuation page -- exactly what caused a large
                // directory's later entries to vanish entirely rather
                // than just being deferred to a second TReadDir call.
                let safe_limit = count.saturating_mul(3) / 4;
                if total + entry_size > safe_limit {
                    break;
                }
                total += entry_size;
                entry_count += 1;
                dir_data.push(entry);
            }
            Ok(FCall::RReadDir {
                data: dir_data,
            })
        })
    }

    /// Sync a file's writes to durable storage (9P2000.L). nano (and
    /// many other editors) explicitly fsync() after writing, and
    /// treats a failure here as a failed save -- this was completely
    /// unimplemented before (defaulting to EOPNOTSUPP), which is what
    /// actually produced the "operation not supported" error on save.
    fn rfsync<'life0, 'life1, 'async_trait>(
        &'life0 self,
        fid: &'life1 FId<Self::FId>,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
    {
        let path = fid.aux.lock().unwrap().clone();
        Box::pin(async move {
            if let Some(real_path) = find_file_for_path(&path) {
                if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&real_path) {
                    let _ = file.sync_all();
                }
            }
            Ok(FCall::RFSync)
        })
    }

    fn rmkdir<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        parent: &'life1 FId<Self::FId>,
        name: &'life2 str,
        _perm: u32,
        _gid: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
    {
        let path = parent.aux.lock().unwrap().clone();
        let name = name.to_string();
        Box::pin(async move {
            let parent_tag_name = path
                .strip_prefix("/")
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            let new_tag_name = if parent_tag_name.is_empty() {
                name.clone()
            } else {
                format!("{}/{}", parent_tag_name, name)
            };

            let conn = match db::init_db() {
                Ok(c) => c,
                Err(_) => return Err(Error::No(EPERM)),
            };
            let tag_id = match db::create_tag(&conn, &new_tag_name, "") {
                Ok(id) => id,
                Err(_) => return Err(Error::No(EPERM)),
            };

            Ok(FCall::RMkDir {
                qid: QId {
                    typ: QIdType::DIR,
                    version: dir_version(),
                    path: 100 + (tag_id as u64),
                },
            })
        })
    }

    /// Rename/move a file (9P2000.L). This is what editors like nano
    /// rely on for atomic saves: write to a temp file, then rename it
    /// over the target. Without this implemented, that rename fails
    /// and nano falls back to writing a `<name>.save` file instead of
    /// actually saving -- which is exactly the bug this fixes.
    ///
    /// Since a file's displayed name is derived from its real on-disk
    /// basename (there's no separate "display name" in the schema),
    /// renaming means physically renaming the real file too, not just
    /// updating a DB label.
    fn rrenameat<'life0, 'life1, 'life2, 'life3, 'life4, 'async_trait>(
        &'life0 self,
        olddirfid: &'life1 FId<Self::FId>,
        oldname: &'life2 str,
        newdirfid: &'life3 FId<Self::FId>,
        newname: &'life4 str,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        'life4: 'async_trait,
    {
        let old_parent = olddirfid.aux.lock().unwrap().clone();
        let new_parent = newdirfid.aux.lock().unwrap().clone();
        let oldname = oldname.to_string();
        let newname = newname.to_string();
        Box::pin(async move {
            let old_tag_name = old_parent
                .strip_prefix("/")
                .unwrap_or(&old_parent)
                .to_string_lossy()
                .to_string();
            let new_tag_name = new_parent
                .strip_prefix("/")
                .unwrap_or(&new_parent)
                .to_string_lossy()
                .to_string();

            let real_old_path = match find_file_in_tag(&old_tag_name, &oldname) {
                Some(p) => p,
                None => {
                    // Not a file -- check if this is actually a tag
                    // (directory) being moved instead, e.g. dragging
                    // "school" into "documents" in Nautilus so it
                    // becomes "documents/school" (along with every
                    // nested tag underneath it).
                    let full_old_tag_path = if old_tag_name.is_empty() {
                        oldname.clone()
                    } else {
                        format!("{}/{}", old_tag_name, oldname)
                    };
                    let full_new_tag_path = if new_tag_name.is_empty() {
                        newname.clone()
                    } else {
                        format!("{}/{}", new_tag_name, newname)
                    };
                    if find_tag_id(&full_old_tag_path).is_some() {
                        return match move_tag_subtree(&full_old_tag_path, &full_new_tag_path) {
                            Ok(()) => Ok(FCall::RRenameAt),
                            Err(msg) if msg.contains("already exists") => Err(Error::No(EEXIST)),
                            Err(_) => Err(Error::No(EPERM)),
                        };
                    }
                    return Err(Error::No(ENOENT));
                }
            };
            let new_tag_id = match find_tag_id(&new_tag_name) {
                Some(id) => id,
                None => return Err(Error::No(ENOENT)),
            };

            // Physically rename to the new basename, keeping it in
            // whatever real directory it currently lives in (managed
            // storage if still staged, ~/Documents if already
            // finalized -- renaming doesn't change that).
            let old_real = std::path::Path::new(&real_old_path);
            let real_dir = old_real.parent().unwrap_or(std::path::Path::new("."));
            let new_real_path = real_dir.join(&newname);
            if std::fs::rename(old_real, &new_real_path).is_err() {
                return Err(Error::No(EPERM));
            }
            let new_real_path_str = new_real_path.to_string_lossy().to_string();

            let conn = match db::init_db() {
                Ok(c) => c,
                Err(_) => return Err(Error::No(EPERM)),
            };

            // If something else is already tagged under the
            // destination name in the destination tag, this rename
            // overwrites it -- drop that old association so there
            // isn't a name collision (the physical bytes it pointed
            // at, if untagged everywhere, are simply left alone
            // rather than deleted).
            if let Some(existing) = find_file_in_tag(&new_tag_name, &newname) {
                if existing != real_old_path {
                    let _ = conn.execute(
                        "DELETE FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
                        rusqlite::params![existing, new_tag_id],
                    );
                }
            }

            if let Some(old_tag_id) = find_tag_id(&old_tag_name) {
                conn.execute(
                    "DELETE FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
                    rusqlite::params![real_old_path, old_tag_id],
                ).ok();
                // Genuine cross-tag move: log the untag side too, so
                // both halves of the move propagate (the tag_file
                // call below already logs the add side).
                if old_tag_name != new_tag_name {
                    if let Some(hash) = crate::db::hash::hash_file_content(&new_real_path) {
                        let _ = crate::db::sync::log_event(
                            &conn,
                            "untag_file",
                            &serde_json::json!({
                                "content_hash": hash,
                                "tag_name": old_tag_name,
                                "file_name": oldname,
                                "size": std::fs::metadata(&new_real_path).map(|m| m.len()).unwrap_or(0),
                            }),
                        );
                    }
                }
            }
            let _ = db::tag_file(&conn, &new_real_path_str, new_tag_id);

            // Log the rename/move for sync. Same tag, different name
            // (the common case -- e.g. nano's atomic save: write a
            // temp file, rename it over the target) gets a dedicated
            // rename_file event, since that's a single atomic change
            // with no in-between state. A genuine cross-tag move (or
            // move+rename together) is logged as untag+tag instead,
            // reusing the already-proven move semantics rather than
            // inventing new ones for a case tag_file's dedup/relocate
            // logic already handles correctly.
            if old_tag_name == new_tag_name && oldname != newname {
                if let Some(hash) = crate::db::hash::hash_file_content(&new_real_path) {
                    let _ = crate::db::sync::log_event(
                        &conn,
                        "rename_file",
                        &serde_json::json!({ "content_hash": hash, "new_name": newname }),
                    );
                }
            }

            Ok(FCall::RRenameAt)
        })
    }

    /// Remove a file or directory (9P2000.L). Used for both `rm`
    /// (untags a file -- the underlying file is never touched) and
    /// `rmdir` (deletes a tag, but only if it has no files and no
    /// nested child tags, matching standard rmdir-on-non-empty
    /// semantics).
    fn runlinkat<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        dirfid: &'life1 FId<Self::FId>,
        name: &'life2 str,
        flags: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
    {
        const AT_REMOVEDIR: u32 = 0x200;
        let path = dirfid.aux.lock().unwrap().clone();
        let name = name.to_string();
        Box::pin(async move {
            let parent_tag_name = path
                .strip_prefix("/")
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();

            if flags & AT_REMOVEDIR != 0 {
                let target_tag_name = if parent_tag_name.is_empty() {
                    name.clone()
                } else {
                    format!("{}/{}", parent_tag_name, name)
                };
                let conn = match db::init_db() {
                    Ok(c) => c,
                    Err(_) => return Err(Error::No(EPERM)),
                };
                let has_files = db::tags::find_tag_id_fast(&conn, &target_tag_name)
                    .ok()
                    .flatten()
                    .and_then(|id| db::get_file_tags_for_tag(&conn, id).ok())
                    .map(|ft| !ft.is_empty())
                    .unwrap_or(false);
                let has_children = db::tags::get_tags_with_prefix(&conn, &target_tag_name)
                    .map(|tags| tags.iter().any(|(_, n, _)| n != &target_tag_name))
                    .unwrap_or(false);
                if has_files || has_children {
                    return Err(Error::No(ENOTEMPTY));
                }
                if db::delete_tag(&conn, &target_tag_name).is_err() {
                    return Err(Error::No(EPERM));
                }
            } else {
                let real_path = match find_file_in_tag(&parent_tag_name, &name) {
                    Some(p) => p,
                    None => return Err(Error::No(ENOENT)),
                };
                let conn = match db::init_db() {
                    Ok(c) => c,
                    Err(_) => return Err(Error::No(EPERM)),
                };
                if db::untag_file(&conn, &real_path, &parent_tag_name).is_err() {
                    return Err(Error::No(EPERM));
                }
            }
            Ok(FCall::RUnlinkAt)
        })
    }
}

/// Resolve a single name under `path`, returning the new path and the qid
/// for the resolved component. Used by both rwalk (for each wname) and
/// rlookup (for the single name). The resolution queries the tag
/// database directly and is the single source of truth for what
/// exists at each path.
///
/// We do NOT synthesize fake directories for `.Trash`, `.Trash-1000`,
/// or any other special path. Doing so in the past has caused the
/// Linux kernel's v9fs client to mark the mount as broken on first
/// `ls`, because it received a valid qid for a non-existent
/// directory and then failed to populate that directory during
/// readdir or lookup. Returning ENOENT for anything that doesn't
/// actually exist is the only correct behavior.
fn resolve_one(path: &PathBuf, name: &str) -> std::result::Result<(PathBuf, QId), Error> {
    match name {
        "." => Ok((
            path.clone(),
            if *path == PathBuf::from("/") {
                ROOT_QID
            } else {
                QId { typ: QIdType::DIR, version: dir_version(), path: 1 }
            },
        )),
        ".." => {
            let mut new_path = path.clone();
            if new_path != PathBuf::from("/") {
                new_path.pop();
            }
            let qid = if new_path == PathBuf::from("/") {
                ROOT_QID
            } else {
                QId { typ: QIdType::DIR, version: dir_version(), path: 1 }
            };
            Ok((new_path, qid))
        }
        _ => {
            let child_path = path.join(name);
            // Tags are stored in the DB with their full hierarchical
            // name (e.g. "school/SE5346-Sys-Arch-and-Des"), not just
            // their last path component. Build that full name by
            // stripping the leading "/" and joining the remaining
            // components with "/" -- using only file_name() here
            // matched top-level tags by coincidence (a top-level tag's
            // name equals its own last component) but returned ENOENT
            // for every nested walk, since the bare last-component
            // name never matches a stored "parent/child" tag name.
            let tag_name = child_path
                .strip_prefix("/")
                .unwrap_or(&child_path)
                .to_string_lossy()
                .to_string();

            let mut path_id: Option<u64> = None;
            if let Ok(conn) = db::init_db() {
                if let Ok(Some(id)) = db::tags::find_tag_id_fast(&conn, &tag_name) {
                    path_id = Some(100 + (id as u64));
                }
            }

            match path_id {
                Some(id) => Ok((
                    child_path,
                    QId {
                        typ: QIdType::DIR,
                        version: dir_version(),
                        path: id,
                    },
                )),
                None => {
                    // Not a tag directory -- check whether it's an
                    // actual tagged file in this directory before
                    // giving up.
                    let parent_tag_name = path
                        .strip_prefix("/")
                        .unwrap_or(path)
                        .to_string_lossy()
                        .to_string();
                    match find_file_in_tag(&parent_tag_name, name) {
                        Some(real_path) => Ok((
                            child_path,
                            QId {
                                typ: QIdType::FILE,
                                version: 1,
                                path: file_qid_path(&real_path),
                            },
                        )),
                        None => Err(Error::No(ENOENT)),
                    }
                }
            }
        }
    }
}

pub async fn start_server(port: u16) -> std::result::Result<(), String> {
    let server = NinepServer::new();
    let listen_addr = format!("tcp!0.0.0.0!{}", port);
    eprintln!("9P server binding to {}", listen_addr);

    rs9p::srv::srv_async(server, &listen_addr)
        .await
        .map_err(|e| format!("9P server error: {}", e))
}

pub async fn run_server() -> std::result::Result<(), String> {
    if let Some(parent) = db::get_db_path().parent() {
        std::fs::create_dir_all(parent).ok();
    }
    start_server(NINEP_PORT).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// `.` and `..` always resolve to the current/parent directory. These
    /// don't depend on the tag database so they should work in any
    /// state, including an empty database.
    #[test]
    fn resolve_dot_returns_current_directory() {
        let result = resolve_one(&PathBuf::from("/"), ".").unwrap();
        assert_eq!(result.0, PathBuf::from("/"));
        assert_eq!(result.1.path, ROOT_QID.path);

        let result = resolve_one(&PathBuf::from("/work"), ".").unwrap();
        assert_eq!(result.0, PathBuf::from("/work"));
        assert_eq!(result.1.path, 1);
    }

    #[test]
    fn resolve_dotdot_pops_parent() {
        let result = resolve_one(&PathBuf::from("/work"), "..").unwrap();
        assert_eq!(result.0, PathBuf::from("/"));
        assert_eq!(result.1.path, ROOT_QID.path);

        // At root, ".." stays at root
        let result = resolve_one(&PathBuf::from("/"), "..").unwrap();
        assert_eq!(result.0, PathBuf::from("/"));
    }

    /// .Trash must return ENOENT, not a fake qid. The Linux v9fs
    /// client relies on ENOENT to skip the XDG trash probe cleanly.
    /// Returning a fake qid that has no underlying inode is what
    /// caused the persistent "ls returns EIO" bug.
    #[test]
    fn resolve_trash_returns_enoent() {
        let result = resolve_one(&PathBuf::from("/"), ".Trash");
        assert!(result.is_err(), "expected .Trash to error");
        let err = result.unwrap_err();
        assert!(matches!(err, Error::No(ENOENT)),
                "expected ENOENT, got {:?}", err);
    }

    #[test]
    fn resolve_trash_uid_returns_enoent() {
        let result = resolve_one(&PathBuf::from("/"), ".Trash-1000");
        assert!(result.is_err(), "expected .Trash-1000 to error");
        let err = result.unwrap_err();
        assert!(matches!(err, Error::No(ENOENT)),
                "expected ENOENT, got {:?}", err);
    }

    /// Walking to a nonexistent tag should return ENOENT, not a fake
    /// qid. The empty database in this test means every name lookup
    /// will fail.
    #[test]
    fn resolve_nonexistent_tag_returns_enoent() {
        // With no DB set up in this test, get_all_tags will fail and
        // resolve_one should fall through to Err(ENOENT).
        let result = resolve_one(&PathBuf::from("/"), "nonexistent_tag");
        assert!(result.is_err(), "expected nonexistent tag to error");
        let err = result.unwrap_err();
        assert!(matches!(err, Error::No(ENOENT)),
                "expected ENOENT, got {:?}", err);
    }

    /// list_root_entries_sync must NOT include any `.Trash` entries.
    /// The kernel walks the root to find tags, and a phantom
    /// `.Trash` entry was the original source of the EIO bug.
    #[test]
    fn list_root_does_not_include_trash() {
        let entries = NinepServer::list_root_entries_sync();
        for e in &entries {
            assert_ne!(e.name, ".Trash",
                        "list_root_entries_sync must not include .Trash");
            assert_ne!(e.name, ".Trash-1000",
                        "list_root_entries_sync must not include .Trash-1000");
        }
        // The first two entries are always "." and "..".
        assert_eq!(entries[0].name, ".");
        assert_eq!(entries[1].name, "..");
    }

    // The following tests would call rgetattr/rreaddir/rlopen directly
    // on a server instance, which requires constructing an FId with
    // a specific aux (path). The rs9p crate's FId struct has only a
    // public `aux` field and a private `fid` field, so the tests below
    // would need a way to construct an FId with our NinepFid type.
    // The integration test in the corten repo's GitHub Actions runs
    // the actual mount and ls path against a real kernel to verify
    // the end-to-end behavior. The unit tests here cover the lower-
    // level logic (resolve_one and list_root_entries_sync) that
    // those handlers delegate to.
}
