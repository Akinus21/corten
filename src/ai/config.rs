use rusqlite::{Connection, Result};
use serde::Deserialize;
use std::path::PathBuf;
use std::ffi::CStr;

pub fn get_real_home_dir() -> PathBuf {
    if let Ok(sudo_user) = std::env::var("SUDO_USER") {
        #[cfg(unix)]
        {
            let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
            let mut result: *mut libc::passwd = std::ptr::null_mut();
            let mut buf: Vec<u8> = vec![0; 8192];
            
            let mut user_with_nul = sudo_user.as_bytes().to_vec();
            user_with_nul.push(0);
            
            let ret = unsafe {
                libc::getpwnam_r(
                    user_with_nul.as_ptr() as *const libc::c_char,
                    &mut pwd,
                    buf.as_mut_ptr() as *mut libc::c_char,
                    buf.len(),
                    &mut result,
                )
            };
            
            if ret == 0 && !result.is_null() {
                let dir = unsafe { (*result).pw_dir };
                if !dir.is_null() {
                    return PathBuf::from(unsafe { CStr::from_ptr(dir).to_string_lossy().into_owned() });
                }
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home);
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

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
    let mut path = get_real_home_dir();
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
mount_point = "/mnt/corten"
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
            mount_point: "/mnt/corten".to_string(),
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