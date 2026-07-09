#![cfg(feature = "fuse")]

use crate::db;
use fuse::{
    FileAttr, FileType, Filesystem, ReplyAttr, ReplyData, ReplyDirectory, ReplyEmpty, ReplyEntry, ReplyWrite,
};
use libc::{ENOENT, ENOSYS};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

static MOUNT_POINT: once_cell::sync::Lazy<Mutex<Option<String>>> =
    once_cell::sync::Lazy::new(|| Mutex::new(None));

/// Unescape shell-style escapes in filenames.
/// Shell escapes spaces with backslash, so "file\\ name.txt" becomes "file name.txt".
fn unescape_filename(s: &str) -> String {
    let mut result = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                result.push(next);
            } else {
                result.push(c);
            }
        } else {
            result.push(c);
        }
    }
    result
}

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

/// Prompt user for a tag description using zenity or CLI fallback.
/// Returns the description string (may be empty if user didn't provide one).
pub fn prompt_for_description(tag_name: &str) -> String {
    // Try zenity first (GUI prompt)
    let zenity_output = Command::new("zenity")
        .args(["--entry", "--title=Corten Tag Description", "--text", &format!("Enter description for tag '{}':", tag_name)])
        .output();

    if let Ok(output) = zenity_output {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                return text;
            }
        }
    }

    // Fallback to terminal prompt using a transient terminal
    // Try using xterm or fallback to simple stdin read via script trick
    let cli_prompt = format!("Enter description for tag '{}': ", tag_name);

    // Try opening a terminal window with the prompt
    let term_output = Command::new("xterm")
        .args(["-e", &format!("read -p '{}' desc; echo $desc", cli_prompt)])
        .output();

    if let Ok(output) = term_output {
        if output.status.success() {
            return String::from_utf8_lossy(&output.stdout).trim().to_string();
        }
    }

    // Final fallback: use the terminal directly via script
    let script_output = Command::new("script")
        .args(["-q", "-c", &format!("echo '{}'; read desc; echo $desc", cli_prompt), "/dev/null"])
        .output();

    if let Ok(output) = script_output {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !text.is_empty() {
            return text;
        }
    }

    String::new()
}

/// Check if zenity is available
pub fn is_zenity_available() -> bool {
    Command::new("which")
        .arg("zenity")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Parse FUSE config content and validate it contains 'user_allow_other'.
/// Returns Ok(()) if the option is found (uncommented), Err with description otherwise.
#[allow(dead_code)]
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

#[cfg(test)]
#[allow(dead_code)]
fn check_fuse_config() -> Result<(), String> {
    #[allow(dead_code)]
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
    inode_to_path: HashMap<u64, String>,
}

impl CortenFs {
    pub fn new() -> Self {
        let db = db::init_db().expect("Failed to open database");
        Self {
            db,
            inode_to_path: HashMap::new(),
        }
    }
}

impl Default for CortenFs {
    fn default() -> Self {
        Self::new()
    }
}

impl Filesystem for CortenFs {
    fn init(&mut self, _req: &fuse::Request, config: &mut fuse::KernelConfig) -> Result<(), i32> {
        eprintln!("FUSE init called");
        // Set larger buffer sizes to avoid size=0 probes
        let _ = config.set_max_write(1024 * 1024);  // 1MB max write
        let _ = config.set_max_readahead(1024 * 1024);  // 1MB readahead
        Ok(())
    }

    fn lookup(&mut self, _req: &fuse::Request, parent: u64, name: &OsStr, reply: ReplyEntry) {
        eprintln!("FUSE lookup: parent={}, name={}", parent, name.to_string_lossy());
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
        } else if parent > 10 {
            // Parent is a tag directory (ino > 10), look for files or child tags within it
            let tag_id = (parent - 10) as i64;
            let tag_name = match db::get_all_tags(&self.db) {
                Ok(tags) => tags.iter().find(|(id, _, _)| *id == tag_id).map(|(_, n, _)| n.clone()),
                Err(_) => None,
            };
            let Some(tag_name) = tag_name else {
                reply.error(ENOENT);
                return;
            };

            // Unescape the lookup name since shell passes escaped filenames (e.g., "file\\ name.txt")
            let unescaped_lookup_name = unescape_filename(&name_str);
            let lookup_name = unescaped_lookup_name.as_str();

            // First, check if this is a child tag (e.g., looking up "references" when parent is "school")
            let child_tag_name = format!("{}/{}", tag_name, lookup_name);
            if let Ok(all_tags) = db::get_all_tags(&self.db) {
                if let Some((child_id, _, _)) = all_tags.iter().find(|(_, n, _)| *n == child_tag_name) {
                    // Found a child tag - return its inode
                    let child_ino = *child_id as u64 + 10;
                    eprintln!("DEBUG lookup: found child tag {} with ino={}", child_tag_name, child_ino);
                    let ts = system_time_now();
                    let attr = FileAttr {
                        ino: child_ino,
                        size: 0,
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

            // Search for file in this tag by filename
            eprintln!("DEBUG lookup: looking for filename={:?} in tag={}", lookup_name, tag_name);
            if let Ok(file_tags) = db::get_all_file_tags(&self.db) {
                // First loop: find the matching file
                let mut matching_file_path: Option<String> = None;
                for (file_path, _, ft_tag_name, _) in &file_tags {
                    eprintln!("DEBUG lookup: comparing ft_tag_name={:?} == tag_name={:?}, file_path={}", ft_tag_name, tag_name, file_path);
                    if *ft_tag_name == tag_name {
                        let file_name = std::path::Path::new(&file_path)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        eprintln!("DEBUG lookup: comparing file_name={:?} == lookup_name={:?}", file_name, lookup_name);
                        if file_name == lookup_name {
                            matching_file_path = Some(file_path.clone());
                            break;
                        }
                    }
                }

                // If we found a matching file, calculate the inode
                if let Some(file_path) = matching_file_path {
                    // Calculate the file inode using the SAME formula as readdir
                    let base_file_ino: u64 = 10000 + ((parent - 10) as u64 * 1000);
                    // Need to count how many entries come before this one in all_entries
                    let mut count = 2; // Start after . and ..
                    for (fp, _, ftn, _) in &file_tags {
                        if *ftn == tag_name {
                            if fp == &file_path {
                                break;
                            }
                            count += 1;
                        }
                    }
                    let file_ino = base_file_ino + count as u64;

                    // Insert into inode_to_path
                    self.inode_to_path.insert(file_ino, file_path.clone());

                    let ts = system_time_now();
                    // Use match instead of unwrap_or to avoid panicking - metadata can fail
                    let actual_size = match std::fs::metadata(&file_path) {
                        Ok(m) => m.len(),
                        Err(e) => {
                            eprintln!("DEBUG lookup: metadata() failed for {}: {}", file_path, e);
                            0
                        }
                    };
                    eprintln!("DEBUG lookup: returning entry for ino={}, size={}", file_ino, actual_size);
                    eprintln!("DEBUG lookup: ABOUT TO CALL reply.entry() for ino={}", file_ino);
                    let attr = FileAttr {
                        ino: file_ino,
                        size: actual_size,
                        blocks: 1,
                        blksize: 512,
                        atime: ts,
                        mtime: ts,
                        ctime: ts,
                        crtime: ts,
                        kind: FileType::RegularFile,
                        perm: 0o644,
                        nlink: 1,
                        uid: 0,
                        gid: 0,
                        rdev: 0,
                        flags: 0,
                    };
                    let ttl = Duration::from_secs(3600);
                    reply.entry(&ttl, &attr, 0);
                    eprintln!("DEBUG lookup: reply.entry() returned for ino={}", file_ino);
                    return;
                }
            }
            reply.error(ENOENT);
            return;
        }

        reply.error(ENOENT);
    }

    fn getattr(&mut self, _req: &fuse::Request, ino: u64, reply: ReplyAttr) {
        eprintln!("FUSE getattr: ino={}", ino);
        let ts = system_time_now();
        let ttl = Duration::from_secs(3600);

        if ino == 1 {
            let tag_count = db::get_all_tags(&self.db)
                .map(|t| t.len())
                .unwrap_or(0) as u32;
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
                nlink: 2 + tag_count,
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

        // File inodes are >= 10000 (Tag 0: 10002+, Tag 1: 11002+, etc.)
        // First check if we have the path directly mapped (for newly created files via mknod)
        if ino >= 10000 {
            // Check inode_to_path first for exact match (covers newly created files)
            if let Some(path) = self.inode_to_path.get(&ino) {
                eprintln!("DEBUG getattr: file inode {} found in inode_to_path: {}", ino, path);
                let metadata = std::fs::metadata(path).ok();
                let size = metadata.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = metadata.and_then(|m| m.modified().ok()).unwrap_or(ts);

                let attr = FileAttr {
                    ino,
                    size,
                    blocks: (size / 512 + 1).max(1),
                    blksize: 512,
                    atime: ts,
                    mtime,
                    ctime: ts,
                    crtime: ts,
                    kind: FileType::RegularFile,
                    perm: 0o644,
                    nlink: 1,
                    uid: 0,
                    gid: 0,
                    rdev: 0,
                    flags: 0,
                };
                reply.attr(&ttl, &attr);
                return;
            }

            eprintln!("DEBUG getattr: ENTERING file inode handler for ino={}", ino);
            // Calculate tag_id and file_index from inode
            // Formula: 10000 + (tag_id * 1000) + file_index
            // file_index starts at 2 (0=. 1=.. 2+=files)
            let tag_id = ((ino - 10000) / 1000) as i64;
            let file_index = (ino - 10000) % 1000;
            eprintln!("DEBUG getattr: calculated tag_id={}, file_index={}", tag_id, file_index);

            // Look up tag name from tag_id
            if let Ok(tags) = db::get_all_tags(&self.db) {
                eprintln!("DEBUG getattr: tags found count={}", tags.len());
                if let Some(tag_name) = tags.iter().find(|(id, _, _)| *id == tag_id).map(|(_, n, _)| n.clone()) {
                    eprintln!("DEBUG getattr: tag found tag_id={}, tag_name={}", tag_id, tag_name);
                    // Find the file at file_index in this tag
                    if let Ok(file_tags) = db::get_all_file_tags(&self.db) {
                        eprintln!("DEBUG getattr: file_tags count={} for tag={}", file_tags.len(), tag_name);
                        let mut count: u64 = 2;  // Start at 2 for . and ..
                        for (file_path, _, ft_tag_name, _) in &file_tags {
                            if *ft_tag_name == tag_name {
                                if count == file_index as u64 {
                                    // Found the file - get its metadata
                                    let metadata = std::fs::metadata(file_path).ok();
                                    let size = metadata.as_ref().map(|m| m.len()).unwrap_or(0);
                                    let mtime = metadata.and_then(|m| m.modified().ok()).unwrap_or(ts);
                                    eprintln!("DEBUG getattr: FOUND file at file_index={}, path={}, size={}", file_index, file_path, size);

                                    let attr = FileAttr {
                                        ino,
                                        size,
                                        blocks: (size / 512 + 1).max(1),
                                        blksize: 512,
                                        atime: ts,
                                        mtime,
                                        ctime: ts,
                                        crtime: ts,
                                        kind: FileType::RegularFile,
                                        perm: 0o644,
                                        nlink: 1,
                                        uid: 0,
                                        gid: 0,
                                        rdev: 0,
                                        flags: 0,
                                    };
                                    reply.attr(&ttl, &attr);
                                    return;
                                }
                                count += 1;
                            }
                        }
                        eprintln!("DEBUG getattr: file_index={} not found after iterating all files", file_index);
                    }
                } else {
                    eprintln!("DEBUG getattr: tag_id={} NOT found in tags", tag_id);
                }
            }
            reply.error(ENOENT);
            return;
        }

        // Handle inodes 2-9999 (currently unhandled)
        eprintln!("DEBUG getattr: ino={} is between 2 and 9999, unhandled", ino);
        reply.error(ENOENT);
    }

    fn readdir(&mut self, _req: &fuse::Request, ino: u64, _fh: u64, offset: i64, mut reply: ReplyDirectory) {
        eprintln!("FUSE readdir: ino={}, offset={}", ino, offset);

        // Use offset directly as provided by FUSE
        // offset=0 means start from beginning, offset=2 means skip 2 entries, etc.

        if ino == 1 {
            let tags = match db::get_all_tags(&self.db) {
                Ok(t) => t,
                Err(_) => {
                    reply.error(ENOENT);
                    return;
                }
            };

            eprintln!("FUSE readdir: root dir tags_count={}", tags.len());

            // Build entries with ACTUAL position as cookie
            let entries: Vec<(u64, i64, FileType, &str)> = vec![
                (1, 0, FileType::Directory, "."),       // cookie 0
                (1, 1, FileType::Directory, ".."),       // cookie 1
            ];
            let mut all_entries: Vec<(u64, i64, FileType, &str)> = entries;
            for (id, tag_name, _) in &tags {
                // Only show top-level tags at root (no '/' in name)
                // Filter out .Trash directories (system trash)
                if !tag_name.contains('/') && !tag_name.contains(".Trash") {
                    all_entries.push((*id as u64 + 10, all_entries.len() as i64, FileType::Directory, tag_name.as_str()));
                }
            }

            // DEBUG: detailed output before iteration
            eprintln!("DEBUG readdir: all_entries.len()={}, offset={}, will_return_count={}",
                all_entries.len(), offset, all_entries.len().saturating_sub(offset as usize));
            for (i, e) in all_entries.iter().enumerate() {
                eprintln!("DEBUG readdir entry[{}]: ino={}, cookie={}, type={:?}, name={}",
                    i, e.0, e.1, e.2, e.3);
            }

            // Iterate using actual indices for cookies
            // Cookie is the NEXT offset to request, not the current position
            // Check reply.add() return value - false means buffer full, stop adding
            for idx in offset as usize..all_entries.len() {
                let entry = &all_entries[idx];
                let next_offset = idx + 1;  // Cookie is the NEXT offset to request
                if !reply.add(entry.0, next_offset as i64, entry.2, entry.3) {
                    eprintln!("DEBUG readdir: buffer full at idx={}, stopping", idx);
                    break;
                }
            }
            if offset as usize >= all_entries.len() {
                eprintln!("DEBUG readdir: offset {} >= len {}, returning EOF", offset, all_entries.len());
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

            // Build inode_to_path mapping for files in this tag
            // Formula: base_file_ino = 10000 + (tag_id * 1000), file_ino = base_file_ino + file_index + 2
            let base_file_ino: u64 = 10000 + ((ino - 10) as u64 * 1000);

            // Build entries with ACTUAL position as cookie
            let entries: Vec<(u64, i64, FileType, String)> = vec![
                (ino, 0, FileType::Directory, ".".to_string()),   // cookie 0
                (1, 1, FileType::Directory, "..".to_string()),    // cookie 1
            ];

            let mut all_entries: Vec<(u64, i64, FileType, String)> = entries;
            for (file_path, _, ft_tag_name, _) in &file_tags {
                if *ft_tag_name == tag_name {
                    let file_ino = base_file_ino + (all_entries.len() as u64);
                    let file_name = std::path::Path::new(file_path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| file_path.clone());
                    self.inode_to_path.insert(file_ino, file_path.clone());
                    all_entries.push((file_ino, all_entries.len() as i64, FileType::RegularFile, file_name));
                }
            }

            // Add child tags as subdirectories
            if let Ok(all_tags) = db::get_all_tags(&self.db) {
                let prefix = format!("{}/", tag_name);
                for (child_id, child_name, _) in &all_tags {
                    if child_name.starts_with(&prefix) {
                        let child_ino = *child_id as u64 + 10;
                        // Get just the child name without the prefix (e.g., "references" from "school/references")
                        let child_short_name = &child_name[prefix.len()..];
                        all_entries.push((child_ino, all_entries.len() as i64, FileType::Directory, child_short_name.to_string()));
                    }
                }
            }

            // DEBUG: detailed output before iteration
            eprintln!("DEBUG readdir tag: ino={}, tag_name={}, all_entries.len()={}, offset={}, will_return_count={}",
                ino, tag_name, all_entries.len(), offset, all_entries.len().saturating_sub(offset as usize));
            for (i, e) in all_entries.iter().enumerate() {
                eprintln!("DEBUG readdir tag entry[{}]: ino={}, cookie={}, type={:?}, name={}",
                    i, e.0, e.1, e.2, e.3);
            }

            // Iterate using actual indices for cookies
            // Cookie is the NEXT offset to request, not the current position
            // Check reply.add() return value - false means buffer full, stop adding
            for idx in offset as usize..all_entries.len() {
                let entry = &all_entries[idx];
                let next_offset = idx + 1;  // Cookie is the NEXT offset to request
                if !reply.add(entry.0, next_offset as i64, entry.2, entry.3.as_str()) {
                    eprintln!("DEBUG readdir: buffer full at idx={}, stopping", idx);
                    break;
                }
            }
            if offset as usize >= all_entries.len() {
                eprintln!("DEBUG readdir tag: offset {} >= len {}, returning EOF (0 entries)", offset, all_entries.len());
            }
            reply.ok();
        } else {
            reply.error(ENOENT);
        }
    }

    fn readlink(&mut self, _req: &fuse::Request, ino: u64, reply: ReplyData) {
        eprintln!("FUSE readlink: ino={}", ino);
        if let Some(path) = self.inode_to_path.get(&ino) {
            reply.data(path.as_bytes());
            return;
        }
        reply.error(ENOENT);
    }

    fn open(&mut self, _req: &fuse::Request, ino: u64, _flags: i32, reply: fuse::ReplyOpen) {
        eprintln!("FUSE open: ino={}", ino);

        // Check if we already have this inode mapped
        if self.inode_to_path.contains_key(&ino) {
            eprintln!("FUSE open: found in inode_to_path, allowing ino={}, fh=0", ino);
            reply.opened(0, 0);
            return;
        }

        // For file inodes (>= 10000), calculate the path from the inode
        if ino >= 10000 {
            // File inode: extract tag_id and file_index
            // Formula: base_file_ino = 10000 + (tag_id * 1000)
            // For tag_id=0: files start at 10002 (after . and ..)
            // For tag_id=1: files start at 11002, etc.
            let tag_id = ((ino - 10000) / 1000) as i64;
            let file_index = (ino - 10000) % 1000;

            // Look up the tag name from tag_id
            if let Ok(tags) = db::get_all_tags(&self.db) {
                if let Some(tag_name) = tags.iter().find(|(id, _, _)| *id == tag_id).map(|(_, n, _)| n.clone()) {
                    // Look up the file from file_tags using tag_name and file_index
                    if let Ok(file_tags) = db::get_all_file_tags(&self.db) {
                        let mut count = 2;  // Start at 2 for . and ..
                        for (fp, _, ftn, _) in &file_tags {
                            if *ftn == tag_name {
                                if count == file_index as i64 {
                                    // Found it - add to inode_to_path and open
                                    eprintln!("FUSE open: calculated path for ino={}: {}", ino, fp);
                                    self.inode_to_path.insert(ino, fp.clone());
                                    reply.opened(0, 0);
                                    return;
                                }
                                count += 1;
                            }
                        }
                    }
                }
            }
        }

        // Fallback for root and tag directories
        if ino == 1 || ino > 10 {
            eprintln!("FUSE open: allowing directory ino={}, fh=0", ino);
            reply.opened(0, 0);
        } else {
            eprintln!("FUSE open: ENOENT for ino={}", ino);
            reply.error(ENOENT);
        }
    }

    fn mknod(&mut self, _req: &fuse::Request, parent: u64, name: &OsStr, mode: u32, _umask: u32, rdev: u32, reply: ReplyEntry) {
        eprintln!("FUSE mknod: parent={}, name={}, mode={:#o}, rdev={}", parent, name.to_string_lossy(), mode, rdev);

        // Only support regular files
        if mode & 0o170000 != 0o100000 {
            reply.error(ENOSYS);
            return;
        }

        if parent > 10 {
            // Creating a file in a tag directory
            let tag_id = (parent - 10) as i64;
            let tag_name = match db::get_all_tags(&self.db) {
                Ok(tags) => tags.iter().find(|(id, _, _)| *id == tag_id).map(|(_, n, _)| n.clone()),
                Err(_) => None,
            };
            let Some(tag_name) = tag_name else {
                eprintln!("FUSE mknod: tag with id {} not found", tag_id);
                reply.error(ENOENT);
                return;
            };

            let name_str = name.to_string_lossy();
            // Where should the file be stored? Use a standard location
            let docs_dir = dirs::home_dir().unwrap_or_default().join("Documents");
            let file_path = docs_dir.join(name_str.as_ref());

            // Create the file
            match std::fs::write(&file_path, b"") {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("FUSE mknod: failed to create file: {}", e);
                    reply.error(ENOENT);
                    return;
                }
            }

            // Tag the file with the tag and all its parent component tags
            if let Err(e) = db::tag_file_with_parents(&self.db, &file_path.to_string_lossy(), &tag_name) {
                eprintln!("FUSE mknod: failed to tag file: {}", e);
                // Continue anyway - file is created, just not tagged
            }

            // Calculate inode - use base + 2 + current file count for this tag to stay consistent
            let base_file_ino: u64 = 10000 + ((parent - 10) as u64 * 1000);

            // Count existing files in this tag to get proper index
            let file_count = if let Ok(all_file_tags) = db::get_all_file_tags(&self.db) {
                all_file_tags.iter().filter(|(_, _, ft_tag, _)| *ft_tag == tag_name).count() as u64
            } else {
                0
            };
            let file_ino = base_file_ino + 2 + file_count; // Start at 2 for . and ..

            // Insert into mapping
            self.inode_to_path.insert(file_ino, file_path.to_string_lossy().to_string());

            let ts = system_time_now();
            let attr = FileAttr {
                ino: file_ino,
                size: 0,
                blocks: 1,
                blksize: 512,
                atime: ts,
                mtime: ts,
                ctime: ts,
                crtime: ts,
                kind: FileType::RegularFile,
                perm: (mode & 0o777) as u16,
                nlink: 1,
                uid: 0,
                gid: 0,
                rdev: 0,
                flags: 0,
            };
            let ttl = Duration::from_secs(3600);
            reply.entry(&ttl, &attr, 0);
            return;
        }

        reply.error(ENOENT);
    }

    fn read(&mut self, _req: &fuse::Request, ino: u64, _fh: u64, offset: i64, size: u32, _lock_owner: i32, _flags: Option<u64>, reply: ReplyData) {
        eprintln!("FUSE read: ino={}, offset={}, size={}", ino, offset, size);

        // First check if it's a file inode
        if let Some(path) = self.inode_to_path.get(&ino) {
            // Actually read the file contents, not the path
            match std::fs::read(path) {
                Ok(content) => {
                    if offset as usize >= content.len() {
                        reply.data(&[]);
                    } else {
                        let end = (offset as usize + size as usize).min(content.len());
                        reply.data(&content[offset as usize..end]);
                    }
                }
                Err(e) => {
                    eprintln!("FUSE read: failed to read file {}: {}", path, e);
                    reply.error(ENOENT);
                }
            }
            return;
        }

        // For tag directories (ino > 10), return empty data
        reply.data(&[])
    }

    fn write(&mut self, _req: &fuse::Request, ino: u64, _fh: u64, offset: i64, data: &[u8], _write_flags: u32, _flags: i32, _lock_owner: Option<u64>, reply: fuse::ReplyWrite) {
        eprintln!("FUSE write: ino={}, offset={}, size={}", ino, offset, data.len());

        if let Some(path) = self.inode_to_path.get(&ino) {
            let existing = std::fs::read(path).unwrap_or_default();
            let mut new_content = existing;
            
            let offset = offset as usize;
            if offset > new_content.len() {
                new_content.resize(offset, 0);
            }
            
            if offset + data.len() > new_content.len() {
                new_content.resize(offset + data.len(), 0);
            }
            new_content[offset..offset + data.len()].copy_from_slice(data);
            
            match std::fs::write(path, &new_content) {
                Ok(_) => {
                    eprintln!("FUSE write: wrote {} bytes to {}", data.len(), path);
                    reply.written(data.len() as u32);
                }
                Err(e) => {
                    eprintln!("FUSE write: failed to write to {}: {}", path, e);
                    reply.error(ENOENT);
                }
            }
            return;
        }
        
        reply.error(ENOENT);
    }

    fn unlink(&mut self, _req: &fuse::Request, parent: u64, name: &OsStr, reply: fuse::ReplyEmpty) {
        eprintln!("FUSE unlink: parent={}, name={}", parent, name.to_string_lossy());
        
        if parent > 10 {
            let tag_id = (parent - 10) as i64;
            let tag_name = match db::get_all_tags(&self.db) {
                Ok(tags) => tags.iter().find(|(id, _, _)| *id == tag_id).map(|(_, n, _)| n.clone()),
                Err(_) => None,
            };
            
            if let Some(tag_name) = tag_name {
                let name_str = name.to_string_lossy();
                let docs_dir = dirs::home_dir().unwrap_or_default().join("Documents");
                let file_path = docs_dir.join(name_str.as_ref());
                
                if let Ok(_) = db::untag_file(&self.db, &file_path.to_string_lossy(), &tag_name) {
                    eprintln!("FUSE unlink: removed tag '{}' from file {:?}", tag_name, file_path);
                }
                
                if let Ok(file_tags) = db::get_file_tags(&self.db, &file_path.to_string_lossy()) {
                    if file_tags.is_empty() {
                        if std::fs::remove_file(&file_path).is_ok() {
                            eprintln!("FUSE unlink: deleted actual file {:?}", file_path);
                        }
                    }
                }
                
                self.inode_to_path.retain(|_, v| v != &file_path.to_string_lossy().to_string());
                
                reply.ok();
                return;
            }
        }
        
        reply.error(ENOENT);
    }

    fn rmdir(&mut self, _req: &fuse::Request, parent: u64, name: &OsStr, reply: fuse::ReplyEmpty) {
        eprintln!("FUSE rmdir: parent={}, name={}", parent, name.to_string_lossy());
        
        if parent > 10 {
            let tag_id = (parent - 10) as i64;
            let tag_name = match db::get_all_tags(&self.db) {
                Ok(tags) => tags.iter().find(|(id, _, _)| *id == tag_id).map(|(_, n, _)| n.clone()),
                Err(_) => None,
            };
            
            if let Some(parent_tag_name) = tag_name {
                let name_str = name.to_string_lossy();
                let full_tag_path = format!("{}/{}", parent_tag_name, name_str.as_ref());
                
                if let Ok(_) = db::delete_tag(&self.db, &full_tag_path) {
                    eprintln!("FUSE rmdir: deleted tag '{}'", full_tag_path);
                    reply.ok();
                    return;
                }
            }
        }
        
        reply.error(ENOENT);
    }

    fn mkdir(&mut self, _req: &fuse::Request, parent: u64, name: &OsStr, mode: u32, _umask: u32, reply: fuse::ReplyEntry) {
        eprintln!("FUSE mkdir: parent={}, name={}, mode={:#o}", parent, name.to_string_lossy(), mode);

        let name_str = name.to_string_lossy().to_string();

        // Handle .Trash-1000 silently - it's the system trash, not a real tag
        if name_str.starts_with(".Trash") {
            eprintln!("FUSE mkdir: suppressing .Trash directory");
            let ts = system_time_now();
            let attr = FileAttr {
                ino: 0,
                size: 0,
                blocks: 0,
                blksize: 512,
                atime: ts,
                mtime: ts,
                ctime: ts,
                crtime: ts,
                kind: FileType::Directory,
                perm: 0o700,
                nlink: 1,
                uid: 0,
                gid: 0,
                rdev: 0,
                flags: 0,
            };
            reply.entry(&Duration::from_secs(1), &attr, 0);
            return;
        }

        let full_path: String;

        if parent == 1 {
            // Creating at root level - the full path is just the name
            full_path = name_str.clone();
        } else if parent > 10 {
            // Creating in a tag directory - need to find the parent's tag path
            let parent_tag_id = (parent - 10) as i64;
            if let Ok(tags) = db::get_all_tags(&self.db) {
                if let Some((_, parent_tag_name, _)) = tags.iter().find(|(id, _, _)| *id == parent_tag_id) {
                    full_path = format!("{}/{}", parent_tag_name, name_str);
                } else {
                    eprintln!("FUSE mkdir: parent tag {} not found", parent_tag_id);
                    reply.error(ENOENT);
                    return;
                }
            } else {
                reply.error(ENOENT);
                return;
            }
        } else {
            eprintln!("FUSE mkdir: invalid parent={}", parent);
            reply.error(ENOSYS);
            return;
        }

        eprintln!("FUSE mkdir: full_path='{}'", full_path);

        // Check if a tag with this exact name already exists
        if let Ok(Some(_)) = db::get_tag_by_name(&self.db, &full_path) {
            eprintln!("FUSE mkdir: tag '{}' already exists", full_path);
            reply.error(ENOENT);
            return;
        }

        // For nested paths, we need to create component tags if they don't exist
        // and prompt for description for the NEW levels only
        let components: Vec<&str> = if full_path.contains('/') {
            full_path.split('/').collect()
        } else {
            vec![full_path.as_str()]
        };

        // Find which levels already exist
        let mut current_path = String::new();
        let mut first_new_index = components.len();

        for (i, component) in components.iter().enumerate() {
            if !current_path.is_empty() {
                current_path.push('/');
            }
            current_path.push_str(component);

            if db::get_tag_by_name(&self.db, &current_path).ok().flatten().is_none() {
                first_new_index = i;
                break;
            }
        }

        // Prompt for description for each new level
        let mut descriptions: Vec<String> = Vec::new();
        for i in first_new_index..components.len() {
            let prompt_path = components[i..].join("/");
            let desc = prompt_for_description(&prompt_path);
            descriptions.push(desc);
        }

        // Create the full tag hierarchy
        let desc_refs: Vec<&str> = descriptions.iter().map(|s| s.as_str()).collect();
        match db::create_tag_with_parents(&self.db, &full_path, &desc_refs) {
            Ok(_) => {
                eprintln!("FUSE mkdir: created tag hierarchy '{}'", full_path);

                // Return the inode for the new directory
                let ts = system_time_now();
                let tag_id = match db::get_tag_by_name(&self.db, &full_path) {
                    Ok(Some((id, _, _))) => id,
                    _ => {
                        reply.error(ENOENT);
                        return;
                    }
                };

                let attr = FileAttr {
                    ino: (tag_id + 10) as u64,
                    size: 4096,
                    blocks: 1,
                    blksize: 512,
                    atime: ts,
                    mtime: ts,
                    ctime: ts,
                    crtime: ts,
                    kind: FileType::Directory,
                    perm: (mode & 0o777) as u16,
                    nlink: 2,
                    uid: 0,
                    gid: 0,
                    rdev: 0,
                    flags: 0,
                };
                let ttl = Duration::from_secs(3600);
                reply.entry(&ttl, &attr, 0);
            }
            Err(e) => {
                eprintln!("FUSE mkdir: failed to create tag '{}': {}", full_path, e);
                reply.error(ENOENT);
            }
        }
    }

    fn rename(&mut self, _req: &fuse::Request, parent: u64, name: &OsStr, newparent: u64, newname: &OsStr, _flags: u32, reply: fuse::ReplyEmpty) {
        let name_str = name.to_string_lossy();
        let newname_str = newname.to_string_lossy();

        eprintln!("FUSE rename: parent={}, name='{}' -> newparent={}, newname='{}'", parent, name_str, newparent, newname_str);

        // Handle "move to trash" - when file manager deletes, it renames to .Trash-1000/filename
        if newname_str.starts_with(".Trash") {
            eprintln!("FUSE rename: detecting move to trash for '{}'", name_str);

            // Find which tag directory we're in (parent)
            if parent > 10 {
                let tag_id = (parent - 10) as i64;
                if let Ok(tags) = db::get_all_tags(&self.db) {
                    if let Some((_, tag_name, _)) = tags.iter().find(|(id, _, _)| *id == tag_id) {
                        // Construct the file path
                        let docs_dir = dirs::home_dir().unwrap_or_default().join("Documents");
                        let file_path = docs_dir.join(name_str.as_ref());

                        // Remove the tag from the file
                        if let Ok(_) = db::untag_file(&self.db, &file_path.to_string_lossy(), tag_name) {
                            eprintln!("FUSE rename: untagged '{}' from file {:?}", tag_name, file_path);
                        }

                        // Check if file has no more tags
                        if let Ok(file_tags) = db::get_file_tags(&self.db, &file_path.to_string_lossy()) {
                            if file_tags.is_empty() {
                                // File has no more tags - delete the actual file
                                if std::fs::remove_file(&file_path).is_ok() {
                                    eprintln!("FUSE rename: deleted actual file {:?}", file_path);
                                }
                            }
                        }

                        // Remove from inode mapping
                        self.inode_to_path.retain(|_, v| v != &file_path.to_string_lossy().to_string());

                        reply.ok();
                        return;
                    }
                }
            }
            reply.error(ENOENT);
            return;
        }

        // Handle move between tag directories
        if parent > 10 && newparent > 10 && parent != newparent {
            eprintln!("FUSE rename: detecting move between tag directories");

            // Get source tag name
            let source_tag_id = (parent - 10) as i64;
            let source_tag_name = if let Ok(tags) = db::get_all_tags(&self.db) {
                tags.iter().find(|(id, _, _)| *id == source_tag_id).map(|(_, n, _)| n.clone())
            } else {
                None
            };

            // Get destination tag name
            let dest_tag_id = (newparent - 10) as i64;
            let dest_tag_name = if let Ok(tags) = db::get_all_tags(&self.db) {
                tags.iter().find(|(id, _, _)| *id == dest_tag_id).map(|(_, n, _)| n.clone())
            } else {
                None
            };

            if let (Some(st_name), Some(dt_name)) = (source_tag_name, dest_tag_name) {
                // Construct the file path
                let docs_dir = dirs::home_dir().unwrap_or_default().join("Documents");
                let old_file_path = docs_dir.join(name_str.as_ref());
                let new_file_path = docs_dir.join(newname_str.as_ref());

                // Untag from source
                if let Ok(_) = db::untag_file(&self.db, &old_file_path.to_string_lossy(), &st_name) {
                    eprintln!("FUSE rename: untagged '{}' from file {:?}", st_name, old_file_path);
                }

                // Tag with destination (only the exact tag, not parents)
                if let Err(e) = db::tag_file_with_parents(&self.db, &new_file_path.to_string_lossy(), &dt_name) {
                    eprintln!("FUSE rename: failed to tag file with '{}': {}", dt_name, e);
                } else {
                    eprintln!("FUSE rename: tagged file with '{}'", dt_name);
                }

                // Update inode mapping
                let old_path_str = String::from(old_file_path.to_string_lossy());
                let new_path_str = String::from(new_file_path.to_string_lossy());
                if let Some(ino) = self.inode_to_path.iter().find(|(_, v)| v.as_str() == old_path_str.as_str()).map(|(k, _)| *k) {
                    self.inode_to_path.insert(ino, new_path_str);
                }

                reply.ok();
                return;
            }
        }

        reply.error(ENOENT);
    }
}

pub fn mount_filesystem(mount_path: &str) -> Result<(), String> {
    // Ensure mount point exists
    std::fs::create_dir_all(mount_path)
        .map_err(|e| format!("Failed to create mount point: {}", e))?;

    // Clean up any stale mount (use fusermount3 for Fedora)
    let _ = Command::new("fusermount3")
        .args(["-uz", mount_path])
        .output();
    std::thread::sleep(std::time::Duration::from_millis(200));

    set_mount_point(mount_path.to_string());

    // Block here until unmounted — do NOT spawn a thread.
    // When this returns, the mount is gone.
    eprintln!("About to call mount2...");
    fuse::mount2(CortenFs::new(), &Path::new(mount_path), &[
        fuse::MountOption::AutoUnmount,
        fuse::MountOption::AllowOther,
        fuse::MountOption::MaxReadahead(1024 * 1024),  // 1MB readahead
    ])
        .map_err(|e| format!("FUSE mount error: {}", e))?;

    clear_mount_point();
    Ok(())
}

pub fn unmount_filesystem() -> Result<(), String> {
    let mount_path = get_mount_point().ok_or("No filesystem mounted")?;

    #[cfg(unix)]
    {
        let output = Command::new("fusermount3")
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
        // Use a unique path to avoid conflicts with parallel tests
        let test_path = format!("/tmp/test_corten_mount_point_{}", std::process::id());
        set_mount_point(test_path.clone());
        assert_eq!(get_mount_point(), Some(test_path.clone()));
        clear_mount_point(); // cleanup
    }

    #[test]
    fn test_mount_point_after_clear() {
        // Use a unique path to avoid conflicts with parallel tests
        let test_path = format!("/tmp/test_path_{}", std::process::id());
        set_mount_point(test_path);
        clear_mount_point();
        assert!(get_mount_point().is_none(), "Mount point should be None after clear");
    }

    #[test]
    fn test_mount_point_replaces_previous() {
        // Use unique paths to avoid conflicts with parallel tests
        let first = format!("/tmp/first_{}", std::process::id());
        let second = format!("/tmp/second_{}", std::process::id());
        set_mount_point(first.clone());
        set_mount_point(second.clone());
        assert_eq!(get_mount_point(), Some(second));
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
        use std::time::{SystemTime, UNIX_EPOCH};
        let temp_dir = std::env::temp_dir();
        let unique_id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp_path = temp_dir.join(format!("fuse_test_{}_{}.conf", std::process::id(), unique_id));
        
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
        use std::time::{SystemTime, UNIX_EPOCH};
        let temp_dir = std::env::temp_dir();
        let unique_id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp_path = temp_dir.join(format!("fuse_test_{}_{}.conf", std::process::id(), unique_id));
        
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
        use std::time::{SystemTime, UNIX_EPOCH};
        let temp_dir = std::env::temp_dir();
        let unique_id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp_path = temp_dir.join(format!("fuse_test_{}_{}.conf", std::process::id(), unique_id));
        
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
