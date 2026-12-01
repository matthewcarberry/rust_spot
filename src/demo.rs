//! Fake data for checking the layout without a Spotify account.
//! Debug builds (or the `demo` feature): run with `RUST_SPOT_DEMO=1`.
//! Set `RUST_SPOT_DEMO_ART=http://host/dir` to load cover art from
//! `{dir}/0.jpg` .. `{dir}/9.jpg`, so memory can be measured with art.

use crate::api::{Album, Home, Item, Kind, Playlist, Track, TrackList};

/// A distinct URL per item (the query string makes each one a separate cache
/// entry, like real covers) over ten image files.
fn art(kind: &str, i: usize) -> Option<String> {
    std::env::var("RUST_SPOT_DEMO_ART")
        .ok()
        .map(|d| format!("{}/{}.jpg?{kind}{i}", d.trim_end_matches('/'), i % 10))
}

fn track(i: usize) -> Track {
    Track {
        uri: format!("spotify:track:demo{i}"),
        name: format!("Demo Song {i}"),
        artists: "The Example Band, Guest Singer".into(),
        artist_list: vec![
            ("The Example Band".into(), "spotify:artist:a1".into()),
            ("Guest Singer".into(), "spotify:artist:a2".into()),
        ],
        album: format!("Example Album {}", i % 4),
        album_uri: Some(format!("spotify:album:al{}", i % 4)),
        duration_ms: 150_000 + i as u64 * 7_000,
        image: art("t", i % 12),
        added_at: "2025-03-07T12:00:00Z".into(),
    }
}

pub fn playlists() -> Vec<Playlist> {
    (0..14)
        .map(|i| Playlist {
            id: format!("p{i}"),
            uri: format!("spotify:playlist:p{i}"),
            name: ["Evening Mix", "Road Trip", "Focus", "Summer 2025", "Chill", "Workout", "Throwbacks"][i % 7].to_owned()
                + if i >= 7 { " II" } else { "" },
            owner: "matt".into(),
            image: art("p", i),
            total: Some(30),
        })
        .collect()
}

pub fn home() -> Home {
    let artist = |i: usize| Item {
        kind: Kind::Artist,
        id: format!("a{i}"),
        uri: format!("spotify:artist:a{i}"),
        title: format!("Artist {i}"),
        subtitle: "Artist".into(),
        image: art("a", i),
    };
    let album = |i: usize| {
        Album { id: format!("al{i}"), uri: format!("spotify:album:al{i}"), name: format!("Example Album {i}"),
            artists: "The Example Band".into(), image: art("al", i), year: "2024".into() }
        .item()
    };
    Home {
        recent_contexts: playlists().iter().take(5).map(|p| p.item()).chain((0..3).map(album)).collect(),
        recent_tracks: (0..12).map(track).collect(),
        top_tracks: (20..32).map(track).collect(),
        top_artists: (0..10).map(artist).collect(),
        albums: (0..9).map(album).collect(),
        followed: (10..16).map(artist).collect(),
        shows: (0..4)
            .map(|i| Item { kind: Kind::Show, id: format!("s{i}"), uri: format!("spotify:show:s{i}"),
                title: format!("Podcast {i}"), subtitle: "Podcast".into(), image: art("s", i) })
            .collect(),
    }
}

pub fn list() -> TrackList {
    TrackList {
        title: "Evening Mix".into(),
        subtitle: "matt · 40 songs".into(),
        image: art("p", 0),
        context_uri: Some("spotify:playlist:p0".into()),
        tracks: (0..40).map(track).collect(),
        note: None,
    }
}
