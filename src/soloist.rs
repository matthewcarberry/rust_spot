//! Launching Spotify Soloist and talking to its local WebSocket API.
//!
//! Soloist is Spotify's headless Spotify Connect client: it does the actual
//! streaming and audio output. rust_spot starts it with `--ws 127.0.0.1:0`,
//! reads the chosen port from `ws.port` in Soloist's data directory, and then
//! exchanges JSON messages with it.

use crate::config::{self, Config};
use serde_json::{Value, json};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Messages from the Soloist connection thread to the UI.
pub enum Event {
    Connected,
    Disconnected(String),
    /// The Soloist process ended. `expired` is true for exit code 10.
    Exited { code: Option<i32>, expired: bool },
    Message(Value),
}

pub struct Soloist {
    cmd_tx: Sender<Value>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl Soloist {
    /// Starts (or attaches to) Soloist and spawns the connection thread.
    pub fn start(cfg: &Config, events: Sender<Event>, repaint: impl Fn() + Send + 'static) -> Self {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Value>();
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let data_dir = config::soloist_data_dir();

        // If a Soloist with the WebSocket API is already running on this data
        // directory (e.g. started by hand), reuse it instead of launching another.
        let already_running = discover(&data_dir).is_some_and(|a| {
            TcpStream::connect_timeout(&a, Duration::from_millis(300)).is_ok()
        });
        if !already_running && cfg.launch_soloist {
            match spawn(cfg, &data_dir) {
                Ok(c) => *child.lock().unwrap() = Some(c),
                Err(e) => {
                    let _ = events.send(Event::Disconnected(e));
                }
            }
        }

        let thread_child = child.clone();
        let thread_stop = stop.clone();
        std::thread::Builder::new()
            .name("soloist-ws".into())
            .spawn(move || connection_loop(data_dir, cmd_rx, events, repaint, thread_child, thread_stop))
            .expect("failed to spawn soloist thread");

        Self { cmd_tx, child, stop }
    }

    pub fn send(&self, cmd: Value) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn command(&self, name: &str) {
        self.send(json!({ "type": "command", "command": name }));
    }

    pub fn play_uri(&self, uri: &str) {
        self.send(json!({ "type": "command", "command": "play", "uri": uri }));
    }

    pub fn seek(&self, ms: u64) {
        self.send(json!({ "type": "command", "command": "seek", "position_ms": ms }));
    }

    pub fn set_volume(&self, v: u8) {
        self.send(json!({ "type": "command", "command": "set_volume", "volume": v.min(100) }));
    }

    pub fn set_shuffle(&self, on: bool) {
        self.send(json!({ "type": "command", "command": "set_shuffle", "enabled": on }));
    }

    /// `mode` is "off", "context" or "track". Soloist has no single repeat
    /// command, so this follows the documented two-step mapping.
    pub fn set_repeat(&self, mode: &str) {
        let (track, context) = match mode {
            "track" => (true, false),
            "context" => (false, true),
            _ => (false, false),
        };
        let cmd = |c: &str, on: bool| json!({ "type": "command", "command": c, "enabled": on });
        if track {
            self.send(cmd("set_repeat_context", context));
            self.send(cmd("set_repeat_track", track));
        } else {
            self.send(cmd("set_repeat_track", track));
            self.send(cmd("set_repeat_context", context));
        }
    }

    pub fn add_to_queue(&self, uri: &str) {
        self.send(json!({ "type": "command", "command": "add_to_queue", "uri": uri }));
    }

    pub fn request_queue(&self) {
        self.send(json!({ "type": "command", "command": "get_queue", "limit": 50 }));
    }

    /// Stops the Soloist process if rust_spot started it.
    pub fn shutdown(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Soloist {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn spawn(cfg: &Config, data_dir: &Path) -> Result<Child, String> {
    let exe = cfg.soloist_path.trim();
    if exe.is_empty() || !Path::new(exe).exists() {
        return Err(format!("Soloist was not found at \"{exe}\". Check Settings."));
    }
    let _ = std::fs::create_dir_all(data_dir);
    // Remove endpoint files left behind by a crashed run so we don't connect to a stale port.
    let _ = std::fs::remove_file(data_dir.join("ws.port"));
    let _ = std::fs::remove_file(data_dir.join("ws.addr"));

    let log = std::fs::create_dir_all(config::app_dir())
        .and_then(|_| std::fs::File::create(config::app_dir().join("soloist.log")));

    let mut cmd = Command::new(exe);
    cmd.arg("--device-name")
        .arg(cfg.device_name.trim())
        .arg("--api-key")
        .arg(cfg.soloist_api_key.trim())
        .arg("--data-dir")
        .arg(data_dir)
        .arg("--ws")
        .arg("127.0.0.1:0")
        .arg("--initial-volume")
        .arg(cfg.volume.min(100).to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    match log {
        Ok(f) => cmd.stderr(Stdio::from(f)),
        Err(_) => cmd.stderr(Stdio::null()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| format!("Could not start Soloist: {e}"))
}

/// Reads `ws.addr` / `ws.port` that Soloist writes into its data directory.
fn discover(data_dir: &Path) -> Option<SocketAddr> {
    let port: u16 = std::fs::read_to_string(data_dir.join("ws.port"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let addr = std::fs::read_to_string(data_dir.join("ws.addr")).unwrap_or_default();
    let addr = addr.trim();
    if let Ok(full) = addr.parse::<SocketAddr>() {
        return Some(SocketAddr::new(full.ip(), port));
    }
    let ip = addr.parse().unwrap_or(std::net::IpAddr::from([127, 0, 0, 1]));
    // Soloist may report 0.0.0.0 for "all interfaces"; connect via loopback.
    let ip = if ip.is_unspecified() { std::net::IpAddr::from([127, 0, 0, 1]) } else { ip };
    Some(SocketAddr::new(ip, port))
}

fn connection_loop(
    data_dir: std::path::PathBuf,
    cmd_rx: Receiver<Value>,
    events: Sender<Event>,
    repaint: impl Fn(),
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    let notify = |e: Event| {
        let _ = events.send(e);
        repaint();
    };
    let mut last_error = String::new();
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        // Did the child process die?
        if let Some(c) = child.lock().unwrap().as_mut()
            && let Ok(Some(status)) = c.try_wait()
        {
            let code = status.code();
            notify(Event::Exited { code, expired: code == Some(10) });
            child.lock().unwrap().take();
        }

        let Some(addr) = discover(&data_dir) else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        match session(addr, &cmd_rx, &notify, &stop) {
            Ok(()) => {}
            Err(e) => {
                if e != last_error {
                    notify(Event::Disconnected(e.clone()));
                    last_error = e;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1000));
    }
}

/// One WebSocket session. Returns when the connection drops.
fn session(
    addr: SocketAddr,
    cmd_rx: &Receiver<Value>,
    notify: &impl Fn(Event),
    stop: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("Waiting for Soloist ({e})"))?;
    stream.set_nodelay(true).ok();
    let url = format!("ws://{addr}/");
    let (mut ws, _) = tungstenite::client::client(url.as_str(), stream)
        .map_err(|e| format!("Soloist handshake failed: {e}"))?;
    ws.get_mut()
        .set_read_timeout(Some(Duration::from_millis(40)))
        .ok();
    notify(Event::Connected);
    // Drop commands queued while disconnected; they'd be stale now.
    while cmd_rx.try_recv().is_ok() {}

    let mut last_ping = Instant::now();
    loop {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = ws.close(None);
            return Ok(());
        }
        loop {
            match cmd_rx.try_recv() {
                Ok(cmd) => ws
                    .send(tungstenite::Message::text(cmd.to_string()))
                    .map_err(|e| format!("Lost connection to Soloist: {e}"))?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if last_ping.elapsed() > Duration::from_secs(20) {
            last_ping = Instant::now();
            ws.send(tungstenite::Message::Ping(Vec::new().into()))
                .map_err(|e| format!("Lost connection to Soloist: {e}"))?;
        }
        match ws.read() {
            Ok(tungstenite::Message::Text(t)) => {
                if let Ok(v) = serde_json::from_str::<Value>(t.as_str()) {
                    notify(Event::Message(v));
                }
            }
            Ok(tungstenite::Message::Close(_)) => {
                return Err("Soloist closed the connection".into());
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(format!("Lost connection to Soloist: {e}")),
        }
    }
}

// ---------------------------------------------------------------------------
// Player state built from Soloist events.

#[derive(Debug, Clone, Default)]
pub struct Item {
    pub uri: String,
    pub name: String,
    pub artists: String,
    /// (name, uri) per artist, for clickable links.
    pub artist_list: Vec<(String, String)>,
    pub parent_name: String,
    pub parent_uri: String,
    pub cover: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Default)]
pub struct PlayerState {
    pub connected: bool,
    pub logged_in: bool,
    pub is_active: bool,
    pub device_name: String,
    /// idle | playing | paused | buffering
    pub status: String,
    pub item: Option<Item>,
    pub context_name: String,
    pub context_uri: String,
    position_ms: f64,
    timestamp_ms: f64,
    speed: f64,
    pub volume: u8,
    pub shuffle: bool,
    /// off | context | track
    pub repeat: String,
    pub upcoming: Vec<Item>,
    pub last_error: Option<String>,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = v;
    for p in path {
        match cur.get(p) {
            Some(n) => cur = n,
            None => return "",
        }
    }
    cur.as_str().unwrap_or("")
}

/// Parses a Soloist entity envelope (`uri`, `entity_type`, `decorations`).
fn parse_entity(v: &Value) -> Option<Item> {
    if !v.is_object() {
        return None;
    }
    let d = v.get("decorations").cloned().unwrap_or(Value::Null);
    let artist_list: Vec<(String, String)> = d
        .get("creators")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .map(|x| {
                    (
                        str_at(x, &["entity", "decorations", "identity", "name"]).to_owned(),
                        str_at(x, &["entity", "uri"]).to_owned(),
                    )
                })
                .filter(|(n, _)| !n.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let artists = d
        .get("creators")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .map(|x| str_at(x, &["entity", "decorations", "identity", "name"]))
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let cover = d
        .get("visual_identity")
        .and_then(|vi| vi.get("cover"))
        .and_then(Value::as_array)
        .and_then(|covers| {
            // Prefer the larger sizes so art stays sharp when shown big.
            ["large", "xlarge", "default", "small"].iter().find_map(|want| {
                covers
                    .iter()
                    .find(|c| c.get("size").and_then(Value::as_str) == Some(want))
                    .and_then(|c| c.get("url").and_then(Value::as_str))
            })
            .or_else(|| covers.first().and_then(|c| c.get("url").and_then(Value::as_str)))
        })
        .map(str::to_owned);
    Some(Item {
        uri: str_at(v, &["uri"]).to_owned(),
        name: str_at(&d, &["identity", "name"]).to_owned(),
        artists,
        artist_list,
        parent_name: str_at(&d, &["parent", "entity", "decorations", "identity", "name"]).to_owned(),
        parent_uri: str_at(&d, &["parent", "entity", "uri"]).to_owned(),
        cover,
        duration_ms: d
            .get("playback")
            .and_then(|p| p.get("duration_ms"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
    })
}

impl PlayerState {
    pub fn is_playing(&self) -> bool {
        self.status == "playing" || self.status == "buffering"
    }

    /// Current position, interpolated from the last sync point.
    pub fn position_ms(&self) -> u64 {
        let mut p = self.position_ms;
        if self.speed > 0.0 && self.timestamp_ms > 0.0 {
            p += (now_ms() - self.timestamp_ms).max(0.0) * self.speed;
        }
        let dur = self.item.as_ref().map(|i| i.duration_ms).unwrap_or(0) as f64;
        if dur > 0.0 { p.clamp(0.0, dur) as u64 } else { p.max(0.0) as u64 }
    }

    /// Locally moves the playhead right away (Soloist confirms with a sync later).
    pub fn set_position_local(&mut self, ms: u64) {
        self.position_ms = ms as f64;
        self.timestamp_ms = now_ms();
    }

    fn apply_position(&mut self, p: &Value) {
        self.position_ms = p.get("position_ms").and_then(Value::as_f64).unwrap_or(0.0);
        self.timestamp_ms = p.get("timestamp_ms").and_then(Value::as_f64).unwrap_or(0.0);
        self.speed = p.get("speed").and_then(Value::as_f64).unwrap_or(0.0);
    }

    fn apply_options(&mut self, o: &Value) {
        if let Some(s) = o.get("shuffle").and_then(Value::as_bool) {
            self.shuffle = s;
        }
        if let Some(r) = o.get("repeat").and_then(Value::as_str) {
            self.repeat = r.to_owned();
        }
    }

    fn apply_context(&mut self, c: &Value) {
        let e = parse_entity(c).unwrap_or_default();
        self.context_name = e.name;
        self.context_uri = e.uri;
    }

    /// Applies one Soloist event. Returns true if the queue should be re-requested.
    pub fn apply(&mut self, v: &Value) -> bool {
        let mut want_queue = false;
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "auth_state" => {
                let was = self.logged_in;
                self.logged_in = v.get("logged_in").and_then(Value::as_bool).unwrap_or(false);
                self.is_active = v.get("is_active").and_then(Value::as_bool).unwrap_or(false);
                self.device_name = str_at(v, &["device_name"]).to_owned();
                want_queue = self.logged_in && !was;
            }
            "playback_state" => {
                self.status = str_at(v, &["status"]).to_owned();
                self.item = v.get("item").and_then(parse_entity).filter(|i| !i.uri.is_empty());
                if let Some(c) = v.get("context") {
                    self.apply_context(c);
                }
                if let Some(p) = v.get("position") {
                    self.apply_position(p);
                }
                if let Some(vol) = v.get("volume").and_then(Value::as_u64) {
                    self.volume = vol.min(100) as u8;
                }
                if let Some(a) = v.get("is_active").and_then(Value::as_bool) {
                    self.is_active = a;
                }
                if let Some(o) = v.get("options") {
                    self.apply_options(o);
                }
                want_queue = true;
            }
            "position_sync" => {
                if let Some(p) = v.get("position") {
                    self.apply_position(p);
                }
            }
            "track_changed" => {
                self.item = v.get("item").and_then(parse_entity).filter(|i| !i.uri.is_empty());
                want_queue = true;
            }
            "playback_changed" => {
                self.status = str_at(v, &["status"]).to_owned();
                if !self.is_playing() {
                    // Freeze interpolation until the next position_sync arrives.
                    self.position_ms = self.position_ms() as f64;
                    self.timestamp_ms = now_ms();
                    self.speed = 0.0;
                }
            }
            "volume_changed" => {
                if let Some(vol) = v.get("volume").and_then(Value::as_u64) {
                    self.volume = vol.min(100) as u8;
                }
            }
            "device_changed" => {
                self.is_active = v.get("is_active").and_then(Value::as_bool).unwrap_or(false);
                self.device_name = str_at(v, &["device_name"]).to_owned();
            }
            "context_changed" => {
                if let Some(c) = v.get("context") {
                    self.apply_context(c);
                }
            }
            "options_changed" => {
                if let Some(o) = v.get("options") {
                    self.apply_options(o);
                }
            }
            "queue_changed" => {
                self.upcoming = v
                    .get("upcoming")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|e| e.get("item").and_then(parse_entity))
                            .filter(|i| !i.name.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "error" => {
                self.last_error = Some(str_at(v, &["message"]).to_owned());
            }
            _ => {}
        }
        want_queue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_playback_state() {
        let v: Value = serde_json::from_str(
            r#"{"type":"playback_state","status":"playing",
            "item":{"uri":"spotify:track:x","entity_type":"track","decorations":{
                "identity":{"name":"My Song"},
                "visual_identity":{"cover":[{"url":"http://s","size":"small"},{"url":"http://d","size":"default"}]},
                "parent":{"entity":{"uri":"spotify:album:a","entity_type":"album","decorations":{"identity":{"name":"The Album"}}}},
                "creators":[{"entity":{"uri":"spotify:artist:1","entity_type":"artist","decorations":{"identity":{"name":"A"}}}},
                            {"entity":{"uri":"spotify:artist:2","entity_type":"artist","decorations":{"identity":{"name":"B"}}}}],
                "playback":{"duration_ms":210000}}},
            "context":{"uri":"spotify:playlist:p","entity_type":"playlist","decorations":{"identity":{"name":"Mix"}}},
            "position":{"position_ms":45000,"timestamp_ms":0,"speed":1.0},
            "volume":65,"is_active":true,
            "options":{"shuffle":true,"repeat":"context","playback_speed":1.0,"modes":{}},
            "available_actions":{}}"#,
        )
        .unwrap();
        let mut s = PlayerState::default();
        assert!(s.apply(&v));
        let item = s.item.as_ref().unwrap();
        assert_eq!(item.name, "My Song");
        assert_eq!(item.artists, "A, B");
        assert_eq!(item.parent_name, "The Album");
        assert_eq!(item.cover.as_deref(), Some("http://d"));
        assert_eq!(item.artist_list[1], ("B".to_owned(), "spotify:artist:2".to_owned()));
        assert_eq!(item.duration_ms, 210000);
        assert_eq!(s.context_name, "Mix");
        assert_eq!(s.volume, 65);
        assert!(s.shuffle);
        assert_eq!(s.repeat, "context");
        assert_eq!(s.position_ms(), 45000); // timestamp 0 => no interpolation
    }

    #[test]
    fn parses_queue() {
        let v: Value = serde_json::from_str(
            r#"{"type":"queue_changed","previous":[{"uid":"u0","source":"context","item":{"uri":"spotify:track:0","entity_type":"track","decorations":{}}}],
            "upcoming":[{"uid":"u1","source":"queue","item":{"uri":"spotify:track:1","entity_type":"track","decorations":{"identity":{"name":"Next"}}}}]}"#,
        )
        .unwrap();
        let mut s = PlayerState::default();
        s.apply(&v);
        assert_eq!(s.upcoming.len(), 1);
        assert_eq!(s.upcoming[0].name, "Next");
    }
}
