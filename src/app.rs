//! Application state, background-event handling and actions.
//! Drawing lives in `ui.rs`.

use crate::api::{Home, Item, Kind, Playlist, SearchResults, Track, TrackList};
use crate::config::{self, Config, Pin};
use crate::soloist::{self, PlayerState, Soloist};
use crate::theme;
use crate::worker::{self, ArtistPage, ImageReq, ImageRes, Request, Response};
use eframe::egui::{self, Color32, TextureHandle};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

/// Cover-art texture budget. A 64 px thumbnail is 16 KB and a full-size
/// 640 px cover 1.6 MB, so this still holds a few hundred thumbnails.
const TEXTURE_BUDGET_BYTES: usize = 16 * 1024 * 1024;
/// Cover art that hasn't been on screen for this long is dropped.
const TEXTURE_IDLE: Duration = Duration::from_secs(90);
const MAX_CACHED_LISTS: usize = 6;
/// Hand unused pages back to Windows this long after start-up...
const TRIM_AFTER_START: Duration = Duration::from_secs(15);
/// ...this long after a burst of cover art finishes loading...
const TRIM_AFTER_IMAGES: Duration = Duration::from_secs(4);
/// ...but no more often than this (leaving the window always trims).
const TRIM_MIN_GAP: Duration = Duration::from_secs(30);

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Home,
    Search,
    Liked,
    Playlist(String),
    Album(String),
    Artist { id: String, name: String },
    Show(String),
    /// "Show all" for a Home section.
    Section(Section),
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    JumpBackIn,
    Pinned,
    OnRepeat,
    RecentlyPlayed,
    TopArtists,
    Playlists,
    Albums,
    Followed,
    Podcasts,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::JumpBackIn => "Jump back in",
            Section::Pinned => "Pinned",
            Section::OnRepeat => "On repeat",
            Section::RecentlyPlayed => "Recently played",
            Section::TopArtists => "Your top artists",
            Section::Playlists => "Your playlists",
            Section::Albums => "Your albums",
            Section::Followed => "Artists you follow",
            Section::Podcasts => "Your podcasts",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HomeFilter {
    All,
    Music,
    Podcasts,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibFilter {
    Playlists,
    Albums,
    Artists,
    Podcasts,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RightPanel {
    NowPlaying,
    Queue,
    /// The queue panel's "Recently played" tab.
    Recent,
}

/// When the sleep timer pauses playback.
#[derive(Clone, PartialEq, Debug)]
pub enum Sleep {
    At(Instant),
    /// At the end of this song.
    EndOf(String),
}

#[derive(PartialEq)]
pub enum Auth {
    Unknown,
    NeedSignIn,
    SigningIn,
    SignedIn(String),
}

enum Slot {
    Loading,
    Ready(TextureHandle, usize),
    Failed,
}

struct Tex {
    slot: Slot,
    last_used: u64,
    used_at: Instant,
}

pub struct RustSpot {
    pub cfg: Config,
    pub draft: Config,
    pub settings_msg: Option<(String, bool)>,

    // Spotify Web API (browsing).
    api_tx: Sender<Request>,
    api_rx: Receiver<Response>,
    pub auth: Auth,
    pub playlists: Vec<Playlist>,
    pub playlists_loading: bool,
    pub home: Option<Home>,
    pub home_loading: bool,
    pub home_filter: HomeFilter,
    pub lib_filter: Option<LibFilter>,
    pub lists: HashMap<String, TrackList>,
    list_order: Vec<String>,
    pub loading: HashSet<String>,
    pub artists: HashMap<String, ArtistPage>,
    /// Artist name and picture by URI, for the Now Playing panel.
    pub artist_info: HashMap<String, Item>,
    checked_artist_for: String,
    pub selected_row: Option<(String, usize)>,
    /// Play this list as soon as it finishes loading (e.g. Liked Songs' play button).
    pending_play: Option<String>,

    // Search.
    pub query: String,
    query_changed: Option<Instant>,
    pub search: Option<(String, SearchResults)>,
    pub searching: bool,
    pub focus_search: bool,

    // Soloist (playback).
    pub soloist: Option<Soloist>,
    soloist_rx: Option<Receiver<soloist::Event>>,
    pub player: PlayerState,
    pub soloist_status: String,
    pub seek_drag: Option<f32>,
    pub volume_drag: Option<f32>,
    pub pre_mute_volume: Option<u8>,
    /// Liked state of tracks we've asked about (for the heart button).
    pub saved: HashMap<String, bool>,
    checked_saved_for: String,
    saved_asked: HashSet<String>,
    pub sleep: Option<Sleep>,
    /// Recently played songs for the queue panel, newest first.
    pub recent: Option<Vec<Track>>,
    pub recent_loading: bool,
    recent_due: Option<Instant>,
    recent_track: String,

    // Navigation and layout.
    pub view: View,
    back: Vec<View>,
    forward: Vec<View>,
    pub right_panel: Option<RightPanel>,
    pub pin_dialog: Option<(String, String)>,

    // Images.
    img_tx: Sender<ImageReq>,
    img_rx: Receiver<ImageRes>,
    textures: HashMap<(String, u32), Tex>,
    texture_bytes: usize,
    pub avg_colors: HashMap<String, Color32>,
    pub frame_no: u64,

    pub toast: Option<(String, Instant)>,
    /// Spotify's logo (green, white), loaded on first use. See ui::spotify_logo.
    pub spotify_logos: Option<(TextureHandle, TextureHandle)>,
    /// Automatic updates (see update.rs).
    pub updater: crate::update::Updater,
    /// System tray icon for close-to-tray (see tray.rs).
    tray: crate::tray::TrayState,
    /// Hidden in the tray (window closed with close-to-tray on).
    pub in_tray: bool,
    /// Set by the tray's Quit, so the next close really quits.
    quitting: bool,

    // Memory housekeeping (see mem.rs).
    trim_at: Option<Instant>,
    last_trim: Instant,
    last_idle_sweep: Instant,
    away: bool,
    mem_readout: Option<(Instant, String)>,
    /// Debug-only fake data mode: no Web API calls.
    demo: bool,
}

impl RustSpot {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let cfg = Config::load();
        theme::set_accent(&cfg.accent);
        theme::install(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let (api_tx, api_rx) = worker::spawn_api(move || ctx.request_repaint());
        let ctx = cc.egui_ctx.clone();
        let (img_tx, img_rx) = worker::spawn_images(move || ctx.request_repaint());

        let mut app = Self {
            draft: cfg.clone(),
            right_panel: cfg.show_now_playing.then_some(RightPanel::NowPlaying),
            cfg,
            settings_msg: None,
            api_tx,
            api_rx,
            auth: Auth::Unknown,
            playlists: Vec::new(),
            playlists_loading: false,
            home: None,
            home_loading: false,
            home_filter: HomeFilter::All,
            lib_filter: None,
            lists: HashMap::new(),
            list_order: Vec::new(),
            loading: Default::default(),
            artists: HashMap::new(),
            artist_info: HashMap::new(),
            checked_artist_for: String::new(),
            selected_row: None,
            pending_play: None,
            query: String::new(),
            query_changed: None,
            search: None,
            searching: false,
            focus_search: false,
            soloist: None,
            soloist_rx: None,
            player: PlayerState::default(),
            soloist_status: "Not started".into(),
            seek_drag: None,
            volume_drag: None,
            pre_mute_volume: None,
            saved: HashMap::new(),
            checked_saved_for: String::new(),
            saved_asked: HashSet::new(),
            sleep: None,
            recent: None,
            recent_loading: false,
            recent_due: None,
            recent_track: String::new(),
            view: View::Home,
            back: Vec::new(),
            forward: Vec::new(),
            pin_dialog: None,
            img_tx,
            img_rx,
            textures: HashMap::new(),
            texture_bytes: 0,
            avg_colors: HashMap::new(),
            frame_no: 0,
            toast: None,
            spotify_logos: None,
            updater: crate::update::Updater::idle(),
            tray: crate::tray::TrayState::new(),
            in_tray: false,
            quitting: false,
            trim_at: Some(Instant::now() + TRIM_AFTER_START),
            last_trim: Instant::now().checked_sub(TRIM_MIN_GAP).unwrap_or_else(Instant::now),
            last_idle_sweep: Instant::now(),
            away: false,
            mem_readout: None,
            demo: false,
        };
        #[cfg(any(debug_assertions, feature = "demo"))]
        if std::env::var_os("RUST_SPOT_DEMO").is_some() {
            app.demo = true;
            app.auth = Auth::SignedIn("Demo".into());
            app.start_services(&cc.egui_ctx);
            app.playlists = crate::demo::playlists();
            app.home = Some(crate::demo::home());
            for p in &app.playlists {
                app.lists.insert(format!("playlist:{}", p.id), crate::demo::list());
            }
            app.lists.insert("liked".into(), crate::demo::list());
            app.recent = Some((40..52).map(crate::demo::track).collect());
            if std::env::var_os("RUST_SPOT_DEMO_PLAYING").is_some() {
                let (item, upcoming) = crate::demo::now_playing();
                app.player.item = Some(item);
                app.player.upcoming = upcoming;
            }
            let page = crate::demo::artist_page();
            app.lists.insert("top:artist:a1".into(), TrackList { tracks: page.top.clone(), ..Default::default() });
            app.artist_info.insert(page.artist.uri.clone(), page.artist.clone());
            app.artists.insert("artist:a1".into(), page);
            if let Ok(v) = std::env::var("RUST_SPOT_DEMO_VIEW") {
                app.view = match v.as_str() {
                    "playlist" => View::Playlist("p0".into()),
                    "search" => View::Search,
                    "settings" => View::Settings,
                    "artist" => View::Artist { id: "a1".into(), name: "The Example Band".into() },
                    _ => View::Home,
                };
            }
            return app;
        }
        app.check_for_updates(&cc.egui_ctx);
        if app.cfg.is_complete() {
            app.start_services(&cc.egui_ctx);
        } else {
            app.view = View::Settings;
            app.auth = Auth::NeedSignIn;
        }
        app
    }

    pub fn check_for_updates(&mut self, ctx: &egui::Context) {
        let c = ctx.clone();
        self.updater.check(move || c.request_repaint());
    }

    /// Installs a downloaded update and restarts into the new version.
    pub fn restart_to_update(&mut self, ctx: &egui::Context) {
        let had_soloist = self.soloist.is_some();
        if let Some(s) = self.soloist.take() {
            s.shutdown();
        }
        // On success this doesn't return: the updater installs and relaunches.
        if let Err(e) = self.updater.restart_now() {
            self.toast(format!("Couldn't install the update: {e}"));
            if had_soloist {
                self.start_services(ctx);
            }
        }
    }

    pub fn start_services(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.soloist.take() {
            s.shutdown();
        }
        self.player = PlayerState::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let c = ctx.clone();
        self.soloist = Some(Soloist::start(&self.cfg, tx, move || c.request_repaint()));
        self.soloist_rx = Some(rx);
        self.soloist_status = "Starting Soloist…".into();
        if matches!(self.auth, Auth::Unknown | Auth::NeedSignIn) {
            self.auth = Auth::Unknown;
            self.api(Request::Restore { client_id: self.cfg.client_id.trim().to_owned() });
        }
    }

    pub fn api(&self, r: Request) {
        if self.demo {
            return;
        }
        let _ = self.api_tx.send(r);
    }

    pub fn sign_in(&mut self) {
        self.auth = Auth::SigningIn;
        self.api(Request::SignIn { client_id: self.cfg.client_id.trim().to_owned() });
    }

    pub fn sign_out(&mut self) {
        self.api(Request::SignOut);
        self.playlists.clear();
        self.lists.clear();
        self.list_order.clear();
        self.home = None;
        self.artists.clear();
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn save_cfg(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.toast(format!("Couldn't save settings: {e}"));
        }
        self.draft.pins = self.cfg.pins.clone();
        self.draft.library_collapsed = self.cfg.library_collapsed;
        self.draft.show_now_playing = self.cfg.show_now_playing;
        self.draft.close_to_tray = self.cfg.close_to_tray;
        self.draft.accent = self.cfg.accent.clone();
    }

    pub fn device_name(&self) -> String {
        if self.player.device_name.is_empty() {
            self.cfg.device_name.trim().to_owned()
        } else {
            self.player.device_name.clone()
        }
    }

    pub fn signed_in(&self) -> bool {
        matches!(self.auth, Auth::SignedIn(_))
    }

    // -----------------------------------------------------------------------
    // Navigation

    pub fn navigate(&mut self, v: View) {
        if v != self.view {
            self.back.push(std::mem::replace(&mut self.view, v));
            self.forward.clear();
            self.ensure_loaded();
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn go_back(&mut self) {
        if let Some(v) = self.back.pop() {
            self.forward.push(std::mem::replace(&mut self.view, v));
            self.ensure_loaded();
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(v) = self.forward.pop() {
            self.back.push(std::mem::replace(&mut self.view, v));
            self.ensure_loaded();
        }
    }

    pub fn view_key(&self) -> Option<String> {
        match &self.view {
            View::Liked => Some("liked".into()),
            View::Playlist(id) => Some(format!("playlist:{id}")),
            View::Album(id) => Some(format!("album:{id}")),
            View::Artist { id, .. } => Some(format!("artist:{id}")),
            View::Show(id) => Some(format!("show:{id}")),
            _ => None,
        }
    }

    pub fn ensure_loaded(&mut self) {
        if !self.signed_in() {
            return;
        }
        if matches!(self.view, View::Home | View::Section(_)) && self.home.is_none() && !self.home_loading {
            self.load_home();
        }
        let Some(key) = self.view_key() else { return };
        if self.lists.contains_key(&key) || self.artists.contains_key(&key) || self.loading.contains(&key) {
            return;
        }
        self.loading.insert(key);
        let req = match self.view.clone() {
            View::Liked => Request::LoadLiked,
            View::Playlist(id) => Request::LoadPlaylist(id),
            View::Album(id) => Request::LoadAlbum(id),
            View::Artist { id, name } => Request::LoadArtist { id, name },
            View::Show(id) => Request::LoadShow(id),
            _ => return,
        };
        self.api(req);
    }

    pub fn load_home(&mut self) {
        self.home_loading = true;
        self.api(Request::LoadHome(self.playlists.clone()));
    }

    /// Opens what a card represents.
    pub fn open_item(&mut self, item: &Item) {
        match item.kind {
            Kind::Playlist => self.navigate(View::Playlist(item.id.clone())),
            Kind::Album => self.navigate(View::Album(item.id.clone())),
            Kind::Artist => self.navigate(View::Artist { id: item.id.clone(), name: item.title.clone() }),
            Kind::Show => self.navigate(View::Show(item.id.clone())),
            Kind::Liked => self.navigate(View::Liked),
            Kind::Track | Kind::Pin => self.play_item(item),
        }
    }

    /// The card's play button.
    pub fn play_item(&mut self, item: &Item) {
        match item.kind {
            Kind::Liked => {
                if self.lists.contains_key("liked") {
                    self.play_list("liked");
                } else {
                    self.pending_play = Some("liked".into());
                    self.navigate(View::Liked);
                }
            }
            _ => {
                let uri = item.uri.clone();
                self.play_uri(&uri);
            }
        }
    }

    pub fn open_uri(&mut self, uri: &str, name: &str) {
        let mut parts = uri.splitn(3, ':');
        let (_, kind, id) = (parts.next(), parts.next(), parts.next().unwrap_or_default().to_owned());
        match kind {
            Some("album") => self.navigate(View::Album(id)),
            Some("playlist") => self.navigate(View::Playlist(id)),
            Some("artist") => self.navigate(View::Artist { id, name: name.to_owned() }),
            Some("show") => self.navigate(View::Show(id)),
            Some("collection") | Some("user") => self.navigate(View::Liked),
            _ => {}
        }
    }

    pub fn add_pin(&mut self, link: &str, name: &str) -> Result<(), String> {
        let uri = config::parse_spotify_link(link)
            .ok_or("That doesn't look like a Spotify link. Copy it with Share > Copy link.")?;
        if self.cfg.pins.iter().any(|p| p.uri == uri) {
            return Err("That's already pinned.".into());
        }
        let kind = uri.split(':').nth(1).unwrap_or("playlist");
        let name = if name.trim().is_empty() {
            format!("Pinned {kind}")
        } else {
            name.trim().to_owned()
        };
        self.cfg.pins.push(Pin { uri, name });
        self.save_cfg();
        Ok(())
    }

    pub fn remove_pin(&mut self, uri: &str) {
        self.cfg.pins.retain(|p| p.uri != uri);
        self.save_cfg();
    }

    pub fn pin_items(&self) -> Vec<Item> {
        self.cfg
            .pins
            .iter()
            .map(|p| Item {
                kind: Kind::Pin,
                id: p.uri.rsplit(':').next().unwrap_or_default().to_owned(),
                uri: p.uri.clone(),
                title: p.name.clone(),
                subtitle: "Pinned · plays only".into(),
                ..Default::default()
            })
            .collect()
    }

    // -----------------------------------------------------------------------
    // Playback actions

    pub fn play_track_in_list(&mut self, list_key: &str, idx: usize) {
        let Some(list) = self.lists.get(list_key) else { return };
        let Some(track) = list.tracks.get(idx) else { return };
        let device = self.device_name();
        match &list.context_uri {
            Some(ctx_uri) => self.api(Request::PlayInContext {
                device,
                context_uri: ctx_uri.clone(),
                track_uri: track.uri.clone(),
            }),
            None => {
                let uris = list.tracks.iter().map(|t| t.uri.clone()).collect();
                self.api(Request::PlayUris { device, uris, offset: idx });
            }
        }
    }

    pub fn play_list(&mut self, list_key: &str) {
        let Some(list) = self.lists.get(list_key) else { return };
        match &list.context_uri {
            Some(uri) => {
                let uri = uri.clone();
                self.play_uri(&uri);
            }
            None if !list.tracks.is_empty() => self.play_track_in_list(list_key, 0),
            None => {}
        }
    }

    /// Plays a loose list of track URIs (Home's track sections, search results).
    pub fn play_uris(&mut self, uris: Vec<String>, offset: usize) {
        let device = self.device_name();
        self.api(Request::PlayUris { device, uris, offset });
    }

    pub fn play_uri(&mut self, uri: &str) {
        if let Some(s) = &self.soloist {
            s.play_uri(uri);
        }
    }

    /// Plays one song on its own; with Autoplay on in the user's Spotify
    /// settings, Spotify then continues with similar songs (a song radio).
    pub fn start_radio(&mut self, uri: &str, name: &str) {
        if let Some(s) = &self.soloist {
            s.play_uri(uri);
            self.toast(format!("Playing \"{name}\". Autoplay will continue with similar songs."));
        }
    }

    pub fn queue_track(&mut self, uri: &str) {
        if let Some(s) = &self.soloist {
            s.add_to_queue(uri);
            self.toast("Added to queue");
        }
    }

    /// Jumps to the upcoming queue entry at `index` (0 = next song).
    /// Soloist has no "skip to" command, so this skips forward one song at a
    /// time; the songs in between are passed over, as in the Spotify app.
    pub fn jump_in_queue(&mut self, index: usize) {
        if let Some(s) = &self.soloist {
            for _ in 0..=index {
                s.command("skip_next");
            }
            // Show the new order right away instead of the stale list.
            let n = (index + 1).min(self.player.upcoming.len());
            self.player.upcoming.drain(..n);
        }
    }

    pub fn toggle_play(&mut self) {
        if let Some(s) = &self.soloist {
            s.command(if self.player.is_playing() { "pause" } else { "play" });
        }
    }

    /// Asks Spotify (once) whether `uri` is in Liked Songs, for menus.
    pub fn check_saved(&mut self, uri: &str) {
        if uri.starts_with("spotify:track:")
            && !self.saved.contains_key(uri)
            && self.signed_in()
            && self.saved_asked.insert(uri.to_owned())
        {
            self.api(Request::CheckSaved(uri.to_owned()));
        }
    }

    pub fn add_to_playlist(&mut self, p: &Playlist, uri: &str) {
        self.api(Request::AddToPlaylist { playlist_id: p.id.clone(), playlist_name: p.name.clone(), uri: uri.to_owned() });
    }

    pub fn load_recent(&mut self) {
        if self.signed_in() && !self.recent_loading {
            self.recent_loading = true;
            self.api(Request::LoadRecent);
        }
    }

    pub fn set_sleep(&mut self, s: Option<Sleep>) {
        self.toast(match &s {
            None => "Sleep timer turned off".to_owned(),
            Some(Sleep::EndOf(_)) => "Playback will pause at the end of this song".to_owned(),
            Some(Sleep::At(t)) => {
                let mins = (t.saturating_duration_since(Instant::now()).as_secs() + 30) / 60;
                format!("Playback will pause in {}", if mins >= 60 { "1 hour".to_owned() } else { format!("{mins} minutes") })
            }
        });
        self.sleep = s;
    }

    /// "12 min left" style label for the sleep timer menu.
    pub fn sleep_label(&self) -> Option<String> {
        match &self.sleep {
            None => None,
            Some(Sleep::EndOf(_)) => Some("End of song".into()),
            Some(Sleep::At(t)) => {
                let secs = t.saturating_duration_since(Instant::now()).as_secs();
                Some(if secs >= 60 { format!("{} min left", secs.div_ceil(60)) } else { format!("{secs} s left") })
            }
        }
    }

    /// Pauses when the sleep timer runs out, and keeps a repaint scheduled
    /// so it fires while the window is idle.
    fn sleep_tick(&mut self, ctx: &egui::Context) {
        let Some(s) = self.sleep.clone() else { return };
        let fire = match &s {
            Sleep::At(t) => {
                let now = Instant::now();
                if now < *t {
                    ctx.request_repaint_after((*t - now).min(Duration::from_secs(30)));
                }
                now >= *t
            }
            Sleep::EndOf(uri) => {
                let cur = self.player.item.as_ref();
                let changed = cur.is_none_or(|i| &i.uri != uri);
                let left = cur.map(|i| i.duration_ms.saturating_sub(self.player.position_ms())).unwrap_or(0);
                changed || (self.player.is_playing() && left < 600)
            }
        };
        if fire {
            self.sleep = None;
            if self.player.is_playing()
                && let Some(so) = &self.soloist
            {
                so.command("pause");
            }
            self.toast("Sleep timer: playback paused");
        }
    }

    pub fn toggle_saved(&mut self, uri: &str) {
        let now = !self.saved.get(uri).copied().unwrap_or(false);
        self.saved.insert(uri.to_owned(), now);
        self.api(Request::SetSaved { uri: uri.to_owned(), saved: now });
        self.toast(if now { "Added to Liked Songs" } else { "Removed from Liked Songs" });
        self.lists.remove("liked");
        self.list_order.retain(|k| k != "liked");
    }

    // -----------------------------------------------------------------------
    // Background events

    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(v) = self.updater.poll() {
            self.toast(format!("rust_spot {v} is ready. It installs when you close the app, or use Restart now in Settings."));
        }
        while let Ok(r) = self.api_rx.try_recv() {
            match r {
                Response::NeedSignIn => {
                    self.auth = Auth::NeedSignIn;
                    self.recent_loading = false;
                    self.loading.clear();
                    self.home_loading = false;
                }
                Response::SignedIn(name) => {
                    self.auth = Auth::SignedIn(name);
                    self.playlists_loading = true;
                    self.api(Request::LoadPlaylists);
                    self.ensure_loaded();
                }
                Response::Playlists(p) => {
                    self.playlists = p;
                    self.playlists_loading = false;
                    // Home names recent playlists from this list, so (re)load it now.
                    self.load_home();
                }
                Response::Home(h) => {
                    self.home = Some(h);
                    self.home_loading = false;
                }
                Response::Tracks { key, list } => {
                    self.loading.remove(&key);
                    self.cache_list(key.clone(), list);
                    if self.pending_play.as_deref() == Some(key.as_str()) {
                        self.pending_play = None;
                        self.play_list(&key);
                    }
                }
                Response::Artist { key, page } => {
                    self.loading.remove(&key);
                    // Popular songs play like any other list.
                    let list = TrackList { title: page.artist.title.clone(), tracks: page.top.clone(), ..Default::default() };
                    self.cache_list(format!("top:{key}"), list);
                    self.artists.insert(key, page);
                }
                Response::ArtistInfo(item) => {
                    self.artist_info.insert(item.uri.clone(), item);
                }
                Response::Saved { uri, saved } => {
                    self.saved.insert(uri, saved);
                }
                Response::Search { query, results } => {
                    self.searching = false;
                    self.search = Some((query, results));
                }
                Response::PlayFallback { uri, reason } => {
                    crate::api::log(&format!("Web API playback failed ({reason}); using Soloist play"));
                    if let Some(s) = &self.soloist {
                        s.play_uri(&uri);
                    }
                }
                Response::Added { playlist_id, playlist_name } => {
                    self.toast(format!("Added to {playlist_name}"));
                    let key = format!("playlist:{playlist_id}");
                    self.lists.remove(&key);
                    self.list_order.retain(|k| k != &key);
                    if let Some(p) = self.playlists.iter_mut().find(|p| p.id == playlist_id) {
                        p.total = p.total.map(|t| t + 1);
                    }
                    self.ensure_loaded();
                }
                Response::Recent(t) => {
                    self.recent_loading = false;
                    self.recent = Some(t);
                }
                Response::Error(e) => {
                    self.recent_loading = false;
                    self.loading.clear();
                    self.searching = false;
                    self.playlists_loading = false;
                    self.home_loading = false;
                    if self.auth == Auth::SigningIn {
                        self.auth = Auth::NeedSignIn;
                    }
                    self.toast(e);
                }
            }
        }

        let mut events = Vec::new();
        if let Some(rx) = &self.soloist_rx {
            while let Ok(e) = rx.try_recv() {
                events.push(e);
            }
        }
        for e in events {
            match e {
                soloist::Event::Connected => {
                    self.player.connected = true;
                    self.soloist_status = "Connected".into();
                }
                soloist::Event::Disconnected(why) => {
                    self.player.connected = false;
                    self.soloist_status = why;
                }
                soloist::Event::Exited { code, expired } => {
                    self.player.connected = false;
                    self.soloist_status = if expired {
                        "This Soloist build has expired. Download the latest Soloist and restart.".into()
                    } else {
                        format!(
                            "Soloist stopped (exit code {}). See soloist.log in {}",
                            code.map(|c| c.to_string()).unwrap_or("?".into()),
                            config::app_dir().display()
                        )
                    };
                    self.toast(self.soloist_status.clone());
                }
                soloist::Event::Message(v) => {
                    if self.player.apply(&v)
                        && let Some(s) = &self.soloist
                    {
                        s.request_queue();
                    }
                    if let Some(err) = self.player.last_error.take() {
                        self.toast(format!("Soloist: {err}"));
                    }
                }
            }
        }

        // Fetch the main artist's picture for "About the artist".
        if let Some(uri) = self.player.item.as_ref().and_then(|i| i.artist_list.first()).map(|(_, u)| u.clone())
            && uri != self.checked_artist_for
            && uri.starts_with("spotify:artist:")
            && self.signed_in()
        {
            self.checked_artist_for = uri.clone();
            if !self.artist_info.contains_key(&uri) {
                self.api(Request::ArtistInfo(uri.rsplit(':').next().unwrap_or_default().to_owned()));
            }
        }

        // Ask whether the current track is in Liked Songs (for the heart).
        if let Some(item) = &self.player.item
            && item.uri != self.checked_saved_for
            && item.uri.starts_with("spotify:track:")
            && self.signed_in()
        {
            self.checked_saved_for = item.uri.clone();
            if !self.saved.contains_key(&item.uri) {
                self.api(Request::CheckSaved(item.uri.clone()));
            }
        }

        // Keep "Recently played" current: Spotify records a play shortly
        // after a song changes, so refresh a few seconds later.
        let cur = self.player.item.as_ref().map(|i| i.uri.clone()).unwrap_or_default();
        if cur != self.recent_track {
            self.recent_track = cur;
            if self.recent.is_some() {
                self.recent_due = Some(Instant::now() + Duration::from_secs(8));
            }
        }
        if self.right_panel == Some(RightPanel::Recent) {
            if self.recent.is_none() {
                self.load_recent();
            } else if let Some(t) = self.recent_due {
                if Instant::now() >= t {
                    self.recent_due = None;
                    self.load_recent();
                } else {
                    ctx.request_repaint_after(t - Instant::now());
                }
            }
        }
        self.sleep_tick(ctx);

        while let Ok(img) = self.img_rx.try_recv() {
            let key = (img.url.clone(), img.size);
            if let Some(c) = img.avg {
                self.avg_colors.insert(img.url.clone(), c);
            }
            let slot = match img.image {
                Some(ci) => {
                    let bytes = ci.width() * ci.height() * 4;
                    self.texture_bytes += bytes;
                    Slot::Ready(ctx.load_texture(&img.url, ci, egui::TextureOptions::LINEAR), bytes)
                }
                None => Slot::Failed,
            };
            self.textures.insert(key, Tex { slot, last_used: self.frame_no, used_at: Instant::now() });
            self.schedule_trim(TRIM_AFTER_IMAGES);
        }
        self.evict_textures();

        // Debounced search-as-you-type.
        if let Some(t) = self.query_changed
            && t.elapsed() > Duration::from_millis(400)
        {
            self.query_changed = None;
            let q = self.query.trim().to_owned();
            if !q.is_empty() && self.signed_in() {
                self.searching = true;
                self.api(Request::Search(q));
            }
        }
    }

    pub fn query_edited(&mut self) {
        self.query_changed = Some(Instant::now());
        if self.view != View::Search {
            self.navigate(View::Search);
        }
    }

    fn evict_textures(&mut self) {
        // Drop art that hasn't been drawn for a while, so memory goes back
        // down after browsing instead of staying at the budget.
        if self.last_idle_sweep.elapsed() > Duration::from_secs(10) {
            self.last_idle_sweep = Instant::now();
            let before = self.texture_bytes;
            let mut freed = 0;
            self.textures.retain(|_, t| {
                let keep = t.used_at.elapsed() < TEXTURE_IDLE || matches!(t.slot, Slot::Loading);
                if !keep && let Slot::Ready(_, bytes) = t.slot {
                    freed += bytes;
                }
                keep
            });
            self.texture_bytes = before - freed;
            if freed > 0 {
                self.schedule_trim(TRIM_AFTER_IMAGES);
            }
        }
        if self.texture_bytes <= TEXTURE_BUDGET_BYTES {
            return;
        }
        let mut ages: Vec<(u64, (String, u32))> = self
            .textures
            .iter()
            .filter(|(_, t)| t.last_used + 2 < self.frame_no)
            .map(|(k, t)| (t.last_used, k.clone()))
            .collect();
        ages.sort_by_key(|(a, _)| *a);
        for (_, k) in ages {
            if self.texture_bytes <= TEXTURE_BUDGET_BYTES * 3 / 4 {
                break;
            }
            if let Some(Tex { slot: Slot::Ready(_, bytes), .. }) = self.textures.remove(&k) {
                self.texture_bytes -= bytes;
            }
        }
    }

    /// Keeps a loaded track list, dropping the least recently loaded beyond the cap.
    fn cache_list(&mut self, key: String, list: TrackList) {
        self.list_order.retain(|k| k != &key);
        self.list_order.push(key.clone());
        self.lists.insert(key, list);
        while self.list_order.len() > MAX_CACHED_LISTS {
            let old = self.list_order.remove(0);
            self.lists.remove(&old);
        }
    }

    /// Asks for a working-set trim after `delay`, unless one is already due sooner.
    fn schedule_trim(&mut self, delay: Duration) {
        let at = Instant::now() + delay;
        if self.trim_at.is_none_or(|t| t > at) {
            self.trim_at = Some(at);
        }
    }

    /// Trims when the window is left (minimised or unfocused) and when a
    /// scheduled trim is due. Keeps a repaint pending so a due trim still
    /// runs while the app is idle.
    fn housekeeping(&mut self, ctx: &egui::Context) {
        let (focused, minimized) = ctx.input(|i| (i.viewport().focused, i.viewport().minimized));
        let away = minimized == Some(true) || focused == Some(false);
        if away && !self.away {
            self.trim_at = Some(Instant::now());
        }
        self.away = away;
        if let Some(at) = self.trim_at {
            let now = Instant::now();
            let ready = at.max(self.last_trim + TRIM_MIN_GAP);
            if now >= ready || (away && now >= at) {
                crate::mem::trim();
                self.trim_at = None;
                self.last_trim = now;
            } else {
                ctx.request_repaint_after(ready - now);
            }
        }
    }

    /// "Memory in use" for Settings, refreshed every couple of seconds.
    pub fn memory_readout(&mut self) -> String {
        if let Some((at, text)) = &self.mem_readout
            && at.elapsed() < Duration::from_secs(2)
        {
            return text.clone();
        }
        let text = match crate::mem::usage() {
            Some(u) => format!(
                "{:.1} MB ({:.1} MB including shared libraries)",
                u.private as f64 / 1048576.0,
                u.total as f64 / 1048576.0
            ),
            None => "Not available".to_owned(),
        };
        self.mem_readout = Some((Instant::now(), text.clone()));
        text
    }

    /// Returns the texture for `url` at roughly `px` physical pixels, requesting it if needed.
    pub fn texture(&mut self, url: Option<&str>, px: f32) -> Option<TextureHandle> {
        let url = url?;
        let size = match px as u32 {
            0..=72 => 64,
            73..=150 => 128,
            151..=280 => 256,
            281..=420 => 384,
            _ => 640,
        };
        let key = (url.to_owned(), size);
        match self.textures.get_mut(&key) {
            Some(t) => {
                t.last_used = self.frame_no;
                t.used_at = Instant::now();
                match &t.slot {
                    Slot::Ready(h, _) => Some(h.clone()),
                    _ => None,
                }
            }
            None => {
                let _ = self.img_tx.send(ImageReq { url: url.to_owned(), size });
                self.textures.insert(key, Tex { slot: Slot::Loading, last_used: self.frame_no, used_at: Instant::now() });
                None
            }
        }
    }
}

impl RustSpot {
    /// Close-to-tray: turns a click on the window's X into hiding the window,
    /// and handles clicks on the tray icon and its menu.
    fn tray_logic(&mut self, ctx: &egui::Context) {
        let close = ctx.input(|i| i.viewport().close_requested());
        if close && self.cfg.close_to_tray && !self.quitting && crate::tray::SUPPORTED {
            let c = ctx.clone();
            if self.tray.ensure(move || c.request_repaint()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.in_tray = true;
                // Nothing is on screen: hand unused pages back right away.
                self.trim_at = Some(Instant::now());
            }
        }
        while let Some(action) = self.tray.next_action() {
            match action {
                crate::tray::Action::Show => {
                    self.in_tray = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                crate::tray::Action::PlayPause => self.toggle_play(),
                crate::tray::Action::Next => {
                    if let Some(s) = &self.soloist {
                        s.command("skip_next");
                    }
                }
                crate::tray::Action::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let tip = match &self.player.item {
            Some(i) if !i.artists.is_empty() => format!("{} · {}", i.name, i.artists),
            Some(i) => i.name.clone(),
            None => "rust_spot".to_owned(),
        };
        self.tray.set_tooltip(&tip);
    }
}

impl eframe::App for RustSpot {
    /// Runs every frame, and also while the window is hidden in the tray
    /// (when `ui` isn't called), so playback events, the sleep timer and the
    /// tray keep working.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.tray_logic(ctx);
        self.housekeeping(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame_no += 1;
        crate::ui::draw(self, ui);
        // Keep the progress bar moving while playing; otherwise stay idle (no CPU use).
        // Nothing is visible while minimised, so don't wake up at all then:
        // the drawing memory the trim released stays out of RAM.
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if self.player.is_playing() && !minimized {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.soloist.take() {
            s.shutdown();
        }
        self.updater.install_on_exit();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}
