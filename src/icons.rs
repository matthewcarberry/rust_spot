//! Vector icons drawn with egui's painter.
//!
//! These don't depend on any font, so they render the same on every Windows
//! install. (Font glyphs like 🔀 showed up as empty boxes in 0.1.0.)

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::CubicBezierShape};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    Home,
    HomeFilled,
    Search,
    Library,
    Plus,
    Volume0,
    Volume1,
    Volume2,
    Volume3,
    Queue,
    Devices,
    NowPlaying,
    Heart,
    HeartFilled,
    Note,
    Clock,
    Back,
    Forward,
    Close,
    Gear,
    Pin,
    Person,
    Podcast,
    Share,
    Timer,
    Radio,
    Album,
    More,
    Link,
}

fn arc(center: Pos2, r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            center + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect()
}

fn line(p: &Painter, pts: Vec<Pos2>, s: Stroke) {
    p.add(Shape::line(pts, s));
}

fn arrow_head(p: &Painter, tip: Pos2, dir: Vec2, size: f32, color: Color32) {
    let d = dir.normalized();
    let n = Vec2::new(-d.y, d.x);
    let base = tip - d * size;
    p.add(Shape::convex_polygon(
        vec![tip, base + n * size * 0.6, base - n * size * 0.6],
        color,
        Stroke::NONE,
    ));
}

/// Draws `icon` centered at `c`, fitting in a `size`×`size` box.
pub fn paint(p: &Painter, c: Pos2, size: f32, icon: Icon, color: Color32) {
    let h = size / 2.0;
    let w = (size / 12.0).max(1.4);
    let s = Stroke::new(w, color);
    let v = |x: f32, y: f32| c + Vec2::new(x * h, y * h);
    match icon {
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![v(-0.62, -0.85), v(0.85, 0.0), v(-0.62, 0.85)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for x in [-0.42, 0.42] {
                p.rect_filled(
                    Rect::from_center_size(v(x, 0.0), Vec2::new(size * 0.22, size * 0.85)),
                    1.5,
                    color,
                );
            }
        }
        Icon::Prev | Icon::Next => {
            let d = if icon == Icon::Next { 1.0 } else { -1.0 };
            p.add(Shape::convex_polygon(
                vec![v(-0.7 * d, -0.8), v(0.45 * d, 0.0), v(-0.7 * d, 0.8)],
                color,
                Stroke::NONE,
            ));
            p.rect_filled(
                Rect::from_center_size(v(0.68 * d, 0.0), Vec2::new(size * 0.14, size * 0.8)),
                1.0,
                color,
            );
        }
        Icon::Shuffle => {
            // Two crossing paths with arrow heads on the right.
            let cb = |a: Pos2, b: Pos2| {
                CubicBezierShape::from_points_stroke(
                    [a, Pos2::new((a.x + b.x) / 2.0, a.y), Pos2::new((a.x + b.x) / 2.0, b.y), b],
                    false,
                    Color32::TRANSPARENT,
                    s,
                )
            };
            p.add(cb(v(-0.9, -0.55), v(0.6, 0.55)));
            p.add(cb(v(-0.9, 0.55), v(0.6, -0.55)));
            arrow_head(p, v(0.95, -0.55), Vec2::X, size * 0.28, color);
            arrow_head(p, v(0.95, 0.55), Vec2::X, size * 0.28, color);
        }
        Icon::Repeat | Icon::RepeatOne => {
            let r = Rect::from_center_size(c, Vec2::new(size * 0.85, size * 0.6));
            p.rect_stroke(r, size * 0.15, s, eframe::egui::StrokeKind::Middle);
            // Gap + arrow head on the top edge.
            arrow_head(p, Pos2::new(r.center().x + size * 0.12, r.top()), Vec2::X, size * 0.26, color);
            if icon == Icon::RepeatOne {
                p.circle_filled(r.right_top() + Vec2::new(0.0, -1.0), size * 0.22, color);
                p.text(
                    r.right_top() + Vec2::new(0.0, -1.0),
                    eframe::egui::Align2::CENTER_CENTER,
                    "1",
                    eframe::egui::FontId::proportional(size * 0.32),
                    Color32::BLACK,
                );
            }
        }
        Icon::Home | Icon::HomeFilled => {
            let pts = vec![v(0.0, -0.9), v(0.85, -0.1), v(0.85, 0.85), v(-0.85, 0.85), v(-0.85, -0.1)];
            if icon == Icon::HomeFilled {
                p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                p.add(Shape::closed_line(pts, s));
                p.rect_stroke(
                    Rect::from_min_max(v(-0.25, 0.25), v(0.25, 0.85)),
                    1.0,
                    s,
                    eframe::egui::StrokeKind::Middle,
                );
            }
        }
        Icon::Search => {
            p.circle_stroke(v(-0.15, -0.15), h * 0.62, s);
            line(p, vec![v(0.32, 0.32), v(0.88, 0.88)], Stroke::new(w * 1.3, color));
        }
        Icon::Library => {
            line(p, vec![v(-0.75, -0.85), v(-0.75, 0.85)], s);
            line(p, vec![v(-0.25, -0.85), v(-0.25, 0.85)], s);
            line(p, vec![v(0.2, -0.8), v(0.8, 0.85)], s);
        }
        Icon::Plus => {
            line(p, vec![v(0.0, -0.75), v(0.0, 0.75)], s);
            line(p, vec![v(-0.75, 0.0), v(0.75, 0.0)], s);
        }
        Icon::Volume0 | Icon::Volume1 | Icon::Volume2 | Icon::Volume3 => {
            p.add(Shape::convex_polygon(
                vec![v(-0.9, -0.3), v(-0.5, -0.3), v(-0.05, -0.75), v(-0.05, 0.75), v(-0.5, 0.3), v(-0.9, 0.3)],
                color,
                Stroke::NONE,
            ));
            match icon {
                Icon::Volume0 => {
                    line(p, vec![v(0.3, -0.35), v(0.9, 0.35)], s);
                    line(p, vec![v(0.3, 0.35), v(0.9, -0.35)], s);
                }
                _ => {
                    let waves = match icon {
                        Icon::Volume1 => 1,
                        Icon::Volume2 => 2,
                        _ => 3,
                    };
                    for i in 0..waves {
                        let r = h * (0.35 + 0.28 * i as f32);
                        line(p, arc(v(-0.05, 0.0), r, -PI / 4.0, PI / 4.0, 10), s);
                    }
                }
            }
        }
        Icon::Queue => {
            line(p, vec![v(-0.85, -0.65), v(0.85, -0.65)], s);
            line(p, vec![v(-0.85, -0.05), v(0.2, -0.05)], s);
            line(p, vec![v(-0.85, 0.55), v(0.2, 0.55)], s);
            p.add(Shape::convex_polygon(
                vec![v(0.45, -0.15), v(0.95, 0.25), v(0.45, 0.65)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Devices => {
            p.rect_stroke(
                Rect::from_min_max(v(-0.9, -0.75), v(0.3, 0.45)),
                1.5,
                s,
                eframe::egui::StrokeKind::Middle,
            );
            line(p, vec![v(-0.5, 0.75), v(-0.1, 0.75)], s);
            p.rect_stroke(
                Rect::from_min_max(v(0.45, -0.35), v(0.95, 0.85)),
                1.5,
                s,
                eframe::egui::StrokeKind::Middle,
            );
        }
        Icon::NowPlaying => {
            p.rect_stroke(
                Rect::from_min_max(v(-0.9, -0.75), v(0.9, 0.75)),
                2.0,
                s,
                eframe::egui::StrokeKind::Middle,
            );
            p.add(Shape::convex_polygon(
                vec![v(-0.25, -0.35), v(0.35, 0.0), v(-0.25, 0.35)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Heart | Icon::HeartFilled => {
            let mut pts = arc(v(-0.42, -0.3), h * 0.45, PI * 0.8, PI * 2.0, 10);
            pts.extend(arc(v(0.42, -0.3), h * 0.45, PI, PI * 2.2, 10));
            pts.push(v(0.0, 0.85));
            if icon == Icon::HeartFilled {
                // Fill as two circles plus a triangle (the outline isn't convex).
                p.circle_filled(v(-0.42, -0.3), h * 0.45, color);
                p.circle_filled(v(0.42, -0.3), h * 0.45, color);
                p.add(Shape::convex_polygon(
                    vec![v(-0.85, -0.12), v(0.85, -0.12), v(0.0, 0.85)],
                    color,
                    Stroke::NONE,
                ));
            } else {
                p.add(Shape::closed_line(pts, s));
            }
        }
        Icon::Note => {
            p.circle_filled(v(-0.35, 0.55), h * 0.3, color);
            line(p, vec![v(-0.08, 0.55), v(-0.08, -0.8), v(0.6, -0.55)], s);
        }
        Icon::Clock => {
            p.circle_stroke(c, h * 0.85, s);
            line(p, vec![v(0.0, -0.5), v(0.0, 0.0), v(0.35, 0.25)], s);
        }
        Icon::Back | Icon::Forward => {
            let d = if icon == Icon::Forward { 1.0 } else { -1.0 };
            line(p, vec![v(-0.25 * d, -0.6), v(0.25 * d, 0.0), v(-0.25 * d, 0.6)], Stroke::new(w * 1.3, color));
        }
        Icon::Close => {
            line(p, vec![v(-0.6, -0.6), v(0.6, 0.6)], s);
            line(p, vec![v(-0.6, 0.6), v(0.6, -0.6)], s);
        }
        Icon::Gear => {
            p.circle_stroke(c, h * 0.32, s);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                let d = Vec2::new(a.cos(), a.sin());
                line(p, vec![c + d * h * 0.55, c + d * h * 0.88], Stroke::new(w * 1.6, color));
            }
            p.circle_stroke(c, h * 0.6, s);
        }
        Icon::Pin => {
            p.add(Shape::convex_polygon(
                vec![v(-0.45, -0.85), v(0.45, -0.85), v(0.3, -0.1), v(0.6, 0.2), v(-0.6, 0.2), v(-0.3, -0.1)],
                color,
                Stroke::NONE,
            ));
            line(p, vec![v(0.0, 0.2), v(0.0, 0.9)], s);
        }
        Icon::Person => {
            p.circle_stroke(v(0.0, -0.4), h * 0.38, s);
            line(p, arc(v(0.0, 0.9), h * 0.8, PI, 2.0 * PI, 14), s);
        }
        Icon::Podcast => {
            p.circle_filled(v(0.0, -0.2), h * 0.18, color);
            line(p, arc(v(0.0, -0.2), h * 0.45, PI * 0.75, PI * 2.25, 16), s);
            line(p, arc(v(0.0, -0.2), h * 0.8, PI * 0.75, PI * 2.25, 20), s);
            line(p, vec![v(0.0, 0.0), v(0.0, 0.9)], s);
        }
        Icon::Share => {
            // An open box with an arrow leaving it upwards.
            line(p, vec![v(-0.35, -0.15), v(-0.75, -0.15), v(-0.75, 0.85), v(0.75, 0.85), v(0.75, -0.15), v(0.35, -0.15)], s);
            line(p, vec![v(0.0, 0.35), v(0.0, -0.85)], s);
            line(p, vec![v(-0.35, -0.5), v(0.0, -0.85), v(0.35, -0.5)], s);
        }
        Icon::Timer => {
            p.circle_stroke(v(0.0, 0.12), h * 0.75, s);
            line(p, vec![v(0.0, 0.12), v(0.0, -0.3)], s);
            line(p, vec![v(-0.25, -0.92), v(0.25, -0.92)], s);
        }
        Icon::Radio => {
            p.circle_filled(c, h * 0.16, color);
            for r in [0.48, 0.85] {
                line(p, arc(c, h * r, -PI * 0.3, PI * 0.3, 10), s);
                line(p, arc(c, h * r, PI * 0.7, PI * 1.3, 10), s);
            }
        }
        Icon::Album => {
            p.circle_stroke(c, h * 0.85, s);
            p.circle_filled(c, h * 0.2, color);
        }
        Icon::More => {
            for x in [-0.65, 0.0, 0.65] {
                p.circle_filled(v(x, 0.0), h * 0.13, color);
            }
        }
        Icon::Link => {
            let r = Rect::from_center_size(v(-0.28, 0.28), Vec2::new(size * 0.38, size * 0.62));
            let r2 = Rect::from_center_size(v(0.28, -0.28), Vec2::new(size * 0.38, size * 0.62));
            for rr in [r, r2] {
                p.rect_stroke(rr, size * 0.19, s, eframe::egui::StrokeKind::Middle);
            }
        }
    }
}
