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
            .user_agent(concat!("rust_spot/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    })
}

#[derive(Debug, Clone, Default)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
    /// (name, uri) per artist, for clickable artist links.
    pub artist_list: Vec<(String, String)>,
    pub album: String,
    pub album_uri: Option<String>,
    pub duration_ms: u64,
    pub image: Option<String>,
    /// When it was added to a playlist / Liked Songs (ISO 8601), if known.
    pub added_at: String,
}

/// What a card or tile on Home represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Playlist,
    Album,
    Artist,
    Show,
    Track,
    Liked,
    /// A playlist the user pinned by link (may not be readable via the API).
    Pin,
}

/// A generic card: playlist, album, artist, podcast, track...
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub uri: String,
    pub title: String,
    pub subtitle: String,
    pub image: Option<String>,
    /// (name, uri) of the artists named at the end of `subtitle`, so cards
    /// can make each name a link.
    pub links: Vec<(String, String)>,
    /// (name, uri) of a song's album, so its title can link there.
    pub album: Option<(String, String)>,
}

/// Everything shown on Home besides the user's playlists.
#[derive(Debug, Clone, Default)]
pub struct Home {
    /// Playlists/albums/artists the user played recently ("Jump back in").
    pub recent_contexts: Vec<Item>,
    pub recent_tracks: Vec<Track>,
    pub top_tracks: Vec<Track>,
    pub top_artists: Vec<Item>,
    pub albums: Vec<Item>,
    pub followed: Vec<Item>,
    pub shows: Vec<Item>,
}

#[derive(Debug, Clone, Default)]
pub struct Playlist {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub owner: String,
    pub image: Option<String>,
    pub total: Option<u64>,
    pub owner_id: String,
    pub collaborative: bool,
    /// True when the signed-in user can add songs (they own it or collaborate).
    pub editable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Album {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub artist_list: Vec<(String, String)>,
    pub image: Option<String>,
    pub year: String,
    /// "album", "single" or "compilation".
    pub album_type: String,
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
    /// (name, uri) of the artists at the start of `subtitle` (albums), shown as links.
    pub links: Vec<(String, String)>,
}

pub struct Api {
    client_id: String,
    token: Token,
    user_id: String,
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

/// Picks the largest image (Spotify usually offers 640, 300 and 64 px).
/// The image thread downsizes it to what's on screen, so art stays sharp.
fn image(v: &Value, _min: u64) -> Option<String> {
    let imgs = v.get("images")?.as_array()?;
    imgs.iter()
        .filter_map(|img| {
            let url = img.get("url")?.as_str()?;
            let w = img.get("width").and_then(Value::as_u64).unwrap_or(0);
            Some((w, url))
        })
        .max_by_key(|(w, _)| *w)
        .map(|(_, u)| u.to_owned())
}

/// (name, uri) of each artist.
fn artist_list(v: &Value) -> Vec<(String, String)> {
    v.get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|x| (s(x, "name"), s(x, "uri")))
                .filter(|(n, _)| !n.is_empty())
                .collect()
        })
        .unwrap_or_default()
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
        artist_list: artist_list(v),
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
        added_at: String::new(),
    })
}

/// Parses a playlist/library entry: `{added_at, item|track: {...}}`.
fn parse_entry(i: &Value) -> Option<Track> {
    let t = i.get("item").or_else(|| i.get("track"))?;
    let mut track = parse_track(t, None)?;
    track.added_at = s(i, "added_at");
    Some(track)
}

impl Playlist {
    pub fn item(&self) -> Item {
        Item {
            kind: Kind::Playlist,
            id: self.id.clone(),
            uri: self.uri.clone(),
            title: self.name.clone(),
            subtitle: format!("By {}", self.owner),
            image: self.image.clone(),
            links: Vec::new(),
            album: None,
        }
    }
}

impl Album {
    pub fn item(&self) -> Item {
        Item {
            kind: Kind::Album,
            id: self.id.clone(),
            uri: self.uri.clone(),
            title: self.name.clone(),
            subtitle: if self.year.is_empty() {
                self.artists.clone()
            } else {
                format!("{} · {}", self.year, self.artists)
            },
            image: self.image.clone(),
            links: self.artist_list.clone(),
            album: None,
        }
    }
}

impl Artist {
    pub fn item(&self) -> Item {
        Item {
            kind: Kind::Artist,
            id: self.id.clone(),
            uri: self.uri.clone(),
            title: self.name.clone(),
            subtitle: "Artist".into(),
            image: self.image.clone(),
            links: Vec::new(),
            album: None,
        }
    }
}

fn id_of(uri: &str) -> String {
    uri.rsplit(':').next().unwrap_or_default().to_owned()
}

fn parse_show(v: &Value) -> Option<Item> {
    if v.is_null() {
        return None;
    }
    Some(Item {
        kind: Kind::Show,
        id: s(v, "id"),
        uri: s(v, "uri"),
        title: s(v, "name"),
        subtitle: "Podcast".into(),
        image: image(v, 64),
        links: Vec::new(),
        album: None,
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
        owner_id: v.get("owner").map(|o| s(o, "id")).unwrap_or_default(),
        collaborative: v.get("collaborative").and_then(Value::as_bool).unwrap_or(false),
        editable: false,
    })
}

fn parse_album(v: &Value) -> Album {
    Album {
        id: s(v, "id"),
        uri: s(v, "uri"),
        name: s(v, "name"),
        artists: artist_names(v),
        artist_list: artist_list(v),
        image: image(v, 64),
        year: s(v, "release_date").chars().take(4).collect(),
        album_type: s(v, "album_type"),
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
        Self { client_id, token, user_id: String::new() }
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
                ("POST", Some(b)) => http().post(url).header("Authorization", &auth).send_json(b),
                ("DELETE", _) => http().delete(url).header("Authorization", &auth).call(),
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
    /// Follows `next` links from `first`, reading at most `max` items, and
    /// converts each page with `parse` as it arrives. Only one page of raw
    /// JSON is held at a time, which keeps peak memory low for big playlists.
    fn paged<T>(&mut self, first: &str, max: usize, mut parse: impl FnMut(&Value) -> Option<T>) -> Result<Vec<T>> {
        let mut out = Vec::new();
        let mut seen = 0;
        let mut next = Some(first.to_owned());
        while let Some(url) = next.take() {
            let page = self.get(&url)?;
            if let Some(items) = page.get("items").and_then(Value::as_array) {
                let take = items.len().min(max - seen);
                seen += take;
                out.extend(items[..take].iter().filter_map(&mut parse));
            }
            if seen >= max {
                break;
            }
            next = page.get("next").and_then(Value::as_str).map(str::to_owned);
        }
        out.shrink_to_fit();
        Ok(out)
    }

    pub fn me(&mut self) -> Result<String> {
        let v = self.get("/me")?;
        self.user_id = s(&v, "id");
        let name = s(&v, "display_name");
        Ok(if name.is_empty() { s(&v, "id") } else { name })
    }

    pub fn my_playlists(&mut self) -> Result<Vec<Playlist>> {
        let me = self.user_id.clone();
        let mut lists = self.paged("/me/playlists?limit=50", 1000, parse_playlist)?;
        for p in &mut lists {
            p.editable = p.collaborative || (!me.is_empty() && p.owner_id == me);
        }
        Ok(lists)
    }

    /// Adds one song or episode to the end of a playlist.
    pub fn add_to_playlist(&mut self, playlist_id: &str, uri: &str) -> Result<()> {
        self.request(
            "POST",
            &format!("{API}/playlists/{}/items", urlencoding::encode(playlist_id)),
            Some(json!({ "uris": [uri] })),
        )
        .map(|_| ())
    }

    /// The last 50 songs played on this account, newest first. A song
    /// played several times in a row is listed once.
    pub fn recently_played(&mut self) -> Result<Vec<Track>> {
        let v = self.get("/me/player/recently-played?limit=50")?;
        let mut out: Vec<Track> = Vec::new();
        for it in v.get("items").and_then(Value::as_array).into_iter().flatten() {
            if let Some(t) = it.get("track").and_then(|t| parse_track(t, None))
                && out.last().is_none_or(|l| l.uri != t.uri)
            {
                out.push(t);
            }
        }
        Ok(out)
    }

    pub fn liked_songs(&mut self) -> Result<TrackList> {
        let tracks = self.paged("/me/tracks?limit=50", MAX_LIST_TRACKS, parse_entry)?;
        Ok(TrackList {
            title: "Liked Songs".into(),
            subtitle: format!("{} songs", tracks.len()),
            image: None,
            context_uri: None,
            tracks,
            note: None,
            links: Vec::new(),
        })
    }

    pub fn playlist(&mut self, id: &str) -> Result<TrackList> {
        let meta = self.get(&format!("/playlists/{id}"))?;
        let info = parse_playlist(&meta).unwrap_or_default();
        let mut note = None;
        let tracks = match self.paged(&format!("/playlists/{id}/items?limit=50"), MAX_LIST_TRACKS, parse_entry) {
            Ok(tracks) => tracks,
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
            links: Vec::new(),
        })
    }

    pub fn album(&mut self, id: &str) -> Result<TrackList> {
        let v = self.get(&format!("/albums/{id}"))?;
        let album = parse_album(&v);
        let mut tracks: Vec<Track> = v
            .get("tracks")
            .and_then(|t| t.get("items"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|t| parse_track(t, Some(&album))).collect())
            .unwrap_or_default();
        if let Some(next) = v.get("tracks").and_then(|t| t.get("next")).and_then(Value::as_str) {
            tracks.extend(self.paged(next, MAX_LIST_TRACKS, |t| parse_track(t, Some(&album)))?);
        }
        Ok(TrackList {
            subtitle: format!("{} · {} · {} songs", album.artists, album.year, tracks.len()),
            title: album.name,
            image: image(&v, 200),
            context_uri: Some(album.uri),
            tracks,
            note: None,
            links: album.artist_list,
        })
    }

    pub fn artist_albums(&mut self, id: &str) -> Result<Vec<Album>> {
        self.paged(&format!("/artists/{id}/albums?include_groups=album,single&limit=10"), 60, |a| {
            Some(parse_album(a))
        })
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

    /// Gathers everything for Home. Each section is best-effort: if Spotify
    /// refuses one (e.g. a restricted endpoint), that section is just empty.
    pub fn home(&mut self, my_playlists: &[Playlist]) -> Result<Home> {
        let mut home = Home::default();
        let mut first_err: Option<ApiError> = None;
        let mut note = |e: ApiError| {
            log(&format!("home section failed: {e}"));
            if matches!(e, ApiError::Unauthorized) {
                first_err = Some(e);
            }
        };

        match self.get("/me/player/recently-played?limit=50") {
            Ok(v) => {
                let items = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                let mut seen_tracks = std::collections::HashSet::new();
                let mut seen_ctx = std::collections::HashSet::new();
                for it in &items {
                    let Some(t) = it.get("track") else { continue };
                    if let Some(track) = parse_track(t, None)
                        && seen_tracks.insert(track.uri.clone())
                        && home.recent_tracks.len() < 20
                    {
                        home.recent_tracks.push(track);
                    }
                    let Some(ctx) = it.get("context").filter(|c| !c.is_null()) else { continue };
                    let uri = s(ctx, "uri");
                    if uri.is_empty() || !seen_ctx.insert(uri.clone()) || home.recent_contexts.len() >= 12 {
                        continue;
                    }
                    let kind = s(ctx, "type");
                    let item = match kind.as_str() {
                        "album" => t.get("album").map(|a| parse_album(a).item()),
                        "playlist" => my_playlists
                            .iter()
                            .find(|p| p.uri == uri)
                            .map(Playlist::item)
                            .or_else(|| {
                                self.get(&format!("/playlists/{}", id_of(&uri)))
                                    .ok()
                                    .and_then(|m| parse_playlist(&m))
                                    .map(|p| p.item())
                            }),
                        "artist" => self
                            .get(&format!("/artists/{}", id_of(&uri)))
                            .ok()
                            .map(|a| parse_artist(&a).item()),
                        "collection" => Some(Item {
                            kind: Kind::Liked,
                            uri,
                            title: "Liked Songs".into(),
                            subtitle: "Playlist".into(),
                            ..Default::default()
                        }),
                        "show" => self
                            .get(&format!("/shows/{}", id_of(&uri)))
                            .ok()
                            .and_then(|v| parse_show(&v)),
                        _ => None,
                    };
                    if let Some(i) = item {
                        home.recent_contexts.push(i);
                    }
                }
            }
            Err(e) => note(e),
        }
        match self.get("/me/top/tracks?time_range=short_term&limit=20") {
            Ok(v) => {
                home.top_tracks = v
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|t| parse_track(t, None)).collect())
                    .unwrap_or_default()
            }
            Err(e) => note(e),
        }
        match self.get("/me/top/artists?time_range=medium_term&limit=20") {
            Ok(v) => {
                home.top_artists = v
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter(|x| !x.is_null()).map(|x| parse_artist(x).item()).collect())
                    .unwrap_or_default()
            }
            Err(e) => note(e),
        }
        match self.get("/me/albums?limit=50") {
            Ok(v) => {
                home.albums = v
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.get("album"))
                            .map(|x| parse_album(x).item())
                            .collect()
                    })
                    .unwrap_or_default()
            }
            Err(e) => note(e),
        }
        match self.get("/me/following?type=artist&limit=50") {
            Ok(v) => {
                home.followed = v
                    .get("artists")
                    .and_then(|a| a.get("items"))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter(|x| !x.is_null()).map(|x| parse_artist(x).item()).collect())
                    .unwrap_or_default()
            }
            Err(e) => note(e),
        }
        match self.get("/me/shows?limit=50") {
            Ok(v) => {
                home.shows = v
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|x| x.get("show")).filter_map(parse_show).collect())
                    .unwrap_or_default()
            }
            Err(e) => note(e),
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(home),
        }
    }

    /// A podcast's episodes as a track list (newest first).
    pub fn show(&mut self, id: &str) -> Result<TrackList> {
        let meta = self.get(&format!("/shows/{id}"))?;
        let show = parse_show(&meta).unwrap_or_default();
        let tracks = self.paged(&format!("/shows/{id}/episodes?limit=50"), 200, |e| {
            if e.is_null() {
                return None;
            }
            let mut t = parse_track(e, None)?;
            t.artists = show.title.clone();
            t.album = show.title.clone();
            t.added_at = s(e, "release_date");
            t.image = t.image.or_else(|| show.image.clone());
            Some(t)
        })?;
        Ok(TrackList {
            title: show.title,
            subtitle: format!("Podcast · {} episodes", tracks.len()),
            image: image(&meta, 200),
            context_uri: Some(show.uri),
            tracks,
            note: None,
            links: Vec::new(),
        })
    }

    /// An artist's name and image.
    pub fn artist(&mut self, id: &str) -> Result<Item> {
        Ok(parse_artist(&self.get(&format!("/artists/{id}"))?).item())
    }

    /// An artist's popular songs. Uses Spotify's top-tracks list when the app
    /// is allowed it, otherwise the best search matches credited to them.
    pub fn artist_top_tracks(&mut self, id: &str, name: &str) -> Vec<Track> {
        let uri = format!("spotify:artist:{id}");
        let from_top = self
            .get(&format!("/artists/{id}/top-tracks?market=from_token"))
            .map(|v| {
                v.get("tracks")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|t| parse_track(t, None)).collect::<Vec<_>>())
                    .unwrap_or_default()
            });
        match from_top {
            Ok(t) if !t.is_empty() => return t,
            Ok(_) => {}
            Err(e) => log(&format!("top-tracks unavailable, using search: {e}")),
        }
        let q = format!("artist:\"{name}\"");
        self.get(&format!("/search?q={}&type=track&limit=10", urlencoding::encode(&q)))
            .map(|v| {
                v.get("tracks")
                    .and_then(|x| x.get("items"))
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|t| parse_track(t, None))
                            .filter(|t| t.artist_list.iter().any(|(_, u)| *u == uri))
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Playlists that feature an artist (a playlist search for their name).
    pub fn artist_playlists(&mut self, name: &str) -> Vec<Item> {
        self.get(&format!("/search?q={}&type=playlist&limit=10", urlencoding::encode(name)))
            .map(|v| {
                v.get("playlists")
                    .and_then(|x| x.get("items"))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(parse_playlist).map(|p| p.item()).collect())
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Whether `uri` is in the user's library (Liked Songs for tracks).
    pub fn is_saved(&mut self, uri: &str) -> Result<bool> {
        let v = self.get(&format!("/me/library/contains?uris={}", urlencoding::encode(uri)))?;
        Ok(v.as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }

    pub fn set_saved(&mut self, uri: &str, saved: bool) -> Result<()> {
        let url = format!("{API}/me/library?uris={}", urlencoding::encode(uri));
        self.request(if saved { "PUT" } else { "DELETE" }, &url, None).map(|_| ())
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
