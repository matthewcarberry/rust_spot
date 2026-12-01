// Hide the console window in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod app;
mod auth;
mod config;
mod soloist;
mod theme;
mod worker;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        // OpenGL renderer: much smaller memory footprint than the wgpu backend.
        renderer: eframe::Renderer::Glow,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("rust_spot")
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([820.0, 560.0]),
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
