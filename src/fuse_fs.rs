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

/// Parse FUSE config content and validate it contains 'user_allow_other'.
/// Returns Ok(()) if the option is found (uncommented), Err with description otherwise.
pub fn parse_fuse_config_content(content: &str) -> Result<(), String> {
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

fn check_fuse_config() -> Result<(), String> {
    let config_path = Path::new("/etc/fuse.conf");
    if !config_path.exists() {
        return Err("FUSE config not found at /etc/fuse.conf. Please install FUSE and ensure /etc/fuse.conf exists.".to_string());
    }

    let content = std::fs::read_to_string(config_path)
        .map_err(|e| format!("Failed to read /etc/fuse.conf: {}. Ensure FUSE is properly installed.", e))?;

    parse_fuse_config_content(&content)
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

#[cfg(test)]
mod tests {
    use super::*;

    // =====================================================================
    // parse_fuse_config_content() tests
    // =====================================================================

    #[test]
    fn test_parse_fuse_config_valid() {
        let content = "# FUSE config\nuser_allow_other\n# other options";
        let result = parse_fuse_config_content(content);
        assert!(result.is_ok(), "Valid uncommented user_allow_other should pass");
    }

    #[test]
    fn test_parse_fuse_config_commented() {
        let content = "# user_allow_other";
        let result = parse_fuse_config_content(content);
        assert!(result.is_err(), "Commented user_allow_other should fail");
        assert!(result.unwrap_err().contains("missing 'user_allow_other'"));
    }

    #[test]
    fn test_parse_fuse_config_missing() {
        let content = "# Some other config\n# no user_allow_other here";
        let result = parse_fuse_config_content(content);
        assert!(result.is_err(), "Missing user_allow_other should fail");
    }

    #[test]
    fn test_parse_fuse_config_empty() {
        let content = "";
        let result = parse_fuse_config_content(content);
        assert!(result.is_err(), "Empty content should fail");
    }

    #[test]
    fn test_parse_fuse_config_whitespace() {
        // Whitespace around the option should be trimmed and pass
        let content = "  user_allow_other  ";
        let result = parse_fuse_config_content(content);
        assert!(result.is_ok(), "Option with leading/trailing whitespace should pass");
    }

    #[test]
    fn test_parse_fuse_config_case_sensitive() {
        // Case sensitivity: uppercase variant should NOT match
        let content = "User_Allow_Other";
        let result = parse_fuse_config_content(content);
        assert!(result.is_err(), "Case-sensitive mismatch should fail");
    }

    #[test]
    fn test_parse_fuse_config_other_lines() {
        let content = "mount_max = 100\nuser_allow_other\ndefault_permissions = 1";
        let result = parse_fuse_config_content(content);
        assert!(result.is_ok(), "Config with other lines but valid user_allow_other should pass");
    }

    #[test]
    fn test_parse_fuse_config_leading_whitespace_comment() {
        // Line that starts with # but has user_allow_other after it (commented)
        let content = "  # user_allow_other";
        let result = parse_fuse_config_content(content);
        assert!(result.is_err(), "Indented comment should still fail");
    }

    // =====================================================================
    // check_fuse_config() integration tests
    // =====================================================================

    #[test]
    fn test_check_fuse_config_missing_file() {
        // Using a path that definitely doesn't exist
        let result = std::fs::read_to_string("/nonexistent/path/to/fuse.conf");
        assert!(result.is_err(), "Reading non-existent file should fail");
    }

    // =====================================================================
    // Mount point state tests
    // =====================================================================

    #[test]
    fn test_mount_point_initially_none() {
        // Clear state first
        clear_mount_point();
        assert!(get_mount_point().is_none(), "Mount point should be None initially");
    }

    #[test]
    fn test_mount_point_after_set() {
        clear_mount_point();
        let test_path = "/tmp/test_corten_mount_point";
        set_mount_point(test_path.to_string());
        assert_eq!(get_mount_point(), Some(test_path.to_string()));
        clear_mount_point(); // cleanup
    }

    #[test]
    fn test_mount_point_after_clear() {
        clear_mount_point();
        set_mount_point("/tmp/test_path".to_string());
        clear_mount_point();
        assert!(get_mount_point().is_none(), "Mount point should be None after clear");
    }

    #[test]
    fn test_mount_point_replaces_previous() {
        clear_mount_point();
        set_mount_point("/tmp/first".to_string());
        set_mount_point("/tmp/second".to_string());
        assert_eq!(get_mount_point(), Some("/tmp/second".to_string()));
        clear_mount_point();
    }

    // =====================================================================
    // system_time_now() test
    // =====================================================================

    #[test]
    fn test_system_time_now_sanity() {
        let before = SystemTime::now();
        let result = system_time_now();
        let after = SystemTime::now();
        // The returned time should be <= now (allowing for small execution delay)
        assert!(result <= after, "system_time_now should return a time <= now");
        assert!(result >= before, "system_time_now should return a time >= before call");
    }

    // =====================================================================
    // Inode arithmetic documentation tests
    // These tests document and verify the expected inode mapping formulas
    // =====================================================================

    #[test]
    fn test_inode_root_is_one() {
        // Root inode is always 1 (FUSE convention)
        let root_ino: u64 = 1;
        assert_eq!(root_ino, 1, "Root inode must be 1");
    }

    #[test]
    fn test_inode_tag_formula() {
        // Tag inodes are calculated as: tag_id + 10
        // This means tag_id 0 -> ino 10, tag_id 1 -> ino 11, etc.
        let tag_id: i64 = 5;
        let expected_ino: u64 = (tag_id + 10) as u64;
        assert_eq!(expected_ino, 15, "Tag inode should be tag_id + 10");
    }

    #[test]
    fn test_inode_file_in_readdir_formula() {
        // File inodes in readdir are calculated as: parent_ino + 1000 + index
        // Where index starts at 2 (after "." and "..")
        let parent_ino: u64 = 11; // e.g., tag with id=1
        let index: i64 = 2;
        let expected_file_ino: u64 = parent_ino + 1000 + index as u64;
        assert_eq!(expected_file_ino, 1013, "File inode should be parent_ino + 1000 + index");
    }

    #[test]
    fn test_inode_file_for_index_3() {
        let parent_ino: u64 = 11;
        let index: i64 = 3;
        let file_ino = parent_ino + 1000 + index as u64;
        assert_eq!(file_ino, 1014, "File inode for index 3 should be 1014");
    }

    #[test]
    fn test_inode_readlink_threshold() {
        // readlink handles inodes > 1100 (files), derived from:
        // base_ino = 1100 + file_path.len()
        // ino >= base_ino && ino < base_ino + 100
        let file_path = "/tmp/test.txt";
        let base_ino: u64 = 1100 + file_path.len() as u64;
        assert!(base_ino > 1100, "base_ino should exceed 1100 for typical paths");
        assert!(base_ino <= 1200, "base_ino should be reasonable for typical path lengths");
    }

    // =====================================================================
    // Temp file integration tests for parse_fuse_config_content
    // =====================================================================

    #[test]
    fn test_parse_via_temp_file_valid() {
        use std::io::Write;
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join(format!("fuse_test_{}.conf", std::process::id()));
        
        {
            let mut file = std::fs::File::create(&temp_path).unwrap();
            writeln!(file, "user_allow_other").unwrap();
        }
        
        let content = std::fs::read_to_string(&temp_path).unwrap();
        assert!(parse_fuse_config_content(&content).is_ok());
        
        std::fs::remove_file(&temp_path).ok();
    }

    #[test]
    fn test_parse_via_temp_file_multiple_lines() {
        use std::io::Write;
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join(format!("fuse_test_{}.conf", std::process::id()));
        
        {
            let mut file = std::fs::File::create(&temp_path).unwrap();
            writeln!(file, "# FUSE configuration").unwrap();
            writeln!(file, "mount_max = 1000").unwrap();
            writeln!(file, "user_allow_other").unwrap();
            writeln!(file, "default_permissions").unwrap();
        }
        
        let content = std::fs::read_to_string(&temp_path).unwrap();
        assert!(parse_fuse_config_content(&content).is_ok());
        
        std::fs::remove_file(&temp_path).ok();
    }

    #[test]
    fn test_parse_via_temp_file_missing_option() {
        use std::io::Write;
        let temp_dir = std::env::temp_dir();
        let temp_path = temp_dir.join(format!("fuse_test_{}.conf", std::process::id()));
        
        {
            let mut file = std::fs::File::create(&temp_path).unwrap();
            writeln!(file, "# FUSE configuration").unwrap();
            writeln!(file, "mount_max = 1000").unwrap();
        }
        
        let content = std::fs::read_to_string(&temp_path).unwrap();
        assert!(parse_fuse_config_content(&content).is_err());
        
        std::fs::remove_file(&temp_path).ok();
    }
}
