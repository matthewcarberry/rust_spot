//! Background threads: one for Spotify Web API calls, a small pool for cover art.
//! The UI thread never blocks on the network.

use crate::api::{self, Album, Api, ApiError, Home, Item, Playlist, SearchResults, Track, TrackList};
use crate::auth::{self, Token};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

pub enum Request {
    /// Use the saved token if there is one; otherwise report `NeedSignIn`.
    Restore { client_id: String },
    SignIn { client_id: String },
    SignOut,
    LoadPlaylists,
    LoadPlaylist(String),
    LoadAlbum(String),
    LoadLiked,
    LoadArtist { id: String, name: String },
    /// Name and picture of an artist, for the Now Playing panel.
    ArtistInfo(String),
    LoadShow(String),
    /// Home sections; needs the user's playlists to name recent playlist contexts.
    LoadHome(Vec<Playlist>),
    Search(String),
    CheckSaved(String),
    SetSaved { uri: String, saved: bool },
    /// Play a track inside a playlist/album on our Soloist device.
    PlayInContext { device: String, context_uri: String, track_uri: String },
    /// Play an explicit list of tracks from `offset` (Liked Songs, search results).
    PlayUris { device: String, uris: Vec<String>, offset: usize },
    AddToPlaylist { playlist_id: String, playlist_name: String, uri: String },
    /// The account's recently played songs, for the queue panel.
    LoadRecent,
}

/// Everything on an artist's page.
#[derive(Clone)]
pub struct ArtistPage {
    pub artist: Item,
    pub albums: Vec<Album>,
    pub top: Vec<Track>,
    pub playlists: Vec<Item>,
}

pub enum Response {
    NeedSignIn,
    SignedIn(String),
    Playlists(Vec<Playlist>),
    Tracks { key: String, list: TrackList },
    Artist { key: String, page: ArtistPage },
    ArtistInfo(Item),
    Home(Home),
    Saved { uri: String, saved: bool },
    Search { query: String, results: SearchResults },
    /// Web API playback failed, so the UI should fall back to Soloist's `play uri`.
    PlayFallback { uri: String, reason: String },
    /// A song was added to a playlist.
    Added { playlist_id: String, playlist_name: String },
    Recent(Vec<Track>),
    Error(String),
}

pub fn spawn_api(repaint: impl Fn() + Send + 'static) -> (Sender<Request>, Receiver<Response>) {
    let (req_tx, req_rx) = std::sync::mpsc::channel::<Request>();
    let (res_tx, res_rx) = std::sync::mpsc::channel::<Response>();
    std::thread::Builder::new()
        .name("spotify-api".into())
        .spawn(move || {
            let mut api: Option<Api> = None;
            let send = |r: Response| {
                let _ = res_tx.send(r);
                repaint();
            };
            for req in req_rx {
                if let Some(r) = handle(&mut api, req) {
                    send(r);
                }
            }
        })
        .expect("failed to spawn api thread");
    (req_tx, res_rx)
}

fn err(e: ApiError) -> Response {
    match e {
        ApiError::Unauthorized => Response::NeedSignIn,
        other => Response::Error(other.to_string()),
    }
}

fn handle(api: &mut Option<Api>, req: Request) -> Option<Response> {
    match req {
        Request::Restore { client_id } => {
            let Some(token) = Token::load() else { return Some(Response::NeedSignIn) };
            if !token.has_all_scopes() {
                // Saved by an older version: sign in again to grant the new permissions.
                return Some(Response::NeedSignIn);
            }
            let mut a = Api::new(client_id, token);
            Some(match a.me() {
                Ok(name) => {
                    *api = Some(a);
                    Response::SignedIn(name)
                }
                Err(e) => err(e),
            })
        }
        Request::SignIn { client_id } => Some(match auth::sign_in(&client_id) {
            Ok(token) => {
                let mut a = Api::new(client_id, token);
                match a.me() {
                    Ok(name) => {
                        *api = Some(a);
                        Response::SignedIn(name)
                    }
                    Err(e) => err(e),
                }
            }
            Err(e) => Response::Error(e),
        }),
        Request::SignOut => {
            *api = None;
            Token::delete();
            Some(Response::NeedSignIn)
        }
        other => {
            let Some(a) = api.as_mut() else { return Some(Response::NeedSignIn) };
            Some(match other {
                Request::LoadPlaylists => a.my_playlists().map(Response::Playlists).unwrap_or_else(err),
                Request::LoadPlaylist(id) => a
                    .playlist(&id)
                    .map(|list| Response::Tracks { key: format!("playlist:{id}"), list })
                    .unwrap_or_else(err),
                Request::LoadAlbum(id) => a
                    .album(&id)
                    .map(|list| Response::Tracks { key: format!("album:{id}"), list })
                    .unwrap_or_else(err),
                Request::LoadLiked => a
                    .liked_songs()
                    .map(|list| Response::Tracks { key: "liked".into(), list })
                    .unwrap_or_else(err),
                Request::LoadArtist { id, name } => {
                    let artist = a.artist(&id).unwrap_or(Item {
                        kind: api::Kind::Artist,
                        id: id.clone(),
                        uri: format!("spotify:artist:{id}"),
                        title: name,
                        ..Default::default()
                    });
                    match a.artist_albums(&id) {
                        Ok(albums) => {
                            let top = a.artist_top_tracks(&id, &artist.title);
                            let playlists = a.artist_playlists(&artist.title);
                            Response::Artist { key: format!("artist:{id}"), page: ArtistPage { artist, albums, top, playlists } }
                        }
                        Err(e) => err(e),
                    }
                }
                Request::ArtistInfo(id) => match a.artist(&id) {
                    Ok(item) => Response::ArtistInfo(item),
                    Err(_) => return None,
                },
                Request::LoadShow(id) => a
                    .show(&id)
                    .map(|list| Response::Tracks { key: format!("show:{id}"), list })
                    .unwrap_or_else(err),
                Request::LoadHome(playlists) => a.home(&playlists).map(Response::Home).unwrap_or_else(err),
                Request::CheckSaved(uri) => match a.is_saved(&uri) {
                    Ok(saved) => Response::Saved { uri, saved },
                    Err(_) => return None,
                },
                Request::SetSaved { uri, saved } => match a.set_saved(&uri, saved) {
                    Ok(()) => Response::Saved { uri, saved },
                    Err(e) => Response::Error(format!("Couldn't update Liked Songs: {e}")),
                },
                Request::Search(q) => a
                    .search(&q)
                    .map(|results| Response::Search { query: q, results })
                    .unwrap_or_else(err),
                Request::PlayInContext { device, context_uri, track_uri } => {
                    let r = a.find_device(&device).and_then(|id| match id {
                        Some(id) => a.play_in_context(&id, &context_uri, &track_uri),
                        None => Err(ApiError::Other("device not listed".into())),
                    });
                    match r {
                        Ok(()) => return None,
                        Err(e) => Response::PlayFallback { uri: track_uri, reason: e.to_string() },
                    }
                }
                Request::PlayUris { device, uris, offset } => {
                    // Send a window of at most 100 tracks starting at the chosen one.
                    let end = (offset + 100).min(uris.len());
                    let window = uris[offset.min(end)..end].to_vec();
                    let first = window.first().cloned().unwrap_or_default();
                    let r = a.find_device(&device).and_then(|id| match id {
                        Some(id) => a.play_uris(&id, &window, 0),
                        None => Err(ApiError::Other("device not listed".into())),
                    });
                    match r {
                        Ok(()) => return None,
                        Err(e) => Response::PlayFallback { uri: first, reason: e.to_string() },
                    }
                }
                Request::AddToPlaylist { playlist_id, playlist_name, uri } => match a.add_to_playlist(&playlist_id, &uri) {
                    Ok(()) => Response::Added { playlist_id, playlist_name },
                    Err(e) => Response::Error(format!("Couldn't add to {playlist_name}: {e}")),
                },
                Request::LoadRecent => match a.recently_played() {
                    Ok(t) => Response::Recent(t),
                    Err(ApiError::Unauthorized) => Response::NeedSignIn,
                    Err(e) => Response::Error(format!("Couldn't load recently played: {e}")),
                },
                Request::Restore { .. } | Request::SignIn { .. } | Request::SignOut => unreachable!(),
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Cover art

pub struct ImageReq {
    pub url: String,
    /// Target edge length in pixels (images are square-ish album covers).
    pub size: u32,
}

pub struct ImageRes {
    pub url: String,
    pub size: u32,
    pub image: Option<eframe::egui::ColorImage>,
    /// Average colour, used to tint page headers like the desktop app does.
    pub avg: Option<eframe::egui::Color32>,
}

pub fn spawn_images(repaint: impl Fn() + Send + Sync + 'static) -> (Sender<ImageReq>, Receiver<ImageRes>) {
    let (req_tx, req_rx) = std::sync::mpsc::channel::<ImageReq>();
    let (res_tx, res_rx) = std::sync::mpsc::channel::<ImageRes>();
    let req_rx = Arc::new(Mutex::new(req_rx));
    let repaint = Arc::new(repaint);
    for i in 0..2 {
        let rx = req_rx.clone();
        let tx = res_tx.clone();
        let repaint = repaint.clone();
        std::thread::Builder::new()
            .name(format!("images-{i}"))
            .spawn(move || {
                loop {
                    let req = match rx.lock().unwrap().recv() {
                        Ok(r) => r,
                        Err(_) => return,
                    };
                    let image = fetch_image(&req.url, req.size);
                    let avg = image.as_ref().map(average_color);
                    if tx.send(ImageRes { url: req.url, size: req.size, image, avg }).is_err() {
                        return;
                    }
                    repaint();
                }
            })
            .expect("failed to spawn image thread");
    }
    (req_tx, res_rx)
}

fn fetch_image(url: &str, size: u32) -> Option<eframe::egui::ColorImage> {
    let bytes = api::http()
        .get(url)
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(5 * 1024 * 1024)
        .read_to_vec()
        .ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    // Downscale on this thread so the GPU texture (and RAM) stays small.
    // High-quality downscale (never upscale) so covers stay crisp.
    let img = if img.width() > size || img.height() > size {
        img.resize(size, size, image::imageops::FilterType::CatmullRom)
    } else {
        img
    };
    let img = img.to_rgba8();
    let (w, h) = img.dimensions();
    Some(eframe::egui::ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        img.as_raw(),
    ))
}

fn average_color(img: &eframe::egui::ColorImage) -> eframe::egui::Color32 {
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for p in img.pixels.iter().step_by(7) {
        r += p.r() as u64;
        g += p.g() as u64;
        b += p.b() as u64;
        n += 1;
    }
    let n = n.max(1);
    eframe::egui::Color32::from_rgb((r / n) as u8, (g / n) as u8, (b / n) as u8)
}
