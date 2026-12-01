//! Look and feel: a dark, desktop-music-app style theme and small drawing helpers.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter,
    Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, text::LayoutJob, text::TextWrapping,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0, 0, 0);
pub const PANEL: Color32 = Color32::from_rgb(18, 18, 18);
pub const CARD: Color32 = Color32::from_rgb(24, 24, 24);
pub const HOVER: Color32 = Color32::from_rgb(42, 42, 42);
pub const SELECTED: Color32 = Color32::from_rgb(58, 58, 58);
pub const TEXT: Color32 = Color32::from_rgb(255, 255, 255);
pub const SUBTEXT: Color32 = Color32::from_rgb(179, 179, 179);
pub const DIM: Color32 = Color32::from_rgb(110, 110, 110);
/// rust_spot's own accent (deliberately not Spotify's brand green).
pub const ACCENT: Color32 = Color32::from_rgb(64, 201, 255);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(22, 60, 92);
pub const ERROR: Color32 = Color32::from_rgb(255, 120, 110);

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
        fonts.font_data.insert("ui".into(), Arc::new(FontData::from_owned(data)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "ui".into());
    }
    let mut bold_family: Vec<String> = Vec::new();
    if let Some(data) = bold_data {
        fonts.font_data.insert("ui-bold".into(), Arc::new(FontData::from_owned(data)));
        bold_family.push("ui-bold".into());
    }
    // Fall back to the regular stack (incl. emoji/icon glyphs).
    bold_family.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(bold(), bold_family);
    ctx.set_fonts(fonts);

    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::dark();
    let v = &mut style.visuals;
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(36, 36, 36);
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT_DARK;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(40, 40, 40));
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(36, 36, 36);
    v.widgets.inactive.bg_fill = Color32::from_rgb(36, 36, 36);
    v.widgets.hovered.weak_bg_fill = HOVER;
    v.widgets.hovered.bg_fill = HOVER;
    v.widgets.active.weak_bg_fill = SELECTED;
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
    style
        .text_styles
        .insert(egui::TextStyle::Body, font(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, font(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, bold_font(24.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, font(12.0));
    ctx.set_global_style(style);
}

fn system_font(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR")
        .map(|w| std::path::PathBuf::from(w).join("Fonts"))?;
    names.iter().find_map(|n| std::fs::read(dir.join(n)).ok())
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

/// Simple vector icons, drawn so they stay crisp at any DPI.
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
}

pub fn paint_icon(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let h = size / 2.0;
    match icon {
        Icon::Play => {
            let pts = vec![
                center + Vec2::new(-h * 0.7, -h),
                center + Vec2::new(h, 0.0),
                center + Vec2::new(-h * 0.7, h),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Pause => {
            let w = size * 0.28;
            for dx in [-h * 0.55, h * 0.55] {
                painter.rect_filled(
                    Rect::from_center_size(center + Vec2::new(dx, 0.0), Vec2::new(w, size)),
                    1,
                    color,
                );
            }
        }
        Icon::Prev | Icon::Next => {
            let dir = if icon == Icon::Next { 1.0 } else { -1.0 };
            let pts = vec![
                center + Vec2::new(-h * 0.8 * dir, -h),
                center + Vec2::new(h * 0.5 * dir, 0.0),
                center + Vec2::new(-h * 0.8 * dir, h),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            painter.rect_filled(
                Rect::from_center_size(
                    center + Vec2::new(h * 0.75 * dir, 0.0),
                    Vec2::new(size * 0.16, size),
                ),
                1,
                color,
            );
        }
    }
}

/// A round icon button. `filled` draws a white disc (the main play button).
pub fn icon_button(ui: &mut Ui, icon: Icon, diameter: f32, filled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    let p = ui.painter();
    let hovered = resp.hovered();
    if filled {
        let r = if hovered { diameter / 2.0 } else { diameter / 2.0 - 1.0 };
        p.circle_filled(rect.center(), r, TEXT);
        paint_icon(p, rect.center(), diameter * 0.36, icon, BG);
    } else {
        paint_icon(p, rect.center(), diameter * 0.42, icon, if hovered { TEXT } else { SUBTEXT });
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A glyph button (uses the emoji/icon font). `active` tints it with the accent.
pub fn glyph_button(ui: &mut Ui, glyph: &str, size: f32, active: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size + 12.0), Sense::click());
    let color = if active {
        ACCENT
    } else if resp.hovered() {
        TEXT
    } else {
        SUBTEXT
    };
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, glyph, font(size), color);
    if active {
        ui.painter()
            .circle_filled(rect.center_bottom() - Vec2::new(0.0, 1.0), 2.0, ACCENT);
    }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A horizontal progress/volume bar. Returns the new fraction while the user
/// drags or clicks, and whether the drag ended this frame.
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
    let filled = Rect::from_min_max(track.min, Pos2::new(track.left() + track.width() * f, track.max.y));
    p.rect_filled(filled, 2, if active { ACCENT } else { TEXT });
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
