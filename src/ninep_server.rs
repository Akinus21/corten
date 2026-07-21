#![cfg(feature = "ninep")]

use crate::db;
use rs9p::fcall::{FCall, QId, QIdType, Stat, Data, DirEntry, DirEntryData, GetAttrMask};
use rs9p::srv::{Filesystem, FId};
use rs9p::{Result, errno::ENOENT, Error};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

const ROOT_QID: QId = QId {
    typ: QIdType::DIR,
    version: 1,
    path: 1,
};

const TRASH_QID: QId = QId {
    typ: QIdType::DIR,
    version: 1,
    path: 9001,
};

const TRASH_UID_QID: QId = QId {
    typ: QIdType::DIR,
    version: 1,
    path: 9002,
};

use crate::commands::NINEP_PORT;

pub type NinepFid = Arc<Mutex<PathBuf>>;

#[derive(Clone)]
pub struct NinepServer;

impl NinepServer {
    pub fn new() -> Self {
        Self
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

        entries.push(DirEntry {
            qid: TRASH_QID,
            offset: 3,
            typ: 4,
            name: ".Trash".to_string(),
        });
        entries.push(DirEntry {
            qid: TRASH_UID_QID,
            offset: 4,
            typ: 4,
            name: ".Trash-1000".to_string(),
        });

        if let Ok(conn) = db::init_db() {
            if let Ok(tags) = db::get_all_tags(&conn) {
                for (i, (id, tag_name, _)) in tags.iter().enumerate() {
                    if !tag_name.contains('/') && !tag_name.contains(".Trash") {
                        entries.push(DirEntry {
                            qid: QId {
                                typ: QIdType::DIR,
                                version: 1,
                                path: 100 + (*id as u64),
                            },
                            offset: (i + 5) as u64,
                            typ: 4,
                            name: tag_name.clone(),
                        });
                    }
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
            if let Ok(file_tags) = db::get_all_file_tags(&conn) {
                for (path, _, ft_tag_name, _) in file_tags {
                    if ft_tag_name == tag_name {
                        let file_name = std::path::Path::new(&path)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.clone());
                        entries.push(DirEntry {
                            qid: QId {
                                typ: QIdType::FILE,
                                version: 1,
                                path: 0,
                            },
                            offset: (entries.len() + 1) as u64,
                            typ: 8,
                            name: file_name,
                        });
                    }
                }
            }
            if let Ok(tags) = db::get_all_tags(&conn) {
                let prefix = format!("{}/", tag_name);
                for (child_id, child_name, _) in tags {
                    if child_name.starts_with(&prefix) {
                        let child_short_name = &child_name[prefix.len()..];
                        entries.push(DirEntry {
                            qid: QId {
                                typ: QIdType::DIR,
                                version: 1,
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
        Box::pin(async move {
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
            let is_dir = path == PathBuf::from("/") || path.to_string_lossy().contains("/");
            
            let path_value = if is_dir {
                if path == PathBuf::from("/") {
                    1u64
                } else if path == PathBuf::from("/.Trash") {
                    TRASH_QID.path
                } else if path == PathBuf::from("/.Trash-1000") {
                    TRASH_UID_QID.path
                } else if path == PathBuf::from("/.Trash/1000") {
                    TRASH_UID_QID.path
                } else {
                    let last = path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let mut result = 1u64;
                    if last == ".Trash" {
                        result = TRASH_QID.path;
                    } else if last == ".Trash-1000" {
                        result = TRASH_UID_QID.path;
                    } else {
                        let in_trash = path.parent()
                            .map(|p| p.to_string_lossy().as_ref() == "/.Trash")
                            .unwrap_or(false);
                        if in_trash && last == "1000" {
                            result = TRASH_UID_QID.path;
                        } else if let Ok(conn) = db::init_db() {
                            if let Ok(tags) = db::get_all_tags(&conn) {
                                for (id, name, _) in tags.iter() {
                                    if name == &last {
                                        result = 100 + (*id as u64);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    result
                }
            } else {
                0u64
            };

            let qid = QId {
                typ: if is_dir { QIdType::DIR } else { QIdType::FILE },
                version: 1,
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
                mode: if is_dir { 0o755 | 0o40000 } else { 0o644 | 0o100000 },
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
            let qid = if path == PathBuf::from("/.Trash") {
                TRASH_QID
            } else if path == PathBuf::from("/.Trash-1000") {
                TRASH_UID_QID
            } else {
                ROOT_QID
            };
            Ok(FCall::RlOpen {
                qid,
                iounit: 65536,
            })
        })
    }

    fn rlcreate<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        _fid: &'life1 FId<Self::FId>,
        _name: &'life2 str,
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
        Box::pin(async move { Err(Error::No(ENOENT)) })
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
            if let Ok(conn) = db::init_db() {
                if let Ok(file_tags) = db::get_all_file_tags(&conn) {
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    for (file_path, _, _, _) in file_tags {
                        let fpath = std::path::Path::new(&file_path);
                        if fpath.file_name().map(|n| n.to_string_lossy().to_string())
                            == Some(file_name.clone())
                        {
                            match std::fs::read(&file_path) {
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
                    }
                }
            }
            Ok(FCall::RRead { data: Data(vec![]) })
        })
    }

    fn rwrite<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        _fid: &'life1 FId<Self::FId>,
        _offset: u64,
        _data: &'life2 Data,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
    {
        Box::pin(async move { Err(Error::No(ENOENT)) })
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
        } else if path == PathBuf::from("/.Trash") {
            let mut e = Vec::new();
            e.push(DirEntry { qid: TRASH_QID, offset: 1, typ: 4, name: ".".to_string() });
            e.push(DirEntry { qid: ROOT_QID, offset: 2, typ: 4, name: "..".to_string() });
            e
        } else if path == PathBuf::from("/.Trash-1000") {
            let mut e = Vec::new();
            e.push(DirEntry { qid: TRASH_UID_QID, offset: 1, typ: 4, name: ".".to_string() });
            e.push(DirEntry { qid: ROOT_QID, offset: 2, typ: 4, name: "..".to_string() });
            e
        } else {
            let last = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            Self::list_tag_entries_sync(&last)
        };
        Box::pin(async move {
            let mut dir_data = DirEntryData::new();
            let mut total: u32 = 0;
            for entry in entries {
                if entry.offset <= offset {
                    continue;
                }
                let entry_size = entry.size();
                if total + entry_size > count {
                    break;
                }
                total += entry_size;
                dir_data.push(entry);
            }
            Ok(FCall::RReadDir {
                data: dir_data,
            })
        })
    }

    fn rmkdir<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        _parent: &'life1 FId<Self::FId>,
        _name: &'life2 str,
        _perm: u32,
        _gid: u32,
    ) -> Pin<Box<dyn Future<Output = Result<FCall>> + Send + 'async_trait>>
    where
        Self: Sync + 'async_trait,
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
    {
        Box::pin(async move { Err(Error::No(ENOENT)) })
    }
}

/// Resolve a single name under `path`, returning the new path and the qid
/// for the resolved component. Used by both rwalk (for each wname) and
/// rlookup (for the single name). Mirrors the XDG-trash aware logic that
/// used to live inline in rwalk.
fn resolve_one(path: &PathBuf, name: &str) -> std::result::Result<(PathBuf, QId), Error> {
    match name {
        "." => Ok((
            path.clone(),
            if *path == PathBuf::from("/") {
                ROOT_QID
            } else {
                QId { typ: QIdType::DIR, version: 1, path: 1 }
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
                QId { typ: QIdType::DIR, version: 1, path: 1 }
            };
            Ok((new_path, qid))
        }
        _ => {
            let child_path = path.join(name);
            if name == ".Trash" {
                Ok((child_path, TRASH_QID))
            } else if name == ".Trash-1000" {
                Ok((child_path, TRASH_UID_QID))
            } else if name == "1000" && *path == PathBuf::from("/.Trash") {
                Ok((child_path, TRASH_UID_QID))
            } else {
                let tag_name = child_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();

                if let Ok(conn) = db::init_db() {
                    if let Ok(tags) = db::get_all_tags(&conn) {
                        for (id, tag, _) in tags.iter() {
                            if tag == &tag_name {
                                return Ok((
                                    child_path,
                                    QId {
                                        typ: QIdType::DIR,
                                        version: 1,
                                        path: 100 + (*id as u64),
                                    },
                                ));
                            }
                        }
                    }
                }
                Err(Error::No(ENOENT))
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
