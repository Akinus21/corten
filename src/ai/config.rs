use rusqlite::{Connection, Result};
use serde::{Deserialize, Serialize};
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
#[derive(Debug, Clone, Deserialize, Serialize)]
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
scan_interval_minutes = 10

# Mount configuration
[mount]
mount_point = "/mnt/corten"

# Patina web UI configuration
[patina]
port = 3457
storage_root = ""

# Beams sync configuration (client mode: set peer_url to your Beams
# server; leave blank if this device only runs as a server).
# authelia_issuer and audience are needed on BOTH client and server
# for auth to work; client_id/client_secret are client-only.
[beams]
peer_url = ""
authelia_issuer = ""
client_id = ""
client_secret = ""
audience = ""
sync_interval_minutes = 5
sync_event_threshold = 1
sync_cooldown_seconds = 10
"#;
    std::fs::write(config_path, default_config)
}

#[derive(Debug, Deserialize, Serialize)]
struct Config {
    #[serde(default)]
    ollama: OllamaConfig,
    #[serde(default)]
    mount: MountConfig,
    #[serde(default)]
    patina: PatinaConfig,
    #[serde(default)]
    beams: BeamsConfig,
    #[serde(default)]
    watcher: WatcherConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct BeamsConfig {
    /// URL of the Beams server to sync with (e.g.
    /// "http://10.200.200.5:3457"). Empty if this device only runs as
    /// a server, not a syncing client.
    #[serde(default)]
    pub peer_url: String,
    /// Authelia's base URL (e.g. "https://auth.akinus21.com"). Used
    /// on the client to request tokens, and on the server to
    /// validate them against Authelia's published JWKS -- both sides
    /// need this set for auth to work at all.
    #[serde(default)]
    pub authelia_issuer: String,
    /// OIDC client_id registered in Authelia for the client_credentials
    /// grant (see the corten-beams client config). Client-side only.
    #[serde(default)]
    pub client_id: String,
    /// OIDC client_secret. Client-side only -- never needed on the
    /// server, which only verifies tokens, never requests them.
    #[serde(default)]
    pub client_secret: String,
    /// The audience value both sides agree on: the client requests
    /// it, Authelia stamps it into the issued token, and the server
    /// checks the token's `aud` claim against it.
    #[serde(default)]
    pub audience: String,
    /// How often the periodic background sync timer runs, in
    /// minutes. 0 means "use the default" (5 minutes) rather than
    /// disabling it -- to disable periodic sync entirely, don't run
    /// `corten beams start`.
    #[serde(default)]
    pub sync_interval_minutes: u32,
    /// Trigger an immediate sync once this many local unsynced
    /// events have accumulated, rather than waiting for the next
    /// periodic timer tick -- adapts to actual activity instead of a
    /// fixed interval. 0 disables this (periodic timer only).
    #[serde(default)]
    pub sync_event_threshold: u32,
    /// Minimum seconds between threshold-triggered syncs, to avoid
    /// spawning a redundant sync process per event during a burst of
    /// activity. 0 means "use the default" (30 seconds).
    #[serde(default)]
    pub sync_cooldown_seconds: u32,
}

/// Load Beams configuration from ~/.config/corten/config.toml
pub fn load_beams_config() -> BeamsConfig {
    let config_path = get_config_path();
    if !config_path.exists() {
        if let Err(e) = create_default_config(&config_path) {
            eprintln!("Warning: failed to create default config: {}", e);
        }
        return BeamsConfig::default();
    }
    let contents = match std::fs::read_to_string(&config_path) {
        Ok(c) => c,
        Err(_) => return BeamsConfig::default(),
    };
    toml::from_str(&contents)
        .map(|config: Config| config.beams)
        .unwrap_or_default()
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct WatcherConfig {
    /// Directories to watch and auto-tag new files from -- e.g.
    /// "~/Documents", "~/Downloads". The tag each directory maps to
    /// is inferred from its lowercased basename ("Documents" ->
    /// "documents"), matching the naming already used for manual
    /// `corten tag-folder` runs.
    #[serde(default)]
    pub watch_dirs: Vec<String>,
    /// How often the periodic watcher timer scans for new files, in
    /// minutes. 0 means "use the default" (10 minutes).
    #[serde(default)]
    pub scan_interval_minutes: u32,
}

pub fn load_watcher_config() -> WatcherConfig {
    let config_path = get_config_path();
    if !config_path.exists() {
        return WatcherConfig::default();
    }
    let contents = match std::fs::read_to_string(&config_path) {
        Ok(c) => c,
        Err(_) => return WatcherConfig::default(),
    };
    toml::from_str(&contents)
        .map(|config: Config| config.watcher)
        .unwrap_or_default()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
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

/// Configuration for the Patina web UI/API server.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PatinaConfig {
    pub port: u16,
    /// Empty string means "use the default (alongside the DB)",
    /// computed at runtime -- lets the config file stay portable
    /// across machines without a hardcoded absolute path unless the
    /// user explicitly wants one (e.g. pointing at a bulk storage
    /// mount on the Beams server).
    pub storage_root: String,
}

impl Default for PatinaConfig {
    fn default() -> Self {
        Self {
            port: 3457,
            storage_root: String::new(),
        }
    }
}

/// Load Patina configuration from ~/.config/corten/config.toml
pub fn load_patina_config() -> PatinaConfig {
    let config_path = get_config_path();

    if !config_path.exists() {
        if let Err(e) = create_default_config(&config_path) {
            eprintln!("Warning: failed to create default config: {}", e);
        }
        return PatinaConfig::default();
    }

    let contents = match std::fs::read_to_string(&config_path) {
        Ok(c) => c,
        Err(_) => return PatinaConfig::default(),
    };

    toml::from_str(&contents)
        .map(|config: Config| config.patina)
        .unwrap_or_default()
}

/// Save Patina configuration to ~/.config/corten/config.toml,
/// preserving the other sections (ollama/mount) as they currently
/// are on disk. This is what backs Patina's own settings panel being
/// able to edit corten's config from the web UI.
pub fn save_patina_config(patina: &PatinaConfig) -> std::io::Result<()> {
    let config_path = get_config_path();

    let mut config = if config_path.exists() {
        std::fs::read_to_string(&config_path)
            .ok()
            .and_then(|c| toml::from_str::<Config>(&c).ok())
            .unwrap_or_else(|| Config {
                ollama: OllamaConfig::default(),
                mount: MountConfig::default(),
                patina: PatinaConfig::default(),
                beams: BeamsConfig::default(),
                watcher: WatcherConfig::default(),
            })
    } else {
        Config {
            ollama: OllamaConfig::default(),
            mount: MountConfig::default(),
            patina: PatinaConfig::default(),
            beams: BeamsConfig::default(),
            watcher: WatcherConfig::default(),
        }
    };
    config.patina = patina.clone();

    let serialized = toml::to_string_pretty(&config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&config_path, serialized)
}

/// Get all tags from the database formatted for prompt injection.
pub fn get_tags_for_prompt(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, description FROM tags ORDER BY name")?;
    let tags = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>>>()?;
    Ok(tags)
}