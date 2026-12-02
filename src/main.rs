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
mod tray;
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

/// The window and tray icon: Spotify's official icon at 64 px (from the
/// icon download on Spotify's design page, resized only). A small icon keeps
/// memory down: eframe holds on to the icon's pixels for the life of the app.
pub(crate) fn app_icon() -> eframe::egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/spotify_icon_64.png"))
        .expect("bundled icon")
        .to_rgba8();
    let (width, height) = img.dimensions();
    eframe::egui::IconData { rgba: img.into_raw(), width, height }
}
