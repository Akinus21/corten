#![cfg(feature = "ninep")]

use crate::db;
use async_trait::async_trait;
use rs9p::error;
use rs9p::fcall::{FCall, QId, QIdType};
use rs9p::srv::{Filesystem, FId};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

const ROOT_QID: QId = QId {
    typ: QIdType::DIR,
    version: 1,
    path: 1,
};

const NINEP_PORT: u16 = 564;

#[derive(Clone)]
pub struct NinepServer {
    db: Arc<RwLock<rusqlite::Connection>>,
}

#[derive(Default)]
pub struct NinepFid {
    pub path: RwLock<PathBuf>,
}

impl NinepServer {
    pub fn new() -> Self {
        let conn = db::init_db().expect("Failed to open database");
        Self {
            db: Arc::new(RwLock::new(conn)),
        }
    }

    fn get_tag_qid(tag_id: i64) -> QId {
        QId {
            typ: QIdType::DIR,
            version: 1,
            path: 100 + (tag_id as u64),
        }
    }

    async fn list_tag_entries(&self, tag_name: &str) -> Vec<(String, QId, bool)> {
        let mut entries = Vec::new();

        entries.push((
            ".".to_string(),
            ROOT_QID,
            true,
        ));
        entries.push((
            "..".to_string(),
            ROOT_QID,
            true,
        ));

        let db = self.db.read().await;
        if let Ok(file_tags) = db::get_all_file_tags(&db) {
            for (path, _, ft_tag_name) in file_tags {
                if ft_tag_name == tag_name {
                    let file_name = std::path::Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.clone());
                    entries.push((file_name, QId {
                        typ: QIdType::FILE,
                        version: 1,
                        path: 0,
                    }, false));
                }
            }
        }

        if let Ok(all_tags) = db::get_all_tags(&db) {
            let prefix = format!("{}/", tag_name);
            for (child_id, child_name, _) in all_tags {
                if child_name.starts_with(&prefix) {
                    let child_short_name = &child_name[prefix.len()..];
                    entries.push((
                        child_short_name.to_string(),
                        Self::get_tag_qid(child_id),
                        true,
                    ));
                }
            }
        }

        entries
    }

    async fn list_root_entries(&self) -> Vec<(String, QId, bool)> {
        let mut entries = Vec::new();

        entries.push((".".to_string(), ROOT_QID, true));
        entries.push(("..".to_string(), ROOT_QID, true));

        let db = self.db.read().await;
        if let Ok(tags) = db::get_all_tags(&db) {
            for (id, tag_name, _) in tags {
                if !tag_name.contains('/') && !tag_name.contains(".Trash") {
                    entries.push((
                        tag_name.clone(),
                        Self::get_tag_qid(id),
                        true,
                    ));
                }
            }
        }

        entries
    }
}

#[async_trait]
impl Filesystem for NinepServer {
    type FId = NinepFid;

    async fn rversion(&self, msize: u32, _version: &str) -> error::Result<FCall> {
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
    ) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
    }

    async fn rattach(
        &self,
        fid: &FId<Self::FId>,
        _afid: Option<&FId<Self::FId>>,
        _uname: &str,
        _aname: &str,
        _n_uname: u32,
    ) -> error::Result<FCall> {
        *fid.aux.path.write().await = PathBuf::from("/");
        Ok(FCall::RAttach { qid: ROOT_QID })
    }

    async fn rwalk(
        &self,
        fid: &FId<Self::FId>,
        newfid: &FId<Self::FId>,
        wnames: &[String],
    ) -> error::Result<FCall> {
        let mut path = fid.aux.path.read().await.clone();

        for name in wnames {
            match name.as_str() {
                "." => continue,
                ".." => {
                    if path != PathBuf::from("/") {
                        path.pop();
                    }
                }
                _ => {
                    path = path.join(name);
                }
            }
        }

        *newfid.aux.path.write().await = path;

        Ok(FCall::RWalk { wqids: vec![ROOT_QID] })
    }

    async fn rclunk(&self, fid: &FId<Self::FId>) -> error::Result<FCall> {
        *fid.aux.path.write().await = PathBuf::new();
        Ok(FCall::RClunk)
    }

    async fn rremove(&self, _fid: &FId<Self::FId>) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
    }

    async fn rgetattr(&self, fid: &FId<Self::FId>, _req_mask: rs9p::fcall::GetAttrMask) -> error::Result<FCall> {
        let path = fid.aux.path.read().await.clone();
        let is_dir = path == PathBuf::from("/") || path.to_string_lossy().contains("/");

        let qid = if is_dir {
            ROOT_QID
        } else {
            QId {
                typ: QIdType::FILE,
                version: 1,
                path: 0,
            }
        };

        Ok(FCall::RGetAttr {
            result: rs9p::fcall::GetAttrResult {
                qid,
                mode: if is_dir { 0o755 | 0o40000 } else { 0o644 | 0o100000 },
                uid: 0,
                gid: 0,
                nlink: 1,
                length: 0,
                atime: 0,
                mtime: 0,
                ctime: 0,
                btime: 0,
                gen: 0,
                data_version: 0,
            },
        })
    }

    async fn rlopen(&self, fid: &FId<Self::FId>, _flags: u32) -> error::Result<FCall> {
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
    ) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
    }

    async fn rread(&self, fid: &FId<Self::FId>, offset: u64, count: u32) -> error::Result<FCall> {
        let path = fid.aux.path.read().await.clone();

        if path == PathBuf::from("/") {
            return Ok(FCall::RRead { data: vec![] });
        }

        let db = self.db.read().await;
        if let Ok(file_tags) = db::get_all_file_tags(&db) {
            let file_name = path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            for (file_path, _, _) in file_tags {
                let fpath = std::path::Path::new(&file_path);
                if fpath.file_name().map(|n| n.to_string_lossy().to_string()) == Some(file_name.clone()) {
                    match std::fs::read(&file_path) {
                        Ok(content) => {
                            let start = offset as usize;
                            let end = (offset as usize + count as usize).min(content.len());
                            if start >= content.len() {
                                return Ok(FCall::RRead { data: vec![] });
                            }
                            return Ok(FCall::RRead {
                                data: content[start..end].to_vec(),
                            });
                        }
                        Err(_) => return Ok(FCall::RRead { data: vec![] }),
                    }
                }
            }
        }

        Ok(FCall::RRead { data: vec![] })
    }

    async fn rwrite(&self, fid: &FId<Self::FId>, _offset: u64, _data: &[u8]) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
    }

    async fn rreaddir(&self, fid: &FId<Self::FId>, offset: u64, count: u32) -> error::Result<FCall> {
        let path = fid.aux.path.read().await.clone();

        let entries = if path == PathBuf::from("/") {
            self.list_root_entries().await
        } else {
            let tag_name = path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            self.list_tag_entries(&tag_name).await
        };

        let mut data = Vec::new();
        let mut i = offset as usize;

        while i < entries.len() && data.len() < count as usize {
            let (name, qid, is_dir) = &entries[i];

            let stat = rs9p::fcall::DotlStat {
                qid: qid.clone(),
                st_mode: if *is_dir { 0o755 | 0o40000 } else { 0o644 | 0o100000 },
                st_uid: 0,
                st_gid: 0,
                st_nlink: 1,
                st_rdev: 0,
                st_size: 0,
                st_blksize: 512,
                st_blocks: 0,
                st_atime_sec: 0,
                st_atime_nsec: 0,
                st_mtime_sec: 0,
                st_mtime_nsec: 0,
                st_ctime_sec: 0,
                st_ctime_nsec: 0,
                st_btime_sec: 0,
                st_btime_nsec: 0,
                st_gen: 0,
                st_version: 0,
                name: name.clone(),
            };

            let encoded = rs9p::serialize::serialize_stat(&stat);
            if let Ok(encoded) = encoded {
                let len = (encoded.len() as u16).to_le_bytes();
                data.extend_from_slice(&len);
                data.extend_from_slice(&encoded);
            }

            i += 1;
        }

        Ok(FCall::RReadDir {
            data,
            count: data.len() as u32,
        })
    }

    async fn rmkdir(
        &self,
        _parent: &FId<Self::FId>,
        _name: &str,
        _perm: u32,
        _gid: u32,
    ) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
    }

    async fn rrename(
        &self,
        _fid: &FId<Self::FId>,
        _newparent: &FId<Self::FId>,
        _name: &str,
    ) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
    }

    async fn rrenameat(
        &self,
        _oldparent: &FId<Self::FId>,
        _oldname: &str,
        _newparent: &FId<Self::FId>,
        _newname: &str,
    ) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
    }

    async fn runlinkat(
        &self,
        _dir: &FId<Self::FId>,
        _name: &str,
        _flags: u32,
    ) -> error::Result<FCall> {
        Err(error::Error::NotSupported)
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
