//! Spotify sign-in using the Authorization Code flow with PKCE.
//!
//! No client secret is needed. The browser is sent to Spotify's consent page
//! and Spotify redirects back to a tiny one-shot HTTP listener on 127.0.0.1.

use crate::config::{self, REDIRECT_PORT};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const AUTHORIZE_URL: &str = "https://accounts.spotify.com/authorize";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const SCOPES: &str = "playlist-read-private playlist-read-collaborative user-library-read \
                      user-library-modify user-read-playback-state user-modify-playback-state \
                      user-read-recently-played user-top-read user-follow-read \
                      playlist-modify-public playlist-modify-private";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix time (seconds) after which the access token should be refreshed.
    pub expires_at: u64,
    /// Space-separated scopes Spotify granted.
    #[serde(default)]
    pub scope: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Token {
    /// True if this token was granted every scope the current version needs.
    /// Tokens from older versions lack newer scopes, so the user signs in again.
    pub fn has_all_scopes(&self) -> bool {
        let have: std::collections::HashSet<&str> = self.scope.split_whitespace().collect();
        SCOPES.split_whitespace().all(|s| have.contains(s))
    }

    pub fn is_expired(&self) -> bool {
        now_secs() + 60 >= self.expires_at
    }

    pub fn load() -> Option<Self> {
        let s = std::fs::read_to_string(config::token_file()).ok()?;
        serde_json::from_str(&s).ok()
    }

    pub fn save(&self) {
        let path = config::token_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string(self) {
            let _ = std::fs::write(path, s);
        }
    }

    pub fn delete() {
        let _ = std::fs::remove_file(config::token_file());
    }

    fn from_response(r: TokenResponse, old: Option<&Token>) -> Result<Self, String> {
        let old_refresh = old.map(|t| t.refresh_token.as_str());
        let scope = r
            .scope
            .clone()
            .or_else(|| old.map(|t| t.scope.clone()))
            .unwrap_or_default();
        let refresh_token = r
            .refresh_token
            .or_else(|| old_refresh.map(str::to_owned))
            .ok_or("Spotify did not return a refresh token")?;
        Ok(Token {
            access_token: r.access_token,
            refresh_token,
            expires_at: now_secs() + r.expires_in,
            scope,
        })
    }
}

fn random_string(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("OS random number generator unavailable");
    URL_SAFE_NO_PAD.encode(buf)
}

/// Runs the whole interactive sign-in. Blocks until the user finishes in the
/// browser (or five minutes pass), so call it from a background thread.
pub fn sign_in(client_id: &str) -> Result<Token, String> {
    let verifier = random_string(64);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random_string(16);
    let redirect = config::redirect_uri();

    // Bind before opening the browser so the redirect can't race us.
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).map_err(|e| {
        format!("Could not listen on 127.0.0.1:{REDIRECT_PORT} for the sign-in redirect: {e}")
    })?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;

    let url = format!(
        "{AUTHORIZE_URL}?client_id={}&response_type=code&redirect_uri={}\
         &code_challenge_method=S256&code_challenge={}&scope={}&state={}",
        urlencoding::encode(client_id),
        urlencoding::encode(&redirect),
        challenge,
        urlencoding::encode(SCOPES),
        state,
    );
    open::that_detached(&url).map_err(|e| format!("Could not open the browser: {e}"))?;

    let code = wait_for_code(&listener, &state)?;

    let resp: TokenResponse = crate::api::http()
        .post(TOKEN_URL)
        .send_form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("client_id", client_id),
            ("code_verifier", verifier.as_str()),
        ])
        .map_err(|e| format!("Token exchange failed: {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("Bad token response: {e}"))?;
    let token = Token::from_response(resp, None)?;
    token.save();
    Ok(token)
}

pub fn refresh(client_id: &str, token: &Token) -> Result<Token, String> {
    let resp: TokenResponse = crate::api::http()
        .post(TOKEN_URL)
        .send_form([
            ("grant_type", "refresh_token"),
            ("refresh_token", token.refresh_token.as_str()),
            ("client_id", client_id),
        ])
        .map_err(|e| format!("Token refresh failed: {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("Bad token response: {e}"))?;
    let token = Token::from_response(resp, Some(token))?;
    token.save();
    Ok(token)
}

fn wait_for_code(listener: &TcpListener, expected_state: &str) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        let (mut stream, _) = match listener.accept() {
            Ok(conn) => conn,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        // "GET /callback?code=...&state=... HTTP/1.1"
        let Some(target) = line.split_whitespace().nth(1) else { continue };
        let Some(query) = target
            .strip_prefix("/callback?")
            .map(|q| q.to_owned())
        else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            continue;
        };
        let params: Vec<(String, String)> = query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| {
                (
                    k.to_owned(),
                    urlencoding::decode(v).map(|c| c.into_owned()).unwrap_or_default(),
                )
            })
            .collect();
        let get = |k: &str| params.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());

        let (ok, message) = match (get("state"), get("code"), get("error")) {
            (_, _, Some(err)) => (false, format!("Spotify sign-in was not completed: {err}")),
            (Some(s), Some(_), _) if s != expected_state => {
                (false, "Sign-in state did not match. Please try again.".to_owned())
            }
            (Some(_), Some(_), _) => (true, "Signed in. You can close this tab.".to_owned()),
            _ => (false, "Unexpected sign-in response.".to_owned()),
        };
        let body = format!(
            "<!doctype html><meta charset=utf-8><title>rust_spot</title>\
             <body style=\"font-family:sans-serif;background:#121212;color:#eee;\
             display:grid;place-items:center;height:90vh\"><h2>{message}</h2></body>"
        );
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        return if ok {
            Ok(get("code").unwrap_or_default())
        } else {
            Err(message)
        };
    }
    Err("Timed out waiting for Spotify sign-in".into())
}
