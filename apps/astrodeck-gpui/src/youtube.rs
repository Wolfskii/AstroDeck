//! Serial worker for the shared YouTube Music guest service.
use astrodeck_youtube::{
    self as service, YouTubeLocalLibrary, YouTubeMusicState, YouTubeSearchTrack, YouTubeStatus,
};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc},
};

#[derive(Clone)]
pub enum Command {
    RefreshLibrary,
    SetVisible(bool),
    Search(String),
    Discover(String),
    Save(YouTubeSearchTrack),
    CreatePlaylist(String),
    /// Creates a playlist and puts this track in it.
    CreatePlaylistWith(String, Option<YouTubeSearchTrack>),
    RenamePlaylist(String, String),
    DeletePlaylist(String),
    AddToPlaylist(String, YouTubeSearchTrack),
    RemoveFromPlaylist(String, String),
    Play(YouTubeSearchTrack, Option<String>),
    Toggle,
    Pause,
    Previous,
    Next,
    Volume(u8),
    Seek(u64),
    Shuffle,
    SetSaved(bool),
    Artwork(String),
    FetchLyrics {
        track_id: String,
        title: String,
        artist: String,
        album: Option<String>,
        duration_ms: Option<u64>,
        provider_order: Vec<String>,
    },
}

pub enum Update {
    Library(Result<YouTubeLocalLibrary, String>),
    Status(YouTubeStatus),
    Search(Result<Vec<YouTubeSearchTrack>, String>),
    PlaylistCreated(Result<YouTubeLocalLibrary, String>),
    Action(Result<(), String>),
    Artwork(String, Option<Arc<gpui::RenderImage>>),
    Lyrics(Result<crate::lyrics::LyricsDocument, String>),
}

pub struct YouTubeJob {
    commands: mpsc::Sender<Command>,
    pub updates: mpsc::Receiver<Update>,
}

impl YouTubeJob {
    pub fn send(&self, command: Command) -> Result<(), String> {
        self.commands
            .send(command)
            .map_err(|_| "YouTube Music worker is unavailable".into())
    }
}

pub fn start(base: Option<PathBuf>) -> Result<YouTubeJob, String> {
    let (commands, rx) = mpsc::channel();
    let (tx, updates) = mpsc::channel();
    std::thread::Builder::new()
        .name("youtube-gpui".into())
        .spawn(move || {
            let state = Arc::new(YouTubeMusicState::default());
            let status_tx = tx.clone();
            service::init(
                &state,
                base.as_deref(),
                Some(Arc::new(move |status| {
                    let _ = status_tx.send(Update::Status(status));
                })),
                None,
            );
            service::publish_status(&state);
            let mut visible = false;
            loop {
                let command = match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                    Ok(command) => command,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if visible {
                            let status = service::status(&state);
                            if status.is_playing {
                                let _ = tx.send(Update::Status(status));
                            }
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                match command {
                    Command::SetVisible(value) => visible = value,
                    Command::RefreshLibrary => {
                        let _ = tx.send(Update::Library(service::get_library(&state)));
                    }
                    Command::Search(query) => {
                        let state = state.clone();
                        let search_tx = tx.clone();
                        if let Err(error) = std::thread::Builder::new()
                            .name("youtube-search".into())
                            .spawn(move || {
                                let result =
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        service::search(&state, &query)
                                    }))
                                    .unwrap_or_else(|_| {
                                        Err("YouTube Music search stopped unexpectedly.".into())
                                    });
                                let _ = search_tx.send(Update::Search(result));
                            })
                        {
                            let _ = tx.send(Update::Search(Err(format!(
                                "Could not start search: {error}"
                            ))));
                        }
                    }
                    Command::Discover(category) => {
                        let state = state.clone();
                        let search_tx = tx.clone();
                        if let Err(error) = std::thread::Builder::new()
                            .name("youtube-discover".into())
                            .spawn(move || {
                                let result =
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        service::discover(&state, &category)
                                    }))
                                    .unwrap_or_else(|_| {
                                        Err("YouTube Music discovery stopped unexpectedly.".into())
                                    });
                                let _ = search_tx.send(Update::Search(result));
                            })
                        {
                            let _ = tx.send(Update::Search(Err(format!(
                                "Could not start discovery: {error}"
                            ))));
                        }
                    }
                    Command::Artwork(url) => {
                        let image_tx = tx.clone();
                        let _ = std::thread::Builder::new()
                            .name("youtube-artwork".into())
                            .spawn(move || {
                                let image = reqwest::blocking::Client::builder()
                                    .timeout(std::time::Duration::from_secs(8))
                                    .build()
                                    .ok()
                                    .and_then(|client| client.get(&url).send().ok())
                                    .filter(|response| response.status().is_success())
                                    .and_then(|response| response.bytes().ok())
                                    .filter(|bytes| bytes.len() <= 4_000_000)
                                    .and_then(|bytes| {
                                        crate::media::decode_image(&bytes, Some(512))
                                    });
                                let _ = image_tx.send(Update::Artwork(url, image));
                            });
                    }
                    Command::Save(track) => match service::save_track(&state, track) {
                        Ok(library) => {
                            let _ = tx.send(Update::Library(Ok(library)));
                            let _ = tx.send(Update::Action(Ok(())));
                        }
                        Err(error) => {
                            let _ = tx.send(Update::Action(Err(error)));
                        }
                    },
                    Command::CreatePlaylist(name) => {
                        let _ = tx.send(Update::PlaylistCreated(service::create_playlist(
                            &state, name,
                        )));
                    }
                    Command::CreatePlaylistWith(name, track) => {
                        let result = service::create_playlist(&state, name).and_then(|library| {
                            match (library.playlists.last().map(|list| list.id.clone()), track) {
                                (Some(playlist), Some(track)) => {
                                    service::add_track_with_metadata(&state, playlist, track)
                                }
                                _ => Ok(library),
                            }
                        });
                        let done = result.as_ref().map(|_| ()).map_err(Clone::clone);
                        if result.is_ok() {
                            let _ = tx.send(Update::Library(result));
                        }
                        let _ = tx.send(Update::Action(done));
                    }
                    Command::RenamePlaylist(id, name) => {
                        match service::rename_playlist(&state, id, name) {
                            Ok(library) => {
                                let _ = tx.send(Update::Library(Ok(library)));
                                let _ = tx.send(Update::Action(Ok(())));
                            }
                            Err(error) => {
                                let _ = tx.send(Update::Action(Err(error)));
                            }
                        }
                    }
                    Command::FetchLyrics {
                        track_id,
                        title,
                        artist,
                        album,
                        duration_ms,
                        provider_order,
                    } => {
                        let lyrics_tx = tx.clone();
                        if let Err(error) = std::thread::Builder::new()
                            .name("youtube-lyrics".into())
                            .spawn(move || {
                                let result =
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        crate::lyrics::fetch(
                                            &provider_order,
                                            &track_id,
                                            &title,
                                            &artist,
                                            album.as_deref(),
                                            duration_ms,
                                        )
                                    }))
                                    .unwrap_or_else(|_| {
                                        Err("Lyrics lookup stopped unexpectedly.".into())
                                    });
                                let _ = lyrics_tx.send(Update::Lyrics(result));
                            })
                        {
                            let _ = tx.send(Update::Lyrics(Err(format!(
                                "Could not start lyrics lookup: {error}"
                            ))));
                        }
                    }
                    Command::DeletePlaylist(id) => match service::delete_playlist(&state, id) {
                        Ok(library) => {
                            let _ = tx.send(Update::Library(Ok(library)));
                            let _ = tx.send(Update::Action(Ok(())));
                        }
                        Err(error) => {
                            let _ = tx.send(Update::Action(Err(error)));
                        }
                    },
                    Command::AddToPlaylist(playlist, track) => {
                        let result = service::add_track_with_metadata(&state, playlist, track);
                        match result {
                            Ok(library) => {
                                let _ = tx.send(Update::Library(Ok(library)));
                                let _ = tx.send(Update::Action(Ok(())));
                            }
                            Err(error) => {
                                let _ = tx.send(Update::Action(Err(error)));
                            }
                        }
                    }
                    Command::RemoveFromPlaylist(playlist, track) => {
                        match service::remove_track_from_playlist(&state, playlist, track) {
                            Ok(library) => {
                                let _ = tx.send(Update::Library(Ok(library)));
                                let _ = tx.send(Update::Action(Ok(())));
                            }
                            Err(error) => {
                                let _ = tx.send(Update::Action(Err(error)));
                            }
                        }
                    }
                    Command::SetSaved(saved) => match service::set_saved(&state, saved) {
                        Ok(_) => {
                            let _ = tx.send(Update::Library(service::get_library(&state)));
                            let _ = tx.send(Update::Action(Ok(())));
                        }
                        Err(error) => {
                            let _ = tx.send(Update::Action(Err(error)));
                        }
                    },
                    action => {
                        let result = match action {
                            Command::Play(track, playlist) => {
                                service::play(&state, track, playlist)
                            }
                            Command::Toggle => service::toggle_play(&state),
                            Command::Pause => {
                                service::pause(&state);
                                Ok(())
                            }
                            Command::Previous => service::navigate(&state, -1),
                            Command::Next => service::navigate(&state, 1),
                            Command::Volume(value) => {
                                service::set_volume(&state, value).map(|_| ())
                            }
                            Command::Seek(position) => service::seek(&state, position),
                            Command::Shuffle => service::toggle_shuffle(&state).map(|_| ()),
                            Command::RefreshLibrary
                            | Command::SetVisible(_)
                            | Command::Search(_)
                            | Command::Discover(_)
                            | Command::Save(_)
                            | Command::CreatePlaylist(_)
                            | Command::CreatePlaylistWith(_, _)
                            | Command::RenamePlaylist(_, _)
                            | Command::DeletePlaylist(_)
                            | Command::AddToPlaylist(_, _)
                            | Command::RemoveFromPlaylist(_, _)
                            | Command::SetSaved(_) => {
                                unreachable!()
                            }
                            Command::Artwork(_) | Command::FetchLyrics { .. } => unreachable!(),
                        };
                        let _ = tx.send(Update::Action(result));
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(YouTubeJob { commands, updates })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shuffle_updates_status_without_starting_audio() {
        let temp = tempfile::tempdir().unwrap();
        let job = start(Some(temp.path().to_path_buf())).unwrap();
        job.send(Command::Shuffle).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match job
                .updates
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap()
            {
                Update::Status(status) if status.is_shuffle => break,
                Update::Action(Err(error)) => panic!("shuffle failed: {error}"),
                _ => {}
            }
        }
    }
    #[test]
    fn worker_reads_saved_guest_library_without_network_or_playback() {
        let temp = tempfile::tempdir().unwrap();
        let existing = YouTubeMusicState::default();
        service::init(&existing, Some(temp.path()), None, None);
        service::save_track(
            &existing,
            YouTubeSearchTrack {
                video_id: "example".into(),
                title: "Song".into(),
                artist_name: "Artist".into(),
                album_name: None,
                cover_art_url: None,
                duration_ms: None,
            },
        )
        .unwrap();
        let worker = start(Some(temp.path().to_path_buf())).unwrap();
        worker.send(Command::RefreshLibrary).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let update = worker
                .updates
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap();
            if let Update::Library(result) = update {
                let library = result.unwrap();
                assert_eq!(library.saved_tracks.len(), 1);
                assert_eq!(library.saved_tracks[0].video_id, "example");
                break;
            }
        }
    }

    #[test]
    fn worker_saves_a_track_and_handles_blank_search_without_network() {
        let temp = tempfile::tempdir().unwrap();
        let worker = start(Some(temp.path().to_path_buf())).unwrap();
        worker.send(Command::Search("   ".into())).unwrap();
        worker
            .send(Command::Save(YouTubeSearchTrack {
                video_id: "example".into(),
                title: "Song".into(),
                artist_name: "Artist".into(),
                album_name: None,
                cover_art_url: None,
                duration_ms: None,
            }))
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut searched = false;
        let mut saved = false;
        while !searched || !saved {
            match worker
                .updates
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap()
            {
                Update::Search(result) => {
                    assert!(result.unwrap().is_empty());
                    searched = true;
                }
                Update::Library(result) => {
                    assert_eq!(result.unwrap().saved_tracks[0].video_id, "example");
                    saved = true;
                }
                Update::Action(Err(error)) => panic!("save failed: {error}"),
                _ => {}
            }
        }
    }

    #[test]
    fn worker_creates_playlist_and_adds_and_removes_track() {
        let temp = tempfile::tempdir().unwrap();
        let worker = start(Some(temp.path().to_path_buf())).unwrap();
        worker.send(Command::CreatePlaylist("Mix".into())).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let id = loop {
            if let Update::PlaylistCreated(result) = worker
                .updates
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap()
            {
                break result.unwrap().playlists[0].id.clone();
            }
        };
        let track = YouTubeSearchTrack {
            video_id: "example".into(),
            title: "Song".into(),
            artist_name: "Artist".into(),
            album_name: None,
            cover_art_url: None,
            duration_ms: None,
        };
        worker
            .send(Command::AddToPlaylist(id.clone(), track))
            .unwrap();
        loop {
            if let Update::Library(result) = worker
                .updates
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap()
            {
                let library = result.unwrap();
                assert_eq!(library.playlists[0].track_ids, ["example"]);
                assert_eq!(library.playlist_tracks[0].video_id, "example");
                break;
            }
        }
        worker
            .send(Command::RemoveFromPlaylist(id, "example".into()))
            .unwrap();
        loop {
            if let Update::Library(result) = worker
                .updates
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap()
            {
                let library = result.unwrap();
                assert!(library.playlists[0].track_ids.is_empty());
                assert_eq!(library.playlist_tracks[0].video_id, "example");
                break;
            }
        }
    }

    #[test]
    #[ignore = "requires access to YouTube Music"]
    fn live_guest_search_returns_results() {
        let worker = start(None).unwrap();
        worker
            .send(Command::Search("ambient instrumental".into()))
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let update = worker
                .updates
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap();
            if let Update::Search(result) = update {
                assert!(!result.unwrap().is_empty());
                break;
            }
        }
    }
}
