//! All drawing: top bar, library sidebar, main views, Now Playing panel and player bar.

use crate::api::{Album, Item, Kind, Track, TrackList};
use crate::app::{Auth, HomeFilter, LibFilter, RightPanel, RustSpot, Section, View};
use crate::config;
use crate::icons::{self, Icon};
use crate::menu;
use crate::soloist;
use crate::theme::{
    self, ELEVATED, HOVER, PANEL, SELECTED, SUBTEXT, TEXT, accent, accent_dark,
};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, Ui, UiBuilder, Vec2,
};
use std::time::Duration;

const GAP: f32 = 16.0;
const MIN_CARD: f32 = 168.0;

pub fn draw(app: &mut RustSpot, ui: &mut Ui) {
    let ctx = ui.ctx().clone();

    if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Space)) {
        app.toggle_play();
    }
    if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::L)) {
        app.focus_search = true;
    }
    // Mouse back/forward buttons, Alt+Left/Right and keyboard browser keys
    // move through page history like the desktop app.
    let (back, fwd) = ctx.input(|i| {
        (
            i.pointer.button_pressed(egui::PointerButton::Extra1)
                || i.key_pressed(egui::Key::BrowserBack)
                || (i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)),
            i.pointer.button_pressed(egui::PointerButton::Extra2)
                || i.key_pressed(egui::Key::BrowserForward)
                || (i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight)),
        )
    });
    if back {
        app.go_back();
    } else if fwd {
        app.go_forward();
    }

    egui::Panel::top("topbar")
        .exact_size(64.0)
        .show_separator_line(false)
        .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(12, 8)))
        .show(ui, |ui| top_bar(app, ui));

    egui::Panel::bottom("player")
        .exact_size(80.0)
        .show_separator_line(false)
        .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(12, 6)))
        .show(ui, |ui| player_bar(app, ui));

    let lib = egui::Panel::left("library")
        .show_separator_line(false)
        .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 8, right: 4, top: 0, bottom: 0 }));
    let lib = if app.cfg.library_collapsed {
        lib.resizable(false).exact_size(84.0)
    } else {
        lib.resizable(true).default_size(320.0).size_range(260.0..=480.0)
    };
    lib.show(ui, |ui| library(app, ui));

    if let Some(panel) = app.right_panel {
        egui::Panel::right("nowplaying")
            .resizable(true)
            .default_size(300.0)
            .size_range(260.0..=440.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 4, right: 8, top: 0, bottom: 0 }))
            .show(ui, |ui| right_panel(app, ui, panel));
    }

    egui::CentralPanel::default()
        .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(4, 0)))
        .show(ui, |ui| {
            Frame::new()
                .fill(PANEL)
                .corner_radius(8)
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.set_clip_rect(ui.max_rect());
                    main_view(app, ui);
                });
        });

    pin_dialog(app, &ctx);
    toast(app, &ctx);
}

// ---------------------------------------------------------------------------
// Shared pieces

/// Paints a cover image (or a placeholder) into `rect`.
fn cover(app: &mut RustSpot, ui: &Ui, rect: Rect, url: Option<&str>, placeholder: Icon, radius: f32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let r = radius.min(255.0) as u8;
    let px = rect.width() * ui.ctx().pixels_per_point();
    match app.texture(url, px) {
        Some(tex) => {
            egui::Image::from_texture((tex.id(), rect.size()))
                .corner_radius(r)
                .paint_at(ui, rect);
        }
        None => {
            ui.painter().rect_filled(rect, r, Color32::from_rgb(40, 40, 40));
            icons::paint(ui.painter(), rect.center(), rect.height() * 0.38, placeholder, theme::DIM);
        }
    }
}

fn placeholder_for(kind: Kind) -> Icon {
    match kind {
        Kind::Artist => Icon::Person,
        Kind::Show => Icon::Podcast,
        Kind::Pin => Icon::Pin,
        _ => Icon::Note,
    }
}

/// Paints the Liked Songs artwork (accent gradient with a heart).
fn liked_art(ui: &Ui, rect: Rect, radius: f32) {
    let top = accent_dark();
    let mesh = diagonal_gradient(rect, theme::darken(accent(), 0.15), top);
    ui.painter().add(mesh);
    // Round the corners by overpainting with the background is fiddly; a small
    // radius on a solid rect reads the same at this size.
    let _ = radius;
    icons::paint(ui.painter(), rect.center(), rect.height() * 0.38, Icon::HeartFilled, TEXT);
}

fn item_art(app: &mut RustSpot, ui: &Ui, rect: Rect, item: &Item, radius: f32) {
    match item.kind {
        Kind::Liked => liked_art(ui, rect, radius),
        Kind::Pin => {
            ui.painter().rect_filled(rect, radius as u8, accent_dark());
            icons::paint(ui.painter(), rect.center(), rect.height() * 0.38, Icon::Pin, accent());
        }
        Kind::Artist => cover(app, ui, rect, item.image.as_deref(), Icon::Person, rect.width() / 2.0),
        k => cover(app, ui, rect, item.image.as_deref(), placeholder_for(k), radius),
    }
}

fn diagonal_gradient(rect: Rect, a: Color32, b: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), a);
    mesh.colored_vertex(rect.right_top(), b);
    mesh.colored_vertex(rect.left_bottom(), b);
    mesh.colored_vertex(rect.right_bottom(), theme::darken(b, 0.3));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    egui::Shape::mesh(mesh)
}

fn vertical_gradient(rect: Rect, top: Color32, bottom: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    egui::Shape::mesh(mesh)
}

/// Header tint: the cover's average colour, slightly muted, else the accent.
fn header_color(app: &RustSpot, url: Option<&str>) -> Color32 {
    let c = url
        .and_then(|u| app.avg_colors.get(u).copied())
        .unwrap_or_else(|| theme::darken(accent(), 0.45));
    // Keep it from being too bright behind white text.
    let lum = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if lum > 140.0 { theme::darken(c, 1.0 - 140.0 / lum) } else { c }
}

fn round_button(ui: &mut Ui, icon: Icon, diameter: f32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    let enabled = ui.is_enabled();
    let bg = if resp.hovered() && enabled { HOVER } else { Color32::from_rgb(18, 18, 18) };
    ui.painter().circle_filled(rect.center(), diameter / 2.0, bg);
    let fg = if enabled { TEXT } else { theme::DIM };
    icons::paint(ui.painter(), rect.center(), diameter * 0.45, icon, fg);
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn pill_button(s: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(s).family(theme::bold()).size(14.5).color(Color32::BLACK))
        .fill(TEXT)
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(0.0, 36.0))
}

fn outline_button(s: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(s).family(theme::bold()).size(13.5))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, Color32::from_rgb(120, 120, 120)))
        .corner_radius(CornerRadius::same(16))
        .min_size(Vec2::new(0.0, 32.0))
}

fn banner(ui: &mut Ui, msg: &str) {
    Frame::new().inner_margin(Margin::symmetric(24, 6)).show(ui, |ui| {
        Frame::new()
            .fill(ELEVATED)
            .corner_radius(6)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(msg).size(14.0));
            });
    });
}

fn spinner_block(ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(80.0);
        ui.spinner();
    });
}

fn toast(app: &mut RustSpot, ctx: &egui::Context) {
    let Some((msg, at)) = &app.toast else { return };
    if at.elapsed() > Duration::from_secs(4) {
        app.toast = None;
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(500));
    let msg = msg.clone();
    egui::Area::new(egui::Id::unique("toast"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -100.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(Color32::from_rgb(46, 119, 208))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.label(RichText::new(msg).color(TEXT).size(14.0));
                });
        });
}

fn pin_dialog(app: &mut RustSpot, ctx: &egui::Context) {
    let Some((mut link, mut name)) = app.pin_dialog.take() else { return };
    let mut open = true;
    let mut done = false;
    egui::Window::new("Pin a playlist")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new(
                "Paste a Spotify link, such as your Discover Weekly or a Daily Mix. \
                 In Spotify, use Share > Copy link to playlist.",
            ).color(SUBTEXT));
            ui.add_space(8.0);
            ui.add(egui::TextEdit::singleline(&mut link).hint_text("https://open.spotify.com/playlist/…")
                .desired_width(f32::INFINITY).margin(Margin::symmetric(10, 7)));
            ui.add(egui::TextEdit::singleline(&mut name).hint_text("Name (e.g. Discover Weekly)")
                .desired_width(f32::INFINITY).margin(Margin::symmetric(10, 7)));
            ui.add_space(6.0);
            ui.label(RichText::new(
                "Spotify doesn't let apps read the songs in its own mixes, so pinned items can be played but not opened.",
            ).color(theme::DIM).size(12.5));
            ui.add_space(8.0);
            if ui.add(pill_button("Pin")).clicked() {
                match app.add_pin(&link, &name) {
                    Ok(()) => done = true,
                    Err(e) => app.toast(e),
                }
            }
        });
    if open && !done {
        app.pin_dialog = Some((link, name));
    }
}

// ---------------------------------------------------------------------------
// Top bar

/// Spotify's official full logo, which Spotify's design rules require next to
/// their content. Files are Spotify's own (assets/spotify_logo_*.png, resized
/// only). Rules followed: never below 70 px wide, green only on black, white
/// on other dark backgrounds, clear space of half the logo's height around it,
/// never over artwork. Clicking it opens the Spotify app.
fn spotify_logo(app: &mut RustSpot, ui: &mut Ui, green: bool, height: f32) {
    let (g, w) = app.spotify_logos.get_or_insert_with(|| {
        let load = |name: &str, bytes: &[u8]| {
            let img = image::load_from_memory(bytes).expect("bundled logo").to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            ui.ctx().load_texture(name, color, egui::TextureOptions::LINEAR)
        };
        (
            load("spotify-logo-green", include_bytes!("../assets/spotify_logo_green.png")),
            load("spotify-logo-white", include_bytes!("../assets/spotify_logo_white.png")),
        )
    });
    let tex = if green { g.clone() } else { w.clone() };
    let size = tex.size_vec2();
    let width = (height * size.x / size.y).max(70.0);
    let height = width * size.y / size.x;
    let resp = ui
        .add(egui::Image::new((tex.id(), Vec2::new(width, height))).sense(Sense::click()))
        .on_hover_text("Open Spotify")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() && open::that("spotify:").is_err() {
        let _ = open::that("https://open.spotify.com");
    }
}

fn top_bar(app: &mut RustSpot, ui: &mut Ui) {
    let full = ui.available_rect_before_wrap();
    // Left: back / forward.
    ui.scope_builder(UiBuilder::new().max_rect(full).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.add_space(4.0);
        ui.add_enabled_ui(app.can_go_back(), |ui| {
            if round_button(ui, Icon::Back, 32.0, "Go back").clicked() {
                app.go_back();
            }
        });
        ui.add_enabled_ui(app.can_go_forward(), |ui| {
            if round_button(ui, Icon::Forward, 32.0, "Go forward").clicked() {
                app.go_forward();
            }
        });
        // Clear space of at least half the logo's height on each side.
        ui.add_space(16.0);
        spotify_logo(app, ui, true, 24.0);
    });

    // Center: home + search.
    let search_w = (full.width() * 0.4).clamp(240.0, 480.0);
    let center_w = 48.0 + 8.0 + search_w;
    let center = Rect::from_center_size(full.center(), Vec2::new(center_w, 48.0));
    ui.scope_builder(UiBuilder::new().max_rect(center).layout(Layout::left_to_right(Align::Center)), |ui| {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
        let bg = if resp.hovered() { HOVER } else { ELEVATED };
        ui.painter().circle_filled(r.center(), 24.0, bg);
        let home = app.view == View::Home;
        icons::paint(ui.painter(), r.center(), 22.0, if home { Icon::HomeFilled } else { Icon::Home },
            if home || resp.hovered() { TEXT } else { SUBTEXT });
        if resp.on_hover_text("Home").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.navigate(View::Home);
        }
        ui.add_space(8.0);

        let (box_rect, _) = ui.allocate_exact_size(Vec2::new(search_w, 48.0), Sense::hover());
        let edit_id = ui.scope_id().with("search");
        let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
        let hovered = ui.rect_contains_pointer(box_rect);
        ui.painter().rect_filled(box_rect, 24, if hovered && !focused { HOVER } else { ELEVATED });
        if focused {
            ui.painter().rect_stroke(box_rect, 24, Stroke::new(2.0, TEXT), egui::StrokeKind::Inside);
        }
        icons::paint(ui.painter(), box_rect.left_center() + Vec2::new(24.0, 0.0), 20.0, Icon::Search,
            if focused { TEXT } else { SUBTEXT });
        let edit_rect = Rect::from_min_max(box_rect.min + Vec2::new(48.0, 8.0), box_rect.max - Vec2::new(16.0, 8.0));
        let r = ui.put(
            edit_rect,
            egui::TextEdit::singleline(&mut app.query)
                .id(edit_id)
                .frame(Frame::NONE)
                .hint_text(RichText::new("What do you want to play?").color(SUBTEXT))
                .font(theme::font(15.5))
                .align(Align2::LEFT_CENTER),
        );
        if app.focus_search {
            app.focus_search = false;
            r.request_focus();
        }
        if r.gained_focus() && app.view != View::Search {
            app.navigate(View::Search);
        }
        if r.changed() {
            app.query_edited();
        }
    });

    // Right: settings + account.
    ui.scope_builder(UiBuilder::new().max_rect(full).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.add_space(4.0);
        match &app.auth {
            Auth::SignedIn(name) => {
                let initial = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                let name = name.clone();
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                ui.painter().circle_filled(rect.center(), 20.0, ELEVATED);
                ui.painter().circle_filled(rect.center(), 15.0, accent());
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, initial, theme::bold_font(14.0), theme::BG);
                let resp = resp.on_hover_text(&name).on_hover_cursor(egui::CursorIcon::PointingHand);
                egui::Popup::menu(&resp).show(|ui| {
                    ui.set_min_width(180.0);
                    ui.label(RichText::new(name).color(SUBTEXT));
                    ui.separator();
                    if ui.button("Settings").clicked() {
                        app.navigate(View::Settings);
                    }
                    if ui.button("Sign out of Spotify").clicked() {
                        app.sign_out();
                    }
                });
            }
            Auth::NeedSignIn if app.cfg.is_complete() => {
                if ui.add(pill_button("Sign in")).clicked() {
                    app.sign_in();
                }
            }
            Auth::SigningIn => {
                ui.spinner();
                ui.label(RichText::new("Finish signing in in your browser").color(SUBTEXT));
            }
            _ => {}
        }
        if theme::icon_button(ui, Icon::Gear, 18.0, app.view == View::Settings, "Settings").clicked() {
            app.navigate(View::Settings);
        }
    });
}

// ---------------------------------------------------------------------------
// Library sidebar

fn library_items(app: &RustSpot) -> Vec<Item> {
    let f = app.lib_filter;
    let mut out = Vec::new();
    let want = |x: LibFilter| f.is_none() || f == Some(x);
    if want(LibFilter::Playlists) {
        out.push(Item {
            kind: Kind::Liked,
            uri: "liked".into(),
            title: "Liked Songs".into(),
            subtitle: "Playlist".into(),
            ..Default::default()
        });
        out.extend(app.pin_items());
        out.extend(app.playlists.iter().map(|p| {
            let mut i = p.item();
            i.subtitle = format!("Playlist · {}", p.owner);
            i
        }));
    }
    if let Some(h) = &app.home {
        if want(LibFilter::Albums) {
            out.extend(h.albums.iter().cloned().map(|mut i| {
                let artist = i.subtitle.split(" · ").last().unwrap_or("").to_owned();
                i.subtitle = format!("Album · {artist}");
                i
            }));
        }
        if want(LibFilter::Artists) {
            out.extend(h.followed.iter().cloned());
        }
        if want(LibFilter::Podcasts) {
            out.extend(h.shows.iter().cloned());
        }
    }
    out
}

fn item_selected(app: &RustSpot, item: &Item) -> bool {
    match (&app.view, item.kind) {
        (View::Liked, Kind::Liked) => true,
        (View::Playlist(id), Kind::Playlist) => *id == item.id,
        (View::Album(id), Kind::Album) => *id == item.id,
        (View::Artist { id, .. }, Kind::Artist) => *id == item.id,
        (View::Show(id), Kind::Show) => *id == item.id,
        _ => false,
    }
}

fn library(app: &mut RustSpot, ui: &mut Ui) {
    let collapsed = app.cfg.library_collapsed;
    Frame::new()
        .fill(PANEL)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(8, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(ui.available_height());

            // Header.
            if collapsed {
                ui.vertical_centered(|ui| {
                    if theme::icon_button(ui, Icon::Library, 22.0, false, "Expand Your Library").clicked() {
                        app.cfg.library_collapsed = false;
                        app.save_cfg();
                    }
                    if theme::icon_button(ui, Icon::Plus, 18.0, false, "Pin a playlist by link").clicked() {
                        app.pin_dialog = Some(Default::default());
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(170.0, 36.0), Sense::click());
                    let c = if resp.hovered() { TEXT } else { SUBTEXT };
                    icons::paint(ui.painter(), r.left_center() + Vec2::new(16.0, 0.0), 22.0, Icon::Library, c);
                    ui.painter().text(r.left_center() + Vec2::new(36.0, 0.0), Align2::LEFT_CENTER,
                        "Your Library", theme::bold_font(15.5), c);
                    if resp.on_hover_text("Collapse Your Library").clicked() {
                        app.cfg.library_collapsed = true;
                        app.save_cfg();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::icon_button(ui, Icon::Plus, 18.0, false, "Pin a playlist by link").clicked() {
                            app.pin_dialog = Some(Default::default());
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    ui.add_space(4.0);
                    for (f, label) in [
                        (LibFilter::Playlists, "Playlists"),
                        (LibFilter::Albums, "Albums"),
                        (LibFilter::Artists, "Artists"),
                        (LibFilter::Podcasts, "Podcasts"),
                    ] {
                        let sel = app.lib_filter == Some(f);
                        if theme::chip(ui, label, sel).clicked() {
                            app.lib_filter = if sel { None } else { Some(f) };
                        }
                    }
                });
                ui.add_space(8.0);
            }

            let items = library_items(app);
            let playing_ctx = app.player.context_uri.clone();
            egui::ScrollArea::vertical()
                .id_salt("library")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if app.playlists_loading && app.playlists.is_empty() {
                        ui.vertical_centered(|ui| ui.spinner());
                    }
                    for item in &items {
                        let selected = item_selected(app, item);
                        let playing = !playing_ctx.is_empty()
                            && (item.uri == playing_ctx
                                || (item.kind == Kind::Liked && playing_ctx.contains(":collection")));
                        let resp = if collapsed {
                            library_tile(app, ui, item, selected)
                        } else {
                            library_row(app, ui, item, selected, playing)
                        };
                        if resp.double_clicked() {
                            app.play_item(item);
                        } else if resp.clicked() {
                            app.open_item(item);
                        }
                        library_menu(app, &resp, item);
                    }
                });
        });
}

fn library_menu(app: &mut RustSpot, resp: &egui::Response, item: &Item) {
    resp.context_menu(|ui| {
        if ui.button("Play").clicked() {
            app.play_item(item);
            ui.close();
        }
        if item.kind != Kind::Pin && ui.button("Open").clicked() {
            app.open_item(item);
            ui.close();
        }
        if item.kind == Kind::Pin && ui.button("Remove pin").clicked() {
            app.remove_pin(&item.uri);
            ui.close();
        }
    });
}

fn library_row(app: &mut RustSpot, ui: &mut Ui, item: &Item, selected: bool, playing: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    if selected {
        ui.painter().rect_filled(rect, 6, SELECTED);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 6, HOVER);
    }
    let img = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::splat(48.0));
    item_art(app, ui, img, item, 4.0);
    let x = img.right() + 12.0;
    let w = rect.right() - x - 30.0;
    let p = ui.painter();
    theme::text(p, Pos2::new(x, rect.center().y - 10.0), Align2::LEFT_CENTER, &item.title,
        theme::font(15.0), if playing { accent() } else { TEXT }, w);
    theme::text(p, Pos2::new(x, rect.center().y + 11.0), Align2::LEFT_CENTER, &item.subtitle,
        theme::font(13.0), SUBTEXT, w);
    if playing {
        icons::paint(p, rect.right_center() - Vec2::new(18.0, 0.0), 14.0, Icon::Volume2, accent());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn library_tile(app: &mut RustSpot, ui: &mut Ui, item: &Item, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    if selected {
        ui.painter().rect_filled(rect, 6, SELECTED);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 6, HOVER);
    }
    let img = Rect::from_center_size(rect.center(), Vec2::splat(48.0));
    item_art(app, ui, img, item, 4.0);
    resp.on_hover_text(format!("{}\n{}", item.title, item.subtitle))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------------------------------------------------------------------------
// Right panel: Now Playing / Queue

fn right_panel(app: &mut RustSpot, ui: &mut Ui, panel: RightPanel) {
    Frame::new()
        .fill(PANEL)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(ui.available_height());
            ui.horizontal(|ui| {
                let close_w = 40.0;
                let more_w = if panel == RightPanel::NowPlaying && app.player.item.is_some() { 36.0 } else { 0.0 };
                let w = ui.available_width() - close_w - more_w;
                match panel {
                    RightPanel::NowPlaying => {
                        let title = if app.player.context_name.is_empty() {
                            "Now playing".to_owned()
                        } else {
                            app.player.context_name.clone()
                        };
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::hover());
                        let ctx_uri = app.player.context_uri.clone();
                        if !app.player.context_name.is_empty() && !ctx_uri.is_empty() {
                            if link_text(ui, r.left_center(), Align2::LEFT_CENTER, &title, theme::bold_font(16.0), TEXT, w, "np-ctx")
                                .clicked()
                            {
                                app.open_uri(&ctx_uri, &title);
                            }
                        } else {
                            theme::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &title, theme::bold_font(16.0), TEXT, w);
                        }
                        if let Some(item) = app.player.item.clone() {
                            let more = theme::icon_button(ui, Icon::More, 16.0, false, "More options");
                            let song = menu::Song::from_playing(&item);
                            egui::Popup::menu(&more).show(|ui| menu::song_menu(app, ui, &song, false));
                        }
                    }
                    RightPanel::Queue | RightPanel::Recent => {
                        // Tabs: Queue | Recently played, underlined in the accent colour.
                        ui.spacing_mut().item_spacing.x = 18.0;
                        for (tab, label) in [(RightPanel::Queue, "Queue"), (RightPanel::Recent, "Recently played")] {
                            let sel = panel == tab;
                            let font = theme::bold_font(15.0);
                            let tw = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), TEXT).size().x;
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(tw, 28.0), Sense::click());
                            let c = if sel || resp.hovered() { TEXT } else { SUBTEXT };
                            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, font, c);
                            if sel {
                                ui.painter().hline(r.x_range(), r.bottom() + 3.0, Stroke::new(2.0, accent()));
                            }
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                app.right_panel = Some(tab);
                            }
                        }
                        ui.add_space((ui.available_width() - close_w).max(0.0));
                    }
                }
                if theme::icon_button(ui, Icon::Close, 14.0, false, "Close").clicked() {
                    app.right_panel = None;
                    app.cfg.show_now_playing = false;
                    app.save_cfg();
                }
            });
            ui.add_space(10.0);
            egui::ScrollArea::vertical().id_salt("np").auto_shrink([false, false]).show(ui, |ui| {
                // Leave room for the scroll bar; content that is exactly as
                // wide as the panel makes the resizable panel creep wider.
                ui.set_max_width(ui.available_width() - 10.0);
                match panel {
                    RightPanel::NowPlaying => now_playing(app, ui),
                    RightPanel::Queue => queue(app, ui),
                    RightPanel::Recent => recent(app, ui),
                }
            });
        });
}

fn now_playing(app: &mut RustSpot, ui: &mut Ui) {
    let Some(item) = app.player.item.clone() else {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            icons::paint(ui.painter(), ui.cursor().min + Vec2::new(ui.available_width() / 2.0, 30.0), 48.0, Icon::Note, theme::DIM);
            ui.add_space(70.0);
            ui.label(RichText::new("Nothing playing").color(SUBTEXT).size(15.0));
            ui.add_space(4.0);
            ui.label(RichText::new(connection_hint(app)).color(theme::DIM).size(13.0));
        });
        return;
    };
    let w = ui.available_width();
    let (img, _) = ui.allocate_exact_size(Vec2::splat(w), Sense::hover());
    cover(app, ui, img, item.cover.as_deref(), Icon::Note, 8.0);
    // Attribution for the song shown, below (never over) the artwork.
    ui.add_space(12.0);
    spotify_logo(app, ui, false, 21.0);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let tw = ui.available_width() - 76.0;
        ui.vertical(|ui| {
            ui.set_width(tw);
            let (r, _) = ui.allocate_exact_size(Vec2::new(tw, 30.0), Sense::hover());
            if item.parent_uri.is_empty() {
                theme::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &item.name, theme::bold_font(22.0), TEXT, tw);
            } else if link_text(ui, r.left_center(), Align2::LEFT_CENTER, &item.name, theme::bold_font(22.0), TEXT, tw, "np-title")
                .clicked()
            {
                app.open_uri(&item.parent_uri, &item.parent_name);
            }
            let (r, _) = ui.allocate_exact_size(Vec2::new(tw, 20.0), Sense::hover());
            if let Some((u, n)) = links(ui, r.left_center(), &item.artist_list, &item.artists, theme::font(14.5), SUBTEXT, tw, "np-artists") {
                app.open_uri(&u, &n);
            }
        });
        ui.spacing_mut().item_spacing.x = 2.0;
        let share = theme::icon_button(ui, Icon::Share, 18.0, false, "Share");
        let song = menu::Song::from_playing(&item);
        egui::Popup::menu(&share).show(|ui| menu::share_items(ui, &song));
        heart(app, ui, &item.uri, 20.0);
    });
    if item.uri.starts_with("spotify:track:") {
        ui.add_space(8.0);
        if ui.add(outline_button("Start radio")).on_hover_text("Play this song, then let Spotify's autoplay continue with similar songs").clicked() {
            app.start_radio(&item.uri, &item.name);
        }
    }
    ui.add_space(18.0);

    if let Some(next) = app.player.upcoming.first().cloned() {
        Frame::new().fill(ELEVATED).corner_radius(8).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Next in queue").family(theme::bold()).size(15.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Label::new(RichText::new("Open queue").size(13.0).color(SUBTEXT)).sense(Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        app.right_panel = Some(RightPanel::Queue);
                    }
                });
            });
            ui.add_space(6.0);
            if queue_row(app, ui, &next, false, "np-next") {
                app.jump_in_queue(0);
            }
        });
    }
    if !item.parent_name.is_empty() {
        ui.add_space(12.0);
        Frame::new().fill(ELEVATED).corner_radius(8).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("From the album").color(SUBTEXT).size(12.5));
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
            theme::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &item.parent_name, theme::bold_font(16.0), TEXT, r.width());
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.open_uri(&item.parent_uri, &item.parent_name);
            }
        });
    }
    about_artist(app, ui, &item);
}

/// "About the artist": a wide picture with the name; opens the artist page.
fn about_artist(app: &mut RustSpot, ui: &mut Ui, item: &soloist::Item) {
    let Some((name, uri)) = item.artist_list.first().cloned() else { return };
    let Some(info) = app.artist_info.get(&uri).cloned() else { return };
    ui.add_space(12.0);
    // A little under the full width, so the resizable panel doesn't grow to fit it.
    let w = (ui.available_width() - 2.0).floor();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, w * 0.62 + 52.0), Sense::click());
    ui.painter().rect_filled(rect, 8, if resp.hovered() { HOVER } else { ELEVATED });
    let img = Rect::from_min_size(rect.min, Vec2::new(w, w * 0.62));
    // Crop the square picture to the card's shape, keeping the top (faces).
    let px = w * ui.ctx().pixels_per_point();
    if let Some(tex) = app.texture(info.image.as_deref(), px) {
        egui::Image::from_texture((tex.id(), img.size()))
            .uv(Rect::from_min_max(Pos2::new(0.0, 0.05), Pos2::new(1.0, 0.67)))
            .corner_radius(egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 })
            .paint_at(ui, img);
    }
    let p = ui.painter();
    // Darken the top of the picture so the heading stays readable.
    let shade = Rect::from_min_size(img.min, Vec2::new(w, 56.0));
    p.add(vertical_gradient(shade, Color32::from_black_alpha(150), Color32::TRANSPARENT));
    theme::text(p, img.left_top() + Vec2::new(14.0, 20.0), Align2::LEFT_CENTER, "About the artist",
        theme::bold_font(15.0), TEXT, w - 28.0);
    theme::text(p, Pos2::new(rect.left() + 14.0, img.bottom() + 26.0), Align2::LEFT_CENTER, &name,
        theme::bold_font(16.0), TEXT, w - 28.0);
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        app.open_uri(&uri, &name);
    }
}

fn queue(app: &mut RustSpot, ui: &mut Ui) {
    ui.label(RichText::new("Now playing").family(theme::bold()).size(15.0));
    ui.add_space(4.0);
    match app.player.item.clone() {
        Some(item) => {
            queue_row(app, ui, &item, true, "now");
        }
        None => {
            ui.label(RichText::new("Nothing playing").color(SUBTEXT));
        }
    }
    ui.add_space(16.0);
    let next = if app.player.context_name.is_empty() {
        "Next up".to_owned()
    } else {
        format!("Next from: {}", app.player.context_name)
    };
    ui.label(RichText::new(next).family(theme::bold()).size(15.0));
    ui.add_space(4.0);
    let upcoming = app.player.upcoming.clone();
    if upcoming.is_empty() {
        ui.label(RichText::new("The queue is empty").color(SUBTEXT));
    }
    for (i, item) in upcoming.iter().enumerate() {
        if queue_row(app, ui, item, false, ("up", i)) {
            app.jump_in_queue(i);
        }
    }
}

/// The queue panel's "Recently played" tab: newest first; click to play.
fn recent(app: &mut RustSpot, ui: &mut Ui) {
    let Some(list) = app.recent.clone() else {
        spinner_block(ui);
        return;
    };
    if list.is_empty() {
        ui.label(RichText::new("Songs you play will show up here").color(SUBTEXT));
        return;
    }
    let uris: Vec<String> = list.iter().map(|t| t.uri.clone()).collect();
    for (i, t) in list.iter().enumerate() {
        let item = soloist::Item {
            uri: t.uri.clone(),
            name: t.name.clone(),
            artists: t.artists.clone(),
            artist_list: t.artist_list.clone(),
            parent_name: t.album.clone(),
            parent_uri: t.album_uri.clone().unwrap_or_default(),
            cover: t.image.clone(),
            duration_ms: t.duration_ms,
        };
        if queue_row(app, ui, &item, false, ("recent", i)) {
            app.play_uris(uris.clone(), i);
        }
    }
}

/// Paints one queue row like the desktop app: on hover the row lights up,
/// a play button covers the art and a ••• menu button appears. The song
/// name links to its album and each artist to their page. Returns true when
/// a playable row was clicked.
fn queue_row(app: &mut RustSpot, ui: &mut Ui, item: &soloist::Item, current: bool, salt: impl std::hash::Hash + std::fmt::Debug + Copy) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    // Hover also counts while this row's menu is open.
    let menu_id = ui.scope_id().with((salt, "q-more"));
    let menu_open = egui::Popup::is_id_open(ui.ctx(), menu_id.with("popup"));
    let hovered = resp.contains_pointer() || menu_open;
    if hovered {
        ui.painter().rect_filled(rect, 6, HOVER);
    }
    let img = Rect::from_min_size(rect.min + Vec2::new(4.0, 8.0), Vec2::splat(40.0));
    cover(app, ui, img, item.cover.as_deref(), Icon::Note, 4.0);
    if hovered && !current {
        ui.painter().rect_filled(img, 4, Color32::from_black_alpha(140));
        icons::paint(ui.painter(), img.center(), 16.0, Icon::Play, TEXT);
    }
    let x = img.right() + 12.0;
    let more_w = if hovered { 36.0 } else { 4.0 };
    let w = rect.right() - x - more_w;
    let title_color = if current { accent() } else { TEXT };
    let title_pos = Pos2::new(x, rect.center().y - 9.0);
    let mut link = None;
    if item.parent_uri.starts_with("spotify:album:") {
        if link_text(ui, title_pos, Align2::LEFT_CENTER, &item.name, theme::font(14.5), title_color, w, (salt, "q-title")).clicked() {
            link = Some((item.parent_uri.clone(), item.parent_name.clone()));
        }
    } else {
        theme::text(ui.painter(), title_pos, Align2::LEFT_CENTER, &item.name, theme::font(14.5), title_color, w);
    }
    let artist_color = if hovered { TEXT } else { SUBTEXT };
    if let Some(c) = links(ui, Pos2::new(x, rect.center().y + 11.0), &item.artist_list, &item.artists,
        theme::font(13.0), artist_color, w, (salt, "q-artists"))
    {
        link = Some(c);
    }
    let song = menu::Song::from_playing(item);
    let mut more_clicked = false;
    if hovered {
        let c = Pos2::new(rect.right() - 20.0, rect.center().y);
        let more = ui.interact(Rect::from_center_size(c, Vec2::splat(28.0)), menu_id, Sense::click());
        icons::paint(ui.painter(), c, 16.0, Icon::More, if more.hovered() { TEXT } else { SUBTEXT });
        let more = more.on_hover_text(format!("More options for {}", item.name)).on_hover_cursor(egui::CursorIcon::PointingHand);
        more_clicked = more.clicked();
        egui::Popup::menu(&more).show(|ui| menu::song_menu(app, ui, &song, false));
    }
    resp.container_context_menu(|ui| menu::song_menu(app, ui, &song, false));
    if let Some((u, n)) = link {
        app.open_uri(&u, &n);
        return false;
    }
    !current && !more_clicked && resp.clicked()
}

fn heart(app: &mut RustSpot, ui: &mut Ui, uri: &str, size: f32) {
    if !uri.starts_with("spotify:track:") || !app.signed_in() {
        return;
    }
    let saved = app.saved.get(uri).copied().unwrap_or(false);
    let icon = if saved { Icon::HeartFilled } else { Icon::Heart };
    let tip = if saved { "Remove from Liked Songs" } else { "Save to Liked Songs" };
    if theme::icon_button(ui, icon, size, saved, tip).clicked() {
        app.toggle_saved(uri);
    }
}

/// Paints comma-separated names where each one is a link (underlined on
/// hover). Returns the (uri, name) that was clicked.
#[allow(clippy::too_many_arguments)]
fn links(
    ui: &Ui,
    left_center: Pos2,
    parts: &[(String, String)],
    fallback: &str,
    font: egui::FontId,
    color: Color32,
    max_w: f32,
    salt: impl std::hash::Hash + std::fmt::Debug,
) -> Option<(String, String)> {
    if parts.is_empty() {
        theme::text(ui.painter(), left_center, Align2::LEFT_CENTER, fallback, font, color, max_w);
        return None;
    }
    let p = ui.painter();
    let mut x = left_center.x;
    let end = left_center.x + max_w;
    let mut clicked = None;
    for (i, (name, uri)) in parts.iter().enumerate() {
        if i > 0 {
            let r = theme::text(p, Pos2::new(x, left_center.y), Align2::LEFT_CENTER, ", ", font.clone(), color, end - x);
            x = r.right();
        }
        if end - x < 12.0 {
            break;
        }
        let r = theme::text(p, Pos2::new(x, left_center.y), Align2::LEFT_CENTER, name, font.clone(), color, end - x);
        let truncated = r.right() >= end - 1.0;
        if !uri.is_empty() {
            let resp = ui.interact(r, ui.scope_id().with((&salt, i, "link")), Sense::click());
            if resp.hovered() {
                theme::text(p, r.left_center(), Align2::LEFT_CENTER, name, font.clone(), TEXT, r.width() + 1.0);
                p.hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, TEXT));
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                clicked = Some((uri.clone(), name.clone()));
            }
        }
        x = r.right();
        if truncated {
            break;
        }
    }
    clicked
}

/// Paints `s` as a link: white and underlined on hover, with a hand cursor.
/// Returns the response so the caller can act on a click.
#[allow(clippy::too_many_arguments)]
fn link_text(
    ui: &Ui,
    pos: Pos2,
    align: Align2,
    s: &str,
    font: egui::FontId,
    color: Color32,
    max_w: f32,
    salt: impl std::hash::Hash + std::fmt::Debug,
) -> egui::Response {
    let p = ui.painter();
    let r = theme::text(p, pos, align, s, font.clone(), color, max_w);
    let resp = ui.interact(r, ui.scope_id().with((salt, "link-text")), Sense::click());
    if resp.hovered() {
        // Grey text brightens; white or accent text keeps its colour.
        let c = if color == SUBTEXT { TEXT } else { color };
        theme::text(p, r.left_top(), Align2::LEFT_TOP, s, font, c, r.width() + 1.0);
        p.hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, c));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------------------------------------------------------------------------
// Player bar

fn connection_hint(app: &RustSpot) -> String {
    if !app.cfg.is_complete() {
        "Finish setup in Settings to start playing".into()
    } else if !app.player.connected {
        app.soloist_status.clone()
    } else if !app.player.logged_in {
        format!("Select \"{}\" in a Spotify app to connect", app.device_name())
    } else {
        "Pick something to play".into()
    }
}

fn player_bar(app: &mut RustSpot, ui: &mut Ui) {
    let full = ui.available_rect_before_wrap();
    let side_w = (full.width() * 0.3).clamp(220.0, 400.0);
    let left = Rect::from_min_size(full.min, Vec2::new(side_w, full.height()));
    let right = Rect::from_min_max(Pos2::new(full.right() - side_w, full.top()), full.max);
    let center = Rect::from_min_max(
        Pos2::new(left.right() + 16.0, full.top()),
        Pos2::new(right.left() - 16.0, full.bottom()),
    );

    // Left: now playing.
    match app.player.item.clone() {
        Some(item) => {
            let img = Rect::from_min_size(Pos2::new(left.left() + 4.0, left.center().y - 28.0), Vec2::splat(56.0));
            cover(app, ui, img, item.cover.as_deref(), Icon::Note, 4.0);
            let song = menu::Song::from_playing(&item);
            let img_resp = ui.interact(img, ui.scope_id().with("np-cover"), Sense::click());
            img_resp.context_menu(|ui| menu::song_menu(app, ui, &song, false));
            if img_resp.on_hover_text("Now playing view").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.right_panel = Some(RightPanel::NowPlaying);
            }
            let x = img.right() + 14.0;
            let w = left.right() - x - 44.0;
            let title_pos = Pos2::new(x, left.center().y - 10.0);
            let title_rect = if item.parent_uri.is_empty() {
                theme::text(ui.painter(), title_pos, Align2::LEFT_CENTER, &item.name, theme::font(14.5), TEXT, w)
            } else {
                let r = link_text(ui, title_pos, Align2::LEFT_CENTER, &item.name, theme::font(14.5), TEXT, w, "bar-title");
                if r.clicked() {
                    app.open_uri(&item.parent_uri, &item.parent_name);
                }
                r.context_menu(|ui| menu::song_menu(app, ui, &song, false));
                r.rect
            };
            if let Some((u, n)) = links(ui, Pos2::new(x, left.center().y + 11.0), &item.artist_list, &item.artists,
                theme::font(12.5), SUBTEXT, w, "bar-artists")
            {
                app.open_uri(&u, &n);
            }
            let artist_w = ui.painter().layout_no_wrap(item.artists.clone(), theme::font(12.5), SUBTEXT).size().x.min(w);
            let heart_x = title_rect.right().max(x + artist_w) + 6.0;
            let heart_rect = Rect::from_center_size(Pos2::new(heart_x + 16.0, left.center().y), Vec2::splat(32.0));
            ui.scope_builder(UiBuilder::new().max_rect(heart_rect), |ui| heart(app, ui, &item.uri, 16.0));
        }
        None => {
            let msg = connection_hint(app);
            theme::text(ui.painter(), left.left_center() + Vec2::new(4.0, 0.0), Align2::LEFT_CENTER, &msg,
                theme::font(13.0), SUBTEXT, left.width());
        }
    }

    // Center: transport controls + seek bar.
    let enabled = app.player.connected && app.player.logged_in;
    ui.scope_builder(UiBuilder::new().max_rect(center), |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(2.0);
                let controls_w = 4.0 * 34.0 + 36.0 + 5.0 * 8.0;
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - controls_w) / 2.0).max(0.0));
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if theme::icon_button(ui, Icon::Shuffle, 18.0, app.player.shuffle, "Shuffle").clicked()
                        && let Some(s) = &app.soloist
                    {
                        s.set_shuffle(!app.player.shuffle);
                    }
                    if theme::icon_button(ui, Icon::Prev, 16.0, false, "Previous").clicked()
                        && let Some(s) = &app.soloist
                    {
                        s.command("skip_prev");
                    }
                    if theme::play_button(ui, app.player.is_playing(), 36.0).clicked() {
                        app.toggle_play();
                    }
                    if theme::icon_button(ui, Icon::Next, 16.0, false, "Next").clicked()
                        && let Some(s) = &app.soloist
                    {
                        s.command("skip_next");
                    }
                    let (icon, next, active, tip) = match app.player.repeat.as_str() {
                        "context" => (Icon::Repeat, "track", true, "Repeat one"),
                        "track" => (Icon::RepeatOne, "off", true, "Turn off repeat"),
                        _ => (Icon::Repeat, "context", false, "Repeat"),
                    };
                    if theme::icon_button(ui, icon, 18.0, active, tip).clicked()
                        && let Some(s) = &app.soloist
                    {
                        s.set_repeat(next);
                    }
                });
                ui.horizontal(|ui| {
                    let dur = app.player.item.as_ref().map(|i| i.duration_ms).unwrap_or(0);
                    let pos = match app.seek_drag {
                        Some(f) => (f as f64 * dur as f64) as u64,
                        None => app.player.position_ms(),
                    };
                    let bar_w = (ui.available_width() - 100.0).clamp(80.0, 620.0);
                    ui.add_space(((ui.available_width() - bar_w - 100.0) / 2.0).max(0.0));
                    ui.add_sized([42.0, 16.0], egui::Label::new(RichText::new(theme::fmt_ms(pos)).size(11.5).color(SUBTEXT)));
                    let frac = if dur > 0 { pos as f32 / dur as f32 } else { 0.0 };
                    let (new, done) = theme::bar(ui, bar_w, frac);
                    if let Some(f) = new {
                        app.seek_drag = Some(f);
                    }
                    if done && let Some(f) = app.seek_drag.take() {
                        let ms = (f as f64 * dur as f64) as u64;
                        if let Some(s) = &app.soloist {
                            s.seek(ms);
                        }
                        app.player.set_position_local(ms);
                    }
                    ui.add_sized([42.0, 16.0], egui::Label::new(RichText::new(theme::fmt_ms(dur)).size(11.5).color(SUBTEXT)));
                });
            });
        });
    });

    // Right: now playing view, queue, device, volume.
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(4.0);
        let vol = app.volume_drag.map(|f| (f * 100.0).round() as u8).unwrap_or(app.player.volume);
        let (new, done) = theme::bar(ui, 96.0, vol as f32 / 100.0);
        if let Some(f) = new {
            app.volume_drag = Some(f);
            let v = (f * 100.0).round() as u8;
            if v != app.player.volume
                && let Some(s) = &app.soloist
            {
                s.set_volume(v);
                app.player.volume = v;
            }
        }
        if done {
            app.volume_drag = None;
        }
        let icon = match vol {
            0 => Icon::Volume0,
            1..=33 => Icon::Volume1,
            34..=66 => Icon::Volume2,
            _ => Icon::Volume3,
        };
        if theme::icon_button(ui, icon, 18.0, false, if vol == 0 { "Unmute" } else { "Mute" }).clicked()
            && let Some(s) = &app.soloist
        {
            if vol > 0 {
                app.pre_mute_volume = Some(vol);
                s.set_volume(0);
            } else {
                s.set_volume(app.pre_mute_volume.take().unwrap_or(50));
            }
        }
        let dev_tip = if app.player.is_active {
            format!("Playing on {} (this computer)", app.device_name())
        } else {
            format!("Make {} the active device", app.device_name())
        };
        if theme::icon_button(ui, Icon::Devices, 18.0, app.player.is_active, &dev_tip).clicked()
            && let Some(s) = &app.soloist
        {
            s.command("activate");
        }
        let q = matches!(app.right_panel, Some(RightPanel::Queue | RightPanel::Recent));
        if theme::icon_button(ui, Icon::Queue, 18.0, q, "Queue").clicked() {
            app.right_panel = if q { None } else { Some(RightPanel::Queue) };
        }
        let np = app.right_panel == Some(RightPanel::NowPlaying);
        if theme::icon_button(ui, Icon::NowPlaying, 18.0, np, "Now playing view").clicked() {
            app.right_panel = if np { None } else { Some(RightPanel::NowPlaying) };
            app.cfg.show_now_playing = !np;
            app.save_cfg();
        }
    });
}

// ---------------------------------------------------------------------------
// Main views

fn main_view(app: &mut RustSpot, ui: &mut Ui) {
    match app.view.clone() {
        View::Settings => settings_view(app, ui),
        _ if !app.cfg.is_complete() => settings_view(app, ui),
        View::Home => home_view(app, ui),
        View::Search => search_view(app, ui),
        View::Section(s) => section_view(app, ui, s),
        View::Artist { id, .. } => artist_view(app, ui, &format!("artist:{id}")),
        View::Liked | View::Playlist(_) | View::Album(_) | View::Show(_) => {
            let key = app.view_key().unwrap_or_default();
            list_view(app, ui, &key);
        }
    }
}

fn signed_in_gate(app: &mut RustSpot, ui: &mut Ui) -> bool {
    match app.auth {
        Auth::SignedIn(_) => true,
        Auth::Unknown => {
            spinner_block(ui);
            false
        }
        _ => {
            ui.vertical_centered(|ui| {
                ui.add_space(90.0);
                ui.label(RichText::new("Sign in to see your music").family(theme::bold()).size(24.0));
                ui.add_space(8.0);
                ui.label(RichText::new(
                    "Your browser will open Spotify's sign-in page. If you used an earlier version, \
                     sign in again so rust_spot can show your recents and top artists.",
                ).color(SUBTEXT));
                ui.add_space(18.0);
                if app.auth == Auth::SigningIn {
                    ui.spinner();
                } else if ui.add(pill_button("Sign in to Spotify")).clicked() {
                    app.sign_in();
                }
            });
            false
        }
    }
}

fn pairing_banner(app: &RustSpot, ui: &mut Ui) {
    if app.player.connected && !app.player.logged_in {
        banner(ui, &format!(
            "One-time setup: open Spotify on your phone or another computer, tap the devices icon, \
             and choose \"{}\". After that, rust_spot plays on its own.",
            app.device_name()
        ));
    } else if !app.player.connected && app.cfg.launch_soloist {
        banner(ui, &format!("Soloist: {}", app.soloist_status));
    }
}

/// What a card asks the app to do.
enum CardAction {
    None,
    Open,
    Play,
    /// An artist name under the title was clicked: (uri, name).
    Link(String, String),
}

/// A Spotify-style card: artwork, bold title, grey subtitle; a round play
/// button slides in on hover. Artists get a round image.
fn card(app: &mut RustSpot, ui: &mut Ui, item: &Item, w: f32, playing: bool) -> CardAction {
    let h = w + 62.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if !ui.is_rect_visible(rect) {
        return CardAction::None;
    }
    if resp.contains_pointer() {
        ui.painter().rect_filled(rect, 8, ELEVATED);
    }
    let img = Rect::from_min_size(rect.min + Vec2::splat(10.0), Vec2::splat(w - 20.0));
    item_art(app, ui, img, item, 6.0);
    let mut action = CardAction::None;
    // The title is a link: songs go to their album, everything else opens.
    let title_color = if playing { accent() } else { TEXT };
    let title_pos = Pos2::new(img.left(), img.bottom() + 16.0);
    let title_target = match item.kind {
        Kind::Track => item.album.clone().map(|(n, u)| CardAction::Link(u, n)),
        Kind::Pin => None,
        _ => Some(CardAction::Open),
    };
    match title_target {
        Some(t) => {
            if link_text(ui, title_pos, Align2::LEFT_CENTER, &item.title, theme::font(15.0), title_color, img.width(), ("card-title", &item.uri))
                .clicked()
            {
                action = t;
            }
        }
        None => {
            theme::text(ui.painter(), title_pos, Align2::LEFT_CENTER, &item.title, theme::font(15.0), title_color, img.width());
        }
    }
    let p = ui.painter();
    // Artist names are links when we know them (songs and albums), the
    // rest of the subtitle (e.g. an album's year) is plain text.
    let joined = item.links.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
    match item.subtitle.strip_suffix(&joined).filter(|_| !item.links.is_empty()) {
        Some(prefix) => {
            let y = img.bottom() + 36.0;
            let r = theme::text(p, Pos2::new(img.left(), y), Align2::LEFT_CENTER, prefix, theme::font(13.0), SUBTEXT, img.width());
            let x = if prefix.is_empty() { img.left() } else { r.right() };
            if let Some((uri, name)) = links(ui, Pos2::new(x, y), &item.links, "", theme::font(13.0), SUBTEXT,
                img.right() - x, ("card", &item.uri))
            {
                action = CardAction::Link(uri, name);
            }
        }
        None => {
            theme::text_rows(p, Pos2::new(img.left(), img.bottom() + 27.0), &item.subtitle,
                theme::font(13.0), SUBTEXT, img.width(), 1);
        }
    }

    let show_btn = resp.contains_pointer() || playing;
    if show_btn {
        let c = img.right_bottom() - Vec2::new(30.0, 30.0);
        let btn = Rect::from_center_size(c, Vec2::splat(48.0));
        let br = ui.interact(btn, resp.id.with("play"), Sense::click());
        theme::paint_accent_play(ui.painter(), c, 48.0, br.hovered());
        if br.clicked() {
            action = CardAction::Play;
        }
    }
    if matches!(action, CardAction::None) && resp.clicked() {
        action = CardAction::Open;
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if item.kind == Kind::Track {
        let song = menu::Song::from_item(item);
        resp.container_context_menu(|ui| menu::song_menu(app, ui, &song, false));
    } else {
        resp.container_context_menu(|ui| {
            ui.set_min_width(220.0);
            if menu::item(ui, Icon::Play, "Play", None).clicked() {
                action = CardAction::Play;
                ui.close();
            }
            if item.kind != Kind::Pin && menu::item(ui, Icon::Forward, "Open", None).clicked() {
                action = CardAction::Open;
                ui.close();
            }
            if item.uri.starts_with("spotify:") && menu::item(ui, Icon::Link, "Copy link", None).clicked() {
                ui.ctx().copy_text(menu::web_link(&item.uri));
                ui.close();
            }
        });
    }
    action
}

/// Lays out cards in rows that fill the width (no horizontal scrolling).
/// `limit_rows` shows only the first N rows (Home sections show one).
fn card_grid(app: &mut RustSpot, ui: &mut Ui, items: &[Item], track_uris: Option<&[String]>, limit_rows: Option<usize>) {
    let avail = ui.available_width();
    let cols = (((avail + GAP) / (MIN_CARD + GAP)).floor() as usize).max(2);
    let w = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
    let playing_uri = app.player.context_uri.clone();
    let playing_track = app.player.item.as_ref().map(|i| i.uri.clone()).unwrap_or_default();
    for (row_i, row) in items.chunks(cols).enumerate() {
        if limit_rows.is_some_and(|n| row_i >= n) {
            break;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (i, item) in row.iter().enumerate() {
                let idx = row_i * cols + i;
                let playing = (!playing_uri.is_empty() && item.uri == playing_uri)
                    || (item.kind == Kind::Track && item.uri == playing_track);
                match card(app, ui, item, w, playing) {
                    CardAction::None => {}
                    CardAction::Link(uri, name) => app.open_uri(&uri, &name),
                    CardAction::Open | CardAction::Play if item.kind == Kind::Track => {
                        if let Some(uris) = track_uris {
                            app.play_uris(uris.to_vec(), idx);
                        } else {
                            app.play_item(item);
                        }
                    }
                    CardAction::Open => app.open_item(item),
                    CardAction::Play => app.play_item(item),
                }
            }
        });
        ui.add_space(8.0);
    }
}

fn cols_for(ui: &Ui) -> usize {
    (((ui.available_width() + GAP) / (MIN_CARD + GAP)).floor() as usize).max(2)
}

fn section_header(ui: &mut Ui, title: &str, show_all: bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).family(theme::bold()).size(23.0));
        if show_all {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = ui.add(egui::Label::new(RichText::new("Show all").family(theme::bold()).size(13.5).color(SUBTEXT))
                    .sense(Sense::click()));
                if r.hovered() {
                    ui.painter().hline(r.rect.x_range(), r.rect.bottom(), Stroke::new(1.0, SUBTEXT));
                }
                clicked = r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            });
        }
    });
    ui.add_space(4.0);
    clicked
}

fn track_items(tracks: &[Track]) -> Vec<Item> {
    tracks
        .iter()
        .map(|t| Item {
            kind: Kind::Track,
            id: t.uri.rsplit(':').next().unwrap_or_default().to_owned(),
            uri: t.uri.clone(),
            title: t.name.clone(),
            subtitle: t.artists.clone(),
            image: t.image.clone(),
            links: t.artist_list.clone(),
            album: t.album_uri.clone().map(|u| (t.album.clone(), u)),
        })
        .collect()
}

/// The items (and, for song sections, their URIs) for a Home section.
fn section_items(app: &RustSpot, s: Section) -> (Vec<Item>, Option<Vec<String>>) {
    let h = app.home.clone().unwrap_or_default();
    let uris = |t: &[Track]| Some(t.iter().map(|x| x.uri.clone()).collect::<Vec<_>>());
    match s {
        Section::JumpBackIn => (h.recent_contexts, None),
        Section::Pinned => (app.pin_items(), None),
        Section::OnRepeat => (track_items(&h.top_tracks), uris(&h.top_tracks)),
        Section::RecentlyPlayed => (track_items(&h.recent_tracks), uris(&h.recent_tracks)),
        Section::TopArtists => (h.top_artists, None),
        Section::Playlists => (app.playlists.iter().map(|p| p.item()).collect(), None),
        Section::Albums => (h.albums, None),
        Section::Followed => (h.followed, None),
        Section::Podcasts => (h.shows, None),
    }
}

fn home_view(app: &mut RustSpot, ui: &mut Ui) {
    pairing_banner(app, ui);
    if !signed_in_gate(app, ui) {
        return;
    }
    // Soft tinted gradient behind the top of Home.
    let top = ui.max_rect();
    let grad = Rect::from_min_size(top.min, Vec2::new(top.width(), 260.0));
    ui.painter().add(vertical_gradient(grad, theme::darken(accent(), 0.72), PANEL));

    egui::ScrollArea::vertical().id_salt("home").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin { left: 24, right: 24, top: 16, bottom: 24 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (f, label) in [(HomeFilter::All, "All"), (HomeFilter::Music, "Music"), (HomeFilter::Podcasts, "Podcasts")] {
                    if theme::chip(ui, label, app.home_filter == f).clicked() {
                        app.home_filter = f;
                    }
                }
            });
            ui.add_space(18.0);

            if app.home_filter != HomeFilter::Podcasts {
                quick_grid(app, ui);
                ui.add_space(26.0);
            }

            if app.home.is_none() && app.home_loading {
                ui.vertical_centered(|ui| ui.spinner());
            }

            let sections: &[Section] = match app.home_filter {
                HomeFilter::All => &[
                    Section::JumpBackIn,
                    Section::Pinned,
                    Section::OnRepeat,
                    Section::RecentlyPlayed,
                    Section::TopArtists,
                    Section::Playlists,
                    Section::Albums,
                    Section::Followed,
                    Section::Podcasts,
                ],
                HomeFilter::Music => &[
                    Section::JumpBackIn,
                    Section::Pinned,
                    Section::OnRepeat,
                    Section::RecentlyPlayed,
                    Section::TopArtists,
                    Section::Playlists,
                    Section::Albums,
                    Section::Followed,
                ],
                HomeFilter::Podcasts => &[Section::Podcasts],
            };
            let cols = cols_for(ui);
            for &s in sections {
                let (items, uris) = section_items(app, s);
                if items.is_empty() {
                    continue;
                }
                if section_header(ui, s.title(), items.len() > cols) {
                    app.navigate(View::Section(s));
                }
                card_grid(app, ui, &items, uris.as_deref(), Some(1));
                ui.add_space(20.0);
            }
            if app.home_filter == HomeFilter::Podcasts && app.home.as_ref().is_some_and(|h| h.shows.is_empty()) {
                ui.label(RichText::new("You don't follow any podcasts yet.").color(SUBTEXT));
            }
            ui.add_space(8.0);
            ui.label(RichText::new(
                "Spotify doesn't share its recommendations with third-party apps. Pin your Discover \
                 Weekly or Daily Mixes with + in Your Library, and autoplay keeps recommending songs \
                 after a playlist ends.",
            ).color(theme::DIM).size(12.5));
        });
    });
}

/// The compact two-row grid of shortcuts at the top of Home.
fn quick_grid(app: &mut RustSpot, ui: &mut Ui) {
    let mut items: Vec<Item> = vec![Item {
        kind: Kind::Liked,
        uri: "liked".into(),
        title: "Liked Songs".into(),
        ..Default::default()
    }];
    let mut seen: std::collections::HashSet<String> = ["liked".to_owned()].into();
    let recent = app.home.as_ref().map(|h| h.recent_contexts.clone()).unwrap_or_default();
    for i in recent
        .into_iter()
        .filter(|i| i.kind != Kind::Liked)
        .chain(app.pin_items())
        .chain(app.playlists.iter().map(|p| p.item()))
    {
        if items.len() >= 8 {
            break;
        }
        if seen.insert(i.uri.clone()) {
            items.push(i);
        }
    }
    let cols = if ui.available_width() > 760.0 { 4 } else { 2 };
    let gap = 8.0;
    let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let playing_ctx = app.player.context_uri.clone();
    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in row {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 56.0), Sense::click());
                let bg = if resp.hovered() { Color32::from_rgba_premultiplied(40, 40, 40, 40) } else { theme::TILE };
                ui.painter().rect_filled(rect, 4, bg);
                let img = Rect::from_min_size(rect.min, Vec2::splat(56.0));
                item_art(app, ui, img, item, 4.0);
                let playing = !playing_ctx.is_empty() && item.uri == playing_ctx;
                let tw = rect.width() - 56.0 - 12.0 - if resp.hovered() { 48.0 } else { 8.0 };
                theme::text(ui.painter(), Pos2::new(img.right() + 12.0, rect.center().y), Align2::LEFT_CENTER,
                    &item.title, theme::bold_font(14.0), if playing { accent() } else { TEXT }, tw);
                let mut played = false;
                if resp.hovered() {
                    let c = rect.right_center() - Vec2::new(24.0, 0.0);
                    let br = ui.interact(Rect::from_center_size(c, Vec2::splat(32.0)), resp.id.with("play"), Sense::click());
                    theme::paint_accent_play(ui.painter(), c, 32.0, br.hovered());
                    if br.clicked() {
                        played = true;
                        app.play_item(item);
                    }
                }
                if !played && resp.clicked() {
                    app.open_item(item);
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        });
        ui.add_space(gap);
    }
}

fn section_view(app: &mut RustSpot, ui: &mut Ui, s: Section) {
    if !signed_in_gate(app, ui) {
        return;
    }
    let (items, uris) = section_items(app, s);
    egui::ScrollArea::vertical().id_salt(("section", s.title())).auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(24, 20)).show(ui, |ui| {
            ui.label(RichText::new(s.title()).family(theme::bold()).size(30.0));
            ui.add_space(14.0);
            card_grid(app, ui, &items, uris.as_deref(), None);
        });
    });
}

// ----- Track lists (playlist / album / Liked Songs / podcast) -----

fn list_view(app: &mut RustSpot, ui: &mut Ui, key: &str) {
    pairing_banner(app, ui);
    if !signed_in_gate(app, ui) {
        return;
    }
    if !app.lists.contains_key(key) {
        app.ensure_loaded();
        spinner_block(ui);
        return;
    }
    let (title, subtitle, image, note, n, header_links) = {
        let l = &app.lists[key];
        (l.title.clone(), l.subtitle.clone(), l.image.clone(), l.note.clone(), l.tracks.len(), l.links.clone())
    };
    let is_liked = key == "liked";
    let kind_label = if is_liked || key.starts_with("playlist") {
        "Playlist"
    } else if key.starts_with("show") {
        "Podcast"
    } else {
        "Album"
    };
    let tint = if is_liked { theme::darken(accent(), 0.35) } else { header_color(app, image.as_deref()) };

    // Background gradient: header colour fading into the panel.
    let area = ui.max_rect();
    ui.painter().add(vertical_gradient(
        Rect::from_min_size(area.min, Vec2::new(area.width(), 300.0)),
        tint,
        theme::darken(tint, 0.6),
    ));
    ui.painter().add(vertical_gradient(
        Rect::from_min_size(area.min + Vec2::new(0.0, 300.0), Vec2::new(area.width(), 220.0)),
        theme::darken(tint, 0.6),
        PANEL,
    ));

    // The header shrinks on small windows so the song list keeps room.
    let header_h = (ui.available_height() * 0.36).clamp(190.0, 300.0);
    let art_size = (header_h - 68.0).min(ui.available_width() * 0.3);
    let (hrect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), header_h), Sense::hover());
    let art = Rect::from_min_size(Pos2::new(hrect.left() + 24.0, hrect.bottom() - 24.0 - art_size), Vec2::splat(art_size));
    if is_liked {
        liked_art(ui, art, 6.0);
    } else {
        cover(app, ui, art, image.as_deref(), Icon::Note, 6.0);
    }
    let x = art.right() + 24.0;
    let tw = hrect.right() - x - 24.0;
    let p = ui.painter();
    theme::text(p, Pos2::new(x, art.bottom() - art_size * 0.62), Align2::LEFT_BOTTOM, kind_label, theme::font(14.0), TEXT, tw);
    // Shrink the big title to fit.
    let mut size = (art_size * 0.31).clamp(30.0, 72.0);
    while size > 30.0 {
        let g = p.layout_no_wrap(title.clone(), theme::bold_font(size), TEXT);
        if g.size().x <= tw {
            break;
        }
        size -= 6.0;
    }
    theme::text(p, Pos2::new(x, art.bottom() - 40.0), Align2::LEFT_BOTTOM, &title, theme::bold_font(size), TEXT, tw);
    // Album pages: the artist names at the start of the subtitle are links.
    let joined = header_links.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
    let sub_y = art.bottom() - 6.0 - 9.0;
    match subtitle.strip_prefix(&joined).filter(|_| !header_links.is_empty()) {
        Some(rest) => {
            let fw = ui.painter().layout_no_wrap(joined.clone(), theme::bold_font(14.0), TEXT).size().x.min(tw);
            if let Some((u, nm)) = links(ui, Pos2::new(x, sub_y), &header_links, "", theme::bold_font(14.0), TEXT, fw + 2.0, "hdr-artists") {
                app.open_uri(&u, &nm);
            }
            theme::text(ui.painter(), Pos2::new(x + fw, sub_y), Align2::LEFT_CENTER, rest, theme::font(14.0), SUBTEXT, tw - fw);
        }
        None => {
            theme::text(p, Pos2::new(x, art.bottom() - 6.0), Align2::LEFT_BOTTOM, &subtitle, theme::font(14.0), SUBTEXT, tw);
        }
    }

    // Action row.
    Frame::new().inner_margin(Margin::symmetric(24, 16)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
            theme::paint_accent_play(ui.painter(), r.center(), 56.0, resp.hovered());
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Play").clicked() {
                app.play_list(key);
            }
            if theme::icon_button(ui, Icon::Shuffle, 26.0, app.player.shuffle, "Shuffle").clicked()
                && let Some(s) = &app.soloist
            {
                s.set_shuffle(!app.player.shuffle);
            }
            if n == 0 && note.is_none() {
                ui.label(RichText::new("Nothing here yet").color(SUBTEXT));
            }
        });
    });
    if let Some(note) = note {
        banner(ui, &note);
    }
    track_table(app, ui, key);
}

#[derive(Clone, Copy)]
struct Cols {
    num: Rect,
    title: Rect,
    album: Option<Rect>,
    date: Option<Rect>,
    dur: Rect,
}

fn columns(r: Rect, show_album: bool, show_date: bool) -> Cols {
    let num_w = 40.0;
    let dur_w = 80.0;
    let date_w = if show_date && r.width() > 720.0 { 140.0 } else { 0.0 };
    let rest = r.width() - num_w - dur_w - date_w;
    let title_w = if show_album { rest * 0.58 } else { rest };
    let num = Rect::from_min_size(r.min, Vec2::new(num_w, r.height()));
    let title = Rect::from_min_size(Pos2::new(num.right() + 8.0, r.top()), Vec2::new(title_w - 8.0, r.height()));
    let album = show_album
        .then(|| Rect::from_min_size(Pos2::new(title.right() + 8.0, r.top()), Vec2::new(rest - title_w - 8.0, r.height())));
    let date = (date_w > 0.0).then(|| {
        Rect::from_min_size(Pos2::new(r.right() - dur_w - date_w, r.top()), Vec2::new(date_w, r.height()))
    });
    let dur = Rect::from_min_max(Pos2::new(r.right() - dur_w, r.top()), r.max);
    Cols { num, title, album, date, dur }
}

/// The virtualised track list. Only visible rows are laid out, so very long
/// playlists cost no more to draw than short ones.
fn track_table(app: &mut RustSpot, ui: &mut Ui, key: &str) {
    let n = app.lists.get(key).map(|l| l.tracks.len()).unwrap_or(0);
    if n == 0 {
        return;
    }
    let show_album = !key.starts_with("album:") && !key.starts_with("show:");
    let show_date = key.starts_with("playlist:") || key == "liked" || key.starts_with("show:");
    let row_h = 56.0;
    Frame::new().inner_margin(Margin::symmetric(24, 0)).show(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        let cols = columns(r, show_album, show_date);
        let p = ui.painter();
        let y = r.center().y;
        let f = theme::font(13.5);
        p.text(Pos2::new(cols.num.center().x, y), Align2::CENTER_CENTER, "#", f.clone(), SUBTEXT);
        p.text(Pos2::new(cols.title.left(), y), Align2::LEFT_CENTER, "Title", f.clone(), SUBTEXT);
        if let Some(a) = cols.album {
            p.text(Pos2::new(a.left(), y), Align2::LEFT_CENTER, "Album", f.clone(), SUBTEXT);
        }
        if let Some(d) = cols.date {
            let label = if key.starts_with("show:") { "Released" } else { "Date added" };
            p.text(Pos2::new(d.left(), y), Align2::LEFT_CENTER, label, f.clone(), SUBTEXT);
        }
        icons::paint(p, Pos2::new(cols.dur.right() - 30.0, y), 15.0, Icon::Clock, SUBTEXT);
        p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, Color32::from_rgb(52, 52, 52)));
    });
    ui.add_space(8.0);

    let current_uri = app.player.item.as_ref().map(|i| i.uri.clone()).unwrap_or_default();
    egui::ScrollArea::vertical()
        .id_salt(("tracks", key))
        .auto_shrink([false, false])
        .show_rows(ui, row_h, n, |ui, range| {
            Frame::new().inner_margin(Margin::symmetric(24, 0)).show(ui, |ui| {
                for idx in range {
                    let Some(t) = app.lists.get(key).and_then(|l| l.tracks.get(idx)).cloned() else { break };
                    track_row(app, ui, key, idx, &t, row_h, show_album, show_date, t.uri == current_uri);
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn track_row(
    app: &mut RustSpot,
    ui: &mut Ui,
    key: &str,
    idx: usize,
    t: &Track,
    h: f32,
    show_album: bool,
    show_date: bool,
    playing: bool,
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let selected = app.selected_row.as_ref() == Some(&(key.to_owned(), idx));
    if selected {
        ui.painter().rect_filled(rect, 4, SELECTED);
    } else if resp.contains_pointer() {
        ui.painter().rect_filled(rect, 4, HOVER);
    }
    let cols = columns(rect, show_album, show_date);
    let title_color = if playing { accent() } else { TEXT };
    if resp.contains_pointer() {
        icons::paint(ui.painter(), cols.num.center(), 13.0, Icon::Play, TEXT);
    } else if playing && app.player.is_playing() {
        icons::paint(ui.painter(), cols.num.center(), 14.0, Icon::Volume2, accent());
    } else {
        ui.painter().text(cols.num.center(), Align2::CENTER_CENTER, (idx + 1).to_string(), theme::font(15.0),
            if playing { accent() } else { SUBTEXT });
    }
    let mut tx = cols.title.left();
    if show_album || key == "search" || key.starts_with("top:") {
        let img = Rect::from_min_size(Pos2::new(tx, rect.center().y - 20.0), Vec2::splat(40.0));
        cover(app, ui, img, t.image.as_deref(), Icon::Note, 4.0);
        tx = img.right() + 12.0;
    }
    let tw = cols.title.right() - tx - 8.0;
    let title_pos = Pos2::new(tx, rect.center().y - 10.0);
    // The song name links to its album, except on that album's own page.
    let mut link_clicked = None;
    match t.album_uri.as_ref().filter(|u| u.starts_with("spotify:album:") && !key.starts_with("album:")) {
        Some(album_uri) => {
            if link_text(ui, title_pos, Align2::LEFT_CENTER, &t.name, theme::font(15.5), title_color, tw, (key, idx, "t"))
                .clicked()
            {
                link_clicked = Some((album_uri.clone(), t.album.clone()));
            }
        }
        None => {
            theme::text(ui.painter(), title_pos, Align2::LEFT_CENTER, &t.name, theme::font(15.5), title_color, tw);
        }
    }
    let artist_color = if resp.contains_pointer() { TEXT } else { SUBTEXT };
    if let Some(c) = links(ui, Pos2::new(tx, rect.center().y + 11.0), &t.artist_list, &t.artists,
        theme::font(13.5), artist_color, tw, (key, idx, "a"))
    {
        link_clicked = Some(c);
    }
    if let Some(a) = cols.album {
        let album = [(t.album.clone(), t.album_uri.clone().unwrap_or_default())];
        if let Some(c) = links(ui, Pos2::new(a.left(), rect.center().y), &album, &t.album,
            theme::font(14.0), artist_color, a.width() - 12.0, (key, idx, "al"))
        {
            link_clicked = Some(c);
        }
    }
    let p = ui.painter();
    if let Some(d) = cols.date {
        theme::text(p, Pos2::new(d.left(), rect.center().y), Align2::LEFT_CENTER, &theme::fmt_date(&t.added_at),
            theme::font(14.0), SUBTEXT, d.width() - 8.0);
    }
    p.text(Pos2::new(cols.dur.right() - 16.0, rect.center().y), Align2::RIGHT_CENTER, theme::fmt_ms(t.duration_ms),
        theme::font(14.0), SUBTEXT);

    let pointer = resp.interact_pointer_pos();
    if let Some((u, n)) = link_clicked {
        app.open_uri(&u, &n);
    } else if resp.double_clicked() || (resp.clicked() && pointer.is_some_and(|p| cols.num.contains(p))) {
        app.play_track_in_list(key, idx);
    } else if resp.clicked() {
        app.selected_row = Some((key.to_owned(), idx));
    }
    let song = menu::Song::from_track(t);
    resp.container_context_menu(|ui| menu::song_menu(app, ui, &song, key.starts_with("album:")));
}

// ----- Artist -----

fn artist_view(app: &mut RustSpot, ui: &mut Ui, key: &str) {
    if !signed_in_gate(app, ui) {
        return;
    }
    let Some(page) = app.artists.get(key).cloned() else {
        app.ensure_loaded();
        spinner_block(ui);
        return;
    };
    let artist = &page.artist;
    let tint = header_color(app, artist.image.as_deref());
    let area = ui.max_rect();
    ui.painter().add(vertical_gradient(
        Rect::from_min_size(area.min, Vec2::new(area.width(), 520.0)),
        tint,
        PANEL,
    ));
    // Per-artist view state: "See more" on Popular, the Discography filter
    // and whether Discography shows every row.
    let state_id = ui.scope_id().with(("artist-state", key));
    let (mut more, mut tab, mut all): (bool, u8, bool) = ui.ctx().data(|d| d.get_temp(state_id)).unwrap_or_default();

    egui::ScrollArea::vertical().id_salt(("artist", key)).auto_shrink([false, false]).show(ui, |ui| {
        let (hrect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 280.0), Sense::hover());
        let art = Rect::from_min_size(Pos2::new(hrect.left() + 24.0, hrect.bottom() - 24.0 - 220.0), Vec2::splat(220.0));
        cover(app, ui, art, artist.image.as_deref(), Icon::Person, 110.0);
        let x = art.right() + 24.0;
        let tw = hrect.right() - x - 24.0;
        let p = ui.painter();
        theme::text(p, Pos2::new(x, art.bottom() - 120.0), Align2::LEFT_BOTTOM, "Artist", theme::font(14.0), TEXT, tw);
        theme::text(p, Pos2::new(x, art.bottom() - 30.0), Align2::LEFT_BOTTOM, &artist.title, theme::bold_font(64.0), TEXT, tw);
        Frame::new().inner_margin(Margin::symmetric(24, 16)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
                theme::paint_accent_play(ui.painter(), r.center(), 56.0, resp.hovered());
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Play").clicked() {
                    app.play_uri(&artist.uri);
                }
                ui.add_space(12.0);
                if theme::icon_button(ui, Icon::Shuffle, 24.0, app.player.shuffle, "Shuffle").clicked()
                    && let Some(s) = &app.soloist
                {
                    s.set_shuffle(!app.player.shuffle);
                }
            });
            ui.add_space(16.0);

            // Popular: five songs, or ten after "See more".
            let list_key = format!("top:{key}");
            if !page.top.is_empty() && app.lists.contains_key(&list_key) {
                section_header(ui, "Popular", false);
                let current = app.player.item.as_ref().map(|i| i.uri.clone()).unwrap_or_default();
                let n = if more { 10 } else { 5 };
                for (i, t) in page.top.iter().take(n).enumerate() {
                    track_row(app, ui, &list_key, i, t, 56.0, false, false, t.uri == current);
                }
                if page.top.len() > 5 {
                    ui.add_space(4.0);
                    let label = if more { "Show less" } else { "See more" };
                    let r = ui.add(egui::Label::new(RichText::new(label).family(theme::bold()).size(13.5).color(SUBTEXT))
                        .sense(Sense::click()));
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        more = !more;
                    }
                }
                ui.add_space(24.0);
            }

            // Discography with the desktop app's filters.
            let show_all = page.albums.len() > cols_for(ui);
            if section_header(ui, "Discography", show_all) {
                all = !all;
            }
            ui.horizontal(|ui| {
                for (i, label) in ["Popular releases", "Albums", "Singles and EPs"].into_iter().enumerate() {
                    if theme::chip(ui, label, tab == i as u8).clicked() {
                        tab = i as u8;
                    }
                }
            });
            ui.add_space(8.0);
            let mut albums: Vec<&Album> = page
                .albums
                .iter()
                .filter(|a| match tab {
                    1 => a.album_type == "album",
                    2 => a.album_type != "album",
                    _ => true,
                })
                .collect();
            if tab == 0 {
                albums.sort_by(|a, b| b.year.cmp(&a.year));
            }
            let items: Vec<Item> = albums
                .iter()
                .map(|a| {
                    let kind = match a.album_type.as_str() {
                        "single" => "Single",
                        "compilation" => "Compilation",
                        _ => "Album",
                    };
                    let mut item = a.item();
                    item.subtitle = if a.year.is_empty() { kind.to_owned() } else { format!("{} · {kind}", a.year) };
                    item.links.clear();
                    item
                })
                .collect();
            if items.is_empty() {
                ui.label(RichText::new("Nothing here yet").color(SUBTEXT));
            }
            card_grid(app, ui, &items, None, if all { None } else { Some(1) });

            if !page.playlists.is_empty() {
                ui.add_space(16.0);
                section_header(ui, &format!("Featuring {}", artist.title), false);
                card_grid(app, ui, &page.playlists, None, Some(1));
            }
        });
    });
    ui.ctx().data_mut(|d| d.insert_temp(state_id, (more, tab, all)));
}

// ----- Search -----

fn search_view(app: &mut RustSpot, ui: &mut Ui) {
    if !signed_in_gate(app, ui) {
        return;
    }
    let Some((query, results)) = app.search.clone() else {
        if app.searching {
            spinner_block(ui);
        } else {
            ui.vertical_centered(|ui| {
                ui.add_space(100.0);
                icons::paint(ui.painter(), ui.cursor().min + Vec2::new(ui.available_width() / 2.0, 20.0), 44.0, Icon::Search, theme::DIM);
                ui.add_space(60.0);
                ui.label(RichText::new("Search for songs, artists, albums, playlists and podcasts").color(SUBTEXT).size(16.0));
            });
        }
        return;
    };
    egui::ScrollArea::vertical().id_salt("search").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(24, 16)).show(ui, |ui| {
            if results.tracks.is_empty() && results.albums.is_empty() && results.artists.is_empty() && results.playlists.is_empty() {
                ui.label(RichText::new(format!("No results found for \"{query}\"")).family(theme::bold()).size(20.0));
                return;
            }
            // Top result + Songs, side by side like the desktop app.
            let top: Option<Item> = results
                .artists
                .first()
                .map(|a| a.item())
                .or_else(|| track_items(&results.tracks).into_iter().next());
            let avail = ui.available_width();
            let wide = avail > 820.0;
            let left_w = if wide { (avail * 0.4).min(440.0) } else { avail };
            ui.horizontal_top(|ui| {
                if let Some(top) = &top {
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        section_header(ui, "Top result", false);
                        top_result(app, ui, top, left_w);
                    });
                }
                if wide && !results.tracks.is_empty() {
                    ui.add_space(GAP);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        section_header(ui, "Songs", false);
                        search_songs(app, ui, &results.tracks, 4);
                    });
                }
            });
            if !wide && !results.tracks.is_empty() {
                ui.add_space(16.0);
                section_header(ui, "Songs", false);
                search_songs(app, ui, &results.tracks, results.tracks.len());
            }
            ui.add_space(24.0);
            for (title, items) in [
                ("Artists", results.artists.iter().map(|a| a.item()).collect::<Vec<_>>()),
                ("Albums", results.albums.iter().map(|a| a.item()).collect()),
                ("Playlists", results.playlists.iter().map(|p| p.item()).collect()),
            ] {
                if items.is_empty() {
                    continue;
                }
                section_header(ui, title, false);
                card_grid(app, ui, &items, None, Some(1));
                ui.add_space(16.0);
            }
        });
    });
}

fn top_result(app: &mut RustSpot, ui: &mut Ui, item: &Item, w: f32) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 232.0), Sense::click());
    ui.painter().rect_filled(rect, 8, if resp.contains_pointer() { HOVER } else { ELEVATED });
    let art = Rect::from_min_size(rect.min + Vec2::splat(20.0), Vec2::splat(96.0));
    item_art(app, ui, art, item, 6.0);
    let title = link_text(ui, Pos2::new(rect.left() + 20.0, art.bottom() + 30.0), Align2::LEFT_CENTER, &item.title,
        theme::bold_font(30.0), TEXT, w - 40.0, ("top-title", &item.uri));
    if title.clicked() {
        match (&item.kind, &item.album) {
            (Kind::Track, Some((n, u))) => app.open_uri(u, n),
            (Kind::Track, None) => app.play_item(item),
            _ => app.open_item(item),
        }
        return;
    }
    let p = ui.painter();
    let label_pos = Pos2::new(rect.left() + 20.0, art.bottom() + 66.0);
    let mut link = None;
    match item.kind {
        Kind::Artist => {
            theme::text(p, label_pos, Align2::LEFT_CENTER, "Artist", theme::font(14.0), SUBTEXT, w - 100.0);
        }
        _ => {
            let r = theme::text(p, label_pos, Align2::LEFT_CENTER, "Song · ", theme::font(14.0), SUBTEXT, w - 100.0);
            link = links(ui, r.right_center(), &item.links, &item.subtitle, theme::font(14.0), TEXT,
                w - 100.0 - r.width(), ("top-artists", &item.uri));
        }
    }
    if let Some((u, n)) = link {
        app.open_uri(&u, &n);
        return;
    }
    if item.kind == Kind::Track {
        let song = menu::Song::from_item(item);
        resp.container_context_menu(|ui| menu::song_menu(app, ui, &song, false));
    }
    let mut played = false;
    if resp.contains_pointer() {
        let c = rect.right_bottom() - Vec2::new(44.0, 44.0);
        let br = ui.interact(Rect::from_center_size(c, Vec2::splat(48.0)), resp.id.with("play"), Sense::click());
        theme::paint_accent_play(ui.painter(), c, 48.0, br.hovered());
        if br.clicked() {
            played = true;
            app.play_item(item);
        }
    }
    if !played && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        app.open_item(item);
    }
}

fn search_songs(app: &mut RustSpot, ui: &mut Ui, tracks: &[Track], max: usize) {
    let key = "search".to_owned();
    app.lists.insert(
        key.clone(),
        TrackList { title: "Search".into(), tracks: tracks.to_vec(), ..Default::default() },
    );
    let current = app.player.item.as_ref().map(|i| i.uri.clone()).unwrap_or_default();
    for (i, t) in tracks.iter().take(max).enumerate() {
        track_row(app, ui, &key, i, t, 56.0, false, false, t.uri == current);
    }
}

// ----- Settings -----

fn section_title(ui: &mut Ui, title: &str) {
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

fn settings_view(app: &mut RustSpot, ui: &mut Ui) {
    egui::ScrollArea::vertical().id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin::symmetric(32, 20)).show(ui, |ui| {
            ui.set_max_width(720.0);
            ui.label(RichText::new("Settings").family(theme::bold()).size(30.0));
            ui.add_space(4.0);
            ui.label(RichText::new(
                "rust_spot uses two things from Spotify: Spotify Soloist plays the audio, and a free \
                 developer app lets rust_spot browse your library. Both need a Spotify Premium account.",
            ).color(SUBTEXT));
            ui.add_space(18.0);

            section_title(ui, "Appearance");
            ui.horizontal_wrapped(|ui| {
                for (name, rgb) in theme::ACCENTS {
                    let sel = app.cfg.accent.eq_ignore_ascii_case(name);
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(92.0, 34.0), Sense::click());
                    ui.painter().rect_filled(r, 17, if sel { SELECTED } else { ELEVATED });
                    ui.painter().circle_filled(r.left_center() + Vec2::new(18.0, 0.0), 8.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                    ui.painter().text(r.left_center() + Vec2::new(32.0, 0.0), Align2::LEFT_CENTER, *name, theme::font(13.5), TEXT);
                    if sel {
                        ui.painter().rect_stroke(r, 17, Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
                    }
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        app.cfg.accent = (*name).to_owned();
                        theme::set_accent(name);
                        theme::apply_visuals(ui.ctx());
                        app.save_cfg();
                    }
                }
            });
            ui.add_space(18.0);

            if crate::tray::SUPPORTED {
                section_title(ui, "Window");
                let mut on = app.cfg.close_to_tray;
                if ui
                    .checkbox(&mut on, "Closing the window (X) keeps rust_spot running in the system tray")
                    .on_hover_text("Music keeps playing. Click the tray icon to bring the window back, or right-click it to quit.")
                    .changed()
                {
                    app.cfg.close_to_tray = on;
                    app.save_cfg();
                }
                ui.add_space(18.0);
            }

            section_title(ui, "1. Spotify Soloist");
            ui.horizontal_wrapped(|ui| {
                ui.label("Download Soloist for Windows from");
                ui.hyperlink_to("Spotify's Soloist page", "https://developer.spotify.com/documentation/soloist");
                ui.label(", unzip it, then paste the path to soloist.exe below.");
            });
            ui.add_space(4.0);
            field(ui, "Path to soloist.exe", &mut app.draft.soloist_path, false, r"C:\Tools\soloist\soloist.exe");
            ui.horizontal_wrapped(|ui| {
                ui.label("Create your personal Soloist API key in the");
                ui.hyperlink_to("Spotify for Developers dashboard", "https://developer.spotify.com/dashboard");
                ui.label("(Soloist API Key page).");
            });
            field(ui, "Soloist API key", &mut app.draft.soloist_api_key, true, "");
            field(ui, "Device name shown in Spotify", &mut app.draft.device_name, false, "rust_spot");
            ui.checkbox(&mut app.draft.launch_soloist, "Start Soloist automatically when rust_spot opens");
            ui.add_space(18.0);

            section_title(ui, "2. Spotify developer app (for browsing)");
            ui.horizontal_wrapped(|ui| {
                ui.label("In the");
                ui.hyperlink_to("dashboard", "https://developer.spotify.com/dashboard");
                ui.label("click Create app, tick Web API, and add this exact Redirect URI:");
            });
            ui.horizontal(|ui| {
                let uri = config::redirect_uri();
                ui.label(RichText::new(&uri).monospace().color(accent()));
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(uri);
                }
            });
            ui.label(RichText::new("Then copy the app's Client ID here. No client secret is needed.").color(SUBTEXT));
            field(ui, "Client ID", &mut app.draft.client_id, false, "");
            ui.add_space(14.0);

            ui.horizontal(|ui| {
                let mut d = app.draft.clone();
                d.soloist_path = d.soloist_path.trim().trim_matches('"').to_owned();
                let changed = d.client_id != app.cfg.client_id
                    || d.soloist_path != app.cfg.soloist_path
                    || d.soloist_api_key != app.cfg.soloist_api_key
                    || d.device_name != app.cfg.device_name
                    || d.launch_soloist != app.cfg.launch_soloist;
                if ui.add_enabled(changed || app.soloist.is_none(), pill_button("Save")).clicked() {
                    let client_changed = d.client_id != app.cfg.client_id;
                    app.cfg.client_id = d.client_id.clone();
                    app.cfg.soloist_path = d.soloist_path.clone();
                    app.cfg.soloist_api_key = d.soloist_api_key.clone();
                    app.cfg.device_name = d.device_name.clone();
                    app.cfg.launch_soloist = d.launch_soloist;
                    app.draft = app.cfg.clone();
                    match app.cfg.save() {
                        Ok(()) if app.cfg.is_complete() => {
                            if client_changed {
                                app.auth = Auth::NeedSignIn;
                            }
                            let ctx = ui.ctx().clone();
                            app.start_services(&ctx);
                            app.settings_msg = Some(("Saved. Soloist is restarting.".into(), true));
                        }
                        Ok(()) => app.settings_msg = Some(("Saved. Fill in every field to start.".into(), false)),
                        Err(e) => app.settings_msg = Some((format!("Could not save settings: {e}"), false)),
                    }
                }
                if let Some((m, ok)) = &app.settings_msg {
                    ui.label(RichText::new(m).color(if *ok { SUBTEXT } else { theme::ERROR }));
                }
            });
            ui.add_space(22.0);

            if !app.cfg.pins.is_empty() {
                section_title(ui, "Pinned");
                for pin in app.cfg.pins.clone() {
                    ui.horizontal(|ui| {
                        ui.label(&pin.name);
                        ui.label(RichText::new(&pin.uri).color(theme::DIM).size(12.0));
                        if ui.add(outline_button("Remove")).clicked() {
                            app.remove_pin(&pin.uri);
                        }
                    });
                }
                ui.add_space(18.0);
            }

            section_title(ui, "Status");
            ui.label(format!("Soloist: {}", app.soloist_status));
            ui.label(format!(
                "Spotify Connect: {}",
                if !app.player.connected {
                    "not connected".to_owned()
                } else if app.player.logged_in {
                    format!("signed in as device \"{}\"", app.device_name())
                } else {
                    format!("waiting for you to pick \"{}\" in a Spotify app", app.device_name())
                }
            ));
            ui.label(format!("Settings folder: {}", config::app_dir().display()));
            ui.label(format!("Memory in use: {}", app.memory_readout()))
                .on_hover_text("The first figure matches the Memory column in Task Manager");
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
            ui.label(RichText::new(format!("rust_spot {}", env!("CARGO_PKG_VERSION"))).color(SUBTEXT));
            ui.add_space(18.0);

            section_title(ui, "Updates");
            ui.label(format!("Updates: {}", app.updater.state.describe()));
            ui.horizontal(|ui| {
                if app.updater.is_ready() {
                    if ui.add(outline_button("Restart now")).clicked() {
                        let ctx = ui.ctx().clone();
                        app.restart_to_update(&ctx);
                    }
                } else if !app.updater.is_busy() && ui.add(outline_button("Check for updates")).clicked() {
                    let ctx = ui.ctx().clone();
                    app.check_for_updates(&ctx);
                }
            });
        });
    });
}
