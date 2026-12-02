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
    /// Accent colour preset name (see `theme::ACCENTS`).
    pub accent: String,
    /// Playlists pinned by link (e.g. Spotify-made mixes the API can't list).
    pub pins: Vec<Pin>,
    /// Library sidebar collapsed to covers only.
    pub library_collapsed: bool,
    /// Show the Now Playing panel on the right.
    pub show_now_playing: bool,
    /// Closing the window (X) hides rust_spot to the system tray instead of quitting.
    pub close_to_tray: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Pin {
    pub uri: String,
    pub name: String,
}

/// Turns an open.spotify.com link (or a spotify: URI) into a `spotify:type:id` URI.
pub fn parse_spotify_link(link: &str) -> Option<String> {
    let link = link.trim();
    if let Some(rest) = link.strip_prefix("spotify:") {
        let mut it = rest.split(':');
        let (kind, id) = (it.next()?, it.next()?);
        return valid(kind, id);
    }
    let path = link.split("open.spotify.com/").nth(1)?;
    let path = path.split(['?', '#']).next()?;
    let mut segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    // Links can carry a locale prefix like "intl-de".
    if segs.first().is_some_and(|s| s.starts_with("intl-")) {
        segs.remove(0);
    }
    valid(segs.first()?, segs.get(1)?)
}

fn valid(kind: &str, id: &str) -> Option<String> {
    let ok_kind = matches!(kind, "playlist" | "album" | "artist" | "show" | "track" | "episode");
    let ok_id = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric());
    (ok_kind && ok_id).then(|| format!("spotify:{kind}:{id}"))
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
            accent: "Blue".into(),
            pins: Vec::new(),
            library_collapsed: false,
            show_now_playing: true,
            close_to_tray: false,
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

#[cfg(test)]
mod tests {
    use super::parse_spotify_link as p;

    #[test]
    fn links() {
        assert_eq!(
            p("https://open.spotify.com/playlist/37i9dQZEVXcJZyENOWUFo7?si=abc").as_deref(),
            Some("spotify:playlist:37i9dQZEVXcJZyENOWUFo7")
        );
        assert_eq!(
            p("https://open.spotify.com/intl-de/album/abc123").as_deref(),
            Some("spotify:album:abc123")
        );
        assert_eq!(p("spotify:artist:xyz").as_deref(), Some("spotify:artist:xyz"));
        assert_eq!(p("https://example.com/x"), None);
        assert_eq!(p("https://open.spotify.com/user/bob"), None);
    }
}
