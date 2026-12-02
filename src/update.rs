//! Automatic updates through Velopack and this repository's GitHub Releases.
//!
//! On launch, a short-lived background thread asks GitHub whether a newer
//! release exists and, if so, downloads it. The thread then ends, so nothing
//! stays resident while the app runs. A downloaded update is installed when
//! the app closes (or straight away with "Restart now" in Settings).
//!
//! Only the installed app updates itself. A plain `rust_spot.exe` (a dev build
//! or one copied out of the install folder) reports "not installed" and does nothing.

use std::sync::mpsc::{self, Receiver};
use std::thread;

use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateManager, VelopackAsset};

const REPO_URL: &str = "https://github.com/matthewcarberry/rust_spot";

#[derive(Clone)]
pub enum State {
    Checking,
    UpToDate,
    Downloading(String),
    /// Downloaded and waiting to be installed.
    Ready(VelopackAsset),
    /// Not running from an install (dev build or a copied exe).
    NotInstalled,
    Failed(String),
}

impl State {
    pub fn describe(&self) -> String {
        match self {
            State::Checking => "checking for updates…".into(),
            State::UpToDate => "up to date".into(),
            State::Downloading(v) => format!("downloading {v}…"),
            State::Ready(a) => format!("{} is ready and installs when you close rust_spot", a.Version),
            State::NotInstalled => "only the installed version updates itself".into(),
            State::Failed(e) => format!("couldn't check ({e})"),
        }
    }
}

pub struct Updater {
    pub state: State,
    rx: Option<Receiver<State>>,
}

fn manager() -> Result<UpdateManager, velopack::Error> {
    UpdateManager::new(GithubSource::new(REPO_URL, None, false), None, None)
}

impl Updater {
    pub fn idle() -> Self {
        Self { state: State::UpToDate, rx: None }
    }

    /// Starts a check (and download, if there is an update) on a background thread.
    /// `wake` is called whenever the state changes, to repaint the window.
    pub fn check(&mut self, wake: impl Fn() + Send + 'static) {
        if self.rx.is_some() || matches!(self.state, State::Ready(_)) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.state = State::Checking;
        self.rx = Some(rx);
        let spawned = thread::Builder::new()
            .name("update".into())
            // Small stack: this thread only makes a few HTTP requests.
            .stack_size(256 * 1024)
            .spawn(move || {
                let send = |s: State| {
                    let _ = tx.send(s);
                    wake();
                };
                let um = match manager() {
                    Ok(um) => um,
                    Err(velopack::Error::NotInstalled(_)) => return send(State::NotInstalled),
                    Err(e) => return send(State::Failed(e.to_string())),
                };
                // An update downloaded last time but not yet installed.
                if let Some(asset) = um.get_update_pending_restart() {
                    return send(State::Ready(asset));
                }
                let info = match um.check_for_updates() {
                    Ok(UpdateCheck::UpdateAvailable(info)) => info,
                    Ok(_) => return send(State::UpToDate),
                    Err(e) => return send(State::Failed(e.to_string())),
                };
                send(State::Downloading(info.TargetFullRelease.Version.clone()));
                match um.download_updates(&info, None) {
                    Ok(()) => send(State::Ready(info.TargetFullRelease.clone())),
                    Err(e) => send(State::Failed(e.to_string())),
                }
            });
        if let Err(e) = spawned {
            self.state = State::Failed(e.to_string());
            self.rx = None;
        }
    }

    /// Picks up state changes from the background thread. Returns the new
    /// version when an update has just finished downloading.
    pub fn poll(&mut self) -> Option<String> {
        let rx = self.rx.as_ref()?;
        let mut ready = None;
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(s) => {
                    if let State::Ready(a) = &s {
                        ready = Some(a.Version.clone());
                    }
                    finished = !matches!(s, State::Checking | State::Downloading(_));
                    self.state = s;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.rx = None;
        }
        ready
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    pub fn is_busy(&self) -> bool {
        self.rx.is_some()
    }

    /// Installs the downloaded update now and starts the new version.
    /// On success this ends the process, so call it only after cleanup.
    pub fn restart_now(&self) -> Result<(), String> {
        let State::Ready(asset) = &self.state else { return Err("No update is ready".into()) };
        let um = manager().map_err(|e| e.to_string())?;
        um.apply_updates_and_restart(asset).map_err(|e| e.to_string())
    }

    /// Called as the app closes: hands a downloaded update to Velopack's
    /// updater, which installs it quietly once this process has exited.
    pub fn install_on_exit(&self) {
        if let State::Ready(asset) = &self.state
            && let Ok(um) = manager()
        {
            let _ = um.wait_exit_then_apply_updates(asset, true, false, Vec::<String>::new());
        }
    }
}

/// Must run first thing in `main`: Velopack calls the exe with special
/// arguments during install, update and uninstall, and this handles them.
pub fn startup() {
    velopack::VelopackApp::build().run();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dev build isn't installed, so the check must stop at once without
    /// touching the network.
    #[test]
    fn not_installed_does_nothing() {
        startup();
        let mut u = Updater::idle();
        u.check(|| {});
        let start = std::time::Instant::now();
        while u.is_busy() && start.elapsed().as_secs() < 5 {
            u.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(matches!(u.state, State::NotInstalled), "got {}", u.state.describe());
        assert!(u.restart_now().is_err());
    }
}
