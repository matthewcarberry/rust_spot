//! Look and feel: a dark desktop-music-app theme and small drawing helpers.

use crate::icons::{self, Icon};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter,
    Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, text::LayoutJob, text::TextWrapping,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

pub const BG: Color32 = Color32::from_rgb(0, 0, 0);
pub const PANEL: Color32 = Color32::from_rgb(18, 18, 18);
pub const ELEVATED: Color32 = Color32::from_rgb(31, 31, 31);
pub const HOVER: Color32 = Color32::from_rgb(42, 42, 42);
pub const SELECTED: Color32 = Color32::from_rgb(52, 52, 52);
pub const TEXT: Color32 = Color32::from_rgb(255, 255, 255);
pub const SUBTEXT: Color32 = Color32::from_rgb(179, 179, 179);
pub const DIM: Color32 = Color32::from_rgb(120, 120, 120);
pub const ERROR: Color32 = Color32::from_rgb(255, 120, 110);
/// Translucent white used for Home's quick-access tiles.
pub const TILE: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);

/// Accent colour presets offered in Settings. Name, RGB.
pub const ACCENTS: &[(&str, [u8; 3])] = &[
    ("Blue", [64, 201, 255]),
    ("Green", [30, 215, 96]),
    ("Purple", [175, 130, 255]),
    ("Orange", [255, 160, 60]),
    ("Pink", [255, 105, 180]),
];

static ACCENT_RGB: AtomicU32 = AtomicU32::new(0x40C9FF);

pub fn set_accent(name: &str) {
    let rgb = ACCENTS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, c)| *c)
        .unwrap_or(ACCENTS[0].1);
    ACCENT_RGB.store(
        (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32,
        Ordering::Relaxed,
    );
}

pub fn accent() -> Color32 {
    let v = ACCENT_RGB.load(Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// A dark tint of the accent, for placeholders such as the Liked Songs tile.
pub fn accent_dark() -> Color32 {
    let a = accent();
    Color32::from_rgb(a.r() / 4 + 10, a.g() / 4 + 10, a.b() / 4 + 10)
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, bold())
}

/// Installs fonts and visuals. On Windows the system's Segoe UI is used (read
/// from the Windows font folder, not bundled) so the app looks native.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular = system_font(&["segoeui.ttf"]);
    let bold_data = system_font(&["segoeuib.ttf", "seguisb.ttf"]);
    if let Some(data) = regular {
        fonts.font_data.insert("ui".into(), Arc::new(FontData::from_blob(data, 0)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "ui".into());
    }
    let mut bold_family: Vec<String> = Vec::new();
    if let Some(data) = bold_data {
        fonts.font_data.insert("ui-bold".into(), Arc::new(FontData::from_blob(data, 0)));
        bold_family.push("ui-bold".into());
    }
    bold_family.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(bold(), bold_family);
    ctx.set_fonts(fonts);
    apply_visuals(ctx);
}

/// (Re)applies colours; called again when the accent changes.
pub fn apply_visuals(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::dark();
    let v = &mut style.visuals;
    v.panel_fill = BG;
    v.window_fill = ELEVATED;
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(50, 50, 50));
    v.extreme_bg_color = ELEVATED;
    v.faint_bg_color = PANEL;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = TEXT;
    v.selection.bg_fill = accent_dark();
    v.selection.stroke = Stroke::new(1.0, accent());
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(40, 40, 40));
    v.widgets.inactive.weak_bg_fill = ELEVATED;
    v.widgets.inactive.bg_fill = ELEVATED;
    v.widgets.hovered.weak_bg_fill = HOVER;
    v.widgets.hovered.bg_fill = HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(90, 90, 90));
    v.widgets.active.weak_bg_fill = SELECTED;
    v.menu_corner_radius = CornerRadius::same(6);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(6);
    }
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(egui::TextStyle::Body, font(14.0));
    style.text_styles.insert(egui::TextStyle::Button, font(14.0));
    style.text_styles.insert(egui::TextStyle::Heading, bold_font(24.0));
    style.text_styles.insert(egui::TextStyle::Small, font(12.0));
    ctx.set_global_style(style);
}

/// Opens a font from the Windows font folder.
///
/// On Windows the file is memory-mapped rather than read into the heap. The
/// mapped pages are backed by the font file itself (and shared with every
/// other app using Segoe UI), so they don't count toward rust_spot's private
/// memory (about 1.5 MB less private memory committed).
fn system_font(names: &[&str]) -> Option<epaint_blob::Blob> {
    let dir = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"))?;
    names.iter().find_map(|n| epaint_blob::open(&dir.join(n)))
}

mod epaint_blob {
    pub use eframe::egui::epaint::text::Blob;
    use std::sync::Arc;

    #[cfg(windows)]
    pub fn open(path: &std::path::Path) -> Option<Blob> {
        let file = std::fs::File::open(path).ok()?;
        // Safety: system font files are read-only and not changed while in use.
        let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
        Some(Arc::new(map))
    }

    #[cfg(not(windows))]
    pub fn open(path: &std::path::Path) -> Option<Blob> {
        Some(Arc::new(std::fs::read(path).ok()?))
    }
}

/// Paints single-line text, truncated with an ellipsis to `max_width`.
pub fn text(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    s: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Rect {
    let mut job = LayoutJob::simple_singleline(s.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(max_width.max(1.0));
    let galley = painter.layout_job(job);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Paints up to `rows` lines of wrapped text, truncating the last one.
pub fn text_rows(painter: &Painter, pos: Pos2, s: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Rect {
    let mut job = LayoutJob::simple(s.to_owned(), font, color, width.max(1.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    let galley = painter.layout_job(job);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

/// A bare icon button. `active` tints it with the accent and adds a dot below.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, active: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size + 14.0), Sense::click());
    let enabled = ui.is_enabled();
    let color = if !enabled {
        DIM
    } else if active {
        accent()
    } else if resp.hovered() {
        TEXT
    } else {
        SUBTEXT
    };
    let scale = if resp.hovered() && enabled { 1.06 } else { 1.0 };
    icons::paint(ui.painter(), rect.center(), size * scale, icon, color);
    if active {
        ui.painter()
            .circle_filled(rect.center_bottom() - Vec2::new(0.0, 2.0), 2.0, accent());
    }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The big round white play/pause button in the player bar.
pub fn play_button(ui: &mut Ui, playing: bool, diameter: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    let r = if resp.hovered() { diameter / 2.0 } else { diameter / 2.0 - 1.0 };
    let fill = if ui.is_enabled() { TEXT } else { DIM };
    ui.painter().circle_filled(rect.center(), r, fill);
    let icon = if playing { Icon::Pause } else { Icon::Play };
    let offset = if playing { Vec2::ZERO } else { Vec2::new(1.5, 0.0) };
    icons::paint(ui.painter(), rect.center() + offset, diameter * 0.42, icon, BG);
    resp.on_hover_text(if playing { "Pause" } else { "Play" })
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The accent-coloured round play button shown on cards and headers.
pub fn paint_accent_play(p: &Painter, center: Pos2, diameter: f32, hovered: bool) {
    let r = if hovered { diameter / 2.0 + 1.0 } else { diameter / 2.0 };
    p.circle_filled(center + Vec2::new(0.0, 2.0), r, Color32::from_black_alpha(90));
    p.circle_filled(center, r, accent());
    icons::paint(p, center + Vec2::new(diameter * 0.04, 0.0), diameter * 0.38, Icon::Play, BG);
}

/// A rounded "chip" toggle like the filters at the top of Home.
pub fn chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font(13.5), TEXT);
    let size = Vec2::new(galley.size().x + 26.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (bg, fg) = if selected {
        (TEXT, BG)
    } else if resp.hovered() {
        (HOVER, TEXT)
    } else {
        (ELEVATED, TEXT)
    };
    ui.painter().rect_filled(rect, 16, bg);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font(13.5), fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A horizontal progress/volume bar. Returns the new fraction while the user
/// drags or clicks, and whether the interaction ended this frame.
pub fn bar(ui: &mut Ui, width: f32, frac: f32) -> (Option<f32>, bool) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 4.0));
    let active = resp.hovered() || resp.dragged();
    let mut f = frac.clamp(0.0, 1.0);
    let mut out = None;
    if (resp.dragged() || resp.clicked() || resp.drag_stopped())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        f = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        out = Some(f);
    }
    let p = ui.painter();
    p.rect_filled(track, 2, Color32::from_rgb(77, 77, 77));
    let filled = Rect::from_min_max(
        track.min,
        Pos2::new(track.left() + track.width() * f, track.max.y),
    );
    p.rect_filled(filled, 2, if active { accent() } else { TEXT });
    if active {
        p.circle_filled(Pos2::new(filled.right(), track.center().y), 6.0, TEXT);
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    (out, resp.drag_stopped() || resp.clicked())
}

pub fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// "2025-03-07T12:00:00Z" -> "Mar 7, 2025".
pub fn fmt_date(iso: &str) -> String {
    let mut parts = iso.get(..10).unwrap_or("").split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return String::new();
    };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mi: usize = m.parse().unwrap_or(0);
    let di: u32 = d.parse().unwrap_or(0);
    match MONTHS.get(mi.wrapping_sub(1)) {
        Some(name) => format!("{name} {di}, {y}"),
        None => String::new(),
    }
}

/// Blends `c` toward black by `t` (0..1).
pub fn darken(c: Color32, t: f32) -> Color32 {
    let k = 1.0 - t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (c.r() as f32 * k) as u8,
        (c.g() as f32 * k) as u8,
        (c.b() as f32 * k) as u8,
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::fmt_date("2025-03-07T12:00:00Z"), "Mar 7, 2025");
        assert_eq!(super::fmt_date("bad"), "");
    }
}
