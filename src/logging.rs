//! Corten system logging.
//!
//! Logs go to two places by default:
//!   1. stderr (so `corten mount` foreground output is visible)
//!   2. `~/.local/share/corten/corten.log` (so background runs are auditable)
//!
//! The log file is rotated on each `corten` invocation (truncated and
//! rewritten) to keep the recent history bounded and predictable.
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

pub fn log(level: Level, msg: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("[{}] [{}] {}\n", now, level.as_str(), msg);

    // stderr
    let _ = std::io::stderr().write_all(line.as_bytes());

    // log file
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log_path()) {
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
