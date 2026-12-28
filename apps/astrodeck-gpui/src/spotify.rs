//! Background access to the shared Spotify service.
use astrodeck_spotify::{spotify as service, spotify_desktop};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

#[derive(Clone)]
pub enum Command {
    /// `fresh` asks Spotify again even when it answered a moment ago.
    Status {
        fresh: bool,
    },
    /// Drops what is remembered about playback and the queue.
    Forget,
    Playlists(u32),
    Queue(u32),
    QueuePlay(usize, String, u32),
    QueueRemove(usize, String, u32),
    QueueMove(usize, usize, String, u32),
    SignIn,
    Disconnect,
    PlayPlaylist(String),
    Transport(&'static str),
    Volume(u8),
    ChangeVolume(i32),
    Seek(u64),
    Shuffle,
    Like,
    Artwork(String, u32),
    /// The user's own playlists, and whether each has this track.
    AddPlaylists(String),
    SetPlaylistTrack(String, String, bool),
    CreatePlaylistWith(String, Option<String>),
    /// Spotify's lyrics, or those of another provider when Spotify has none.
    SongLyrics(crate::ui::player::Song, Vec<String>),
    StopLocal,
    SaveClientId(String),
    SetAuthMode(service::SpotifyAuthMode),
}

#[allow(clippy::large_enum_variant)]
pub enum Update {
    Status(Result<service::SpotifyStatus, String>),
    Playlists(Result<service::SpotifyPlaylistPage, String>),
    Queue(Result<service::SpotifyQueueView, String>),
    SongLyrics(String, Result<crate::lyrics::LyricsDocument, String>),
    AddPlaylists(String, Result<Vec<service::SpotifyAddPlaylist>, String>),
    Artwork(String, Option<Arc<gpui::RenderImage>>),
    Action(Result<(), String>),
    /// The song a skip leads to.
    Preview(service::TrackPreview),
    /// The outcome of a button or slider of the player.
    Player(Command, Result<(), String>),
    SigningIn(bool),
    ClientConfig(service::SpotifyClientConfigResponse),
}

pub struct SpotifyJob {
    /// Changes happen one after the other, and questions do not hold them up.
    changes: mpsc::Sender<Command>,
    questions: mpsc::Sender<Command>,
    pub updates: mpsc::Receiver<Update>,
    pub state: Arc<service::SpotifyState>,
}

pub struct ArtworkLoader {
    requests: mpsc::Sender<(String, u32)>,
    pub updates: mpsc::Receiver<(String, Option<Arc<gpui::RenderImage>>)>,
}

impl ArtworkLoader {
    pub fn start() -> Self {
        let (requests, request_rx) = mpsc::channel::<(String, u32)>();
        let (update_tx, updates) = mpsc::channel();
        let request_rx = Arc::new(std::sync::Mutex::new(request_rx));
        for index in 0..4 {
            let request_rx = request_rx.clone();
            let update_tx = update_tx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("spotify-art-{index}"))
                .spawn(move || {
                    let Ok(client) = reqwest::blocking::Client::builder()
                        .timeout(std::time::Duration::from_secs(8))
                        .build()
                    else {
                        return;
                    };
                    loop {
                        let request = request_rx
                            .lock()
                            .ok()
                            .and_then(|receiver| receiver.recv().ok());
                        let Some((url, max_size)) = request else {
                            break;
                        };
                        let image = fetch_artwork(&client, &url, max_size);
                        if update_tx.send((url, image)).is_err() {
                            break;
                        }
                    }
                });
        }
        Self { requests, updates }
    }

    pub fn request(&self, url: String, max_size: u32) -> Result<(), String> {
        self.requests
            .send((url, max_size))
            .map_err(|_| "Spotify artwork workers are unavailable".into())
    }
}

fn fetch_artwork(
    client: &reqwest::blocking::Client,
    url: &str,
    max_size: u32,
) -> Option<Arc<gpui::RenderImage>> {
    client
        .get(url)
        .send()
        .ok()
        .filter(|response| response.status().is_success())
        .and_then(|response| response.bytes().ok())
        .filter(|bytes| bytes.len() <= 4_000_000)
        .and_then(|bytes| crate::media::decode_image(&bytes, Some(max_size)))
}

/// Spotify's own lyrics first. When it has none, look the song up elsewhere, which only counts
/// when title, artist and length all match closely.
fn song_lyrics(
    state: &service::SpotifyState,
    song: &crate::ui::player::Song,
    providers: &[String],
) -> Result<crate::lyrics::LyricsDocument, String> {
    use crate::lyrics::{LyricLine, LyricsDocument};
    let own = service::get_track_lyrics(state, &song.id).map(|lyrics| LyricsDocument {
        track_id: lyrics.track_id,
        provider: "spotify".into(),
        sync_type: lyrics.sync_type,
        available: lyrics.available,
        lines: lyrics
            .lines
            .into_iter()
            .map(|line| LyricLine {
                start_time_ms: line.start_time_ms,
                words: line.words,
            })
            .collect(),
    });
    let has_own = own.as_ref().is_ok_and(|lyrics| lyrics.available);
    if !has_own && !song.title.is_empty() && !song.artist.is_empty() {
        let other = crate::lyrics::fetch(
            providers,
            &song.id,
            &song.title,
            &song.artist,
            song.album.as_deref(),
            song.duration_ms,
        );
        if let Ok(other) = other {
            if other.available {
                return Ok(other);
            }
        }
    }
    own
}

/// How messages call a command of the player.
pub fn name(command: &Command) -> &'static str {
    match command {
        Command::Transport("togglePlay") => "Play/Pause",
        Command::Transport("nextTrack") => "Next",
        Command::Transport(_) => "Previous",
        Command::Volume(_) | Command::ChangeVolume(_) => "Volume",
        Command::Seek(_) => "Seek",
        Command::Shuffle => "Shuffle",
        Command::Like => "Like",
        _ => "Spotify",
    }
}

impl SpotifyJob {
    pub fn send(&self, command: Command) -> Result<(), String> {
        let worker = match command {
            Command::Status { .. }
            | Command::Playlists(_)
            | Command::Queue(_)
            | Command::Artwork(_, _)
            | Command::AddPlaylists(_) => &self.questions,
            _ => &self.changes,
        };
        worker
            .send(command)
            .map_err(|_| "Spotify worker is unavailable".into())
    }
}

pub fn start(
    base: PathBuf,
    home: Option<PathBuf>,
    preferences: Option<PathBuf>,
) -> Result<SpotifyJob, String> {
    let (changes, rx) = mpsc::channel();
    let (questions, asked) = mpsc::channel();
    let (tx, updates) = mpsc::channel();
    let shared = Arc::new(service::SpotifyState::default());
    let state = shared.clone();
    std::thread::Builder::new()
        .name("spotify-gpui".into())
        .spawn(move || {
            let status_tx = tx.clone();
            let hooks = service::SpotifyHooks {
                publish_status: Box::new(move |status| {
                    let _ = status_tx.send(Update::Status(Ok(status.clone())));
                }),
                pinned_playlists: Box::new(move || {
                    preferences
                        .as_deref()
                        .and_then(|path| astrodeck_core::preferences::load_preferences(path).ok())
                        .map(|prefs| prefs.pinned_playlists)
                        .unwrap_or_default()
                }),
            };
            if let Err(error) = service::init_from_paths(&state, &base, home.as_deref(), hooks) {
                let _ = tx.send(Update::Status(Err(error)));
                return;
            }
            let _ = tx.send(Update::ClientConfig(service::get_client_config_for_ui(
                &state,
            )));
            let signing_in = Arc::new(AtomicBool::new(false));
            answer(state.clone(), asked, tx.clone());
            while let Ok(command) = rx.recv() {
                match command {
                    Command::Forget => {
                        service::invalidate_playback_cache(&state);
                        service::invalidate_queue_cache(&state);
                    }
                    Command::SaveClientId(client_id) => {
                        let result = service::set_client_id_from_settings(&state, &client_id);
                        if result.is_ok() {
                            let _ = tx.send(Update::ClientConfig(
                                service::get_client_config_for_ui(&state),
                            ));
                            let _ = tx.send(Update::Status(service::get_status(&state)));
                        }
                        let _ = tx.send(Update::Action(result));
                    }
                    Command::SetAuthMode(mode) => {
                        let result = service::set_auth_mode_from_settings(&state, mode);
                        if result.is_ok() {
                            let _ = tx.send(Update::ClientConfig(
                                service::get_client_config_for_ui(&state),
                            ));
                            let _ = tx.send(Update::Status(service::get_status(&state)));
                        }
                        let _ = tx.send(Update::Action(result));
                    }
                    Command::QueuePlay(index, id, offset) => {
                        let result = service::play_queue_item(&state, index, &id);
                        let _ = tx.send(Update::Action(result));
                        let _ = tx.send(Update::Queue(service::get_queue(&state, offset, 50)));
                    }
                    // The list on screen already shows the change; reload it only when it failed.
                    Command::QueueRemove(index, id, offset) => {
                        let result = service::remove_queue_item(&state, index, &id);
                        let failed = result.is_err();
                        let _ = tx.send(Update::Action(result));
                        if failed {
                            let _ = tx.send(Update::Queue(service::get_queue(&state, offset, 50)));
                        }
                    }
                    Command::QueueMove(from, to, id, offset) => {
                        let result = service::move_queue_item(&state, from, to, &id);
                        let failed = result.is_err();
                        let _ = tx.send(Update::Action(result));
                        if failed {
                            let _ = tx.send(Update::Queue(service::get_queue(&state, offset, 50)));
                        }
                    }
                    Command::SetPlaylistTrack(playlist, track, add) => {
                        let result = service::set_playlist_track(&state, &playlist, &track, add);
                        let _ = tx.send(Update::AddPlaylists(track, result));
                        let _ = tx.send(Update::Status(service::get_status(&state)));
                    }
                    Command::CreatePlaylistWith(name, track) => {
                        let result =
                            service::create_owned_playlist(&state, &name, track.as_deref());
                        let _ = tx.send(Update::AddPlaylists(track.unwrap_or_default(), result));
                        let _ = tx.send(Update::Playlists(service::list_playlists(&state, 0, 50)));
                    }
                    Command::SongLyrics(song, providers) => {
                        let (state, lyrics_tx) = (state.clone(), tx.clone());
                        let id = song.id.clone();
                        let spawned = std::thread::Builder::new()
                            .name("spotify-lyrics".into())
                            .spawn(move || {
                                let result = song_lyrics(&state, &song, &providers);
                                let _ = lyrics_tx.send(Update::SongLyrics(song.id, result));
                            });
                        if let Err(error) = spawned {
                            let _ = tx.send(Update::SongLyrics(id, Err(error.to_string())));
                        }
                    }
                    Command::SignIn => {
                        if signing_in.swap(true, Ordering::SeqCst) {
                            continue;
                        }
                        let result = (|| {
                            let listener = service::bind_auth_callback(&state)?;
                            let url = service::start_auth_flow(&state)?;
                            crate::plugins::execute(&astrodeck_core::ActionSpec::OpenUrl { url })?;
                            let auth_state = state.clone();
                            let auth_tx = tx.clone();
                            let auth_flag = signing_in.clone();
                            let _ = tx.send(Update::SigningIn(true));
                            std::thread::Builder::new()
                                .name("spotify-auth".into())
                                .spawn(move || {
                                    let result =
                                        service::complete_auth_with_listener(&auth_state, listener);
                                    auth_flag.store(false, Ordering::SeqCst);
                                    let _ = auth_tx.send(Update::SigningIn(false));
                                    match result {
                                        Ok(()) => {
                                            let _ = auth_tx.send(Update::Action(Ok(())));
                                            let _ = auth_tx.send(Update::Status(
                                                service::get_status(&auth_state),
                                            ));
                                            let _ = auth_tx.send(Update::Playlists(
                                                service::list_playlists(&auth_state, 0, 50),
                                            ));
                                        }
                                        Err(error) => {
                                            let _ = auth_tx.send(Update::Action(Err(error)));
                                        }
                                    }
                                })
                                .map_err(|error| error.to_string())?;
                            Ok(())
                        })();
                        match result {
                            Ok(()) => {}
                            Err(error) => {
                                signing_in.store(false, Ordering::SeqCst);
                                let _ = tx.send(Update::SigningIn(false));
                                let _ = tx.send(Update::Action(Err(error)));
                            }
                        }
                    }
                    action => {
                        let result = match action {
                            Command::Disconnect if signing_in.load(Ordering::SeqCst) => {
                                Err("Wait for sign-in to finish before disconnecting.".into())
                            }
                            Command::Disconnect => service::disconnect(&state),
                            Command::PlayPlaylist(id) => service::play_playlist(&state, &id),
                            Command::StopLocal => {
                                spotify_desktop::stop(&state);
                                continue;
                            }
                            command => {
                                let result = play(&state, &command, &tx);
                                let _ = tx.send(Update::Player(command, result));
                                continue;
                            }
                        };
                        if result.is_ok() {
                            let _ = tx.send(Update::Status(service::get_status_fresh(&state)));
                        }
                        let _ = tx.send(Update::Action(result));
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(SpotifyJob {
        changes,
        questions,
        updates,
        state: shared,
    })
}

/// Does what a button or slider of the player asks.
fn play(
    state: &Arc<service::SpotifyState>,
    command: &Command,
    updates: &mpsc::Sender<Update>,
) -> Result<(), String> {
    match command {
        Command::Transport(name) => {
            let direction = match *name {
                "nextTrack" => Some("next"),
                "prevTrack" => Some("prev"),
                _ => None,
            };
            let song = direction.and_then(|to| service::apply_optimistic_skip(state, to));
            if let Some(song) = song {
                let _ = updates.send(Update::Preview(song));
            }
            service::transport(state, name)
        }
        Command::Volume(value) => service::set_volume(state, *value, None).map(|_| ()),
        Command::ChangeVolume(by) => service::adjust_volume(state, *by).map(|_| ()),
        Command::Seek(position) => service::seek(state, *position),
        Command::Shuffle => service::toggle_shuffle(state).map(|_| ()),
        Command::Like => service::toggle_current_track_saved(state).map(|_| ()),
        _ => Err("Unknown Spotify player command".into()),
    }
}

/// Answers questions, in the order they were asked.
fn answer(
    state: Arc<service::SpotifyState>,
    questions: mpsc::Receiver<Command>,
    updates: mpsc::Sender<Update>,
) {
    std::thread::spawn(move || {
        let covers = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build();
        while let Ok(question) = questions.recv() {
            let update = match question {
                Command::Status { fresh: true } => {
                    Update::Status(service::get_status_fresh(&state))
                }
                Command::Status { .. } => Update::Status(service::get_status(&state)),
                Command::Playlists(from) => {
                    Update::Playlists(service::list_playlists(&state, from, 50))
                }
                Command::Queue(from) => Update::Queue(service::get_queue(&state, from, 50)),
                Command::AddPlaylists(track) => {
                    let result = service::list_add_playlists(&state, &track);
                    Update::AddPlaylists(track, result)
                }
                Command::Artwork(url, size) => {
                    let image = covers
                        .as_ref()
                        .ok()
                        .and_then(|client| fetch_artwork(client, &url, size));
                    Update::Artwork(url, image)
                }
                _ => continue,
            };
            if updates.send(update).is_err() {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next_status(job: &SpotifyJob) -> Result<service::SpotifyStatus, String> {
        loop {
            match job
                .updates
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
            {
                Update::Status(status) => return status,
                _ => continue,
            }
        }
    }

    fn next_queue(job: &SpotifyJob) -> Result<service::SpotifyQueueView, String> {
        loop {
            match job
                .updates
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
            {
                Update::Queue(queue) => return queue,
                _ => continue,
            }
        }
    }

    #[test]
    fn worker_loads_disconnected_status_without_network() {
        let temp = tempfile::tempdir().unwrap();
        let job = start(temp.path().to_path_buf(), None, None).unwrap();
        job.send(Command::Status { fresh: false }).unwrap();
        let status = next_status(&job).expect("status query should succeed");
        assert!(!status.is_authenticated, "expected disconnected status");
    }

    #[test]
    fn worker_reads_empty_local_queue_without_network() {
        let temp = tempfile::tempdir().unwrap();
        let job = start(temp.path().to_path_buf(), None, None).unwrap();
        job.send(Command::Queue(0)).unwrap();
        let queue = next_queue(&job).expect("queue query should succeed");
        assert!(queue.up_next.is_empty(), "expected empty queue");
    }
}
