//! The right-click menu for songs, shared by every place a song appears
//! (track lists, song cards, the queue, Now Playing and the player bar).

use crate::api::{Item, Track};
use crate::app::{RustSpot, Sleep};
use crate::icons::{self, Icon};
use crate::soloist;
use crate::theme::{SUBTEXT, TEXT};
use eframe::egui::{self, Atom, Button, IdSalt, Key, Pos2, Response, Ui, Vec2, containers::menu::SubMenuButton};
use std::time::{Duration, Instant};

/// What the menu needs to know about a song.
#[derive(Clone, Debug, Default)]
pub struct Song {
    pub uri: String,
    pub name: String,
    /// (name, uri) per artist.
    pub artists: Vec<(String, String)>,
    /// (name, uri) of its album, if known.
    pub album: Option<(String, String)>,
}

impl Song {
    pub fn from_track(t: &Track) -> Self {
        Self {
            uri: t.uri.clone(),
            name: t.name.clone(),
            artists: t.artist_list.clone(),
            album: t.album_uri.clone().filter(|u| u.starts_with("spotify:album:")).map(|u| (t.album.clone(), u)),
        }
    }

    pub fn from_item(i: &Item) -> Self {
        Self { uri: i.uri.clone(), name: i.title.clone(), artists: i.links.clone(), album: i.album.clone() }
    }

    pub fn from_playing(i: &soloist::Item) -> Self {
        Self {
            uri: i.uri.clone(),
            name: i.name.clone(),
            artists: i.artist_list.clone(),
            album: i.parent_uri.starts_with("spotify:album:").then(|| (i.parent_name.clone(), i.parent_uri.clone())),
        }
    }

    fn is_track(&self) -> bool {
        self.uri.starts_with("spotify:track:")
    }
}

/// `spotify:track:abc` -> `https://open.spotify.com/track/abc`.
pub fn web_link(uri: &str) -> String {
    let mut parts = uri.splitn(3, ':');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("spotify"), Some(kind), Some(id)) => format!("https://open.spotify.com/{kind}/{id}"),
        _ => uri.to_owned(),
    }
}

const ICON: f32 = 16.0;
const WIDTH: f32 = 250.0;

fn paint_icon(ui: &Ui, r: &Response, icon: Icon) {
    let x = r.rect.left() + ui.spacing().button_padding.x + ICON / 2.0;
    let color = if r.hovered() { TEXT } else { SUBTEXT };
    icons::paint(ui.painter(), Pos2::new(x, r.rect.center().y), ICON - 1.0, icon, color);
}

fn button<'a>(label: &'a str, key: Option<&'a str>) -> Button<'a> {
    let b = Button::new((Atom::custom(IdSalt::new(label), Vec2::splat(ICON)), label))
        .min_size(Vec2::new(WIDTH, 30.0))
        .gap(12.0);
    match key {
        Some(k) => b.shortcut_text(k),
        None => b,
    }
}

/// A menu row with an icon on the left and an optional shortcut letter on the right.
pub fn item(ui: &mut Ui, icon: Icon, label: &str, key: Option<&str>) -> Response {
    let r = ui.add(button(label, key));
    paint_icon(ui, &r, icon);
    r
}

/// A menu row that opens a submenu.
pub fn sub(ui: &mut Ui, icon: Icon, label: &str, add: impl FnOnce(&mut Ui)) {
    let b = button(label, None).right_text(SubMenuButton::arrow_atom(None));
    let (r, _) = SubMenuButton::from_button(b).ui(ui, add);
    paint_icon(ui, &r, icon);
}

fn pressed(ui: &Ui, key: Key) -> bool {
    !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(key) && i.modifiers.is_none())
}

/// The "Share" submenu items.
pub fn share_items(ui: &mut Ui, song: &Song) {
    let what = if song.is_track() { "song" } else { "episode" };
    if item(ui, Icon::Link, &format!("Copy {what} link"), None).clicked() {
        ui.ctx().copy_text(web_link(&song.uri));
        ui.close();
    }
    if item(ui, Icon::Note, "Copy Spotify URI", None).clicked() {
        ui.ctx().copy_text(song.uri.clone());
        ui.close();
    }
    if let Some((_, album_uri)) = &song.album
        && item(ui, Icon::Album, "Copy album link", None).clicked()
    {
        ui.ctx().copy_text(web_link(album_uri));
        ui.close();
    }
}

/// Fills a context menu for `song`. `in_album` hides "Go to album" on that album's own page.
pub fn song_menu(app: &mut RustSpot, ui: &mut Ui, song: &Song, in_album: bool) {
    ui.set_min_width(WIDTH);
    let track = song.is_track();
    app.check_saved(&song.uri);

    if track && app.signed_in() {
        sub(ui, Icon::Plus, "Add to playlist", |ui| {
            let lists: Vec<_> = app.playlists.iter().filter(|p| p.editable).cloned().collect();
            if lists.is_empty() {
                ui.label(egui::RichText::new("No playlists you can add to").color(SUBTEXT));
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for p in &lists {
                    if ui.add(Button::new(p.name.as_str()).min_size(Vec2::new(220.0, 28.0)).truncate()).clicked() {
                        app.add_to_playlist(p, &song.uri);
                        ui.close();
                    }
                }
            });
        });
        let saved = app.saved.get(&song.uri).copied() == Some(true);
        let (icon, label) = if saved {
            (Icon::HeartFilled, "Remove from your Liked Songs")
        } else {
            (Icon::Heart, "Save to your Liked Songs")
        };
        if item(ui, icon, label, Some("L")).clicked() || pressed(ui, Key::L) {
            app.toggle_saved(&song.uri);
            ui.close();
        }
    }
    if item(ui, Icon::Queue, "Add to queue", Some("Q")).clicked() || pressed(ui, Key::Q) {
        app.queue_track(&song.uri);
        ui.close();
    }
    let timer = match app.sleep_label() {
        Some(left) => format!("Sleep timer ({left})"),
        None => "Sleep timer".to_owned(),
    };
    sub(ui, Icon::Timer, &timer, |ui| sleep_items(app, ui));

    ui.separator();
    if track && (item(ui, Icon::Radio, "Go to song radio", Some("R")).clicked() || pressed(ui, Key::R)) {
        app.start_radio(&song.uri, &song.name);
        ui.close();
    }
    let artists: Vec<_> = song.artists.iter().filter(|(_, u)| u.starts_with("spotify:artist:")).cloned().collect();
    match artists.as_slice() {
        [] => {}
        [(name, uri)] => {
            if item(ui, Icon::Person, "Go to artist", None).clicked() {
                app.open_uri(uri, name);
                ui.close();
            }
        }
        many => sub(ui, Icon::Person, "Go to artist", |ui| {
            for (name, uri) in many {
                if ui.add(Button::new(name.as_str()).min_size(Vec2::new(180.0, 28.0))).clicked() {
                    app.open_uri(uri, name);
                    ui.close();
                }
            }
        }),
    }
    if let Some((name, uri)) = song.album.clone().filter(|_| !in_album)
        && (item(ui, Icon::Album, "Go to album", Some("A")).clicked() || pressed(ui, Key::A))
    {
        app.open_uri(&uri, &name);
        ui.close();
    }

    ui.separator();
    sub(ui, Icon::Share, "Share", |ui| share_items(ui, song));
}

fn sleep_items(app: &mut RustSpot, ui: &mut Ui) {
    ui.set_min_width(180.0);
    for (label, mins) in [("5 minutes", 5), ("10 minutes", 10), ("15 minutes", 15), ("30 minutes", 30), ("45 minutes", 45), ("1 hour", 60)] {
        if ui.add(Button::new(label).min_size(Vec2::new(180.0, 28.0))).clicked() {
            app.set_sleep(Some(Sleep::At(Instant::now() + Duration::from_secs(mins * 60))));
            ui.close();
        }
    }
    if let Some(cur) = app.player.item.as_ref().map(|i| i.uri.clone())
        && ui.add(Button::new("End of song").min_size(Vec2::new(180.0, 28.0))).clicked()
    {
        app.set_sleep(Some(Sleep::EndOf(cur)));
        ui.close();
    }
    if app.sleep.is_some() {
        ui.separator();
        if ui.add(Button::new("Turn off timer").min_size(Vec2::new(180.0, 28.0))).clicked() {
            app.set_sleep(None);
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::web_link;

    #[test]
    fn web_links() {
        assert_eq!(web_link("spotify:track:abc123"), "https://open.spotify.com/track/abc123");
        assert_eq!(web_link("spotify:album:x"), "https://open.spotify.com/album/x");
        assert_eq!(web_link("not a uri"), "not a uri");
    }
}
