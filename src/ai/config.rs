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
            model: "llama3.2".to_string(),
        }
    }
}

/// Load configuration from ~/.config/corten/config.toml
pub fn load_config() -> OllamaConfig {
    let config_path = get_config_path();

    // Guard: if config file doesn't exist, return defaults
    if !config_path.exists() {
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

fn get_config_path() -> PathBuf {
    let mut path = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push(".config");
    path.push("corten");
    path.push("config.toml");
    path
}

#[derive(Debug, Deserialize)]
struct Config {
    ollama: OllamaConfig,
}

/// Get all tags from the database formatted for prompt injection.
pub fn get_tags_for_prompt(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags ORDER BY name")?;
    let tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}