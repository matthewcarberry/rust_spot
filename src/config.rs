//! User settings, stored as JSON in the platform config directory
//! (`%APPDATA%\rust_spot\config.json` on Windows).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Port of the local loopback server that receives the Spotify sign-in redirect.
/// The Spotify developer app must list `http://127.0.0.1:8898/callback` as a redirect URI.
pub const REDIRECT_PORT: u16 = 8898;

pub fn redirect_uri() -> String {
    format!("http://127.0.0.1:{REDIRECT_PORT}/callback")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Client ID of the user's own app in the Spotify for Developers dashboard.
    pub client_id: String,
    /// Full path to `soloist.exe` (downloaded separately from Spotify).
    pub soloist_path: String,
    /// The user's personal Soloist API key.
    pub soloist_api_key: String,
    /// Name this player shows up as in Spotify Connect.
    pub device_name: String,
    /// Start Soloist automatically when rust_spot opens.
    pub launch_soloist: bool,
    /// Start volume, 0..=100.
    pub volume: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            soloist_path: String::new(),
            soloist_api_key: String::new(),
            device_name: "rust_spot".into(),
            launch_soloist: true,
            volume: 60,
        }
    }
}

impl Config {
    pub fn is_complete(&self) -> bool {
        !self.client_id.trim().is_empty()
            && !self.soloist_path.trim().is_empty()
            && !self.soloist_api_key.trim().is_empty()
            && !self.device_name.trim().is_empty()
    }

    pub fn load() -> Self {
        std::fs::read_to_string(config_file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = config_file();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)
    }
}

pub fn app_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("rust_spot")
}

fn config_file() -> PathBuf {
    app_dir().join("config.json")
}

pub fn token_file() -> PathBuf {
    app_dir().join("token.json")
}

/// Soloist's own data directory. We use Soloist's documented default so a
/// session paired from the command line is reused, and vice versa.
pub fn soloist_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("soloist")
            .join("data")
    }
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/soloist")
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("soloist")
    }
}
