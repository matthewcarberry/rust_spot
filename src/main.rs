// Hide the console window in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod app;
mod auth;
mod config;
#[cfg(any(debug_assertions, feature = "demo"))]
mod demo;
mod soloist;
mod theme;
mod ui;
mod icons;
mod mem;
mod menu;
mod update;
mod worker;

fn main() -> eframe::Result<()> {
    // Handles Velopack's install/update/uninstall hooks; returns straight away otherwise.
    update::startup();
    let options = eframe::NativeOptions {
        // OpenGL renderer: much smaller memory footprint than the wgpu backend.
        renderer: eframe::Renderer::Glow,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("rust_spot")
            .with_inner_size([1400.0, 880.0])
            .with_min_inner_size([820.0, 560.0])
            // Our own small icon. Without one, eframe decodes and keeps its
            // 512 px default icon (1 MB) for the life of the app.
            .with_icon(app_icon()),
        // No MSAA/depth/stencil buffers: egui doesn't need them.
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        ..Default::default()
    };
    eframe::run_native(
        "rust_spot",
        options,
        Box::new(|cc| Ok(Box::new(app::RustSpot::new(cc)))),
    )
}

/// A 64 px blue rounded square with three equaliser bars, drawn in code.
/// It's deliberately not a circle or Spotify green: Spotify's design rules
/// don't allow app icons that look like their logo. tools/make_icon.py draws
/// the same design for the installer and exe icon.
fn app_icon() -> eframe::egui::IconData {
    const N: usize = 64;
    // Corner radius and the 1 px margin around the square.
    const R: f32 = 14.0;
    const M: f32 = 1.0;
    let mut rgba = vec![0u8; N * N * 4];
    // (left x, top y) of each bar; bars run down to y = 46.
    let bars = [(18.0, 26.0), (29.0, 16.0), (40.0, 32.0)];
    for y in 0..N {
        for x in 0..N {
            // Pixel centre, and its distance outside the rounded square (signed).
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let half = N as f32 / 2.0 - M;
            let qx = (fx - N as f32 / 2.0).abs() - (half - R);
            let qy = (fy - N as f32 / 2.0).abs() - (half - R);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - R;
            // Anti-aliased edge.
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            if alpha == 0.0 {
                continue;
            }
            let (gx, gy) = (x as f32, y as f32);
            let bar = bars.iter().any(|&(bx, top)| gx >= bx && gx < bx + 7.0 && gy >= top && gy <= 46.0);
            let rgb = if bar { [0, 0, 0] } else { theme::ACCENTS[0].1 };
            let i = (y * N + x) * 4;
            rgba[i..i + 3].copy_from_slice(&rgb);
            rgba[i + 3] = (alpha * 255.0) as u8;
        }
    }
    eframe::egui::IconData { rgba, width: N as u32, height: N as u32 }
}
