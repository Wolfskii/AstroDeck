use astrodeck_audio::{Output, Pick, CHECK_EVERY};
use rand::Rng;
use rodio::{Decoder, Sink, Source};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::sync::{
    mpsc::{self, Sender},
    Arc, Mutex, OnceLock,
};
use std::thread;
use std::time::{Duration, Instant};
use ytmusic::YtMusic;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeSearchTrack {
    pub video_id: String,
    pub title: String,
    pub artist_name: String,
    pub album_name: Option<String>,
    pub cover_art_url: Option<String>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeLocalPlaylist {
    pub id: String,
    pub name: String,
    pub track_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeLocalLibrary {
    pub profile_name: String,
    pub saved_tracks: Vec<YouTubeSearchTrack>,
    pub playlists: Vec<YouTubeLocalPlaylist>,
    /// Metadata for playlist tracks that are not necessarily liked songs.
    #[serde(default)]
    pub playlist_tracks: Vec<YouTubeSearchTrack>,
}

impl Default for YouTubeLocalLibrary {
    fn default() -> Self {
        Self {
            profile_name: "YouTube Music Guest".to_string(),
            saved_tracks: Vec::new(),
            playlists: Vec::new(),
            playlist_tracks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeStatus {
    #[serde(skip_deserializing)]
    pub provider: &'static str,
    pub is_configured: bool,
    pub is_authenticated: bool,
    pub has_active_device: bool,
    pub current_track_name: Option<String>,
    pub current_artist_name: Option<String>,
    pub current_album_name: Option<String>,
    pub current_cover_art_url: Option<String>,
    pub current_item_id: Option<String>,
    pub progress_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub playback_state: String,
    pub is_playing: bool,
    pub current_volume_percent: u8,
    pub is_current_track_saved: bool,
    pub is_shuffle: bool,
    pub current_playlist_id: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug)]
struct YouTubePlayback {
    track: Option<YouTubeSearchTrack>,
    progress_ms: u64,
    progress_at: Option<Instant>,
    is_playing: bool,
    volume_percent: u8,
    shuffle: bool,
    current_playlist_id: Option<String>,
}

impl Default for YouTubePlayback {
    fn default() -> Self {
        Self {
            track: None,
            progress_ms: 0,
            progress_at: None,
            is_playing: false,
            volume_percent: 80,
            shuffle: false,
            current_playlist_id: None,
        }
    }
}

pub struct YouTubeMusicState {
    api: Arc<YtMusic>,
    playback: Mutex<YouTubePlayback>,
    audio_tx: Mutex<Option<Sender<AudioCommand>>>,
    on_status: Mutex<Option<StatusCallback>>,
    before_play: Mutex<Option<BeforePlayCallback>>,
    library_path: Mutex<Option<std::path::PathBuf>>,
}

impl Default for YouTubeMusicState {
    fn default() -> Self {
        Self {
            api: Arc::new(YtMusic::anonymous()),
            playback: Mutex::new(YouTubePlayback::default()),
            audio_tx: Mutex::new(None),
            on_status: Mutex::new(None),
            before_play: Mutex::new(None),
            library_path: Mutex::new(None),
        }
    }
}

enum AudioCommand {
    Play {
        bytes: Vec<u8>,
        volume: u8,
        result: Sender<Result<(), String>>,
    },
    Pause,
    Resume,
    Volume(u8),
    Seek {
        position: Duration,
        result: Sender<Result<(), String>>,
    },
}

fn ensure_audio_worker(state: &YouTubeMusicState) -> Result<Sender<AudioCommand>, String> {
    let mut guard = state.audio_tx.lock().map_err(|error| error.to_string())?;
    if let Some(sender) = guard.as_ref() {
        return Ok(sender.clone());
    }
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("youtube-audio".to_string())
        .spawn(move || audio_worker(receiver, astrodeck_audio::default_output))
        .map_err(|error| format!("Audio worker could not start: {error}"))?;
    *guard = Some(sender.clone());
    Ok(sender)
}

/// The song that is loaded, and enough to start it again on another output.
struct Loaded {
    bytes: Arc<[u8]>,
    sink: Sink,
    /// Where `sink` began in the song.
    from: Duration,
}

impl Loaded {
    fn new(bytes: Arc<[u8]>, from: Duration, volume: f32, output: &Output) -> Result<Self, String> {
        let mut source = Decoder::try_from(Cursor::new(bytes.clone()))
            .map_err(|error| format!("YouTube Music audio could not be decoded: {error}"))?;
        if !from.is_zero() {
            source
                .try_seek(from)
                .map_err(|error| format!("Could not seek YouTube Music audio: {error}"))?;
        }
        let sink = Sink::connect_new(output.mixer());
        sink.set_volume(volume);
        sink.append(source);
        Ok(Self { bytes, sink, from })
    }

    /// Goes on where it was, on another output.
    fn moved(&self, output: &Output) -> Result<Self, String> {
        let next = Self::new(
            self.bytes.clone(),
            self.from + self.sink.get_pos(),
            self.sink.volume(),
            output,
        )?;
        if self.sink.is_paused() {
            next.sink.pause();
        }
        Ok(next)
    }
}

fn audio_worker(receiver: mpsc::Receiver<AudioCommand>, pick: Pick) {
    let mut output: Option<Output> = None;
    let mut song: Option<Loaded> = None;
    loop {
        let command = match receiver.recv_timeout(CHECK_EVERY) {
            Ok(command) => Some(command),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        // Another output became the default, or this one went away.
        if output.as_mut().is_some_and(Output::moved) {
            if let Ok(next) = Output::open(pick) {
                song = song
                    .filter(|song| !song.sink.empty())
                    .and_then(|song| song.moved(&next).ok());
                output = Some(next);
            }
        }
        match command {
            None => {}
            Some(AudioCommand::Play { bytes, volume, result }) => {
                let opened = match output.take() {
                    Some(output) => Ok(output),
                    None => Output::open(pick),
                };
                let loaded = opened.and_then(|opened| {
                    let output = output.insert(opened);
                    Loaded::new(bytes.into(), Duration::ZERO, f32::from(volume) / 100.0, output)
                });
                let _ = result.send(loaded.map(|loaded| song = Some(loaded)));
            }
            Some(AudioCommand::Pause) => {
                if let Some(song) = &song {
                    song.sink.pause();
                }
            }
            Some(AudioCommand::Resume) => {
                if let Some(song) = &song {
                    song.sink.play();
                }
            }
            Some(AudioCommand::Volume(volume)) => {
                if let Some(song) = &song {
                    song.sink.set_volume(f32::from(volume) / 100.0);
                }
            }
            Some(AudioCommand::Seek { position, result }) => {
                let outcome = song
                    .as_mut()
                    .ok_or_else(|| "YouTube Music has no active audio.".to_string())
                    .and_then(|song| {
                        song.sink
                            .try_seek(position)
                            .map_err(|error| format!("Could not seek YouTube Music audio: {error}"))?;
                        song.from = Duration::ZERO;
                        Ok(())
                    });
                let _ = result.send(outcome);
            }
        }
    }
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("youtube-music")
            .worker_threads(4)
            .build()
            .expect("YouTube Music runtime")
    })
}

pub type StatusCallback = Arc<dyn Fn(YouTubeStatus) + Send + Sync>;
pub type BeforePlayCallback = Arc<dyn Fn() + Send + Sync>;

pub fn init(
    state: &YouTubeMusicState,
    base: Option<&std::path::Path>,
    on_status: Option<StatusCallback>,
    before_play: Option<BeforePlayCallback>,
) {
    if let Ok(mut callback) = state.on_status.lock() {
        *callback = on_status;
    }
    if let Ok(mut callback) = state.before_play.lock() {
        *callback = before_play;
    }
    if let Some(base) = base {
        let _ = std::fs::create_dir_all(base);
        if let Ok(mut path) = state.library_path.lock() {
            *path = Some(base.join("youtube_music_guest_library.json"));
        }
    }
}

fn library_path(state: &YouTubeMusicState) -> Result<std::path::PathBuf, String> {
    state
        .library_path
        .lock()
        .map_err(|error| error.to_string())?
        .clone()
        .ok_or_else(|| "YouTube Music local library is not initialized.".to_string())
}

pub fn get_library(state: &YouTubeMusicState) -> Result<YouTubeLocalLibrary, String> {
    let path = library_path(state)?;
    let Ok(contents) = std::fs::read_to_string(path) else {
        return Ok(YouTubeLocalLibrary::default());
    };
    serde_json::from_str(&contents)
        .map_err(|error| format!("Local YouTube library is invalid: {error}"))
}

fn save_library(state: &YouTubeMusicState, library: &YouTubeLocalLibrary) -> Result<(), String> {
    let path = library_path(state)?;
    let contents = serde_json::to_string_pretty(library).map_err(|error| error.to_string())?;
    std::fs::write(path, contents).map_err(|error| error.to_string())
}

pub fn save_track(
    state: &YouTubeMusicState,
    track: YouTubeSearchTrack,
) -> Result<YouTubeLocalLibrary, String> {
    let mut library = get_library(state)?;
    library
        .saved_tracks
        .retain(|saved| saved.video_id != track.video_id);
    library.saved_tracks.insert(0, track);
    let saved_track_id = library
        .saved_tracks
        .first()
        .map(|track| track.video_id.clone());
    if let Some(liked) = library
        .playlists
        .iter_mut()
        .find(|playlist| playlist.id == "liked")
    {
        if let Some(track_id) = saved_track_id {
            if !liked.track_ids.iter().any(|id| id == &track_id) {
                liked.track_ids.insert(0, track_id);
            }
        }
    } else {
        library.playlists.insert(
            0,
            YouTubeLocalPlaylist {
                id: "liked".to_string(),
                name: "Liked songs".to_string(),
                track_ids: library
                    .saved_tracks
                    .iter()
                    .map(|track| track.video_id.clone())
                    .collect(),
            },
        );
    }
    save_library(state, &library)?;
    publish_status(state);
    Ok(library)
}

pub fn create_playlist(
    state: &YouTubeMusicState,
    name: String,
) -> Result<YouTubeLocalLibrary, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Playlist name is required.".to_string());
    }
    let mut library = get_library(state)?;
    let id = format!(
        "local-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis()
    );
    library.playlists.push(YouTubeLocalPlaylist {
        id,
        name: name.to_string(),
        track_ids: Vec::new(),
    });
    save_library(state, &library)?;
    Ok(library)
}

pub fn rename_playlist(
    state: &YouTubeMusicState,
    playlist_id: String,
    name: String,
) -> Result<YouTubeLocalLibrary, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 100 {
        return Err("Playlist name must be 1 to 100 characters.".into());
    }
    if playlist_id == "liked" {
        return Err("Liked songs cannot be renamed.".into());
    }
    let mut library = get_library(state)?;
    let playlist = library
        .playlists
        .iter_mut()
        .find(|item| item.id == playlist_id)
        .ok_or_else(|| "Local YouTube playlist was not found.".to_string())?;
    playlist.name = name.to_string();
    save_library(state, &library)?;
    Ok(library)
}

pub fn delete_playlist(
    state: &YouTubeMusicState,
    playlist_id: String,
) -> Result<YouTubeLocalLibrary, String> {
    if playlist_id == "liked" {
        return Err("Liked songs cannot be deleted.".into());
    }
    let mut library = get_library(state)?;
    let count = library.playlists.len();
    library.playlists.retain(|item| item.id != playlist_id);
    if library.playlists.len() == count {
        return Err("Local YouTube playlist was not found.".into());
    }
    save_library(state, &library)?;
    Ok(library)
}

pub fn add_track_to_playlist(
    state: &YouTubeMusicState,
    playlist_id: String,
    track_id: String,
) -> Result<YouTubeLocalLibrary, String> {
    let mut library = get_library(state)?;
    let playlist = library
        .playlists
        .iter_mut()
        .find(|playlist| playlist.id == playlist_id)
        .ok_or_else(|| "Local YouTube playlist was not found.".to_string())?;
    if !playlist.track_ids.iter().any(|id| id == &track_id) {
        playlist.track_ids.push(track_id.clone());
    }
    if playlist_id == "liked" {
        if let Some(current) = library
            .playlist_tracks
            .iter()
            .find(|track| track.video_id == track_id)
            .cloned()
            .or_else(|| {
                state
                    .playback
                    .lock()
                    .ok()
                    .and_then(|playback| playback.track.clone())
                    .filter(|track| track.video_id == track_id)
            })
        {
            if !library
                .saved_tracks
                .iter()
                .any(|saved| saved.video_id == track_id)
            {
                library.saved_tracks.insert(0, current);
            }
        }
    }
    save_library(state, &library)?;
    if playlist_id == "liked" {
        publish_status(state);
    }
    Ok(library)
}

/// Add a search result and its metadata together so playlist entries remain playable.
pub fn add_track_with_metadata(
    state: &YouTubeMusicState,
    playlist_id: String,
    track: YouTubeSearchTrack,
) -> Result<YouTubeLocalLibrary, String> {
    let mut library = get_library(state)?;
    let playlist = library
        .playlists
        .iter_mut()
        .find(|p| p.id == playlist_id)
        .ok_or_else(|| "Local YouTube playlist was not found.".to_string())?;
    if !playlist.track_ids.iter().any(|id| id == &track.video_id) {
        playlist.track_ids.push(track.video_id.clone());
    }
    if playlist_id == "liked" {
        library
            .saved_tracks
            .retain(|saved| saved.video_id != track.video_id);
        library.saved_tracks.insert(0, track);
    } else {
        library
            .playlist_tracks
            .retain(|saved| saved.video_id != track.video_id);
        library.playlist_tracks.insert(0, track);
    }
    save_library(state, &library)?;
    if playlist_id == "liked" {
        publish_status(state);
    }
    Ok(library)
}

pub fn remove_track_from_playlist(
    state: &YouTubeMusicState,
    playlist_id: String,
    track_id: String,
) -> Result<YouTubeLocalLibrary, String> {
    let mut library = get_library(state)?;
    let playlist = library
        .playlists
        .iter_mut()
        .find(|playlist| playlist.id == playlist_id)
        .ok_or_else(|| "Local YouTube playlist was not found.".to_string())?;
    playlist.track_ids.retain(|id| id != &track_id);
    if playlist_id == "liked" {
        if let Some(track) = library
            .saved_tracks
            .iter()
            .find(|track| track.video_id == track_id)
            .cloned()
        {
            library
                .playlist_tracks
                .retain(|item| item.video_id != track_id);
            library.playlist_tracks.insert(0, track);
        }
        library
            .saved_tracks
            .retain(|saved| saved.video_id != track_id);
    }
    save_library(state, &library)?;
    if playlist_id == "liked" {
        publish_status(state);
    }
    Ok(library)
}

pub fn add_current_track_to_playlist(
    state: &YouTubeMusicState,
    playlist_id: String,
) -> Result<YouTubeLocalLibrary, String> {
    let track = state
        .playback
        .lock()
        .map_err(|error| error.to_string())?
        .track
        .clone()
        .ok_or_else(|| "YouTube Music has no selected track.".to_string())?;
    add_track_with_metadata(state, playlist_id, track)
}

pub fn search(state: &YouTubeMusicState, query: &str) -> Result<Vec<YouTubeSearchTrack>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let tracks = runtime()
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(20), state.api.search_songs(query)).await
        })
        .map_err(|_| "YouTube Music search timed out.".to_string())?
        .map_err(|error| format!("YouTube Music search failed: {error}"))?;
    Ok(tracks
        .into_iter()
        .filter(|track| track.available && !track.is_video())
        .filter_map(|track| {
            let video_id = track.video_id?;
            let artist_name = track
                .artists
                .iter()
                .map(|artist| artist.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let cover_art_url = track
                .thumbnails
                .iter()
                .max_by_key(|thumbnail| thumbnail.width)
                .map(|thumbnail| thumbnail.url.clone());
            Some(YouTubeSearchTrack {
                video_id,
                title: track.title,
                artist_name,
                album_name: track.album.map(|album| album.name),
                cover_art_url,
                duration_ms: track.duration.map(|duration| duration.as_millis() as u64),
            })
        })
        .collect())
}

pub fn discover(
    state: &YouTubeMusicState,
    category: &str,
) -> Result<Vec<YouTubeSearchTrack>, String> {
    let query = match category {
        "popular" => "popular music hits",
        "playlists" => "popular music playlist",
        "chill" => "chill music playlist",
        _ => "trending music",
    };
    search(state, query)
}

pub fn status(state: &YouTubeMusicState) -> YouTubeStatus {
    let playback = state
        .playback
        .lock()
        .map(|playback| playback.clone())
        .unwrap_or_default();
    let progress_ms = if playback.is_playing {
        Some(
            playback.progress_ms
                + playback
                    .progress_at
                    .map(|started| started.elapsed().as_millis() as u64)
                    .unwrap_or(0),
        )
    } else {
        Some(playback.progress_ms)
    };
    let track = playback.track;
    let is_current_track_saved = track
        .as_ref()
        .and_then(|track| {
            get_library(state).ok().map(|library| {
                library
                    .saved_tracks
                    .iter()
                    .any(|saved| saved.video_id == track.video_id)
            })
        })
        .unwrap_or(false);
    YouTubeStatus {
        provider: "youtubeMusic",
        is_configured: true,
        is_authenticated: false,
        has_active_device: track.is_some(),
        current_track_name: track.as_ref().map(|track| track.title.clone()),
        current_artist_name: track.as_ref().map(|track| track.artist_name.clone()),
        current_album_name: track.as_ref().and_then(|track| track.album_name.clone()),
        current_cover_art_url: track.as_ref().and_then(|track| track.cover_art_url.clone()),
        current_item_id: track.as_ref().map(|track| track.video_id.clone()),
        progress_ms,
        duration_ms: track.as_ref().and_then(|track| track.duration_ms),
        playback_state: if playback.is_playing {
            "playing".to_string()
        } else if track.is_some() {
            "paused".to_string()
        } else {
            "stopped".to_string()
        },
        is_playing: playback.is_playing,
        current_volume_percent: playback.volume_percent,
        is_current_track_saved,
        is_shuffle: playback.shuffle,
        current_playlist_id: playback.current_playlist_id.clone(),
        message:
            "YouTube Music guest playback is ready. Sign-in and account libraries are not enabled."
                .to_string(),
    }
}

pub fn publish_status(state: &YouTubeMusicState) {
    let callback = state
        .on_status
        .lock()
        .ok()
        .and_then(|callback| callback.clone());
    if let Some(callback) = callback {
        callback(status(state));
    }
}

pub fn play(
    state: &YouTubeMusicState,
    track: YouTubeSearchTrack,
    playlist_id: Option<String>,
) -> Result<(), String> {
    let before_play = state
        .before_play
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    if let Some(callback) = before_play {
        callback();
    }
    let (_format, bytes) = runtime()
        .block_on(state.api.load_audio(&track.video_id))
        .map_err(|error| format!("YouTube Music could not play this track: {error}"))?;
    let volume = state
        .playback
        .lock()
        .map(|playback| playback.volume_percent)
        .unwrap_or(80);
    let sender = ensure_audio_worker(state)?;
    let (result_tx, result_rx) = mpsc::channel();
    sender
        .send(AudioCommand::Play {
            bytes,
            volume,
            result: result_tx,
        })
        .map_err(|error| format!("Audio worker is unavailable: {error}"))?;
    result_rx
        .recv_timeout(Duration::from_secs(20))
        .map_err(|error| format!("Audio worker timed out: {error}"))??;
    {
        let mut playback = state.playback.lock().map_err(|error| error.to_string())?;
        playback.track = Some(track);
        playback.progress_ms = 0;
        playback.progress_at = Some(Instant::now());
        playback.is_playing = true;
        playback.current_playlist_id = playlist_id;
    }
    publish_status(state);
    Ok(())
}

pub fn toggle_play(state: &YouTubeMusicState) -> Result<(), String> {
    let mut playback = state.playback.lock().map_err(|error| error.to_string())?;
    if playback.is_playing {
        playback.progress_ms += playback
            .progress_at
            .map(|started| started.elapsed().as_millis() as u64)
            .unwrap_or(0);
        playback.progress_at = None;
        playback.is_playing = false;
        ensure_audio_worker(state)?
            .send(AudioCommand::Pause)
            .map_err(|error| error.to_string())?;
    } else {
        playback.progress_at = Some(Instant::now());
        playback.is_playing = true;
        ensure_audio_worker(state)?
            .send(AudioCommand::Resume)
            .map_err(|error| error.to_string())?;
    }
    drop(playback);
    publish_status(state);
    Ok(())
}

pub fn pause(state: &YouTubeMusicState) {
    if let Ok(sender) = ensure_audio_worker(state) {
        let _ = sender.send(AudioCommand::Pause);
    }
    if let Ok(mut playback) = state.playback.lock() {
        if playback.is_playing {
            playback.progress_ms += playback
                .progress_at
                .map(|started| started.elapsed().as_millis() as u64)
                .unwrap_or(0);
            playback.progress_at = None;
            playback.is_playing = false;
        }
    }
    publish_status(state);
}

pub fn set_volume(state: &YouTubeMusicState, volume_percent: u8) -> Result<u8, String> {
    let volume_percent = volume_percent.min(100);
    ensure_audio_worker(state)?
        .send(AudioCommand::Volume(volume_percent))
        .map_err(|error| error.to_string())?;
    if let Ok(mut playback) = state.playback.lock() {
        playback.volume_percent = volume_percent;
    }
    publish_status(state);
    Ok(volume_percent)
}

pub fn set_saved(state: &YouTubeMusicState, saved: bool) -> Result<bool, String> {
    let track = state
        .playback
        .lock()
        .map_err(|error| error.to_string())?
        .track
        .clone()
        .ok_or_else(|| "YouTube Music has no selected track.".to_string())?;
    if saved {
        save_track(state, track)?;
        return Ok(true);
    }
    let mut library = get_library(state)?;
    library
        .playlist_tracks
        .retain(|item| item.video_id != track.video_id);
    library.playlist_tracks.insert(0, track.clone());
    library
        .saved_tracks
        .retain(|item| item.video_id != track.video_id);
    if let Some(liked) = library
        .playlists
        .iter_mut()
        .find(|playlist| playlist.id == "liked")
    {
        liked.track_ids.retain(|id| id != &track.video_id);
    }
    save_library(state, &library)?;
    publish_status(state);
    Ok(false)
}

pub fn toggle_shuffle(state: &YouTubeMusicState) -> Result<bool, String> {
    let mut playback = state.playback.lock().map_err(|error| error.to_string())?;
    playback.shuffle = !playback.shuffle;
    let value = playback.shuffle;
    drop(playback);
    publish_status(state);
    Ok(value)
}

pub fn navigate(state: &YouTubeMusicState, direction: i32) -> Result<(), String> {
    let (current_id, playlist_id, shuffle) = {
        let playback = state.playback.lock().map_err(|error| error.to_string())?;
        let current_id = playback
            .track
            .as_ref()
            .map(|track| track.video_id.clone())
            .ok_or_else(|| "YouTube Music has no selected track.".to_string())?;
        (
            current_id,
            playback.current_playlist_id.clone(),
            playback.shuffle,
        )
    };
    let library = get_library(state)?;
    let queue = playback_queue(&library, playlist_id.as_deref(), &current_id);
    let index = queue
        .iter()
        .position(|track| track.video_id == current_id)
        .ok_or_else(|| "Save more songs to use previous and next.".to_string())?;
    if queue.is_empty() {
        return Err("Save more songs to use previous and next.".to_string());
    }
    let next = if shuffle && queue.len() > 1 {
        let mut rng = rand::thread_rng();
        let mut selected = rng.gen_range(0..queue.len());
        while selected == index {
            selected = rng.gen_range(0..queue.len());
        }
        selected
    } else if direction > 0 {
        (index + 1) % queue.len()
    } else if index == 0 {
        queue.len() - 1
    } else {
        index - 1
    };
    play(state, queue[next].clone(), playlist_id)
}

fn playback_queue<'a>(
    library: &'a YouTubeLocalLibrary,
    playlist_id: Option<&str>,
    current_id: &str,
) -> Vec<&'a YouTubeSearchTrack> {
    if let Some(playlist) =
        playlist_id.and_then(|id| library.playlists.iter().find(|playlist| playlist.id == id))
    {
        let tracks: Vec<_> = playlist
            .track_ids
            .iter()
            .filter_map(|id| {
                library
                    .saved_tracks
                    .iter()
                    .chain(library.playlist_tracks.iter())
                    .find(|track| &track.video_id == id)
            })
            .collect();
        if tracks.iter().any(|track| track.video_id == current_id) {
            return tracks;
        }
    }
    library.saved_tracks.iter().collect()
}

pub fn seek(state: &YouTubeMusicState, position_ms: u64) -> Result<(), String> {
    let (result_tx, result_rx) = mpsc::channel();
    ensure_audio_worker(state)?
        .send(AudioCommand::Seek {
            position: Duration::from_millis(position_ms),
            result: result_tx,
        })
        .map_err(|error| error.to_string())?;
    result_rx
        .recv_timeout(Duration::from_secs(20))
        .map_err(|error| format!("Audio worker timed out: {error}"))??;
    if let Ok(mut playback) = state.playback.lock() {
        playback.progress_ms = position_ms;
        playback.progress_at = playback.is_playing.then(Instant::now);
    }
    publish_status(state);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_seek_preserves_reported_position() {
        let state = YouTubeMusicState::default();
        state.playback.lock().unwrap().progress_ms = 2_000;
        let (tx, rx) = mpsc::channel();
        *state.audio_tx.lock().unwrap() = Some(tx);
        let worker = std::thread::spawn(move || {
            if let AudioCommand::Seek { result, .. } = rx.recv().unwrap() {
                result.send(Err("cannot seek".into())).unwrap();
            } else {
                panic!("expected seek");
            }
        });
        assert_eq!(seek(&state, 9_000).unwrap_err(), "cannot seek");
        assert_eq!(state.playback.lock().unwrap().progress_ms, 2_000);
        worker.join().unwrap();
    }

    #[test]
    fn guest_library_preserves_saved_tracks_and_playlists() {
        let dir = tempfile::tempdir().unwrap();
        let state = YouTubeMusicState::default();
        init(&state, Some(dir.path()), None, None);
        let track = YouTubeSearchTrack {
            video_id: "example".into(),
            title: "Song".into(),
            artist_name: "Artist".into(),
            album_name: None,
            cover_art_url: None,
            duration_ms: Some(90_000),
        };
        save_track(&state, track.clone()).unwrap();
        save_track(&state, track).unwrap();
        let library = create_playlist(&state, "Mix".into()).unwrap();
        assert_eq!(library.saved_tracks.len(), 1);
        let playlist = library
            .playlists
            .iter()
            .find(|p| p.name == "Mix")
            .unwrap()
            .id
            .clone();
        add_track_to_playlist(&state, playlist.clone(), "example".into()).unwrap();
        add_track_to_playlist(&state, playlist.clone(), "example".into()).unwrap();
        let reloaded = get_library(&state).unwrap();
        assert_eq!(
            reloaded
                .playlists
                .iter()
                .find(|p| p.id == playlist)
                .unwrap()
                .track_ids,
            ["example"]
        );
        assert!(dir.path().join("youtube_music_guest_library.json").exists());
    }

    #[test]
    fn status_callback_receives_current_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let state = YouTubeMusicState::default();
        let updates = Arc::new(Mutex::new(Vec::new()));
        let sink = updates.clone();
        init(
            &state,
            Some(dir.path()),
            Some(Arc::new(move |status| sink.lock().unwrap().push(status))),
            None,
        );
        publish_status(&state);
        let updates = updates.lock().unwrap();
        assert_eq!(updates.len(), 1);
        assert!(!updates[0].is_playing);
    }

    #[test]
    fn playlist_addition_keeps_metadata_and_navigation_order() {
        let dir = tempfile::tempdir().unwrap();
        let state = YouTubeMusicState::default();
        init(&state, Some(dir.path()), None, None);
        let track = |id: &str| YouTubeSearchTrack {
            video_id: id.into(),
            title: id.into(),
            artist_name: "Artist".into(),
            album_name: None,
            cover_art_url: None,
            duration_ms: None,
        };
        let library = create_playlist(&state, "Mix".into()).unwrap();
        let id = library.playlists[0].id.clone();
        add_track_with_metadata(&state, id.clone(), track("first")).unwrap();
        let library = add_track_with_metadata(&state, id.clone(), track("second")).unwrap();
        let queue = playback_queue(&library, Some(&id), "first");
        assert_eq!(
            queue
                .iter()
                .map(|t| t.video_id.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert!(library.saved_tracks.is_empty());
        assert_eq!(library.playlist_tracks.len(), 2);
        assert!(add_track_with_metadata(&state, "missing".into(), track("third")).is_err());
        assert_eq!(get_library(&state).unwrap().playlist_tracks.len(), 2);
    }

    #[test]
    fn unliking_keeps_playlist_tracks_playable() {
        let dir = tempfile::tempdir().unwrap();
        let state = YouTubeMusicState::default();
        init(&state, Some(dir.path()), None, None);
        let track = YouTubeSearchTrack {
            video_id: "song".into(),
            title: "Song".into(),
            artist_name: "Artist".into(),
            album_name: None,
            cover_art_url: None,
            duration_ms: None,
        };
        save_track(&state, track.clone()).unwrap();
        let library = create_playlist(&state, "Mix".into()).unwrap();
        let id = library
            .playlists
            .iter()
            .find(|playlist| playlist.name == "Mix")
            .unwrap()
            .id
            .clone();
        add_track_to_playlist(&state, id.clone(), track.video_id.clone()).unwrap();
        let library =
            remove_track_from_playlist(&state, "liked".into(), track.video_id.clone()).unwrap();
        assert!(library.saved_tracks.is_empty());
        assert_eq!(
            playback_queue(&library, Some(&id), "song")[0].video_id,
            "song"
        );
        let library = add_track_to_playlist(&state, "liked".into(), "song".into()).unwrap();
        assert_eq!(library.saved_tracks[0].video_id, "song");
        state.playback.lock().unwrap().track = Some(track);
        set_saved(&state, false).unwrap();
        assert!(!status(&state).is_current_track_saved);
        let library = get_library(&state).unwrap();
        assert!(library.saved_tracks.is_empty());
        assert_eq!(
            playback_queue(&library, Some(&id), "song")[0].video_id,
            "song"
        );
    }

    #[test]
    fn legacy_library_without_playlist_metadata_loads() {
        let library: YouTubeLocalLibrary =
            serde_json::from_str(r#"{"profileName":"Guest","savedTracks":[],"playlists":[]}"#)
                .unwrap();
        assert!(library.playlist_tracks.is_empty());
    }

    #[test]
    #[ignore = "needs the internet and two audio outputs"]
    fn a_song_goes_on_where_it_was_on_another_output() {
        use rodio::cpal::{self, traits::HostTrait};
        let first = || cpal::default_host().output_devices().ok()?.next();
        let second = || cpal::default_host().output_devices().ok()?.nth(1);
        let state = YouTubeMusicState::default();
        let song = search(&state, "Never Gonna Give You Up").unwrap().remove(0);
        let (_, bytes) = runtime().block_on(state.api.load_audio(&song.video_id)).unwrap();
        let output = Output::open(first).unwrap();
        let song = Loaded::new(bytes.into(), Duration::from_secs(30), 0.0, &output).unwrap();
        thread::sleep(Duration::from_secs(1));
        let other = Output::open(second).unwrap();
        let moved = song.moved(&other).unwrap();
        drop((song, output));
        assert!((30.5..32.0).contains(&moved.from.as_secs_f64()), "{:?}", moved.from);
        thread::sleep(Duration::from_secs(1));
        assert!((0.5..1.5).contains(&moved.sink.get_pos().as_secs_f64()), "{:?}", moved.sink.get_pos());
        assert!(!moved.sink.empty() && !moved.sink.is_paused());
    }
}
