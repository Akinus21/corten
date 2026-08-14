//! Corten system logging.
//!
//! Logs go to two places by default:
//!   1. stderr (so `corten mount` foreground output is visible)
//!   2. `~/.local/share/corten/corten.log` (so background runs are auditable)
//!
//! Two separate rotation mechanisms:
//!   - Session rotation: `mount`/`ninep-server`/`patina serve` (the
//!     commands that represent starting a new long-lived session)
//!     truncate the log fresh at startup. Short-lived commands (tags,
//!     beams sync, etc.) don't -- they append, so frequent background
//!     invocations (like the Beams sync timer) don't wipe out each
//!     other's entries before anyone gets a chance to read them.
//!   - Size rotation: regardless of the above, if the log file has
//!     grown past 500MB, it's archived (renamed with a date-based
//!     name, gzip-compressed) and a fresh log starts. Checked on
//!     every write, since either a chatty long-running process or
//!     many small appends from short-lived ones can cause growth.
//!
//! `corten logs [level]` reads the file back and prints lines that match
//! the requested level (or higher). Default level is INFO. Levels in
//! increasing severity: DEBUG, INFO, WARN, ERROR.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn parse(s: &str) -> Option<Level> {
        match s.to_uppercase().as_str() {
            "DEBUG" => Some(Level::Debug),
            "INFO" => Some(Level::Info),
            "WARN" | "WARNING" => Some(Level::Warn),
            "ERROR" => Some(Level::Error),
            _ => None,
        }
    }

    fn as_str(&self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Level::Debug => 0,
            Level::Info => 1,
            Level::Warn => 2,
            Level::Error => 3,
        }
    }
}

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn log_path() -> PathBuf {
    LOG_PATH
        .get_or_init(|| {
            let home = crate::ai::config::get_real_home_dir();
            let mut path = home;
            path.push(".local");
            path.push("share");
            path.push("corten");
            let _ = fs::create_dir_all(&path);
            path.push("corten.log");
            path
        })
        .clone()
}

/// Initialize logging. Call once at process startup. The current log
/// file is rotated (truncated) so a fresh process starts with a clean
/// record. To disable rotation, set `CORTEN_LOG_NO_ROTATE=1`.
pub fn init() {
    let path = log_path();
    if std::env::var("CORTEN_LOG_NO_ROTATE").as_deref() != Ok("1") {
        let _ = fs::File::create(&path);
    }
    info(&format!("corten {} starting up", env!("CARGO_PKG_VERSION")));
}

/// Log file size cap. Past this, the current log is archived
/// (renamed with a date-based name, gzip-compressed) and a fresh one
/// starts.
const MAX_LOG_SIZE_BYTES: u64 = 500 * 1024 * 1024;

/// Archive the log file if it's grown past MAX_LOG_SIZE_BYTES.
/// Checked on every write rather than only at session start, since
/// growth can come from either a chatty long-running process or many
/// small appends from frequent short-lived ones (like the Beams sync
/// timer). Shells out to `date`/`gzip` rather than adding a
/// compression crate dependency -- both are universally available on
/// Linux and this matches the same pragmatic pattern already used
/// elsewhere (mount, systemctl, which).
fn rotate_if_oversized(path: &PathBuf) {
    let size = match fs::metadata(path) {
        Ok(m) => m.len(),
        Err(_) => return, // no file yet, nothing to rotate
    };
    if size < MAX_LOG_SIZE_BYTES {
        return;
    }

    let timestamp = std::process::Command::new("date")
        .arg("+%Y-%m-%d-%H%M%S")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown-time".to_string());

    let archive_path = match path.parent() {
        Some(dir) => dir.join(format!("corten-{}.log", timestamp)),
        None => return,
    };

    // Rename first so the next log write always has somewhere fresh
    // to go, even if the subsequent gzip step fails for some reason
    // (the archive just stays uncompressed rather than being lost).
    if fs::rename(path, &archive_path).is_err() {
        return;
    }
    let _ = std::process::Command::new("gzip").arg(&archive_path).status();
}

pub fn log(level: Level, msg: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("[{}] [{}] {}\n", now, level.as_str(), msg);

    // stderr
    let _ = std::io::stderr().write_all(line.as_bytes());

    // log file
    let path = log_path();
    rotate_if_oversized(&path);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn debug(msg: &str) {
    log(Level::Debug, msg);
}
pub fn info(msg: &str) {
    log(Level::Info, msg);
}
pub fn warn(msg: &str) {
    log(Level::Warn, msg);
}
pub fn error(msg: &str) {
    log(Level::Error, msg);
}

/// Read the log file back, filter by minimum level, and print to stdout.
pub fn view(min_level: Level) {
    let path = log_path();
    let contents = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("No log file at {} ({})", path.display(), e);
            return;
        }
    };

    let mut shown = 0usize;
    for line in contents.lines() {
        // Two line formats are written to this file:
        //   1. Parent process: "[ts] [LEVEL] message"
        //   2. 9P server child: "[9p] rs9p: message" (no timestamp, no level)
        //
        // For (1) we extract the level from the second whitespace token
        // and filter by the user's requested minimum level.
        // For (2) we always show the line (it's debug-level trace output
        // that the user wants when they ask for `corten logs`).
        let mut parts = line.split_whitespace();
        let first = parts.next();
        let second = parts.next();

        // The 9P server line format starts with the literal "[9p]".
        // Check this first so the bracketed-token check below doesn't
        // accidentally match a 9P line and try to parse "rs9p:" as a
        // log level.
        let mut include = if first == Some("[9p]") {
            true
        } else if let (Some(ts), Some(level_tok)) = (first, second) {
            if ts.starts_with('[') && ts.ends_with(']') {
                let level_str = level_tok
                    .trim_start_matches('[')
                    .trim_end_matches(']');
                match Level::parse(level_str) {
                    Some(lvl) => lvl.rank() >= min_level.rank(),
                    None => false,
                }
            } else {
                false
            }
        } else {
            false
        };

        if include {
            println!("{}", line);
            shown += 1;
        }
    }
    if shown == 0 {
        eprintln!(
            "No log entries at level {} or above in {}",
            min_level.as_str(),
            path.display()
        );
    }
}
