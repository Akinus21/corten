#![cfg(feature = "ninep")]

use crate::db;
use async_trait::async_trait;
use rs9p::fcall::{FCall, QId, QIdType, Stat, Data, DirEntry, DirEntryData, GetAttrMask};
use rs9p::srv::{Filesystem, FId};
use rs9p::{Result, errno::ENOENT, Error};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const ROOT_QID: QId = QId {
    typ: QIdType::DIR,
    version: 1,
    path: 1,
};

const NINEP_PORT: u16 = 564;

#[derive(Clone)]
pub struct NinepFid {
    pub path: Arc<Mutex<PathBuf>>,
}

impl Default for NinepFid {
    fn default() -> Self {
        Self {
            path: Arc::new(Mutex::new(PathBuf::new())),
        }
    }
}

#[derive(Clone)]
pub struct NinepServer;

impl NinepServer {
    pub fn new() -> Self {
        Self
    }

    fn get_tag_qid(tag_id: i64) -> QId {
        QId {
            typ: QIdType::DIR,
            version: 1,
            path: 100 + (tag_id as u64),
        }
    }

    fn list_root_entries(&self) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 1,
            typ: 1,
            name: ".".to_string(),
        });
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 2,
            typ: 1,
            name: "..".to_string(),
        });

        if let Ok(conn) = db::init_db() {
            if let Ok(tags) = db::get_all_tags(&conn) {
                for (i, (id, tag_name, _)) in tags.iter().enumerate() {
                    if !tag_name.contains('/') && !tag_name.contains(".Trash") {
                        entries.push(DirEntry {
                            qid: Self::get_tag_qid(*id),
                            offset: (i + 3) as u64,
                            typ: 1,
                            name: tag_name.clone(),
                        });
                    }
                }
            }
        }
        entries
    }

    fn list_tag_entries(&self, tag_name: &str) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 1,
            typ: 1,
            name: ".".to_string(),
        });
        entries.push(DirEntry {
            qid: ROOT_QID,
            offset: 2,
            typ: 1,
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
                            typ: 2,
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
                            qid: Self::get_tag_qid(child_id),
                            offset: (entries.len() + 1) as u64,
                            typ: 1,
                            name: child_short_name.to_string(),
                        });
                    }
                }
            }
        }
        entries
    }
}

#[async_trait]
impl Filesystem for NinepServer {
    type FId = NinepFid;

    async fn rversion(&self, msize: u32, _version: &str) -> Result<FCall> {
        Ok(FCall::RVersion {
            msize,
            version: "9P2000.L".to_string(),
        })
    }

    async fn rauth(
        &self,
        _fid: &FId<Self::FId>,
        _uname: &str,
        _aname: &str,
        _n_uname: u32,
    ) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }

    async fn rattach(
        &self,
        fid: &FId<Self::FId>,
        _afid: Option<&FId<Self::FId>>,
        _uname: &str,
        _aname: &str,
        _n_uname: u32,
    ) -> Result<FCall> {
        let path = Arc::new(Mutex::new(PathBuf::from("/")));
        fid.aux = NinepFid { path };
        Ok(FCall::RAttach { qid: ROOT_QID })
    }

    async fn rwalk(
        &self,
        fid: &FId<Self::FId>,
        newfid: &FId<Self::FId>,
        wnames: &[String],
    ) -> Result<FCall> {
        let path = (*fid.aux.path.lock().unwrap()).clone();

        for name in wnames {
            match name.as_str() {
                "." => continue,
                ".." => {
                    if path != PathBuf::from("/") {
                        *newfid.aux.path.lock().unwrap() = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                    }
                }
                _ => {
                    *newfid.aux.path.lock().unwrap() = path.join(name);
                }
            }
        }

        Ok(FCall::RWalk { wqids: vec![ROOT_QID] })
    }

    async fn rclunk(&self, fid: &FId<Self::FId>) -> Result<FCall> {
        *fid.aux.path.lock().unwrap() = PathBuf::new();
        Ok(FCall::RClunk)
    }

    async fn rremove(&self, _fid: &FId<Self::FId>) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }

    async fn rgetattr(&self, fid: &FId<Self::FId>, _req_mask: GetAttrMask) -> Result<FCall> {
        let path = &*fid.aux.path.lock().unwrap();
        let is_dir = path == &PathBuf::from("/") || path.to_string_lossy().contains("/");

        let qid = if is_dir {
            ROOT_QID
        } else {
            QId {
                typ: QIdType::FILE,
                version: 1,
                path: 0,
            }
        };

        let stat = Stat {
            mode: if is_dir { 0o755 | 0o40000 } else { 0o644 | 0o100000 },
            uid: 0,
            gid: 0,
            nlink: 1,
            rdev: 0,
            size: 0,
            blksize: 512,
            blocks: 0,
            atime: rs9p::fcall::Time { sec: 0, nsec: 0 },
            mtime: rs9p::fcall::Time { sec: 0, nsec: 0 },
            ctime: rs9p::fcall::Time { sec: 0, nsec: 0 },
        };

        Ok(FCall::RGetAttr {
            valid: GetAttrMask::all(),
            qid,
            stat,
        })
    }

    async fn rlopen(&self, fid: &FId<Self::FId>, _flags: u32) -> Result<FCall> {
        Ok(FCall::RlOpen {
            qid: ROOT_QID,
            iounit: 65536,
        })
    }

    async fn rlcreate(
        &self,
        _fid: &FId<Self::FId>,
        _name: &str,
        _flags: u32,
        _mode: u32,
        _gid: u32,
    ) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }

    async fn rread(&self, fid: &FId<Self::FId>, offset: u64, count: u32) -> Result<FCall> {
        let path = &*fid.aux.path.lock().unwrap();

        if path == &PathBuf::from("/") {
            return Ok(FCall::RRead { data: Data(vec![]) });
        }

        if let Ok(conn) = db::init_db() {
            if let Ok(file_tags) = db::get_all_file_tags(&conn) {
                let file_name = path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                for (file_path, _, _, _) in file_tags {
                    let fpath = std::path::Path::new(&file_path);
                    if fpath.file_name().map(|n| n.to_string_lossy().to_string()) == Some(file_name.clone()) {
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
    }

    async fn rwrite(&self, _fid: &FId<Self::FId>, _offset: u64, _data: &[u8]) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }

    async fn rreaddir(&self, fid: &FId<Self::FId>, offset: u64, _count: u32) -> Result<FCall> {
        let path = &*fid.aux.path.lock().unwrap();

        let entries = if path == &PathBuf::from("/") {
            self.list_root_entries()
        } else {
            let tag_name = path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            self.list_tag_entries(&tag_name)
        };

        let mut dir_data = DirEntryData::new();
        for entry in entries.iter().skip(offset as usize) {
            dir_data.push(entry.clone());
        }

        Ok(FCall::RReadDir {
            data: dir_data,
        })
    }

    async fn rmkdir(
        &self,
        _parent: &FId<Self::FId>,
        _name: &str,
        _perm: u32,
        _gid: u32,
    ) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }

    async fn rrename(
        &self,
        _fid: &FId<Self::FId>,
        _newparent: &FId<Self::FId>,
        _name: &str,
    ) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }

    async fn rrenameat(
        &self,
        _oldparent: &FId<Self::FId>,
        _oldname: &str,
        _newparent: &FId<Self::FId>,
        _newname: &str,
    ) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }

    async fn runlinkat(
        &self,
        _dir: &FId<Self::FId>,
        _name: &str,
        _flags: u32,
    ) -> Result<FCall> {
        Err(Error::No(ENOENT))
    }
}

pub async fn start_server(port: u16) -> Result<(), String> {
    let server = NinepServer::new();
    let listen_addr = format!("tcp!0.0.0.0!{}", port);

    eprintln!("Starting 9P server on port {}...", port);
    eprintln!("Mount with: mount -t 9p -o trans=tcp,port={},version=9p2000.L 127.0.0.1 /mnt/corten", port);

    rs9p::srv::srv_async(server, &listen_addr)
        .await
        .map_err(|e| format!("9P server error: {}", e))
}

pub async fn run_server() -> Result<(), String> {
    start_server(NINEP_PORT).await
}
