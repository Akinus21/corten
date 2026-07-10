#![cfg(feature = "ninep")]

use crate::db;
use async_trait::async_trait;
use rs9p::protocol::{
    DotL, FCall, QId, QIdType, Stat,
};
use rs9p::srv::{FId, Filesystem};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

const ROOT_QID: QId = QId {
    typ: QIdType::Directory,
    version: 1,
    path: 1,
};

const NINEP_PORT: u16 = 564;

#[derive(Clone)]
pub struct NinepServer {
    db: Arc<rusqlite::Connection>,
}

#[derive(Default)]
pub struct NinepFid {
    pub path: RwLock<PathBuf>,
    pub file: Mutex<Option<tokio::fs::File>>,
}

impl NinepServer {
    pub fn new() -> Self {
        let conn = db::init_db().expect("Failed to open database");
        Self {
            db: Arc::new(conn),
        }
    }

    fn get_tag_qid(tag_id: i64) -> QId {
        QId {
            typ: QIdType::Directory,
            version: 1,
            path: 100 + (tag_id as u64),
        }
    }

    fn get_file_qid(tag_id: i64, file_index: u64) -> QId {
        QId {
            typ: QIdType::File,
            version: 1,
            path: 10000 + ((tag_id as u64) * 1000) + file_index,
        }
    }

    fn get_tag_dir_qid(tag_id: i64) -> QId {
        QId {
            typ: QIdType::Directory,
            version: 1,
            path: 100 + (tag_id as u64),
        }
    }

    async fn list_tag_entries(&self, tag_name: &str) -> Vec<(String, QId, bool)> {
        let mut entries = Vec::new();

        entries.push((
            ".".to_string(),
            self.get_tag_dir_qid(0),
            true,
        ));
        entries.push((
            "..".to_string(),
            ROOT_QID,
            true,
        ));

        if let Ok(file_tags) = db::get_all_file_tags(&self.db) {
            for (path, _, ft_tag_name) in file_tags {
                if ft_tag_name == tag_name {
                    let file_name = PathBuf::from(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.clone());
                    entries.push((file_name, QId::default(), false));
                }
            }
        }

        if let Ok(all_tags) = db::get_all_tags(&self.db) {
            let prefix = format!("{}/", tag_name);
            for (child_id, child_name, _) in all_tags {
                if child_name.starts_with(&prefix) {
                    let child_short_name = &child_name[prefix.len()..];
                    entries.push((
                        child_short_name.to_string(),
                        self.get_tag_qid(child_id),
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

        if let Ok(tags) = db::get_all_tags(&self.db) {
            for (id, tag_name, _) in tags {
                if !tag_name.contains('/') && !tag_name.contains(".Trash") {
                    entries.push((
                        tag_name.clone(),
                        self.get_tag_qid(id),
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

    async fn rversion(&self, _msize: u32, _version: &str) -> rs9p::Result<FCall> {
        Ok(FCall::RVersion {
            msize: 65536,
            version: "9P2000.L".to_string(),
        })
    }

    async fn rauth(&self, _fid: &FId<Self::FId>, _uname: &str, _aname: &str) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn rattach(&self, fid: &FId<Self::FId>, _afid: Option<&FId<Self::FId>>, _uname: &str, _aname: &str) -> rs9p::Result<FCall> {
        *fid.aux.path.write().await = PathBuf::from("/");
        Ok(FCall::RAttach {
            qid: ROOT_QID,
        })
    }

    async fn rwalk(&self, fid: &FId<Self::FId>, newfid: &FId<Self::FId>, wnames: &[String]) -> rs9p::Result<FCall> {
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

        Ok(FCall::RWalk {
            wqids: vec![ROOT_QID],
        })
    }

    async fn rclunk(&self, fid: &FId<Self::FId>) -> rs9p::Result<FCall> {
        *fid.aux.path.write().await = PathBuf::new();
        let mut file = fid.aux.file.lock().await;
        *file = None;
        Ok(FCall::RClunk)
    }

    async fn rremove(&self, _fid: &FId<Self::FId>) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn rstat(&self, fid: &FId<Self::FId>) -> rs9p::Result<FCall> {
        let path = fid.aux.path.read().await.clone();

        let stat = if path == PathBuf::from("/") {
            Stat {
                qid: ROOT_QID,
                mode: 0o755 | 0o40000,
                uid: "root".to_string(),
                gid: "root".to_string(),
                n_uid: 0,
                n_gid: 0,
                length: 4096,
                atime: 0,
                mtime: 0,
                name: "/".to_string(),
            }
        } else {
            let name = path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            Stat {
                qid: ROOT_QID,
                mode: 0o755 | 0o40000,
                uid: "root".to_string(),
                gid: "root".to_string(),
                n_uid: 0,
                n_gid: 0,
                length: 4096,
                atime: 0,
                mtime: 0,
                name,
            }
        };

        Ok(FCall::RStat { stat })
    }

    async fn rwstat(&self, _fid: &FId<Self::FId>, _stat: &Stat) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn rlopen(&self, fid: &FId<Self::FId>, _flags: u32) -> rs9p::Result<FCall> {
        let path = fid.aux.path.read().await.clone();

        if path == PathBuf::from("/") {
            return Ok(FCall::RlOpen {
                qid: ROOT_QID,
                iounit: 65536,
            });
        }

        Ok(FCall::RlOpen {
            qid: ROOT_QID,
            iounit: 65536,
        })
    }

    async fn rlcreate(&self, _fid: &FId<Self::FId>, _name: &str, _perm: u32, _mode: u32) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn rread(&self, fid: &FId<Self::FId>, offset: u64, count: u32) -> rs9p::Result<FCall> {
        let path = fid.aux.path.read().await.clone();

        if path == PathBuf::from("/") {
            return Ok(FCall::RRead { data: vec![] });
        }

        if let Ok(file_tags) = db::get_all_file_tags(&self.db) {
            for (file_path, _, _) in file_tags {
                let file_name = PathBuf::from(&file_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if path.file_name().map(|n| n.to_string_lossy().to_string()) == Some(file_name) {
                    match tokio::fs::read(&file_path).await {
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

    async fn rwrite(&self, fid: &FId<Self::FId>, _offset: u64, _data: &[u8]) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn rreaddir(&self, fid: &FId<Self::FId>, offset: u64, count: u32) -> rs9p::Result<FCall> {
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
            let qid_copy = qid.clone();

            let stat = Stat {
                qid: qid_copy,
                mode: if *is_dir { 0o755 | 0o40000 } else { 0o644 | 0o100000 },
                uid: "root".to_string(),
                gid: "root".to_string(),
                n_uid: 0,
                n_gid: 0,
                length: 0,
                atime: 0,
                mtime: 0,
                name: name.clone(),
            };

            if let Ok encoded_stat) = DotL.encode_stat(&stat, 0) {
                data.extend_from_slice(&encoded_stat);
            }

            i += 1;
        }

        Ok(FCall::RReadDir {
            data,
            count: data.len() as u32,
        })
    }

    async fn rmkdir(&self, _parent: &FId<Self::FId>, _name: &str, _perm: u32) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn rrename(&self, _fid: &FId<Self::FId>, _newparent: &FId<Self::FId>, _name: &str) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn rrenameat(&self, _oldparent: &FId<Self::FId>, _oldname: &str, _newparent: &FId<Self::FId>, _newname: &str) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
    }

    async fn runlink(&self, _dir: &FId<Self::FId>, _name: &str) -> rs9p::Result<FCall> {
        Err(rs9p::protocol::Error::NotSupported)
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
