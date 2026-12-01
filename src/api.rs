//! Minimal Spotify Web API client (blocking).
//!
//! Responses are parsed from `serde_json::Value` on purpose: Spotify renamed
//! several fields in 2026 (e.g. playlist `tracks` -> `items`), and parsing
//! loosely lets the player accept either shape.

use crate::auth::{self, Token};
use serde_json::{Value, json};
use std::sync::OnceLock;
use std::time::Duration;

const API: &str = "https://api.spotify.com/v1";
/// Upper bound on tracks loaded for a single list, to keep memory predictable.
const MAX_LIST_TRACKS: usize = 5000;
/// Spotify caps search at 10 results per type for Development Mode apps.
const SEARCH_LIMIT: u32 = 10;

pub fn http() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent("rust_spot/0.1")
            .build()
            .into()
    })
}

#[derive(Debug, Clone, Default)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub album: String,
    pub album_uri: Option<String>,
    pub duration_ms: u64,
    pub image: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Playlist {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub owner: String,
    pub image: Option<String>,
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Album {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub image: Option<String>,
    pub year: String,
}

#[derive(Debug, Clone, Default)]
pub struct Artist {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub image: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    pub playlists: Vec<Playlist>,
}

/// A loaded list of tracks with a header, used for playlists, albums and Liked Songs.
#[derive(Debug, Clone, Default)]
pub struct TrackList {
    pub title: String,
    pub subtitle: String,
    pub image: Option<String>,
    /// Context URI to play (playlist/album). `None` for Liked Songs.
    pub context_uri: Option<String>,
    pub tracks: Vec<Track>,
    /// Set when Spotify withheld the contents (playlists you don't own).
    pub note: Option<String>,
}

pub struct Api {
    client_id: String,
    token: Token,
}

#[derive(Debug)]
pub enum ApiError {
    /// The user has to sign in (again).
    Unauthorized,
    Other(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Spotify sign-in expired. Please sign in again."),
            ApiError::Other(s) => write!(f, "{s}"),
        }
    }
}

type Result<T> = std::result::Result<T, ApiError>;

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// Picks the smallest image that is at least `min` pixels wide, else the largest.
fn image(v: &Value, min: u64) -> Option<String> {
    let imgs = v.get("images")?.as_array()?;
    let mut best: Option<(u64, &str)> = None;
    for img in imgs {
        let url = img.get("url")?.as_str()?;
        let w = img.get("width").and_then(Value::as_u64).unwrap_or(300);
        best = match best {
            None => Some((w, url)),
            Some((bw, _)) if (w >= min && (bw < min || w < bw)) || (bw < min && w > bw) => {
                Some((w, url))
            }
            b => b,
        };
    }
    best.map(|(_, u)| u.to_owned())
}

fn artist_names(v: &Value) -> String {
    v.get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|x| s(x, "name"))
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn parse_track(v: &Value, album_override: Option<&Album>) -> Option<Track> {
    let uri = s(v, "uri");
    if uri.is_empty() || v.is_null() {
        return None;
    }
    let album = v.get("album");
    Some(Track {
        uri,
        name: s(v, "name"),
        artists: artist_names(v),
        album: album_override
            .map(|a| a.name.clone())
            .or_else(|| album.map(|a| s(a, "name")))
            .or_else(|| v.get("show").map(|sh| s(sh, "name")))
            .unwrap_or_default(),
        album_uri: album_override
            .map(|a| a.uri.clone())
            .or_else(|| album.map(|a| s(a, "uri"))),
        duration_ms: v.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
        image: album_override
            .and_then(|a| a.image.clone())
            .or_else(|| album.and_then(|a| image(a, 64)))
            .or_else(|| image(v, 64)),
    })
}

fn parse_playlist(v: &Value) -> Option<Playlist> {
    if v.is_null() {
        return None;
    }
    // 2026 API renamed `tracks` to `items`; accept both.
    let total = v
        .get("items")
        .or_else(|| v.get("tracks"))
        .and_then(|t| t.get("total"))
        .and_then(Value::as_u64);
    Some(Playlist {
        id: s(v, "id"),
        uri: s(v, "uri"),
        name: s(v, "name"),
        owner: v
            .get("owner")
            .map(|o| s(o, "display_name"))
            .unwrap_or_default(),
        image: image(v, 64),
        total,
    })
}

fn parse_album(v: &Value) -> Album {
    Album {
        id: s(v, "id"),
        uri: s(v, "uri"),
        name: s(v, "name"),
        artists: artist_names(v),
        image: image(v, 64),
        year: s(v, "release_date").chars().take(4).collect(),
    }
}

fn parse_artist(v: &Value) -> Artist {
    Artist {
        id: s(v, "id"),
        uri: s(v, "uri"),
        name: s(v, "name"),
        image: image(v, 64),
    }
}

impl Api {
    pub fn new(client_id: String, token: Token) -> Self {
        Self { client_id, token }
    }

    fn ensure_fresh(&mut self) -> Result<()> {
        if self.token.is_expired() {
            self.token = auth::refresh(&self.client_id, &self.token).map_err(|e| {
                log(&e);
                ApiError::Unauthorized
            })?;
        }
        Ok(())
    }

    fn request(&mut self, method: &str, url: &str, body: Option<Value>) -> Result<Value> {
        self.ensure_fresh()?;
        for attempt in 0..2 {
            let auth = format!("Bearer {}", self.token.access_token);
            let res = match (method, &body) {
                ("GET", _) => http().get(url).header("Authorization", &auth).call(),
                ("PUT", Some(b)) => http().put(url).header("Authorization", &auth).send_json(b),
                ("PUT", None) => http().put(url).header("Authorization", &auth).send_empty(),
                _ => unreachable!("unsupported method"),
            };
            match res {
                Ok(mut r) => {
                    let text = r.body_mut().read_to_string().unwrap_or_default();
                    return Ok(serde_json::from_str(&text).unwrap_or(Value::Null));
                }
                Err(ureq::Error::StatusCode(401)) if attempt == 0 => {
                    self.token = auth::refresh(&self.client_id, &self.token)
                        .map_err(|_| ApiError::Unauthorized)?;
                }
                Err(ureq::Error::StatusCode(401)) => return Err(ApiError::Unauthorized),
                Err(ureq::Error::StatusCode(403)) => {
                    return Err(ApiError::Other(
                        "Spotify refused this request (403). Check that your Spotify account \
                         is added as a user of your developer app."
                            .into(),
                    ));
                }
                Err(ureq::Error::StatusCode(404)) => {
                    return Err(ApiError::Other("Not found on Spotify (404).".into()));
                }
                Err(ureq::Error::StatusCode(429)) => {
                    return Err(ApiError::Other(
                        "Spotify rate limit reached. Try again in a minute.".into(),
                    ));
                }
                Err(e) => return Err(ApiError::Other(format!("Network error: {e}"))),
            }
        }
        Err(ApiError::Unauthorized)
    }

    fn get(&mut self, path_or_url: &str) -> Result<Value> {
        let url = if path_or_url.starts_with("http") {
            path_or_url.to_owned()
        } else {
            format!("{API}{path_or_url}")
        };
        self.request("GET", &url, None)
    }

    /// Follows `next` links, collecting `items`, up to `max` entries.
    fn paged(&mut self, first: &str, max: usize) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        let mut next = Some(first.to_owned());
        while let Some(url) = next.take() {
            let page = self.get(&url)?;
            if let Some(items) = page.get("items").and_then(Value::as_array) {
                out.extend(items.iter().cloned());
            }
            if out.len() >= max {
                out.truncate(max);
                break;
            }
            next = page.get("next").and_then(Value::as_str).map(str::to_owned);
        }
        Ok(out)
    }

    pub fn me(&mut self) -> Result<String> {
        let v = self.get("/me")?;
        let name = s(&v, "display_name");
        Ok(if name.is_empty() { s(&v, "id") } else { name })
    }

    pub fn my_playlists(&mut self) -> Result<Vec<Playlist>> {
        Ok(self
            .paged("/me/playlists?limit=50", 1000)?
            .iter()
            .filter_map(parse_playlist)
            .collect())
    }

    pub fn liked_songs(&mut self) -> Result<TrackList> {
        let items = self.paged("/me/tracks?limit=50", MAX_LIST_TRACKS)?;
        let tracks: Vec<Track> = items
            .iter()
            .filter_map(|i| i.get("track").or_else(|| i.get("item")))
            .filter_map(|t| parse_track(t, None))
            .collect();
        Ok(TrackList {
            title: "Liked Songs".into(),
            subtitle: format!("{} songs", tracks.len()),
            image: None,
            context_uri: None,
            tracks,
            note: None,
        })
    }

    pub fn playlist(&mut self, id: &str) -> Result<TrackList> {
        let meta = self.get(&format!("/playlists/{id}"))?;
        let info = parse_playlist(&meta).unwrap_or_default();
        let mut note = None;
        let tracks = match self.paged(&format!("/playlists/{id}/items?limit=50"), MAX_LIST_TRACKS) {
            Ok(items) => items
                .iter()
                .filter_map(|i| i.get("item").or_else(|| i.get("track")))
                .filter_map(|t| parse_track(t, None))
                .collect(),
            Err(ApiError::Unauthorized) => return Err(ApiError::Unauthorized),
            Err(_) => {
                note = Some(
                    "Spotify only shares the song list of playlists you own or collaborate \
                     on. You can still press Play to hear this playlist."
                        .to_owned(),
                );
                Vec::new()
            }
        };
        let count = info.total.map(|t| t as usize).unwrap_or(tracks.len());
        Ok(TrackList {
            title: info.name,
            subtitle: format!("{} · {} songs", info.owner, count),
            image: image(&meta, 200),
            context_uri: Some(info.uri),
            tracks,
            note,
        })
    }

    pub fn album(&mut self, id: &str) -> Result<TrackList> {
        let v = self.get(&format!("/albums/{id}"))?;
        let album = parse_album(&v);
        let mut items: Vec<Value> = v
            .get("tracks")
            .and_then(|t| t.get("items"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(next) = v.get("tracks").and_then(|t| t.get("next")).and_then(Value::as_str) {
            items.extend(self.paged(next, MAX_LIST_TRACKS)?);
        }
        let tracks: Vec<Track> = items.iter().filter_map(|t| parse_track(t, Some(&album))).collect();
        Ok(TrackList {
            subtitle: format!("{} · {} · {} songs", album.artists, album.year, tracks.len()),
            title: album.name,
            image: image(&v, 200),
            context_uri: Some(album.uri),
            tracks,
            note: None,
        })
    }

    pub fn artist_albums(&mut self, id: &str) -> Result<Vec<Album>> {
        Ok(self
            .paged(
                &format!("/artists/{id}/albums?include_groups=album,single&limit=10"),
                60,
            )?
            .iter()
            .map(parse_album)
            .collect())
    }

    pub fn search(&mut self, query: &str) -> Result<SearchResults> {
        let v = self.get(&format!(
            "/search?q={}&type=track,album,artist,playlist&limit={SEARCH_LIMIT}",
            urlencoding::encode(query)
        ))?;
        let items = |key: &str| -> Vec<Value> {
            v.get(key)
                .and_then(|x| x.get("items"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        Ok(SearchResults {
            tracks: items("tracks").iter().filter_map(|t| parse_track(t, None)).collect(),
            albums: items("albums").iter().filter(|a| !a.is_null()).map(parse_album).collect(),
            artists: items("artists").iter().filter(|a| !a.is_null()).map(parse_artist).collect(),
            playlists: items("playlists").iter().filter_map(parse_playlist).collect(),
        })
    }

    /// Finds the Spotify Connect device id of our Soloist instance by name.
    pub fn find_device(&mut self, name: &str) -> Result<Option<String>> {
        let v = self.get("/me/player/devices")?;
        Ok(v.get("devices")
            .and_then(Value::as_array)
            .and_then(|d| {
                d.iter()
                    .find(|x| s(x, "name").eq_ignore_ascii_case(name))
                    .map(|x| s(x, "id"))
            })
            .filter(|id| !id.is_empty()))
    }

    /// Starts `context_uri` at `track_uri` on the given device.
    pub fn play_in_context(&mut self, device_id: &str, context_uri: &str, track_uri: &str) -> Result<()> {
        self.request(
            "PUT",
            &format!("{API}/me/player/play?device_id={}", urlencoding::encode(device_id)),
            Some(json!({ "context_uri": context_uri, "offset": { "uri": track_uri } })),
        )
        .map(|_| ())
    }

    /// Plays an explicit list of tracks starting at `offset` (used for Liked Songs).
    pub fn play_uris(&mut self, device_id: &str, uris: &[String], offset: usize) -> Result<()> {
        self.request(
            "PUT",
            &format!("{API}/me/player/play?device_id={}", urlencoding::encode(device_id)),
            Some(json!({ "uris": uris, "offset": { "position": offset } })),
        )
        .map(|_| ())
    }
}

pub fn log(msg: &str) {
    eprintln!("[rust_spot] {msg}");
}
