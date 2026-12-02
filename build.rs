// Embeds the app icon in rust_spot.exe on Windows, so the exe, the Start menu
// shortcut and the taskbar all show it. The icon comes from tools/make_icon.py.
fn main() {
    println!("cargo:rerun-if-changed=assets/rust_spot.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rust_spot.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=couldn't embed the app icon: {e}");
        }
    }
}
