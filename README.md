# rust_spot

A lightweight desktop music player for Spotify, written in Rust.

rust_spot looks and works like a desktop music app: your library is in the sidebar, playlists and albums open in the middle, and the player controls sit along the bottom. It is designed to use far less memory than the official Spotify desktop app. The target is **under 100 MB of RAM while playing**.

Version: **0.1.0**

## How it works

rust_spot is the window, and Spotify's own software plays the music:

- **[Spotify Soloist](https://developer.spotify.com/documentation/soloist)** is Spotify's headless (no window) Spotify Connect player. It streams and plays the audio on your computer. rust_spot starts it in the background and controls it through Soloist's local WebSocket API (play, pause, skip, seek, volume, shuffle, repeat, queue).
- **The Spotify Web API** is used only for browsing: your playlists, Liked Songs, albums, artists and search. You sign in once through your browser.

Because the audio comes from official Spotify software, nothing here works around Spotify's terms.

## Requirements

- Windows 10 or 11 (x86_64). Linux and Apple Silicon macOS should also work, because Soloist supports them, but only Windows is targeted for now.
- **Spotify Premium.** Both Soloist and Web API developer apps need it.
- The Spotify app on your phone or another computer, used once for pairing.

## Setup (one time, about 10 minutes)

### 1. Download Soloist

1. Go to the [Soloist downloads page](https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates).
2. Download the Windows x86_64 zip.
3. Unzip it somewhere permanent, for example `C:\Tools\soloist\`.

Soloist builds **expire after 90 days**. When yours expires, rust_spot will tell you. Download the new zip and replace `soloist.exe`.

### 2. Create your Soloist API key

1. Sign in to the [Spotify for Developers dashboard](https://developer.spotify.com/dashboard) with your Premium account.
2. Open the **Soloist API Key** page, accept the terms and generate a key.
3. Keep this key private.

### 3. Create a developer app for browsing

1. In the [dashboard](https://developer.spotify.com/dashboard), click **Create app**.
2. Give it any name, for example "rust_spot".
3. Tick **Web API**.
4. Add this exact **Redirect URI**:
   ```
   http://127.0.0.1:8898/callback
   ```
5. Save, then copy the app's **Client ID**. No client secret is needed.

### 4. Fill in Settings

1. Start `rust_spot.exe`. The Settings page opens the first time.
2. Fill in the path to `soloist.exe`, your Soloist API key and your Client ID.
3. Click **Save**.
4. Click **Sign in to Spotify** and approve access in your browser.

### 5. Pair Soloist (first time only)

1. Open Spotify on your phone or another computer.
2. Tap the devices icon and choose **rust_spot**. You can change this device name in Settings.

After this, Soloist remembers the session, so rust_spot works on its own from then on.

## Using it

- **Double-click** a song, or click its number, to play it. Playback continues through the rest of the playlist or album.
- **Right-click** a song to add it to the queue, go to its album or copy its link.
- **Space** plays and pauses.
- **☰** in the player bar shows the queue.
- **🖥** makes this computer the active Spotify device.

### Known limits (set by Spotify, not rust_spot)

- Spotify's 2026 developer rules only show the song list of playlists you **own or collaborate on**. Other playlists, such as ones you follow, can still be played with the big Play button.
- Search returns up to 10 results per category.
- Podcasts play if you start them from another Spotify app, but rust_spot doesn't browse podcasts yet.

## Building from source

```powershell
# Install Rust from https://rustup.rs, then:
cargo build --release
# The program is target\release\rust_spot.exe
```

To cross-compile from Linux:

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

## Why it uses little memory

- The UI uses [egui](https://github.com/emilk/egui) with the OpenGL renderer instead of a web browser engine.
- Long track lists are virtualised: only the visible rows are drawn.
- Cover art is downscaled before it reaches the GPU, and at most a few hundred thumbnails are kept.
- Nothing redraws while music is paused. While playing, the window redraws only 4 times a second to move the progress bar.

Soloist runs as its own process. Its memory counts toward the total too.

## Files

| What | Where (Windows) |
| --- | --- |
| Settings | `%APPDATA%\rust_spot\config.json` |
| Spotify sign-in token | `%APPDATA%\rust_spot\token.json` |
| Soloist log | `%APPDATA%\rust_spot\soloist.log` |
| Soloist session and data | `%LOCALAPPDATA%\soloist\data` |

To sign out, use the account menu (top right). Deleting the Soloist data folder un-pairs the device.

## Versioning

New features bump the minor version (0.1.0 → 0.2.0). Bug fixes bump the patch version (0.1.0 → 0.1.1).

## License

MIT. Spotify, Spotify Connect and Soloist are trademarks of Spotify AB. This project is not affiliated with Spotify.
