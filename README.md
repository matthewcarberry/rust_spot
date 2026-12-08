# rust_spot

A lightweight desktop music player for Spotify, written in Rust.

rust_spot looks and works like a desktop music app: your library is in the sidebar, playlists and albums open in the middle, and the player controls sit along the bottom. It is designed to use far less memory than the official Spotify desktop app. The target is **under 100 MB of RAM while playing**, and ideally under 80 MB in normal use.

Version: **0.5.1**

## How it works

rust_spot is the window, and Spotify's own software plays the music:

- **[Spotify Soloist](https://developer.spotify.com/documentation/soloist)** is Spotify's headless (no window) Spotify Connect player. It streams and plays the audio on your computer. rust_spot starts it in the background and controls it through Soloist's local WebSocket API (play, pause, skip, seek, volume, shuffle, repeat, queue).
- **The Spotify Web API** is used only for browsing: your playlists, Liked Songs, albums, artists and search. You sign in once through your browser.

Because the audio comes from official Spotify software, nothing here works around Spotify's terms.

## Requirements

- Windows 10 or 11 (x86_64). Linux and Apple Silicon macOS should also work, because Soloist supports them, but only Windows is targeted for now.
- **Spotify Premium.** Both Soloist and Web API developer apps need it.
- The Spotify app on your phone or another computer, used once for pairing.

## Install

1. Open the [latest release](https://github.com/matthewcarberry/rust_spot/releases/latest) and download **RustSpot-win-Setup.exe**.
2. Run it. There are no questions to answer: rust_spot installs for your Windows user (no admin needed), adds a Start menu and desktop shortcut, and opens.

**Windows SmartScreen warning.** rust_spot isn't signed with a paid code-signing certificate, so the first time you run the installer Windows may show "Windows protected your PC". Click **More info**, then **Run anyway**. This only happens for the installer, not for updates.

rust_spot is installed to `%LOCALAPPDATA%\RustSpot`. To uninstall it, use **Settings > Apps > Installed apps** in Windows. Your settings and sign-in (in `%APPDATA%\rust_spot`) are kept.

If you used an earlier version by running `rust_spot.exe` directly, install it as above and delete the old exe. Your settings carry over.

### Automatic updates

When rust_spot opens, it checks this repository's GitHub Releases in the background. If there's a newer version, it downloads it quietly and shows a short message. The update installs when you close rust_spot, so the next launch is the new version. To install it straight away, use **Restart now** in **Settings > Updates**. You can also click **Check for updates** there.

The check runs on a short-lived background thread that ends once it's done, so it doesn't add to rust_spot's memory use while you listen. Only the installed version updates itself; a `rust_spot.exe` you built yourself doesn't.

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

1. Start rust_spot from the Start menu. The Settings page opens the first time.
2. Fill in the path to `soloist.exe`, your Soloist API key and your Client ID.
3. Click **Save**.
4. Click **Sign in to Spotify** and approve access in your browser.

### 5. Pair Soloist (first time only)

1. Open Spotify on your phone or another computer.
2. Tap the devices icon and choose **rust_spot**. You can change this device name in Settings.

After this, Soloist remembers the session, so rust_spot works on its own from then on.

## Using it

- **Home:** shortcuts to your recent playlists, plus Jump back in, On repeat, Recently played, Your top artists, your playlists, albums, followed artists and podcasts. Filter with All, Music or Podcasts.
- **Your Library:** the sidebar. Filter it by Playlists, Albums, Artists or Podcasts. Click its title to collapse it to covers only.
- **Pinning Spotify-made playlists:** click **+** in Your Library and paste a Discover Weekly or Daily Mix link (Share > Copy link). Spotify doesn't let apps read the songs in its own mixes, so pinned items play but can't be opened.
- **Now Playing panel (right):** large artwork, Share, Next in queue, and a **Start radio** button.
- **Queue:** click any upcoming song to jump straight to it.
- **Artist pages:** Popular songs, the discography with Popular releases / Albums / Singles and EPs filters, and playlists featuring the artist. Artist names on song and album cards are links.
- **About the artist** card at the bottom of the Now Playing panel.
- **Artist and album names** are clickable everywhere.

- **Double-click** a song, or click its number, to play it. Playback continues through the rest of the playlist or album.
- **Right-click** a song (in any list, card, the queue or the player bar) for the song menu: Add to playlist, Save to Liked Songs (L), Add to queue (Q), Sleep timer, Go to song radio (R), Go to artist, Go to album (A) and Share (copy the song link, Spotify URI or album link).
- **Song, album and artist names are links.** A song's name opens its album, like the desktop app.
- **Share** and **•••** buttons in the Now Playing panel.
- **Queue panel** has a **Recently played** tab. Hover a song to get a play button over its cover and a ••• menu.
- **Mouse back/forward buttons** (and Alt+Left / Alt+Right) move between pages.
- **Sleep timer:** pause after 5 to 60 minutes or at the end of the song.
- **Space** plays and pauses. **Ctrl+L** jumps to search.
- Use the icons at the right of the player bar to show Now Playing, the queue or devices, and to change the volume.
- **Settings > Appearance** changes the accent colour.
- **Settings > Window > close to tray:** turn this on and the window's X hides rust_spot to the system tray while the music keeps playing. Click the tray icon to bring the window back; right-click it for Play / Pause, Next and Quit.

### Known limits (set by Spotify, not rust_spot)

- Spotify's 2026 developer rules only show the song list of playlists you **own or collaborate on**. Other playlists, such as ones you follow, can still be played with the big Play button.
- Search returns up to 10 results per category.
- Spotify blocks third-party apps from its recommendations, radio playlists and "Made for you" mixes. **Start radio** plays the song by itself, and Spotify's **Autoplay** then continues with similar songs. Autoplay must be on in your Spotify settings.
- After updating from 0.1.x you'll be asked to sign in again, because Home needs extra permissions (recently played, top items, followed artists).
- After updating to 0.4.0 you'll be asked to sign in once more, because Add to playlist needs permission to change your playlists.
- Podcasts play if you start them from another Spotify app, but rust_spot doesn't browse podcasts yet.

## Building from source

Debug builds have a demo mode with fake data, for checking the layout without a Spotify account: `RUST_SPOT_DEMO=1 cargo run`.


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

- On Windows, the Segoe UI font files are memory-mapped rather than copied into the app, so those pages are shared with Windows and other apps instead of counting as rust_spot's own memory (about 1.5 MB less private memory committed).
- Hidden in the tray, nothing is drawn at all, and unused pages are handed back to Windows straight away.
- The UI uses [egui](https://github.com/emilk/egui) with the OpenGL renderer instead of a web browser engine.
- Long track lists are virtualised: only the visible rows are drawn.
- Cover art is downloaded at full size for sharpness, then downscaled to the size it's shown at before it reaches the GPU. Art is held in a 16 MB budget, and art that hasn't been on screen for 90 seconds is dropped.
- Nothing redraws while music is paused. While playing, the window redraws only 4 times a second to move the progress bar.
- Long playlists are read from Spotify one page at a time, so only one page of raw data is in memory at once.
- On Windows, rust_spot hands pages it isn't using back to Windows (it trims its working set) about 15 seconds after start-up, after cover art finishes loading, and whenever you minimise or leave the window. Nothing is lost: a page that's needed again comes straight back.
- **Settings → Status** shows the memory rust_spot is using. The first figure is the same as the Memory column in Task Manager.

Most of the remaining memory belongs to your graphics driver, which loads into every app that draws with the GPU, so the total depends on your PC.

Soloist runs as its own process. Its memory counts toward the total too.

## Files

| What | Where (Windows) |
| --- | --- |
| The app (installed) | `%LOCALAPPDATA%\RustSpot` |
| Settings | `%APPDATA%\rust_spot\config.json` |
| Spotify sign-in token | `%APPDATA%\rust_spot\token.json` |
| Soloist log | `%APPDATA%\rust_spot\soloist.log` |
| Soloist session and data | `%LOCALAPPDATA%\soloist\data` |

To sign out, use the account menu (top right). Deleting the Soloist data folder un-pairs the device.

## Versioning

New features bump the minor version (0.1.0 → 0.2.0). Bug fixes bump the patch version (0.1.0 → 0.1.1).

## Releases

Every push to `main` runs `.github/workflows/release.yml`. If there's no GitHub Release for the version in `Cargo.toml` yet, it builds the installer with [Velopack](https://velopack.io) and publishes the release, and installed copies update themselves from it. So bumping the version in a merged pull request is all it takes to ship it. Pull requests build the installer too and attach it to the workflow run as **rust_spot-installer**, for testing before merging.

The installer and shortcut icon is `assets/rust_spot.ico`, made by `tools/make_icon.py` (see Branding).

## Branding

Following [Spotify's design guidelines](https://developer.spotify.com/documentation/design), rust_spot shows Spotify's official full logo wherever it shows Spotify content: in the top bar and under the artwork in Now Playing. Clicking it opens Spotify. The files in `assets/spotify_logo_*.png` are Spotify's own (from their 2024 full-logo download), only resized. They're shown at least 70 px wide, green only on black and white elsewhere, with clear space around them and never over artwork.

Since 0.5.1 the app icon (window, taskbar, tray, Start menu, desktop shortcut, installer) is Spotify's official icon, which the guidelines allow "as an app icon on the app screen of a device". The files are `assets/spotify_icon_*.png`, from Spotify's 2024 icon download, only resized; `tools/make_icon.py` builds `assets/rust_spot.ico` from them.

## License

MIT. Spotify, Spotify Connect and Soloist are trademarks of Spotify AB. This project is not affiliated with Spotify.
