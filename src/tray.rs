//! System tray icon, used when "close to tray" is on (Windows only).
//!
//! The icon is created the first time the window is hidden to the tray, so it
//! costs nothing for people who don't use the option. Clicks and menu picks
//! arrive on tray-icon's own handlers; they're forwarded through a channel
//! and wake the app, which handles them in `App::logic` (that keeps running
//! while the window is hidden).

use std::sync::mpsc::{self, Receiver};

#[cfg_attr(not(windows), allow(dead_code))]
pub enum Action {
    Show,
    PlayPause,
    Next,
    Quit,
}

#[cfg(windows)]
mod sys {
    use super::Action;
    use std::sync::mpsc::Sender;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray {
        icon: TrayIcon,
    }

    impl Tray {
        pub fn new(tx: Sender<Action>, wake: impl Fn() + Send + Sync + Clone + 'static) -> Option<Self> {
            let show = MenuItem::new("Show rust_spot", true, None);
            let play = MenuItem::new("Play / Pause", true, None);
            let next = MenuItem::new("Next", true, None);
            let quit = MenuItem::new("Quit", true, None);
            let menu = Menu::new();
            menu.append_items(&[&show, &PredefinedMenuItem::separator(), &play, &next, &PredefinedMenuItem::separator(), &quit])
                .ok()?;
            let ids = [
                (show.id().clone(), 0u8),
                (play.id().clone(), 1),
                (next.id().clone(), 2),
                (quit.id().clone(), 3),
            ];

            let to_action = |n: u8| match n {
                0 => Action::Show,
                1 => Action::PlayPause,
                2 => Action::Next,
                _ => Action::Quit,
            };
            {
                let tx = tx.clone();
                let wake = wake.clone();
                MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                    if let Some((_, n)) = ids.iter().find(|(id, _)| *id == e.id) {
                        let _ = tx.send(to_action(*n));
                        wake();
                    }
                })));
            }
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                let show = matches!(
                    e,
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                        | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                );
                if show {
                    let _ = tx.send(Action::Show);
                    wake();
                }
            }));

            let img = crate::app_icon();
            let icon = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip("rust_spot")
                .with_icon(Icon::from_rgba(img.rgba, img.width, img.height).ok()?)
                .build()
                .ok()?;
            Some(Self { icon })
        }

        pub fn set_tooltip(&self, text: &str) {
            // Windows limits tray tooltips to 127 characters.
            let text: String = text.chars().take(120).collect();
            let _ = self.icon.set_tooltip(Some(text));
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use super::Action;
    use std::sync::mpsc::Sender;

    /// Not supported outside Windows yet: the window just closes.
    pub struct Tray;

    impl Tray {
        pub fn new(_tx: Sender<Action>, _wake: impl Fn() + Send + Sync + Clone + 'static) -> Option<Self> {
            None
        }

        pub fn set_tooltip(&self, _text: &str) {}
    }
}

/// Whether this platform has a tray icon.
pub const SUPPORTED: bool = cfg!(windows);

pub struct TrayState {
    tray: Option<sys::Tray>,
    rx: Option<Receiver<Action>>,
    tooltip: String,
}

impl TrayState {
    pub fn new() -> Self {
        Self { tray: None, rx: None, tooltip: String::new() }
    }

    /// Creates the tray icon if it doesn't exist yet. Returns false if it couldn't be made.
    pub fn ensure(&mut self, wake: impl Fn() + Send + Sync + Clone + 'static) -> bool {
        if self.tray.is_none() {
            let (tx, rx) = mpsc::channel();
            self.tray = sys::Tray::new(tx, wake);
            self.rx = self.tray.is_some().then_some(rx);
            self.tooltip.clear();
        }
        self.tray.is_some()
    }

    pub fn next_action(&self) -> Option<Action> {
        self.rx.as_ref()?.try_recv().ok()
    }

    pub fn set_tooltip(&mut self, text: &str) {
        if let Some(t) = &self.tray
            && self.tooltip != text
        {
            t.set_tooltip(text);
            self.tooltip = text.to_owned();
        }
    }
}
