//! Application state and all screens.

use crate::api::{Album, Artist, Playlist, SearchResults, Track, TrackList};
use crate::config::{self, Config};
use crate::soloist::{self, PlayerState, Soloist};
use crate::theme::{self, Icon, ACCENT, CARD, HOVER, PANEL, SUBTEXT, TEXT};
use crate::worker::{self, ImageReq, ImageRes, Request, Response};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    TextureHandle, Ui, Vec2,
};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

const MAX_TEXTURES: usize = 400;
const MAX_CACHED_LISTS: usize = 12;

#[derive(Clone, PartialEq, Debug)]
enum View {
    Home,
    Search,
    Liked,
    Playlist(String),
    Album(String),
    Artist { id: String, name: String },
    Settings,
}

#[derive(PartialEq)]
enum Auth {
    Unknown,
    NeedSignIn,
    SigningIn,
    SignedIn(String),
}

enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

struct Tex {
    slot: Slot,
    last_used: u64,
}

pub struct RustSpot {
    cfg: Config,
    draft: Config,
    settings_msg: Option<(String, bool)>,

    // Spotify Web API (browsing).
    api_tx: Sender<Request>,
    api_rx: Receiver<Response>,
    auth: Auth,
    playlists: Vec<Playlist>,
    playlists_loading: bool,
    lists: HashMap<String, TrackList>,
    list_order: Vec<String>,
    loading: std::collections::HashSet<String>,
    artists: HashMap<String, (String, Vec<Album>)>,
    selected_row: Option<(String, usize)>,

    // Search.
    query: String,
    query_changed: Option<Instant>,
    search: Option<(String, SearchResults)>,
    searching: bool,

    // Soloist (playback).
    soloist: Option<Soloist>,
    soloist_rx: Option<Receiver<soloist::Event>>,
    player: PlayerState,
    soloist_status: String,
    seek_drag: Option<f32>,
    volume_drag: Option<f32>,
    pre_mute_volume: Option<u8>,

    // Navigation.
    view: View,
    back: Vec<View>,
    forward: Vec<View>,
    show_queue: bool,

    // Images.
    img_tx: Sender<ImageReq>,
    img_rx: Receiver<ImageRes>,
    textures: HashMap<(String, u32), Tex>,
    frame_no: u64,

    toast: Option<(String, Instant)>,
}

impl RustSpot {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let (api_tx, api_rx) = worker::spawn_api(move || ctx.request_repaint());
        let ctx = cc.egui_ctx.clone();
        let (img_tx, img_rx) = worker::spawn_images(move || ctx.request_repaint());
        let cfg = Config::load();

        let mut app = Self {
            draft: cfg.clone(),
            cfg,
            settings_msg: None,
            api_tx,
            api_rx,
            auth: Auth::Unknown,
            playlists: Vec::new(),
            playlists_loading: false,
            lists: HashMap::new(),
            list_order: Vec::new(),
            loading: Default::default(),
            artists: HashMap::new(),
            selected_row: None,
            query: String::new(),
            query_changed: None,
            search: None,
            searching: false,
            soloist: None,
            soloist_rx: None,
            player: PlayerState::default(),
            soloist_status: "Not started".into(),
            seek_drag: None,
            volume_drag: None,
            pre_mute_volume: None,
            view: View::Home,
            back: Vec::new(),
            forward: Vec::new(),
            show_queue: false,
            img_tx,
            img_rx,
            textures: HashMap::new(),
            frame_no: 0,
            toast: None,
        };
        if app.cfg.is_complete() {
            app.start_services(&cc.egui_ctx);
        } else {
            app.view = View::Settings;
            app.auth = Auth::NeedSignIn;
        }
        app
    }

    fn start_services(&mut self, ctx: &egui::Context) {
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

    fn api(&self, r: Request) {
        let _ = self.api_tx.send(r);
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn device_name(&self) -> String {
        if self.player.device_name.is_empty() {
            self.cfg.device_name.trim().to_owned()
        } else {
            self.player.device_name.clone()
        }
    }

    fn navigate(&mut self, v: View) {
        if v != self.view {
            self.back.push(std::mem::replace(&mut self.view, v));
            self.forward.clear();
            self.ensure_loaded();
        }
    }

    fn view_key(&self) -> Option<String> {
        match &self.view {
            View::Liked => Some("liked".into()),
            View::Playlist(id) => Some(format!("playlist:{id}")),
            View::Album(id) => Some(format!("album:{id}")),
            View::Artist { id, .. } => Some(format!("artist:{id}")),
            _ => None,
        }
    }

    fn ensure_loaded(&mut self) {
        let Some(key) = self.view_key() else { return };
        if self.lists.contains_key(&key) || self.artists.contains_key(&key) || self.loading.contains(&key) {
            return;
        }
        if !matches!(self.auth, Auth::SignedIn(_)) {
            return;
        }
        self.loading.insert(key);
        let req = match self.view.clone() {
            View::Liked => Request::LoadLiked,
            View::Playlist(id) => Request::LoadPlaylist(id),
            View::Album(id) => Request::LoadAlbum(id),
            View::Artist { id, name } => Request::LoadArtist { id, name },
            _ => return,
        };
        self.api(req);
    }

    // -----------------------------------------------------------------------
    // Event handling

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(r) = self.api_rx.try_recv() {
            match r {
                Response::NeedSignIn => {
                    self.auth = Auth::NeedSignIn;
                    self.loading.clear();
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
                }
                Response::Tracks { key, list } => {
                    self.loading.remove(&key);
                    self.list_order.retain(|k| k != &key);
                    self.list_order.push(key.clone());
                    self.lists.insert(key, list);
                    while self.list_order.len() > MAX_CACHED_LISTS {
                        let old = self.list_order.remove(0);
                        self.lists.remove(&old);
                    }
                }
                Response::ArtistAlbums { key, name, albums } => {
                    self.loading.remove(&key);
                    self.artists.insert(key, (name, albums));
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
                Response::Error(e) => {
                    self.loading.clear();
                    self.searching = false;
                    self.playlists_loading = false;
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

        while let Ok(img) = self.img_rx.try_recv() {
            let key = (img.url.clone(), img.size);
            let slot = match img.image {
                Some(ci) => Slot::Ready(ctx.load_texture(&img.url, ci, egui::TextureOptions::LINEAR)),
                None => Slot::Failed,
            };
            self.textures.insert(key, Tex { slot, last_used: self.frame_no });
        }
        self.evict_textures();

        // Debounced search-as-you-type.
        if let Some(t) = self.query_changed
            && t.elapsed() > Duration::from_millis(450)
        {
            self.query_changed = None;
            let q = self.query.trim().to_owned();
            if !q.is_empty() && matches!(self.auth, Auth::SignedIn(_)) {
                self.searching = true;
                self.api(Request::Search(q));
            }
        }
    }

    fn evict_textures(&mut self) {
        if self.textures.len() <= MAX_TEXTURES {
            return;
        }
        let mut ages: Vec<(u64, (String, u32))> = self
            .textures
            .iter()
            .map(|(k, t)| (t.last_used, k.clone()))
            .collect();
        ages.sort_by_key(|(a, _)| *a);
        let excess = self.textures.len() - MAX_TEXTURES * 3 / 4;
        for (_, k) in ages.into_iter().take(excess) {
            self.textures.remove(&k);
        }
    }

    fn texture(&mut self, url: Option<&str>, size: u32) -> Option<TextureHandle> {
        let url = url?;
        let key = (url.to_owned(), size);
        match self.textures.get_mut(&key) {
            Some(t) => {
                t.last_used = self.frame_no;
                match &t.slot {
                    Slot::Ready(h) => Some(h.clone()),
                    _ => None,
                }
            }
            None => {
                let _ = self.img_tx.send(ImageReq { url: url.to_owned(), size });
                self.textures.insert(key, Tex { slot: Slot::Loading, last_used: self.frame_no });
                None
            }
        }
    }

    /// Paints a cover image (or a placeholder) into `rect`.
    fn cover(&mut self, ui: &Ui, rect: Rect, url: Option<&str>, glyph: &str, radius: u8) {
        // Request at 2x the logical size for sharp results on high-DPI screens.
        let px = ((rect.width() * ui.ctx().pixels_per_point()).ceil() as u32).clamp(32, 600);
        let size = if px <= 96 { 96 } else if px <= 200 { 200 } else { 400 };
        match self.texture(url, size) {
            Some(tex) => {
                egui::Image::from_texture((tex.id(), rect.size()))
                    .corner_radius(radius)
                    .paint_at(ui, rect);
            }
            None => {
                ui.painter().rect_filled(rect, radius, Color32::from_rgb(40, 40, 40));
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    glyph,
                    theme::font(rect.height() * 0.4),
                    theme::DIM,
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // Playback actions

    fn play_track_in_list(&mut self, list_key: &str, idx: usize) {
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

    fn play_list(&mut self, list_key: &str) {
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

    fn play_uri(&mut self, uri: &str) {
        if let Some(s) = &self.soloist {
            s.play_uri(uri);
        }
    }

    fn queue_track(&mut self, uri: &str) {
        if let Some(s) = &self.soloist {
            s.add_to_queue(uri);
            self.toast("Added to queue");
        }
    }

    fn open_uri(&mut self, uri: &str, name: &str) {
        let mut parts = uri.splitn(3, ':');
        let (_, kind, id) = (parts.next(), parts.next(), parts.next().unwrap_or_default().to_owned());
        match kind {
            Some("album") => self.navigate(View::Album(id)),
            Some("playlist") => self.navigate(View::Playlist(id)),
            Some("artist") => self.navigate(View::Artist { id, name: name.to_owned() }),
            Some("collection") => self.navigate(View::Liked),
            _ => {}
        }
    }
}

impl eframe::App for RustSpot {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame_no += 1;
        self.poll(&ctx);

        // Keyboard: space toggles play/pause when not typing.
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            self.toggle_play();
        }

        egui::Panel::bottom("player")
            .exact_size(90.0)
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(12, 8)))
            .show_separator_line(false)
            .show(ui, |ui| self.player_bar(ui));

        egui::Panel::left("library")
            .resizable(true)
            .default_size(300.0)
            .size_range(220.0..=420.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 8, right: 4, top: 8, bottom: 0 }))
            .show(ui, |ui| self.sidebar(ui));

        if self.show_queue {
            egui::Panel::right("queue")
                .resizable(false)
                .exact_size(300.0)
                .show_separator_line(false)
                .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 4, right: 8, top: 8, bottom: 0 }))
                .show(ui, |ui| self.queue_panel(ui));
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 4, right: 8, top: 8, bottom: 0 }))
            .show(ui, |ui| {
                Frame::new()
                    .fill(PANEL)
                    .corner_radius(8)
                    .inner_margin(Margin::same(0))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.main_view(ui);
                    });
            });

        self.toast_overlay(&ctx);

        // Keep the progress bar moving while playing; otherwise stay idle (no CPU use).
        if self.player.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.soloist.take() {
            s.shutdown();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}

// ---------------------------------------------------------------------------
// Screens

impl RustSpot {
    fn toggle_play(&mut self) {
        if let Some(s) = &self.soloist {
            s.command(if self.player.is_playing() { "pause" } else { "play" });
        }
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        let Some((msg, at)) = &self.toast else { return };
        if at.elapsed() > Duration::from_secs(5) {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let msg = msg.clone();
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -110.0))
            .interactable(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgb(235, 235, 235))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(520.0);
                        ui.label(RichText::new(msg).color(Color32::BLACK).size(14.0));
                    });
            });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        // Navigation card.
        Frame::new()
            .fill(PANEL)
            .corner_radius(8)
            .inner_margin(Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if self.nav_item(ui, "🏠", "Home", self.view == View::Home) {
                    self.navigate(View::Home);
                }
                if self.nav_item(ui, "🔍", "Search", self.view == View::Search) {
                    self.navigate(View::Search);
                }
            });
        ui.add_space(8.0);

        Frame::new()
            .fill(PANEL)
            .corner_radius(8)
            .inner_margin(Margin::symmetric(8, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ui.available_height() - 4.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("☰  Your Library").family(theme::bold()).size(16.0).color(SUBTEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::glyph_button(ui, "⚙", 15.0, self.view == View::Settings, "Settings").clicked() {
                            self.navigate(View::Settings);
                        }
                    });
                });
                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let liked_sel = self.view == View::Liked;
                        if self.library_row(ui, None, "♥", "Liked Songs", "Playlist", liked_sel, true) {
                            self.navigate(View::Liked);
                        }
                        if self.playlists_loading && self.playlists.is_empty() {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.spinner();
                            });
                        }
                        let playlists = self.playlists.clone();
                        for p in &playlists {
                            let sel = self.view == View::Playlist(p.id.clone());
                            let sub = format!("Playlist · {}", p.owner);
                            if self.library_row(ui, p.image.as_deref(), "♪", &p.name, &sub, sel, false) {
                                self.navigate(View::Playlist(p.id.clone()));
                            }
                        }
                    });
            });
    }

    fn nav_item(&self, ui: &mut Ui, glyph: &str, label: &str, selected: bool) -> bool {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
        let color = if selected || resp.hovered() { TEXT } else { SUBTEXT };
        let p = ui.painter();
        p.text(rect.left_center() + Vec2::new(14.0, 0.0), Align2::LEFT_CENTER, glyph, theme::font(18.0), color);
        p.text(
            rect.left_center() + Vec2::new(48.0, 0.0),
            Align2::LEFT_CENTER,
            label,
            theme::bold_font(15.0),
            color,
        );
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    #[allow(clippy::too_many_arguments)]
    fn library_row(
        &mut self,
        ui: &mut Ui,
        image: Option<&str>,
        glyph: &str,
        title: &str,
        sub: &str,
        selected: bool,
        liked: bool,
    ) -> bool {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0), Sense::click());
        if selected {
            ui.painter().rect_filled(rect, 6, theme::SELECTED);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 6, HOVER);
        }
        let img = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::splat(44.0));
        if liked {
            ui.painter().rect_filled(img, 4, theme::ACCENT_DARK);
            ui.painter().text(img.center(), Align2::CENTER_CENTER, glyph, theme::font(20.0), ACCENT);
        } else {
            self.cover(ui, img, image, glyph, 4);
        }
        let x = img.right() + 12.0;
        let w = rect.right() - x - 8.0;
        let p = ui.painter();
        theme::text(p, Pos2::new(x, rect.center().y - 10.0), Align2::LEFT_CENTER, title, theme::font(15.0),
            if selected { ACCENT } else { TEXT }, w);
        theme::text(p, Pos2::new(x, rect.center().y + 11.0), Align2::LEFT_CENTER, sub, theme::font(13.0), SUBTEXT, w);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn queue_panel(&mut self, ui: &mut Ui) {
        Frame::new()
            .fill(PANEL)
            .corner_radius(8)
            .inner_margin(Margin::symmetric(12, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ui.available_height() - 4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Queue").family(theme::bold()).size(18.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::glyph_button(ui, "✖", 13.0, false, "Close").clicked() {
                            self.show_queue = false;
                        }
                    });
                });
                ui.add_space(10.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(RichText::new("Now playing").family(theme::bold()).size(14.0));
                    ui.add_space(4.0);
                    if let Some(item) = self.player.item.clone() {
                        self.queue_row(ui, &item, true);
                    } else {
                        ui.label(RichText::new("Nothing playing").color(SUBTEXT));
                    }
                    ui.add_space(14.0);
                    let next = if self.player.context_name.is_empty() {
                        "Next up".to_owned()
                    } else {
                        format!("Next from: {}", self.player.context_name)
                    };
                    ui.label(RichText::new(next).family(theme::bold()).size(14.0));
                    ui.add_space(4.0);
                    let upcoming = self.player.upcoming.clone();
                    if upcoming.is_empty() {
                        ui.label(RichText::new("The queue is empty").color(SUBTEXT));
                    }
                    for item in &upcoming {
                        self.queue_row(ui, item, false);
                    }
                });
            });
    }

    fn queue_row(&mut self, ui: &mut Ui, item: &soloist::Item, current: bool) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::hover());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 6, HOVER);
        }
        let img = Rect::from_min_size(rect.min + Vec2::new(4.0, 6.0), Vec2::splat(40.0));
        self.cover(ui, img, item.cover.as_deref(), "♪", 4);
        let x = img.right() + 10.0;
        let w = rect.right() - x - 4.0;
        let p = ui.painter();
        theme::text(p, Pos2::new(x, rect.center().y - 9.0), Align2::LEFT_CENTER, &item.name, theme::font(14.0),
            if current { ACCENT } else { TEXT }, w);
        theme::text(p, Pos2::new(x, rect.center().y + 10.0), Align2::LEFT_CENTER, &item.artists, theme::font(12.5), SUBTEXT, w);
    }

    fn player_bar(&mut self, ui: &mut Ui) {
        let full = ui.available_rect_before_wrap();
        let side_w = (full.width() * 0.3).min(380.0);
        let left = Rect::from_min_size(full.min, Vec2::new(side_w, full.height()));
        let right = Rect::from_min_max(Pos2::new(full.right() - side_w, full.top()), full.max);
        let center = Rect::from_min_max(Pos2::new(left.right() + 16.0, full.top()), Pos2::new(right.left() - 16.0, full.bottom()));

        // Left: now playing.
        let item = self.player.item.clone();
        if let Some(item) = &item {
            let img = Rect::from_min_size(Pos2::new(left.left(), left.center().y - 28.0), Vec2::splat(56.0));
            self.cover(ui, img, item.cover.as_deref(), "♪", 4);
            let x = img.right() + 12.0;
            let w = left.right() - x;
            let title_rect = theme::text(ui.painter(), Pos2::new(x, left.center().y - 10.0), Align2::LEFT_CENTER,
                &item.name, theme::font(14.5), TEXT, w);
            let title_resp = ui.interact(title_rect, ui.scope_id().with("np-title"), Sense::click());
            if !item.parent_uri.is_empty() && title_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                let (u, n) = (item.parent_uri.clone(), item.parent_name.clone());
                self.open_uri(&u, &n);
            }
            theme::text(ui.painter(), Pos2::new(x, left.center().y + 10.0), Align2::LEFT_CENTER,
                &item.artists, theme::font(12.5), SUBTEXT, w);
        } else {
            let msg = self.connection_hint();
            theme::text(ui.painter(), left.left_center(), Align2::LEFT_CENTER, &msg, theme::font(13.0), SUBTEXT, left.width());
        }

        // Center: transport controls + seek bar.
        let enabled = self.player.connected && self.player.logged_in;
        ui.scope_builder(egui::UiBuilder::new().max_rect(center), |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(2.0);
                    let controls_w = 5.0 * 44.0;
                    ui.horizontal(|ui| {
                        ui.add_space(((ui.available_width() - controls_w) / 2.0).max(0.0));
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if theme::glyph_button(ui, "🔀", 16.0, self.player.shuffle, "Shuffle").clicked()
                            && let Some(s) = &self.soloist
                        {
                            s.set_shuffle(!self.player.shuffle);
                        }
                        if theme::icon_button(ui, Icon::Prev, 32.0, false).on_hover_text("Previous").clicked()
                            && let Some(s) = &self.soloist
                        {
                            s.command("skip_prev");
                        }
                        let icon = if self.player.is_playing() { Icon::Pause } else { Icon::Play };
                        if theme::icon_button(ui, icon, 34.0, true).clicked() {
                            self.toggle_play();
                        }
                        if theme::icon_button(ui, Icon::Next, 32.0, false).on_hover_text("Next").clicked()
                            && let Some(s) = &self.soloist
                        {
                            s.command("skip_next");
                        }
                        let (glyph, next, active) = match self.player.repeat.as_str() {
                            "context" => ("🔁", "track", true),
                            "track" => ("🔂", "off", true),
                            _ => ("🔁", "context", false),
                        };
                        if theme::glyph_button(ui, glyph, 16.0, active, "Repeat").clicked()
                            && let Some(s) = &self.soloist
                        {
                            s.set_repeat(next);
                        }
                    });
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        let dur = self.player.item.as_ref().map(|i| i.duration_ms).unwrap_or(0);
                        let pos = match self.seek_drag {
                            Some(f) => (f as f64 * dur as f64) as u64,
                            None => self.player.position_ms(),
                        };
                        let bar_w = (ui.available_width() - 100.0).clamp(80.0, 620.0);
                        ui.add_space(((ui.available_width() - bar_w - 100.0) / 2.0).max(0.0));
                        ui.add_sized([42.0, 16.0], egui::Label::new(RichText::new(theme::fmt_ms(pos)).size(11.5).color(SUBTEXT)));
                        let frac = if dur > 0 { pos as f32 / dur as f32 } else { 0.0 };
                        let (new, done) = theme::bar(ui, bar_w, frac);
                        if let Some(f) = new {
                            self.seek_drag = Some(f);
                        }
                        if done && let Some(f) = self.seek_drag.take() {
                            let ms = (f as f64 * dur as f64) as u64;
                            if let Some(s) = &self.soloist {
                                s.seek(ms);
                            }
                            self.player.set_position_local(ms);
                        }
                        ui.add_sized([42.0, 16.0], egui::Label::new(RichText::new(theme::fmt_ms(dur)).size(11.5).color(SUBTEXT)));
                    });
                });
            });
        });

        // Right: queue, device, volume.
        ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let vol = self.volume_drag.map(|f| (f * 100.0).round() as u8).unwrap_or(self.player.volume);
            let (new, done) = theme::bar(ui, 100.0, vol as f32 / 100.0);
            if let Some(f) = new {
                self.volume_drag = Some(f);
                // Live volume while dragging (Soloist handles rapid updates fine).
                let v = (f * 100.0).round() as u8;
                if v != self.player.volume
                    && let Some(s) = &self.soloist
                {
                    s.set_volume(v);
                    self.player.volume = v;
                }
            }
            if done {
                self.volume_drag = None;
            }
            let glyph = if vol == 0 { "🔇" } else if vol < 50 { "🔉" } else { "🔊" };
            if theme::glyph_button(ui, glyph, 16.0, false, "Mute").clicked()
                && let Some(s) = &self.soloist
            {
                if vol > 0 {
                    self.pre_mute_volume = Some(vol);
                    s.set_volume(0);
                } else {
                    s.set_volume(self.pre_mute_volume.take().unwrap_or(50));
                }
            }
            let dev_tip = if self.player.is_active {
                format!("Playing on {} (this computer)", self.device_name())
            } else {
                format!("{} is ready. Press play to use this computer.", self.device_name())
            };
            if theme::glyph_button(ui, "🖥", 15.0, self.player.is_active, &dev_tip).clicked()
                && let Some(s) = &self.soloist
            {
                s.command("activate");
            }
            if theme::glyph_button(ui, "☰", 16.0, self.show_queue, "Queue").clicked() {
                self.show_queue = !self.show_queue;
            }
        });
    }

    fn connection_hint(&self) -> String {
        if !self.cfg.is_complete() {
            "Finish setup in Settings to start playing".into()
        } else if !self.player.connected {
            self.soloist_status.clone()
        } else if !self.player.logged_in {
            format!("Select \"{}\" in a Spotify app to connect", self.device_name())
        } else {
            "Pick something to play".into()
        }
    }

    fn main_view(&mut self, ui: &mut Ui) {
        // Top bar: back/forward, account.
        Frame::new().inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 4 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                let can_back = !self.back.is_empty();
                let can_fwd = !self.forward.is_empty();
                if ui.add_enabled(can_back, nav_arrow("‹")).on_hover_text("Go back").clicked()
                    && let Some(v) = self.back.pop()
                {
                    self.forward.push(std::mem::replace(&mut self.view, v));
                    self.ensure_loaded();
                }
                if ui.add_enabled(can_fwd, nav_arrow("›")).on_hover_text("Go forward").clicked()
                    && let Some(v) = self.forward.pop()
                {
                    self.back.push(std::mem::replace(&mut self.view, v));
                    self.ensure_loaded();
                }
                if self.view == View::Search {
                    ui.add_space(8.0);
                    let edit = egui::TextEdit::singleline(&mut self.query)
                        .hint_text("What do you want to play?")
                        .desired_width(360.0)
                        .margin(Margin::symmetric(14, 9))
                        .font(theme::font(15.0));
                    let r = ui.add(edit);
                    if r.changed() {
                        self.query_changed = Some(Instant::now());
                    }
                    if !r.has_focus() && self.query.is_empty() && self.search.is_none() {
                        r.request_focus();
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &self.auth {
                    Auth::SignedIn(name) => {
                        let initial = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                        ui.painter().circle_filled(rect.center(), 16.0, theme::ACCENT_DARK);
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, initial, theme::bold_font(15.0), TEXT);
                        let name = name.clone();
                        egui::Popup::menu(&resp).show(|ui| {
                            ui.label(RichText::new(name).color(SUBTEXT));
                            if ui.button("Settings").clicked() {
                                self.navigate(View::Settings);
                            }
                            if ui.button("Sign out of Spotify").clicked() {
                                self.api(Request::SignOut);
                                self.playlists.clear();
                                self.lists.clear();
                                self.list_order.clear();
                            }
                        });
                    }
                    Auth::NeedSignIn if self.cfg.is_complete() => {
                        if ui.add(pill_button("Sign in to Spotify")).clicked() {
                            self.auth = Auth::SigningIn;
                            self.api(Request::SignIn { client_id: self.cfg.client_id.trim().to_owned() });
                        }
                    }
                    Auth::SigningIn => {
                        ui.label(RichText::new("Finish signing in in your browser…").color(SUBTEXT));
                        ui.spinner();
                    }
                    _ => {}
                });
            });
        });

        match self.view.clone() {
            View::Settings => self.settings_view(ui),
            _ if !self.cfg.is_complete() => self.settings_view(ui),
            View::Home => self.home_view(ui),
            View::Search => self.search_view(ui),
            View::Artist { id, .. } => self.artist_view(ui, &format!("artist:{id}")),
            View::Liked | View::Playlist(_) | View::Album(_) => {
                let key = self.view_key().unwrap_or_default();
                self.list_view(ui, &key);
            }
        }
    }

    fn signed_in_gate(&mut self, ui: &mut Ui) -> bool {
        match self.auth {
            Auth::SignedIn(_) => true,
            Auth::Unknown => {
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    ui.spinner();
                });
                false
            }
            _ => {
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    ui.label(RichText::new("Sign in to browse your library").family(theme::bold()).size(22.0));
                    ui.add_space(8.0);
                    ui.label(RichText::new("Your browser will open Spotify's sign-in page.").color(SUBTEXT));
                    ui.add_space(16.0);
                    if self.auth == Auth::SigningIn {
                        ui.spinner();
                    } else if ui.add(pill_button("Sign in to Spotify")).clicked() {
                        self.auth = Auth::SigningIn;
                        self.api(Request::SignIn { client_id: self.cfg.client_id.trim().to_owned() });
                    }
                });
                false
            }
        }
    }

    fn pairing_banner(&mut self, ui: &mut Ui) {
        if !self.player.connected || self.player.logged_in {
            if !self.player.connected && self.cfg.launch_soloist {
                banner(ui, &format!("Soloist: {}", self.soloist_status));
            }
            return;
        }
        banner(
            ui,
            &format!(
                "One-time setup: open Spotify on your phone or another computer, tap the devices icon, \
                 and choose \"{}\". After that, rust_spot plays on its own.",
                self.device_name()
            ),
        );
    }

    fn home_view(&mut self, ui: &mut Ui) {
        self.pairing_banner(ui);
        if !self.signed_in_gate(ui) {
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(24, 8)).show(ui, |ui| {
                let name = match &self.auth {
                    Auth::SignedIn(n) => n.clone(),
                    _ => String::new(),
                };
                ui.label(RichText::new(format!("Welcome back, {name}")).family(theme::bold()).size(28.0));
                ui.add_space(16.0);
                ui.label(RichText::new("Your playlists").family(theme::bold()).size(20.0));
                ui.add_space(8.0);
                let mut cards: Vec<Card> = vec![Card {
                    title: "Liked Songs".into(),
                    sub: "Your favourites".into(),
                    image: None,
                    play_uri: None,
                    open: View::Liked,
                }];
                cards.extend(self.playlists.iter().map(|p| Card {
                    title: p.name.clone(),
                    sub: format!("By {}", p.owner),
                    image: p.image.clone(),
                    play_uri: Some(p.uri.clone()),
                    open: View::Playlist(p.id.clone()),
                }));
                self.card_grid(ui, cards);
            });
        });
    }

    fn card_grid(&mut self, ui: &mut Ui, cards: Vec<Card>) {
        let card_w = 180.0;
        let gap = 12.0;
        let cols = (((ui.available_width() + gap) / (card_w + gap)).floor() as usize).max(1);
        let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
        for row in cards.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for c in row {
                    self.card(ui, c, w);
                }
            });
            ui.add_space(gap);
        }
    }

    fn card(&mut self, ui: &mut Ui, c: &Card, w: f32) {
        let h = w + 58.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().rect_filled(rect, 8, if resp.hovered() { HOVER } else { CARD });
        let img = Rect::from_min_size(rect.min + Vec2::splat(12.0), Vec2::splat(w - 24.0));
        if matches!(c.open, View::Liked) {
            ui.painter().rect_filled(img, 6, theme::ACCENT_DARK);
            ui.painter().text(img.center(), Align2::CENTER_CENTER, "♥", theme::font(img.width() * 0.35), ACCENT);
        } else {
            self.cover(ui, img, c.image.as_deref(), "♪", 6);
        }
        let p = ui.painter();
        theme::text(p, Pos2::new(img.left(), img.bottom() + 16.0), Align2::LEFT_CENTER, &c.title,
            theme::bold_font(14.5), TEXT, img.width());
        theme::text(p, Pos2::new(img.left(), img.bottom() + 36.0), Align2::LEFT_CENTER, &c.sub,
            theme::font(13.0), SUBTEXT, img.width());
        let mut played = false;
        if resp.hovered() {
            let btn = Rect::from_center_size(img.right_bottom() - Vec2::splat(30.0), Vec2::splat(46.0));
            let br = ui.interact(btn, ui.scope_id().with(("card-play", &c.title, rect.min.x as i32, rect.min.y as i32)), Sense::click());
            ui.painter().circle_filled(btn.center(), 23.0, ACCENT);
            theme::paint_icon(ui.painter(), btn.center(), 16.0, Icon::Play, Color32::BLACK);
            if br.clicked() {
                played = true;
                match &c.play_uri {
                    Some(u) => {
                        let u = u.clone();
                        self.play_uri(&u);
                    }
                    None => {
                        // Liked Songs has no context URI: load it, then play from the list view.
                        self.navigate(c.open.clone());
                    }
                }
            }
        }
        if !played && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.navigate(c.open.clone());
        }
    }

    fn list_view(&mut self, ui: &mut Ui, key: &str) {
        self.pairing_banner(ui);
        if !self.signed_in_gate(ui) {
            return;
        }
        if !self.lists.contains_key(key) {
            self.ensure_loaded();
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.spinner();
            });
            return;
        }
        let (title, subtitle, image, note, has_context, n) = {
            let l = &self.lists[key];
            (l.title.clone(), l.subtitle.clone(), l.image.clone(), l.note.clone(), l.context_uri.is_some(), l.tracks.len())
        };
        let is_liked = key == "liked";

        // Header with gradient.
        let header_h = 220.0;
        let (hrect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), header_h), Sense::hover());
        let top = Color32::from_rgb(40, 62, 86);
        let mesh = gradient(hrect, top, PANEL);
        ui.painter().add(mesh);
        let img = Rect::from_min_size(Pos2::new(hrect.left() + 24.0, hrect.top() + 20.0), Vec2::splat(180.0));
        if is_liked {
            ui.painter().rect_filled(img, 6, theme::ACCENT_DARK);
            ui.painter().text(img.center(), Align2::CENTER_CENTER, "♥", theme::font(64.0), ACCENT);
        } else {
            self.cover(ui, img, image.as_deref(), "♪", 6);
        }
        let x = img.right() + 24.0;
        let tw = hrect.right() - x - 24.0;
        let kind = if is_liked || key.starts_with("playlist") { "Playlist" } else { "Album" };
        let p = ui.painter();
        theme::text(p, Pos2::new(x, img.bottom() - 110.0), Align2::LEFT_BOTTOM, kind, theme::font(13.0), TEXT, tw);
        theme::text(p, Pos2::new(x, img.bottom() - 40.0), Align2::LEFT_BOTTOM, &title, theme::bold_font(44.0), TEXT, tw);
        theme::text(p, Pos2::new(x, img.bottom() - 6.0), Align2::LEFT_BOTTOM, &subtitle, theme::font(14.0), SUBTEXT, tw);

        // Action row.
        Frame::new().inner_margin(Margin::symmetric(24, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
                let rad = if resp.hovered() { 28.0 } else { 27.0 };
                ui.painter().circle_filled(r.center(), rad, ACCENT);
                theme::paint_icon(ui.painter(), r.center(), 20.0, Icon::Play, Color32::BLACK);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Play").clicked() {
                    self.play_list(key);
                }
                if !has_context && n == 0 {
                    ui.label(RichText::new("Nothing here yet").color(SUBTEXT));
                }
            });
        });
        if let Some(note) = note {
            banner(ui, &note);
        }

        self.track_table(ui, key);
    }

    /// The virtualised track list. Only visible rows are laid out, so very long
    /// playlists cost no more CPU or memory to draw than short ones.
    fn track_table(&mut self, ui: &mut Ui, key: &str) {
        let n = self.lists.get(key).map(|l| l.tracks.len()).unwrap_or(0);
        if n == 0 {
            return;
        }
        let show_album = !key.starts_with("album:");
        let row_h = 56.0;
        // Column header.
        Frame::new().inner_margin(Margin::symmetric(24, 0)).show(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
            let cols = columns(r, show_album);
            let p = ui.painter();
            p.text(Pos2::new(cols.num.center().x, r.center().y), Align2::CENTER_CENTER, "#", theme::font(13.0), SUBTEXT);
            p.text(Pos2::new(cols.title.left(), r.center().y), Align2::LEFT_CENTER, "Title", theme::font(13.0), SUBTEXT);
            if show_album {
                p.text(Pos2::new(cols.album.left(), r.center().y), Align2::LEFT_CENTER, "Album", theme::font(13.0), SUBTEXT);
            }
            p.text(Pos2::new(cols.dur.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, "⏱", theme::font(13.0), SUBTEXT);
            p.hline(r.x_range(), r.bottom(), egui::Stroke::new(1.0, Color32::from_rgb(45, 45, 45)));
        });
        ui.add_space(6.0);

        let current_uri = self.player.item.as_ref().map(|i| i.uri.clone()).unwrap_or_default();
        egui::ScrollArea::vertical()
            .id_salt(("tracks", key))
            .auto_shrink([false, false])
            .show_rows(ui, row_h, n, |ui, range| {
                Frame::new().inner_margin(Margin::symmetric(24, 0)).show(ui, |ui| {
                    for idx in range {
                        let Some(t) = self.lists.get(key).and_then(|l| l.tracks.get(idx)).cloned() else { break };
                        self.track_row(ui, key, idx, &t, row_h, show_album, t.uri == current_uri);
                    }
                });
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn track_row(&mut self, ui: &mut Ui, key: &str, idx: usize, t: &Track, h: f32, show_album: bool, playing: bool) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
        let selected = self.selected_row.as_ref() == Some(&(key.to_owned(), idx));
        if selected {
            ui.painter().rect_filled(rect, 4, theme::SELECTED);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 4, HOVER);
        }
        let cols = columns(rect, show_album);
        let title_color = if playing { ACCENT } else { TEXT };
        if resp.hovered() {
            theme::paint_icon(ui.painter(), cols.num.center(), 12.0, Icon::Play, TEXT);
        } else {
            let n = (idx + 1).to_string();
            ui.painter().text(cols.num.center(), Align2::CENTER_CENTER, n, theme::font(14.0),
                if playing { ACCENT } else { SUBTEXT });
        }
        let mut tx = cols.title.left();
        if show_album {
            let img = Rect::from_min_size(Pos2::new(tx, rect.center().y - 20.0), Vec2::splat(40.0));
            self.cover(ui, img, t.image.as_deref(), "♪", 4);
            tx = img.right() + 12.0;
        }
        let tw = cols.title.right() - tx - 12.0;
        let p = ui.painter();
        theme::text(p, Pos2::new(tx, rect.center().y - 9.0), Align2::LEFT_CENTER, &t.name, theme::font(15.0), title_color, tw);
        theme::text(p, Pos2::new(tx, rect.center().y + 11.0), Align2::LEFT_CENTER, &t.artists, theme::font(13.0), SUBTEXT, tw);
        if show_album {
            theme::text(p, Pos2::new(cols.album.left(), rect.center().y), Align2::LEFT_CENTER, &t.album,
                theme::font(13.5), SUBTEXT, cols.album.width() - 12.0);
        }
        p.text(Pos2::new(cols.dur.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, theme::fmt_ms(t.duration_ms),
            theme::font(13.5), SUBTEXT);

        if resp.double_clicked() || (resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| cols.num.contains(p))) {
            self.play_track_in_list(key, idx);
        } else if resp.clicked() {
            self.selected_row = Some((key.to_owned(), idx));
        }
        resp.context_menu(|ui| {
            if ui.button("Play").clicked() {
                self.play_track_in_list(key, idx);
                ui.close();
            }
            if ui.button("Add to queue").clicked() {
                self.queue_track(&t.uri);
                ui.close();
            }
            if let Some(album_uri) = &t.album_uri
                && !key.starts_with("album:")
                && ui.button("Go to album").clicked()
            {
                let u = album_uri.clone();
                self.open_uri(&u, &t.album);
                ui.close();
            }
            if ui.button("Copy Spotify link").clicked() {
                let link = t.uri.replacen("spotify:", "https://open.spotify.com/", 1).replacen(':', "/", 1);
                ui.ctx().copy_text(link);
                ui.close();
            }
        });
    }

    fn search_view(&mut self, ui: &mut Ui) {
        if !self.signed_in_gate(ui) {
            return;
        }
        if self.searching && self.search.is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space(60.0);
                ui.spinner();
            });
            return;
        }
        let Some((query, results)) = self.search.clone() else {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(RichText::new("Search for songs, artists, albums and playlists").color(SUBTEXT).size(16.0));
            });
            return;
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(24, 8)).show(ui, |ui| {
                if results.tracks.is_empty() && results.albums.is_empty() && results.artists.is_empty() && results.playlists.is_empty() {
                    ui.label(RichText::new(format!("No results for \"{query}\"")).size(18.0));
                    return;
                }
                if !results.tracks.is_empty() {
                    ui.label(RichText::new("Songs").family(theme::bold()).size(22.0));
                    ui.add_space(6.0);
                    let key = "search".to_owned();
                    let list = TrackList {
                        title: query.clone(),
                        tracks: results.tracks.clone(),
                        ..Default::default()
                    };
                    self.lists.insert(key.clone(), list);
                    let current_uri = self.player.item.as_ref().map(|i| i.uri.clone()).unwrap_or_default();
                    for (i, t) in results.tracks.iter().enumerate() {
                        self.track_row(ui, &key, i, t, 56.0, true, t.uri == current_uri);
                    }
                    ui.add_space(18.0);
                }
                if !results.artists.is_empty() {
                    ui.label(RichText::new("Artists").family(theme::bold()).size(22.0));
                    ui.add_space(6.0);
                    let cards = results.artists.iter().map(artist_card).collect();
                    self.card_grid(ui, cards);
                    ui.add_space(6.0);
                }
                if !results.albums.is_empty() {
                    ui.label(RichText::new("Albums").family(theme::bold()).size(22.0));
                    ui.add_space(6.0);
                    let cards = results.albums.iter().map(album_card).collect();
                    self.card_grid(ui, cards);
                    ui.add_space(6.0);
                }
                if !results.playlists.is_empty() {
                    ui.label(RichText::new("Playlists").family(theme::bold()).size(22.0));
                    ui.add_space(6.0);
                    let cards = results
                        .playlists
                        .iter()
                        .map(|p| Card {
                            title: p.name.clone(),
                            sub: format!("By {}", p.owner),
                            image: p.image.clone(),
                            play_uri: Some(p.uri.clone()),
                            open: View::Playlist(p.id.clone()),
                        })
                        .collect();
                    self.card_grid(ui, cards);
                }
            });
        });
    }

    fn artist_view(&mut self, ui: &mut Ui, key: &str) {
        if !self.signed_in_gate(ui) {
            return;
        }
        let Some((name, albums)) = self.artists.get(key).cloned() else {
            self.ensure_loaded();
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.spinner();
            });
            return;
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(24, 8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&name).family(theme::bold()).size(40.0));
                    ui.add_space(12.0);
                    let artist_uri = format!("spotify:artist:{}", key.trim_start_matches("artist:"));
                    if ui.add(pill_button("Play")).clicked() {
                        self.play_uri(&artist_uri);
                    }
                });
                ui.add_space(12.0);
                ui.label(RichText::new("Discography").family(theme::bold()).size(22.0));
                ui.add_space(6.0);
                let cards = albums.iter().map(album_card).collect();
                self.card_grid(ui, cards);
            });
        });
    }

    fn settings_view(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(32, 12)).show(ui, |ui| {
                ui.set_max_width(720.0);
                ui.label(RichText::new("Settings").family(theme::bold()).size(30.0));
                ui.add_space(4.0);
                ui.label(RichText::new(
                    "rust_spot uses two things from Spotify: Spotify Soloist plays the audio, and a free \
                     developer app lets rust_spot browse your library. Both need a Spotify Premium account.",
                ).color(SUBTEXT));
                ui.add_space(16.0);

                section(ui, "1. Spotify Soloist");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Download Soloist for Windows from");
                    ui.hyperlink_to("Spotify's Soloist page", "https://developer.spotify.com/documentation/soloist");
                    ui.label(", unzip it, then choose soloist.exe below.");
                });
                ui.add_space(4.0);
                field(ui, "Path to soloist.exe", &mut self.draft.soloist_path, false,
                    r"C:\Tools\soloist\soloist.exe");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Create your personal Soloist API key in the");
                    ui.hyperlink_to("Spotify for Developers dashboard", "https://developer.spotify.com/dashboard");
                    ui.label("(Soloist API Key page).");
                });
                field(ui, "Soloist API key", &mut self.draft.soloist_api_key, true, "");
                field(ui, "Device name shown in Spotify", &mut self.draft.device_name, false, "rust_spot");
                ui.checkbox(&mut self.draft.launch_soloist, "Start Soloist automatically when rust_spot opens");
                ui.add_space(16.0);

                section(ui, "2. Spotify developer app (for browsing)");
                ui.horizontal_wrapped(|ui| {
                    ui.label("In the");
                    ui.hyperlink_to("dashboard", "https://developer.spotify.com/dashboard");
                    ui.label("click Create app, tick Web API, and add this exact Redirect URI:");
                });
                ui.horizontal(|ui| {
                    let uri = config::redirect_uri();
                    ui.label(RichText::new(&uri).monospace().color(ACCENT));
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(uri);
                    }
                });
                ui.label(RichText::new("Then copy the app's Client ID here. No client secret is needed.").color(SUBTEXT));
                field(ui, "Client ID", &mut self.draft.client_id, false, "");
                ui.add_space(18.0);

                ui.horizontal(|ui| {
                    let changed = self.draft != self.cfg;
                    if ui.add_enabled(changed || self.soloist.is_none(), pill_button("Save")).clicked() {
                        let mut d = self.draft.clone();
                        d.soloist_path = d.soloist_path.trim().trim_matches('"').to_owned();
                        self.draft = d.clone();
                        match d.save() {
                            Ok(()) => {
                                let client_changed = d.client_id != self.cfg.client_id;
                                self.cfg = d;
                                if self.cfg.is_complete() {
                                    if client_changed {
                                        self.auth = Auth::NeedSignIn;
                                    }
                                    let ctx = ui.ctx().clone();
                                    self.start_services(&ctx);
                                    self.settings_msg = Some(("Saved. Soloist is restarting.".into(), true));
                                } else {
                                    self.settings_msg = Some(("Saved. Fill in every field to start.".into(), false));
                                }
                            }
                            Err(e) => self.settings_msg = Some((format!("Could not save settings: {e}"), false)),
                        }
                    }
                    if let Some((m, ok)) = &self.settings_msg {
                        ui.label(RichText::new(m).color(if *ok { SUBTEXT } else { theme::ERROR }));
                    }
                });
                ui.add_space(24.0);
                section(ui, "Status");
                ui.label(format!("Soloist: {}", self.soloist_status));
                ui.label(format!(
                    "Spotify Connect: {}",
                    if !self.player.connected {
                        "not connected".to_owned()
                    } else if self.player.logged_in {
                        format!("signed in as device \"{}\"", self.device_name())
                    } else {
                        format!("waiting for you to pick \"{}\" in a Spotify app", self.device_name())
                    }
                ));
                ui.label(format!(
                    "Settings folder: {}",
                    config::app_dir().display()
                ));
                ui.label(RichText::new(format!("rust_spot {}", env!("CARGO_PKG_VERSION"))).color(SUBTEXT));
            });
        });
    }
}

// ---------------------------------------------------------------------------
// Small helpers

struct Card {
    title: String,
    sub: String,
    image: Option<String>,
    play_uri: Option<String>,
    open: View,
}

fn album_card(a: &Album) -> Card {
    Card {
        title: a.name.clone(),
        sub: if a.year.is_empty() { a.artists.clone() } else { format!("{} · {}", a.year, a.artists) },
        image: a.image.clone(),
        play_uri: Some(a.uri.clone()),
        open: View::Album(a.id.clone()),
    }
}

fn artist_card(a: &Artist) -> Card {
    Card {
        title: a.name.clone(),
        sub: "Artist".into(),
        image: a.image.clone(),
        play_uri: Some(a.uri.clone()),
        open: View::Artist { id: a.id.clone(), name: a.name.clone() },
    }
}

struct Cols {
    num: Rect,
    title: Rect,
    album: Rect,
    dur: Rect,
}

fn columns(r: Rect, show_album: bool) -> Cols {
    let num_w = 40.0;
    let dur_w = 70.0;
    let rest = r.width() - num_w - dur_w;
    let title_w = if show_album { rest * 0.6 } else { rest };
    let num = Rect::from_min_size(r.min, Vec2::new(num_w, r.height()));
    let title = Rect::from_min_size(Pos2::new(num.right() + 8.0, r.top()), Vec2::new(title_w - 8.0, r.height()));
    let album = Rect::from_min_size(Pos2::new(title.right(), r.top()), Vec2::new(rest - title_w, r.height()));
    let dur = Rect::from_min_max(Pos2::new(r.right() - dur_w, r.top()), r.max);
    Cols { num, title, album, dur }
}

fn gradient(rect: Rect, top: Color32, bottom: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    egui::Shape::mesh(mesh)
}

fn nav_arrow(s: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(s).size(20.0))
        .fill(Color32::from_rgb(10, 10, 10))
        .corner_radius(CornerRadius::same(16))
        .min_size(Vec2::splat(32.0))
}

fn pill_button(s: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(s).family(theme::bold()).size(14.5).color(Color32::BLACK))
        .fill(TEXT)
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(0.0, 36.0))
}

fn banner(ui: &mut Ui, msg: &str) {
    Frame::new().inner_margin(Margin::symmetric(24, 6)).show(ui, |ui| {
        Frame::new()
            .fill(Color32::from_rgb(30, 42, 56))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(msg).size(14.0));
            });
    });
}

fn section(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).family(theme::bold()).size(18.0));
    ui.add_space(4.0);
}

fn field(ui: &mut Ui, label: &str, value: &mut String, password: bool, hint: &str) {
    ui.label(RichText::new(label).color(SUBTEXT).size(13.0));
    ui.add(
        egui::TextEdit::singleline(value)
            .password(password)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(10, 7)),
    );
    ui.add_space(4.0);
}
