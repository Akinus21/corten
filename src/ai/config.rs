use rusqlite::{Connection, Result};
use serde::Deserialize;
use std::path::PathBuf;

/// Configuration for Ollama AI integration.
#[derive(Debug, Clone, Deserialize)]
pub struct OllamaConfig {
    pub base_url: String,
    pub model: String,
}

impl Default for OllamaConfig {
    fn default() -> Self {
        Self {
            base_url: "http://ollama.akinus21.com".to_string(),
            model: "minimax-m2.7:cloud".to_string(),
        }
    }
}

/// Load configuration from ~/.config/corten/config.toml
pub fn load_config() -> OllamaConfig {
    let config_path = get_config_path();

    // Guard: if config file doesn't exist, create it with defaults
    if !config_path.exists() {
        if let Err(e) = create_default_config(&config_path) {
            eprintln!("Warning: failed to create default config: {}", e);
        }
        return OllamaConfig::default();
    }

    // Parse the config file
    let contents = match std::fs::read_to_string(&config_path) {
        Ok(c) => c,
        Err(_) => return OllamaConfig::default(),
    };

    toml::from_str(&contents)
        .map(|config: Config| config.ollama)
        .unwrap_or_default()
}

/// Load mount configuration from ~/.config/corten/config.toml
pub fn load_mount_config() -> MountConfig {
    let config_path = get_config_path();

    if !config_path.exists() {
        if let Err(e) = create_default_config(&config_path) {
            eprintln!("Warning: failed to create default config: {}", e);
        }
        return MountConfig::default();
    }

    let contents = match std::fs::read_to_string(&config_path) {
        Ok(c) => c,
        Err(_) => return MountConfig::default(),
    };

    toml::from_str(&contents)
        .map(|config: Config| config.mount)
        .unwrap_or_default()
}

fn get_config_path() -> PathBuf {
    let mut path = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push(".config");
    path.push("corten");
    path.push("config.toml");
    path
}

fn create_default_config(config_path: &PathBuf) -> std::io::Result<()> {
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

# Mount configuration
[mount]
mount_point = "~/Corten"
"#;
    std::fs::write(config_path, default_config)
}

#[derive(Debug, Deserialize)]
struct Config {
    ollama: OllamaConfig,
    mount: MountConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MountConfig {
    pub mount_point: String,
}

impl Default for MountConfig {
    fn default() -> Self {
        Self {
            mount_point: "~/Corten".to_string(),
        }
    }
}

/// Get all tags from the database formatted for prompt injection.
pub fn get_tags_for_prompt(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags ORDER BY name")?;
    let tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}