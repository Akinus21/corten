#![cfg(feature = "fuse")]

use crate::db;
use fuse::{
    FileAttr, FileType, Filesystem, ReplyAttr, ReplyData, ReplyDirectory, ReplyEntry,
};
use libc::ENOENT;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

static MOUNT_POINT: once_cell::sync::Lazy<Mutex<Option<String>>> =
    once_cell::sync::Lazy::new(|| Mutex::new(None));

pub fn get_mount_point() -> Option<String> {
    MOUNT_POINT.lock().unwrap().clone()
}

fn set_mount_point(path: String) {
    let mut mp = MOUNT_POINT.lock().unwrap();
    *mp = Some(path);
}

fn clear_mount_point() {
    let mut mp = MOUNT_POINT.lock().unwrap();
    *mp = None;
}

fn system_time_now() -> SystemTime {
    SystemTime::now()
}

fn check_fuse_config() -> Result<(), String> {
    let config_path = Path::new("/etc/fuse.conf");
    if !config_path.exists() {
        return Err("FUSE config not found at /etc/fuse.conf. Please install FUSE and ensure /etc/fuse.conf exists.".to_string());
    }

    let content = std::fs::read_to_string(config_path)
        .map_err(|e| format!("Failed to read /etc/fuse.conf: {}. Ensure FUSE is properly installed.", e))?;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "user_allow_other" {
            return Ok(());
        }
    }

    Err(
        "FUSE config is missing 'user_allow_other' option. Add 'user_allow_other' to /etc/fuse.conf to allow non-root users to access FUSE mounts.".to_string()
    )
}

pub struct CortenFs {
    db: rusqlite::Connection,
}

impl CortenFs {
    pub fn new() -> Self {
        let db = db::init_db().expect("Failed to open database");
        Self { db }
    }
}

impl Default for CortenFs {
    fn default() -> Self {
        Self::new()
    }
}

impl Filesystem for CortenFs {
    fn lookup(&mut self, _req: &fuse::Request, parent: u64, name: &OsStr, reply: ReplyEntry) {
        let name_str = name.to_string_lossy();
        let tags = match db::get_all_tags(&self.db) {
            Ok(t) => t,
            Err(_) => {
                reply.error(ENOENT);
                return;
            }
        };

        if parent == 1 {
            for (id, tag_name, _) in &tags {
                if tag_name == &name_str {
                    let ts = system_time_now();
                    let attr = FileAttr {
                        ino: (*id + 10) as u64,
                        size: 4096,
                        blocks: 1,
                        blksize: 512,
                        atime: ts,
                        mtime: ts,
                        ctime: ts,
                        crtime: ts,
                        kind: FileType::Directory,
                        perm: 0o755,
                        nlink: 2,
                        uid: 0,
                        gid: 0,
                        rdev: 0,
                        flags: 0,
                    };
                    let ttl = Duration::from_secs(3600);
                    reply.entry(&ttl, &attr, 0);
                    return;
                }
            }
        }

        reply.error(ENOENT);
    }

    fn getattr(&mut self, _req: &fuse::Request, ino: u64, reply: ReplyAttr) {
        let ts = system_time_now();
        let ttl = Duration::from_secs(3600);

        if ino == 1 {
            let attr = FileAttr {
                ino: 1,
                size: 4096,
                blocks: 1,
                blksize: 512,
                atime: ts,
                mtime: ts,
                ctime: ts,
                crtime: ts,
                kind: FileType::Directory,
                perm: 0o755,
                nlink: 2,
                uid: 0,
                gid: 0,
                rdev: 0,
                flags: 0,
            };
            reply.attr(&ttl, &attr);
            return;
        }

        let tag_id = (ino - 10) as i64;
        if let Ok(tags) = db::get_all_tags(&self.db) {
            if tags.iter().any(|(id, _, _)| *id == tag_id) {
                let file_count = db::get_all_file_tags(&self.db)
                    .ok()
                    .map(|fts| fts.iter().filter(|(_, tid, _, _)| *tid == tag_id).count())
                    .unwrap_or(0);
                let attr = FileAttr {
                    ino,
                    size: 4096,
                    blocks: 1,
                    blksize: 512,
                    atime: ts,
                    mtime: ts,
                    ctime: ts,
                    crtime: ts,
                    kind: FileType::Directory,
                    perm: 0o755,
                    nlink: (file_count + 2) as u32,
                    uid: 0,
                    gid: 0,
                    rdev: 0,
                    flags: 0,
                };
                reply.attr(&ttl, &attr);
                return;
            }
        }

        reply.error(ENOENT);
    }

    fn readdir(&mut self, _req: &fuse::Request, ino: u64, _fh: u64, offset: i64, mut reply: ReplyDirectory) {
        if ino == 1 {
            let tags = match db::get_all_tags(&self.db) {
                Ok(t) => t,
                Err(_) => {
                    reply.error(ENOENT);
                    return;
                }
            };

            let entries: Vec<(u64, i64, FileType, &str)> = vec![
                (1, 0, FileType::Directory, "."),
                (1, 1, FileType::Directory, ".."),
            ];
            let mut all_entries: Vec<(u64, i64, FileType, &str)> = entries;
            for (i, (id, tag_name, _)) in tags.iter().enumerate() {
                all_entries.push((*id as u64 + 10, (i + 2) as i64, FileType::Directory, tag_name.as_str()));
            }

            for entry in all_entries.iter().skip(offset as usize) {
                reply.add(entry.0, entry.1, entry.2, entry.3);
            }
            reply.ok();
        } else if ino > 10 {
            let tag_id = (ino - 10) as i64;
            let tag_name = match db::get_all_tags(&self.db) {
                Ok(tags) => tags.iter().find(|(id, _, _)| *id == tag_id).map(|(_, n, _)| n.clone()),
                Err(_) => None,
            };

            let Some(tag_name) = tag_name else {
                reply.error(ENOENT);
                return;
            };

            let file_tags = match db::get_all_file_tags(&self.db) {
                Ok(fts) => fts,
                Err(_) => {
                    reply.error(ENOENT);
                    return;
                }
            };

            let entries: Vec<(u64, i64, FileType, String)> = vec![
                (ino, 0, FileType::Directory, ".".to_string()),
                (1, 1, FileType::Directory, "..".to_string()),
            ];

            let mut all_entries: Vec<(u64, i64, FileType, String)> = entries;
            let mut idx = 2i64;
            for (file_path, _, ft_tag_name, _) in &file_tags {
                if *ft_tag_name == tag_name {
                    let file_name = std::path::Path::new(file_path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| file_path.clone());
                    all_entries.push((ino + 1000 + idx as u64, idx, FileType::Symlink, file_name));
                    idx += 1;
                }
            }

            for entry in all_entries.iter().skip(offset as usize) {
                reply.add(entry.0, entry.1, entry.2, entry.3.as_str());
            }
            reply.ok();
        } else {
            reply.error(ENOENT);
        }
    }

    fn readlink(&mut self, _req: &fuse::Request, ino: u64, reply: ReplyData) {
        if ino > 1100 {
            let file_tags = match db::get_all_file_tags(&self.db) {
                Ok(fts) => fts,
                Err(_) => {
                    reply.error(ENOENT);
                    return;
                }
            };

            for (file_path, _, _, _) in &file_tags {
                let base_ino = 1100 + file_path.len() as u64;
                if ino >= base_ino && ino < base_ino + 100 {
                    reply.data(file_path.as_bytes());
                    return;
                }
            }
        }
        reply.error(ENOENT);
    }

    fn open(&mut self, _req: &fuse::Request, ino: u64, _flags: i32, reply: fuse::ReplyOpen) {
        if ino > 10 {
            reply.opened(0, 0);
        } else {
            reply.error(ENOENT);
        }
    }

fn read(&mut self, _req: &fuse::Request, ino: u64, _fh: u64, offset: i64, _size: u32, _lock_owner: i32, _flags: Option<u64>, reply: ReplyData) {
        if ino > 1100 {
            let file_tags = match db::get_all_file_tags(&self.db) {
                Ok(fts) => fts,
                Err(_) => {
                    reply.error(ENOENT);
                    return;
                }
            };

            for (file_path, _, _, _) in &file_tags {
                let base_ino = 1100 + file_path.len() as u64;
                if ino >= base_ino && ino < base_ino + 100 {
                    let content = file_path.as_bytes();
                    if offset as usize >= content.len() {
                        reply.data(&[]);
                    } else {
                        reply.data(&content[offset as usize..]);
                    }
                    return;
                }
            }
        }
        reply.error(ENOENT);
    }
}

pub fn mount_filesystem(mount_path: &str) -> Result<(), String> {
    // Ensure FUSE kernel module is loaded before attempting mount
    {
        let output = Command::new("modprobe")
            .args(["fuse"])
            .output()
            .map_err(|e| format!("Failed to run modprobe: {}. Ensure FUSE kernel module is available.", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            eprintln!("Warning: modprobe fuse returned non-zero: {}", stderr);
        }
    }

    // Validate FUSE configuration before attempting mount
    check_fuse_config()?;

    let mount_path_owned = mount_path.to_string();
    let mount_path_for_thread = mount_path.to_string();

    // Clean up any stale FUSE mount at this location
    if std::path::Path::new(mount_path).exists() {
        // First try normal unmount
        let _ = Command::new("fusermount")
            .args(["-u", mount_path])
            .output();

        std::thread::sleep(std::time::Duration::from_millis(200));

        // If still mounted, try force unmount (-z flag)
        if std::path::Path::new(mount_path).exists() {
            let _ = Command::new("fusermount")
                .args(["-uz", mount_path])
                .output();

            std::thread::sleep(std::time::Duration::from_millis(200));
        }

        // Check for and kill any stale FUSE processes using this mount point
        let _ = Command::new("fusermount")
            .args(["-u", mount_path])
            .output();
    }

    // Create mount point directory if it doesn't exist
    std::fs::create_dir_all(mount_path)
        .map_err(|e| format!("Failed to create mount point: {}", e))?;

    std::thread::spawn(move || {
        // This thread runs forever until unmount
        let options: Vec<&OsStr> = vec![std::ffi::OsStr::new("-o"), std::ffi::OsStr::new("allow_other")];
        if let Err(e) = fuse::mount(CortenFs::new(), &Path::new(&mount_path_for_thread), &options) {
            eprintln!("FUSE mount error: {}", e);
        }
    });

    // Wait for FUSE daemon to initialize
    std::thread::sleep(std::time::Duration::from_millis(1000));

    // Verify the mount actually came up by checking if we can read it
    match std::fs::read_dir(&mount_path_owned) {
        Ok(_) => {
            set_mount_point(mount_path_owned);
            Ok(())
        }
        Err(e) => {
            // Could be timing issue, try one more time after a moment
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = std::fs::read_dir(&mount_path_owned)
                .map_err(|_| format!(
                    "Mount verification failed: {}.\n\n\
                    Hint: If you see 'Transport endpoint' or 'Bad transport' errors, \
                    this may indicate a stale FUSE mount.\n\
                    1. Check if the mount point is already in use: ls /var/home/gabriel/Corten\n\
                    2. If it looks stale, try force unmounting: fusermount -uz /var/home/gabriel/Corten\n\
                    3. Also ensure the FUSE kernel module is loaded: modprobe fuse",
                    e
                ));
            set_mount_point(mount_path_owned);
            Ok(())
        }
    }
}

pub fn unmount_filesystem() -> Result<(), String> {
    let mount_path = get_mount_point().ok_or("No filesystem mounted")?;

    #[cfg(unix)]
    {
        let output = Command::new("fusermount")
            .args(["-u", &mount_path])
            .output()
            .map_err(|e| e.to_string())?;

        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }
    }

    clear_mount_point();
    Ok(())
}
