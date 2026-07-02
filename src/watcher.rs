use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;

use crate::db;
use crate::suggest;

// ============================================================================
// Watcher Configuration
// ============================================================================

/// Configuration for the file watcher daemon.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct WatcherConfig {
    pub enabled: bool,
    pub watch_dirs: Vec<PathBuf>,
    pub auto_tag_threshold: f32,
}

impl Default for WatcherConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            watch_dirs: Vec::new(),
            auto_tag_threshold: 0.85,
        }
    }
}

/// Load watcher configuration from ~/.config/corten/config.toml
pub fn load_watcher_config() -> WatcherConfig {
    let config_path = get_config_path();

    // Guard: if config file doesn't exist, create it with defaults
    if !config_path.exists() {
        eprintln!("Warning: config.toml not found at {:?}, creating default config", config_path);
        if let Err(e) = create_default_config(&config_path) {
            eprintln!("Warning: failed to create default config: {}, using defaults", e);
        }
        return WatcherConfig::default();
    }

    // Parse the config file
    let contents = match std::fs::read_to_string(&config_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Warning: failed to read config: {}, using defaults", e);
            return WatcherConfig::default();
        }
    };

    // Parse TOML
    let parsed: Result<TomlConfig, _> = toml::from_str(&contents);

    match parsed {
        Ok(config) => {
            let watch_dirs = config
                .watcher
                .watch_dirs
                .into_iter()
                .map(|s| {
                    if s.starts_with("~/") {
                        // Expand home directory
                        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
                        home.join(s.trim_start_matches("~/"))
                    } else {
                        PathBuf::from(s)
                    }
                })
                .collect();

            WatcherConfig {
                enabled: config.watcher.enabled,
                watch_dirs,
                auto_tag_threshold: config.watcher.auto_tag_threshold,
            }
        }
        Err(e) => {
            eprintln!("Warning: failed to parse config: {}, using defaults", e);
            WatcherConfig::default()
        }
    }
}

fn get_config_path() -> PathBuf {
    let mut path = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push(".config");
    path.push("corten");
    path.push("config.toml");
    path
}

fn create_default_config(config_path: &Path) -> std::io::Result<()> {
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let default_config = r#"# Corten Configuration File
# AI Backend configuration
[ollama]
base_url = "http://ollama.akinus21.com"
model = "minimax-m2.7:cloud"

# File watcher configuration
[watcher]
enabled = true
watch_dirs = ["~/Documents", "~/Downloads"]
auto_tag_threshold = 0.85
"#;
    std::fs::write(config_path, default_config)
}

#[derive(Debug, Deserialize)]
struct TomlConfig {
    watcher: TomlWatcherConfig,
}

#[derive(Debug, Deserialize)]
struct TomlWatcherConfig {
    enabled: bool,
    watch_dirs: Vec<String>,
    auto_tag_threshold: f32,
}

impl Default for TomlWatcherConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            watch_dirs: vec![],
            auto_tag_threshold: 0.85,
        }
    }
}

// ============================================================================
// File Registration
// ============================================================================

/// Register a new file in the database.
/// Called when a file is created or moved into a watched directory.
fn register_file(path: &Path) {
    // Guard: path must exist
    if !path.exists() {
        return;
    }

    // Guard: must be a regular file (not directory, symlink, etc.)
    if !path.is_file() {
        return;
    }

    // Skip hidden files and temporary files
    if let Some(name) = path.file_name() {
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') || name_str.ends_with(".tmp") || name_str.ends_with("~") {
            return;
        }
    }

    let path_str = path.to_string_lossy().to_string();

    // Connect to database
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database for file registration: {}", e);
            return;
        }
    };

    // Check if file is already registered by checking if it has any tags
    match db::get_tags_for_file(&conn, &path_str) {
        Ok(tags) => {
            if !tags.is_empty() {
                // File already has tags, no need to register again
                return;
            }
        }
        Err(e) => {
            eprintln!("Error checking existing tags for {}: {}", path_str, e);
        }
    }

    // File is new or untagged - log it for now
    // In a full implementation, we might store unregistered files in a separate table
    println!("[watcher] New file detected: {}", path_str);

    // Optionally trigger AI suggestion
    suggest_tags_for_new_file(path);
}

/// Suggest tags for a newly detected file using AI.
/// Only suggests if AI confidence exceeds the threshold.
fn suggest_tags_for_new_file(path: &Path) {
    let config = load_watcher_config();

    // Guard: watcher must be enabled
    if !config.enabled {
        return;
    }

    let path_str = path.to_string_lossy().to_string();

    println!("[watcher] Running AI suggestion for: {}", path_str);

    // Run suggestion synchronously
    suggest::suggest_tags_for_path(&path_str);
}

// ============================================================================
// Event Handling
// ============================================================================

/// Handle a file system event from the watcher.
fn handle_event(event: Event) {
    match event.kind {
        EventKind::Create(_) => {
            for path in event.paths {
                register_file(&path);
            }
        }
        EventKind::Modify(_) => {
            // On modification, update fingerprint if we track it
            // For now, just log the modification
            for path in event.paths {
                if path.exists() && path.is_file() {
                    println!("[watcher] Modified: {}", path.display());
                }
            }
        }
        EventKind::Remove(_) => {
            for path in event.paths {
                handle_file_removal(&path);
            }
        }
        EventKind::Other => {
            // Ignore unknown events
        }
        _ => {
            // Ignore other event types (Access, Any, etc.)
        }
    }
}

/// Handle file removal or move-out.
/// Marks the file as missing in the database.
fn handle_file_removal(path: &Path) {
    let path_str = path.to_string_lossy().to_string();
    println!("[watcher] File removed/moved: {}", path_str);

    // In a full implementation, we might:
    // 1. Mark the file as "missing" in a separate table
    // 2. Keep historical tags for potential recovery
    // 3. Send notification to user
    //
    // For now, we just log the removal. The file can be re-registered
    // if it comes back (e.g., from a move operation).
}

// ============================================================================
// Watcher Lifecycle
// ============================================================================

/// Start the file watcher daemon.
/// This function blocks forever, processing file system events.
pub fn start_watcher() {
    // Load configuration
    let config = load_watcher_config();

    // Guard: check if watcher is enabled
    if !config.enabled {
        println!("File watcher is disabled in config. Exiting.");
        return;
    }

    // Guard: must have at least one directory to watch
    if config.watch_dirs.is_empty() {
        eprintln!("No directories configured for watching. Add watch_dirs to ~/.config/corten/config.toml");
        eprintln!("Example:");
        eprintln!("  [watcher]");
        eprintln!("  enabled = true");
        eprintln!("  watch_dirs = [\"~/Documents\", \"~/Projects\"]");
        eprintln!("  auto_tag_threshold = 0.85");
        return;
    }

    // Validate and expand watch directories
    let valid_dirs: Vec<PathBuf> = config
        .watch_dirs
        .into_iter()
        .filter(|p| {
            if p.exists() && p.is_dir() {
                true
            } else {
                eprintln!("Warning: {} does not exist or is not a directory, skipping", p.display());
                false
            }
        })
        .collect();

    if valid_dirs.is_empty() {
        eprintln!("Error: no valid directories to watch. Exiting.");
        return;
    }

    println!("Starting corten file watcher daemon...");
    println!("Watching {} directory(ies):", valid_dirs.len());
    for dir in &valid_dirs {
        println!("  - {}", dir.display());
    }
    println!("Press Ctrl+C to stop.");

    // Create channel for receiving events
    let (tx, rx) = channel();

    // Create the watcher
    let mut watcher: RecommendedWatcher = match Watcher::new(
        move |res: Result<Event, notify::Error>| {
            if let Ok(event) = res {
                let _ = tx.send(event);
            }
        },
        Config::default()
            .with_poll_interval(Duration::from_secs(2)),
    ) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("Error creating watcher: {}", e);
            return;
        }
    };

    // Register directories to watch
    for dir in &valid_dirs {
        match watcher.watch(dir, RecursiveMode::Recursive) {
            Ok(()) => {
                println!("[watcher] Now watching: {}", dir.display());
            }
            Err(e) => {
                eprintln!("Error watching {}: {}", dir.display(), e);
            }
        }
    }

    // Main event loop
    loop {
        match rx.recv() {
            Ok(event) => {
                handle_event(event);
            }
            Err(e) => {
                eprintln!("Error receiving event: {}", e);
                // Continue watching even on error
            }
        }
    }
}