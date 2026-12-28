use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::{distributions::Alphanumeric, Rng};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;


const SPOTIFY_AUTHORIZE_URL: &str = "https://accounts.spotify.com/authorize";
const SPOTIFY_TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const SPOTIFY_CURRENT_PLAYBACK_URL: &str = "https://api.spotify.com/v1/me/player";
const SPOTIFY_SET_VOLUME_URL: &str = "https://api.spotify.com/v1/me/player/volume";
const SPOTIFY_SEEK_URL: &str = "https://api.spotify.com/v1/me/player/seek";
const SPOTIFY_SHUFFLE_URL: &str = "https://api.spotify.com/v1/me/player/shuffle";
const SPOTIFY_LIBRARY_URL: &str = "https://api.spotify.com/v1/me/library";
const SPOTIFY_LIBRARY_CONTAINS_URL: &str = "https://api.spotify.com/v1/me/library/contains";
const SPOTIFY_QUEUE_URL: &str = "https://api.spotify.com/v1/me/player/queue";
const SPOTIFY_PLAYLISTS_URL: &str = "https://api.spotify.com/v1/me/playlists";
const SPOTIFY_ME_URL: &str = "https://api.spotify.com/v1/me";
const SPOTIFY_PLAY_URL: &str = "https://api.spotify.com/v1/me/player/play";
const SPOTIFY_PAUSE_URL: &str = "https://api.spotify.com/v1/me/player/pause";
const SPOTIFY_NEXT_URL: &str = "https://api.spotify.com/v1/me/player/next";
const SPOTIFY_PREVIOUS_URL: &str = "https://api.spotify.com/v1/me/player/previous";
/// How long playback on another device is trusted before asking Spotify again.
const REMOTE_PLAYBACK_TTL: Duration = Duration::from_secs(6);
/// After finding no other active device, wait this long before asking again.
const REMOTE_EMPTY_TTL: Duration = Duration::from_secs(10);
const SPOTIFY_RECENTLY_PLAYED_URL: &str =
    "https://api.spotify.com/v1/me/player/recently-played?limit=1";
const SPOTIFY_COLOR_LYRICS_URL: &str = "https://spclient.wg.spotify.com/color-lyrics/v2/track";
const SPOTIFY_LAST_PLAYBACK_FILE: &str = "spotify_last_playback.json";
const SPOTIFY_VOLUME_FILE: &str = "spotify_volume.json";
const SPOTIFY_DESKTOP_QUEUE_FILE: &str = "spotify_desktop_queue.json";
pub(crate) const DEFAULT_SPOTIFY_VOLUME_PERCENT: u8 = 80;
#[derive(Serialize)]
struct LibraryUrisBody {
    uris: Vec<String>,
}
const CUSTOM_SPOTIFY_SCOPES: &str =
    "user-library-modify user-library-read user-read-playback-state user-modify-playback-state user-read-recently-played playlist-read-private playlist-read-collaborative playlist-modify-public playlist-modify-private";
/// Librespot's access-point login only accepts tokens that include `streaming`.
/// Library scopes let official login like/unlike via the Web API after reconnect;
/// collection-v2 still works without them.
const OFFICIAL_SPOTIFY_SCOPES: &str =
    "streaming user-library-read user-library-modify user-read-recently-played playlist-read-private playlist-read-collaborative";

/// Spotify's official desktop / librespot "keymaster" client id. Already approved,
/// with localhost `/login` redirects registered, so users do not create a developer app.
pub(crate) const OFFICIAL_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
const OFFICIAL_REDIRECT_URI: &str = "http://127.0.0.1:8989/login";
const CUSTOM_REDIRECT_URI: &str = "http://127.0.0.1:43821/callback";

#[derive(Default)]
struct SavedTrackCache {
    track_id: Option<String>,
    saved: Option<bool>,
    checked_at: Option<SystemTime>,
    /// Track id we already attempted a library-contains lookup for (avoids 429 spam).
    saved_lookup_track_id: Option<String>,
}

#[derive(Debug, Copy, Clone)]
enum RateLimitScope {
    PlaybackRead,
    Library,
    Playlists,
}

#[derive(Default)]
struct ApiRateLimitState {
    playback_read_until: Option<SystemTime>,
    library_until: Option<SystemTime>,
    playlists_until: Option<SystemTime>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyQueueView {
    pub context_uri: Option<String>,
    pub context_name: Option<String>,
    pub current: Option<TrackPreview>,
    pub up_next: Vec<TrackPreview>,
    /// Every up-next track, including those past this page.
    pub total: u32,
    pub offset: u32,
    /// AstroDeck can reorder and remove tracks (only in its own player).
    pub editable: bool,
    pub message: Option<String>,
}

/// The newest entry in Spotify's listening history, from any Spotify app.
pub(crate) struct RecentPlay {
    pub track_id: String,
    pub context_uri: Option<String>,
    pub played_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct TrackPreview {
    #[serde(rename = "itemId")]
    pub item_id: String,
    #[serde(rename = "itemType")]
    pub item_type: String,
    #[serde(rename = "trackName")]
    pub track_name: String,
    #[serde(rename = "artistName")]
    pub artist_name: Option<String>,
    #[serde(rename = "albumName")]
    pub album_name: Option<String>,
    #[serde(rename = "coverArtUrl")]
    pub cover_art_url: Option<String>,
    #[serde(rename = "durationMs")]
    pub duration_ms: Option<u64>,
}

#[derive(Default)]
struct PlaybackCache {
    summary: Option<PlaybackSummary>,
    fetched_at: Option<SystemTime>,
    /// Last time Spotify reported no other active device (desktop-login mode).
    empty_at: Option<SystemTime>,
    optimistic_item_id: Option<String>,
    optimistic_until: Option<SystemTime>,
}

#[derive(Default)]
struct QueueCache {
    up_next: Vec<TrackPreview>,
    fetched_at: Option<SystemTime>,
}

#[derive(Default)]
struct PlaylistCache {
    offset: u32,
    limit: u32,
    page: Option<SpotifyPlaylistPage>,
    fetched_at: Option<SystemTime>,
}

#[derive(Default)]
struct PlaybackHistory {
    recent: Vec<TrackPreview>,
}

/// Track ids per playlist, so "which of my playlists contain this song" needs no network.
#[derive(Default)]
struct PlaylistTrackSets {
    by_playlist: HashMap<String, (SystemTime, Arc<HashSet<String>>)>,
    warmed_at: Option<SystemTime>,
}

#[derive(Default)]
struct LikedSongsCache {
    ids: Option<(SystemTime, Arc<Vec<String>>)>,
    total: Option<(SystemTime, u32)>,
}

#[derive(Default)]
struct RecentPlaylists {
    ids: Vec<String>,
    fetched_at: Option<SystemTime>,
}

#[derive(Default)]
struct RecentPlaybackCache {
    display: Option<IdlePlaybackDisplay>,
    fetched_at: Option<SystemTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IdlePlaybackDisplay {
    track_name: String,
    artist_name: Option<String>,
    album_line: Option<String>,
    cover_art_url: Option<String>,
    item_id: Option<String>,
    item_type: Option<String>,
    duration_ms: Option<u64>,
    progress_ms: Option<u64>,
    /// When this was played (history) or saved (AstroDeck), in unix ms.
    #[serde(default)]
    at_ms: Option<u64>,
}

const SPOTIFY_HTTP_TIMEOUT: Duration = Duration::from_secs(12);
const SAVED_TRACK_CACHE_TTL: Duration = Duration::from_secs(120);
/// Reuse /me/player responses for routine status polls (UI extrapolates progress locally).
const PLAYBACK_CACHE_TTL: Duration = Duration::from_secs(30);
const QUEUE_CACHE_TTL: Duration = Duration::from_secs(45);
const PLAYLIST_CACHE_TTL: Duration = Duration::from_secs(300);
const RECENT_PLAYLISTS_TTL: Duration = Duration::from_secs(90);
/// Liked Songs is a library collection, not a playlist, so it gets its own id and URI here.
pub const LIKED_SONGS_ID: &str = "likedsongs";
pub const LIKED_SONGS_URI: &str = "spotify:collection:tracks";
const LIKED_SONGS_IMAGE: &str = "https://misc.scdn.co/liked-songs/liked-songs-640.png";
const LIKED_SONGS_TTL: Duration = Duration::from_secs(600);
const LIKED_SONGS_MAX: u32 = 10_000;
/// How long a playlist's track list is trusted before it is fetched again.
const PLAYLIST_TRACKS_TTL: Duration = Duration::from_secs(600);
/// Minimum time between background refreshes of the whole library.
const LIBRARY_WARM_INTERVAL: Duration = Duration::from_secs(300);
const LIBRARY_WARM_WORKERS: usize = 6;
const SPOTIFY_RECENT_PLAYLISTS_URL: &str = "https://api.spotify.com/v1/me/player/recently-played?limit=50";
const RECENT_PLAYBACK_CACHE_TTL: Duration = Duration::from_secs(120);
const PLAYBACK_HISTORY_MAX: usize = 12;
/// Default backoff when Spotify omits Retry-After on a 429.
const SPOTIFY_DEFAULT_RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(60);
/// Max wait before a single automatic retry (user-initiated actions).
const SPOTIFY_MAX_RETRY_WAIT: Duration = Duration::from_secs(30);
/// Playlist browse should not freeze the overlay for a long Retry-After.
const SPOTIFY_PLAYLIST_RETRY_WAIT: Duration = Duration::from_secs(5);
const SPOTIFY_PLAYLIST_FIELDS: &str =
    "items(id,name,uri,images(url),owner(id,display_name),tracks(total)),total,limit,offset";

#[derive(Default)]
pub struct SpotifyState {
    pub config: Mutex<SpotifyConfig>,
    pub tokens: Mutex<Option<SpotifyTokens>>,
    pub auth_session: Mutex<Option<PendingAuth>>,
    saved_track_cache: Mutex<SavedTrackCache>,
    api_rate_limit: Mutex<ApiRateLimitState>,
    playback_cache: Mutex<PlaybackCache>,
    queue_cache: Mutex<QueueCache>,
    playlist_cache: Mutex<PlaylistCache>,
    playlist_fetch: Mutex<()>,
    playback_history: Mutex<PlaybackHistory>,
    recent_playback_cache: Mutex<RecentPlaybackCache>,
    recent_playlists: Mutex<RecentPlaylists>,
    playlist_tracks: Mutex<PlaylistTrackSets>,
    liked_songs: Mutex<LikedSongsCache>,
    library_warming: std::sync::atomic::AtomicBool,
    /// Playlists started in AstroDeck this run, newest first; Spotify's own history lags behind.
    played_here: Mutex<Vec<String>>,
    pub(crate) desktop_session: Mutex<Option<librespot_core::session::Session>>,
    pub(crate) desktop_player: Arc<Mutex<Option<Arc<librespot_playback::player::Player>>>>,
    pub(crate) desktop_mixer: Mutex<Option<Arc<dyn librespot_playback::mixer::Mixer>>>,
    pub(crate) desktop_queue: Arc<Mutex<crate::spotify_desktop::PlayQueue>>,
    pub(crate) desktop_playback: Arc<Mutex<crate::spotify_desktop::OfficialPlayback>>,
    hooks: OnceLock<SpotifyHooks>,
    pub(crate) self_ref: OnceLock<Weak<SpotifyState>>,
    /// Queue row details for AstroDeck's own player, by track id.
    pub(crate) desktop_track_meta: Mutex<HashMap<String, TrackPreview>>,
    lyrics_cache: Mutex<Option<SpotifyTrackLyrics>>,
    current_user_id: Mutex<Option<String>>,
}

pub struct SpotifyHooks {
    pub publish_status: Box<dyn Fn(&SpotifyStatus) + Send + Sync>,
    pub pinned_playlists: Box<dyn Fn() -> Vec<String> + Send + Sync>,
}

pub fn invalidate_playback_cache(spotify: &SpotifyState) {
    let mut cache = spotify.playback_cache.lock().unwrap();
    cache.summary = None;
    cache.fetched_at = None;
    cache.empty_at = None;
}

pub fn invalidate_queue_cache(spotify: &SpotifyState) {
    let mut cache = spotify.queue_cache.lock().unwrap();
    cache.up_next.clear();
    cache.fetched_at = None;
}

fn interpolate_playback_progress(summary: PlaybackSummary, fetched_at: SystemTime) -> PlaybackSummary {
    if !summary.is_playing {
        return summary;
    }
    let Some(progress_ms) = summary.progress_ms else {
        return summary;
    };
    let elapsed_ms = SystemTime::now()
        .duration_since(fetched_at)
        .unwrap_or_default()
        .as_millis() as u64;
    let mut summary = summary;
    if let Some(duration_ms) = summary.duration_ms {
        summary.progress_ms = Some((progress_ms + elapsed_ms).min(duration_ms));
    } else {
        summary.progress_ms = Some(progress_ms + elapsed_ms);
    }
    summary
}

fn read_playback_cache(spotify: &SpotifyState, max_age: Duration) -> Option<PlaybackSummary> {
    let cache = spotify.playback_cache.lock().unwrap();
    let summary = cache.summary.as_ref()?;
    let fetched_at = cache.fetched_at?;
    let age = SystemTime::now()
        .duration_since(fetched_at)
        .unwrap_or(Duration::MAX);
    if age > max_age {
        return None;
    }
    Some(interpolate_playback_progress(summary.clone(), fetched_at))
}

fn read_playback_cache_stale(spotify: &SpotifyState) -> Option<PlaybackSummary> {
    let cache = spotify.playback_cache.lock().unwrap();
    let summary = cache.summary.as_ref()?.clone();
    let fetched_at = cache.fetched_at?;
    Some(interpolate_playback_progress(summary, fetched_at))
}

fn get_playback_for_mutation(spotify: &SpotifyState) -> Result<PlaybackSummary, String> {
    if let Some(cached) = read_playback_cache_stale(spotify) {
        return Ok(cached);
    }
    get_current_playback(spotify)
}

fn store_playback_cache(spotify: &SpotifyState, summary: &PlaybackSummary) {
    let previous = spotify
        .playback_cache
        .lock()
        .unwrap()
        .summary
        .clone();
    if let Some(prev) = previous.as_ref() {
        record_track_change(spotify, prev, summary);
    }
    let mut cache = spotify.playback_cache.lock().unwrap();
    cache.summary = Some(summary.clone());
    cache.fetched_at = Some(SystemTime::now());
}

fn update_playback_cache_fields<F>(spotify: &SpotifyState, update: F)
where
    F: FnOnce(&mut PlaybackSummary),
{
    let mut cache = spotify.playback_cache.lock().unwrap();
    if let Some(summary) = cache.summary.as_mut() {
        update(summary);
        cache.fetched_at = Some(SystemTime::now());
    }
}

fn cached_playback_item_id(spotify: &SpotifyState) -> Option<String> {
    spotify
        .playback_cache
        .lock()
        .unwrap()
        .summary
        .as_ref()
        .and_then(|summary| summary.item_id.clone())
}

fn spotify_http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(SPOTIFY_HTTP_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())
}

fn retry_after_from_response(response: &reqwest::blocking::Response) -> Duration {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(SPOTIFY_DEFAULT_RATE_LIMIT_BACKOFF)
}

fn scope_rate_limit_until(state: &mut ApiRateLimitState, scope: RateLimitScope) -> &mut Option<SystemTime> {
    match scope {
        RateLimitScope::PlaybackRead => &mut state.playback_read_until,
        RateLimitScope::Library => &mut state.library_until,
        RateLimitScope::Playlists => &mut state.playlists_until,
    }
}

fn set_scope_rate_limit(spotify: &SpotifyState, scope: RateLimitScope, backoff: Duration) {
    let until = SystemTime::now() + backoff;
    let mut state = spotify.api_rate_limit.lock().unwrap();
    let slot = scope_rate_limit_until(&mut state, scope);
    *slot = Some(match *slot {
        Some(existing) if existing > until => existing,
        _ => until,
    });
}

fn clear_scope_rate_limit(spotify: &SpotifyState, scope: RateLimitScope) {
    let mut state = spotify.api_rate_limit.lock().unwrap();
    *scope_rate_limit_until(&mut state, scope) = None;
}

fn scope_rate_limit_wait_remaining(
    spotify: &SpotifyState,
    scope: RateLimitScope,
) -> Option<Duration> {
    let state = spotify.api_rate_limit.lock().unwrap();
    let until = match scope {
        RateLimitScope::PlaybackRead => state.playback_read_until?,
        RateLimitScope::Library => state.library_until?,
        RateLimitScope::Playlists => state.playlists_until?,
    };
    until
        .duration_since(SystemTime::now())
        .ok()
        .filter(|duration| !duration.is_zero())
}

fn is_scope_rate_limited(spotify: &SpotifyState, scope: RateLimitScope) -> bool {
    scope_rate_limit_wait_remaining(spotify, scope).is_some()
}

fn is_playback_read_rate_limited(spotify: &SpotifyState) -> bool {
    is_scope_rate_limited(spotify, RateLimitScope::PlaybackRead)
}

fn is_library_rate_limited(spotify: &SpotifyState) -> bool {
    is_scope_rate_limited(spotify, RateLimitScope::Library)
}

fn scope_rate_limited_error(scope: RateLimitScope) -> String {
    match scope {
        RateLimitScope::PlaybackRead => {
            "Spotify playback read API is rate-limited. Wait for Retry-After, then try again."
                .to_string()
        }
        RateLimitScope::Library => {
            "Spotify library API is rate-limited. Wait for Retry-After, then try again."
                .to_string()
        }
        RateLimitScope::Playlists => {
            "Spotify playlist API is rate-limited. Wait for Retry-After, then try again."
                .to_string()
        }
    }
}

fn apply_scope_rate_limit_from_response(
    spotify: &SpotifyState,
    scope: RateLimitScope,
    response: &reqwest::blocking::Response,
) {
    if response.status().as_u16() != 429 {
        return;
    }
    let backoff = retry_after_from_response(response);
    set_scope_rate_limit(spotify, scope, backoff);
    log::warn!(
        "Spotify {:?} API returned 429; backing off for {} seconds (Retry-After)",
        scope,
        backoff.as_secs()
    );
}

/// Wait until Retry-After expires for a scope. Caps sleep for user-initiated retries.
fn wait_for_scope_rate_limit(
    spotify: &SpotifyState,
    scope: RateLimitScope,
    cap: Option<Duration>,
) {
    let Some(mut remaining) = scope_rate_limit_wait_remaining(spotify, scope) else {
        return;
    };
    if let Some(max) = cap {
        if remaining > max {
            log::info!(
                "Spotify {:?} Retry-After is {}s; waiting {}s before retry",
                scope,
                remaining.as_secs(),
                max.as_secs()
            );
            remaining = max;
        }
    } else {
        log::info!(
            "Spotify {:?} API rate-limited; waiting {}s per Retry-After",
            scope,
            remaining.as_secs()
        );
    }
    std::thread::sleep(remaining);
}

fn ensure_playback_read_available(spotify: &SpotifyState) -> Result<(), String> {
    if is_playback_read_rate_limited(spotify) {
        let seconds = scope_rate_limit_wait_remaining(spotify, RateLimitScope::PlaybackRead)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        return Err(format!(
            "{} Retry again in ~{} seconds.",
            scope_rate_limited_error(RateLimitScope::PlaybackRead),
            seconds
        ));
    }
    Ok(())
}

fn ensure_library_read_available(spotify: &SpotifyState) -> Result<(), String> {
    if is_library_rate_limited(spotify) {
        let seconds = scope_rate_limit_wait_remaining(spotify, RateLimitScope::Library)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        return Err(format!(
            "{} Retry again in ~{} seconds.",
            scope_rate_limited_error(RateLimitScope::Library),
            seconds
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpotifyAuthMode {
    /// OAuth against Spotify's official desktop client id. Default for new installs.
    #[default]
    Official,
    /// User-supplied Web API developer-app client id.
    Custom,
}

impl SpotifyAuthMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::Custom => "custom",
        }
    }
}

pub fn uses_web_api(spotify: &SpotifyState) -> bool {
    spotify
        .config
        .lock()
        .map(|config| config.auth_mode == SpotifyAuthMode::Custom)
        .unwrap_or(false)
}

#[derive(Default, Clone)]
pub struct SpotifyConfig {
    pub auth_mode: SpotifyAuthMode,
    /// Effective client id used for OAuth and token refresh.
    pub client_id: String,
    /// User-entered developer-app id, kept when switching back from official login.
    pub custom_client_id: String,
    pub redirect_uri: String,
    pub token_path: Option<PathBuf>,
    /// `app_local_data_dir/spotify_client.json` — used when `SPOTIFY_CLIENT_ID` is unset.
    pub client_store_path: Option<PathBuf>,
    /// Librespot reusable credentials (`credentials.json`) for official desktop login.
    pub desktop_cache_path: Option<PathBuf>,
    pub last_playback_path: Option<PathBuf>,
    pub volume_path: Option<PathBuf>,
    /// AstroDeck player's queue, kept so a restart carries on where listening stopped.
    pub desktop_queue_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SpotifyClientFile {
    #[serde(default)]
    auth_mode: Option<SpotifyAuthMode>,
    #[serde(default)]
    client_id: String,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyClientConfigResponse {
    pub auth_mode: SpotifyAuthMode,
    pub client_id: String,
    pub locked_by_env: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotifyTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
    pub scope: String,
    /// Client id that issued this refresh token. Empty on logins saved before this field existed.
    #[serde(default)]
    pub client_id: String,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyPlaylist {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub image_url: Option<String>,
    pub track_count: u32,
    pub owner_name: Option<String>,
    pub owned: bool,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAddPlaylist {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub image_url: Option<String>,
    pub track_count: u32,
    pub contains_track: bool,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyPlaylistPage {
    pub items: Vec<SpotifyPlaylist>,
    pub offset: u32,
    pub limit: u32,
    pub total: u32,
    pub next_offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct PlaylistsResponse {
    items: Vec<PlaylistItem>,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    limit: u32,
    #[serde(default)]
    total: u32,
}

#[derive(Debug, Deserialize)]
struct PlaylistItem {
    id: Option<String>,
    name: Option<String>,
    uri: Option<String>,
    #[serde(default)]
    images: Vec<PlaybackImage>,
    tracks: Option<PlaylistTracks>,
    owner: Option<PlaylistOwner>,
}

#[derive(Debug, Deserialize)]
struct PlaylistTracks {
    #[serde(default)]
    total: u32,
}

#[derive(Debug, Deserialize)]
struct PlaylistOwner {
    id: Option<String>,
    display_name: Option<String>,
}

#[derive(Serialize)]
struct PlayContextBody {
    context_uri: String,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct SpotifyStatus {
    #[serde(rename = "isConfigured")]
    pub is_configured: bool,
    #[serde(rename = "isAuthenticated")]
    pub is_authenticated: bool,
    #[serde(rename = "hasActiveDevice")]
    pub has_active_device: bool,
    #[serde(rename = "activeDeviceName")]
    pub active_device_name: Option<String>,
    #[serde(rename = "currentTrackName")]
    pub current_track_name: Option<String>,
    #[serde(rename = "currentArtistName")]
    pub current_artist_name: Option<String>,
    #[serde(rename = "currentCoverArtUrl")]
    pub current_cover_art_url: Option<String>,
    #[serde(rename = "currentAlbumName")]
    pub current_album_name: Option<String>,
    #[serde(rename = "progressMs")]
    pub progress_ms: Option<u64>,
    #[serde(rename = "durationMs")]
    pub duration_ms: Option<u64>,
    #[serde(rename = "playbackState")]
    pub playback_state: String,
    #[serde(rename = "isPlaying")]
    pub is_playing: bool,
    #[serde(rename = "currentVolumePercent")]
    pub current_volume_percent: Option<u8>,
    #[serde(rename = "currentItemType")]
    pub current_item_type: Option<String>,
    #[serde(rename = "currentItemId")]
    pub current_item_id: Option<String>,
    #[serde(rename = "isCurrentTrackSaved")]
    pub is_current_track_saved: Option<bool>,
    #[serde(rename = "isShuffle")]
    pub is_shuffle: bool,
    #[serde(rename = "currentPlaylistId")]
    pub current_playlist_id: Option<String>,
    #[serde(rename = "currentTrackInOwnedPlaylist")]
    pub current_track_in_owned_playlist: bool,
    #[serde(rename = "grantedScopes")]
    pub granted_scopes: Vec<String>,
    #[serde(rename = "usesWebApi")]
    pub uses_web_api: bool,
    #[serde(rename = "nextTrackPreview", skip_serializing_if = "Option::is_none")]
    pub next_track_preview: Option<TrackPreview>,
    #[serde(rename = "prevTrackPreview", skip_serializing_if = "Option::is_none")]
    pub prev_track_preview: Option<TrackPreview>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyLyricLine {
    pub start_time_ms: u64,
    pub words: String,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTrackLyrics {
    pub track_id: String,
    pub sync_type: String,
    pub available: bool,
    pub lines: Vec<SpotifyLyricLine>,
}

impl SpotifyTrackLyrics {
    pub(crate) fn unavailable(track_id: &str) -> Self {
        Self {
            track_id: track_id.to_string(),
            sync_type: "UNSYNCED".to_string(),
            available: false,
            lines: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlaybackSummary {
    pub device_id: String,
    pub device_name: String,
    pub is_playing: bool,
    pub volume_percent: u8,
    pub item_id: Option<String>,
    pub item_type: Option<String>,
    pub item_name: Option<String>,
    pub artist_name: Option<String>,
    pub album_name: Option<String>,
    pub cover_art_url: Option<String>,
    pub progress_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub shuffle_state: bool,
    pub context_playlist_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PendingAuth {
    pub state: String,
    pub code_verifier: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    token_type: String,
    expires_in: u64,
    #[serde(default)]
    scope: String,
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QueueResponse {
    #[serde(default)]
    queue: Vec<PlaybackItem>,
}

#[derive(Debug, Deserialize)]
struct PlaybackResponse {
    device: PlaybackDevice,
    is_playing: bool,
    progress_ms: Option<u64>,
    item: Option<PlaybackItem>,
    #[serde(default)]
    shuffle_state: bool,
    context: Option<PlaybackContext>,
}

#[derive(Debug, Deserialize)]
struct PlaybackContext {
    uri: Option<String>,
    #[serde(rename = "type")]
    context_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlaybackDevice {
    id: Option<String>,
    name: String,
    volume_percent: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct PlaybackItem {
    id: Option<String>,
    name: String,
    #[serde(rename = "type")]
    item_type: String,
    duration_ms: Option<u64>,
    #[serde(default)]
    artists: Vec<PlaybackArtist>,
    album: Option<PlaybackAlbum>,
    #[serde(default)]
    images: Vec<PlaybackImage>,
}

#[derive(Debug, Deserialize)]
struct PlaybackAlbum {
    name: Option<String>,
    #[serde(default)]
    images: Vec<PlaybackImage>,
}

#[derive(Debug, Deserialize, Clone)]
struct PlaybackImage {
    url: String,
}

#[derive(Debug, Deserialize)]
struct PlaybackArtist {
    name: String,
}

#[derive(Debug, Deserialize)]
struct RecentlyPlayedResponse {
    items: Vec<RecentlyPlayedItem>,
}

#[derive(Debug, Deserialize)]
struct RecentlyPlayedItem {
    track: PlaybackItem,
    context: Option<RecentlyPlayedContext>,
    #[serde(default)]
    played_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RecentlyPlayedContext {
    #[serde(rename = "type")]
    #[allow(dead_code)]
    context_type: Option<String>,
    name: Option<String>,
    uri: Option<String>,
}

fn read_stored_client_file(path: &PathBuf) -> Option<SpotifyClientFile> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn env_client_id() -> String {
    std::env::var("SPOTIFY_CLIENT_ID")
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn env_redirect_uri() -> Option<String> {
    let value = std::env::var("SPOTIFY_REDIRECT_URI")
        .unwrap_or_default()
        .trim()
        .to_string();
    (!value.is_empty()).then_some(value)
}

fn resolve_auth_mode(stored: Option<&SpotifyClientFile>, env_id: &str) -> SpotifyAuthMode {
    if !env_id.is_empty() {
        return SpotifyAuthMode::Custom;
    }
    match stored {
        Some(file) => match file.auth_mode {
            Some(mode) => mode,
            None if !file.client_id.trim().is_empty() => SpotifyAuthMode::Custom,
            None => SpotifyAuthMode::Official,
        },
        None => SpotifyAuthMode::Official,
    }
}

fn stored_custom_client_id(stored: Option<&SpotifyClientFile>, env_id: &str) -> String {
    if !env_id.is_empty() {
        return env_id.to_string();
    }
    stored
        .map(|file| file.client_id.trim().to_string())
        .unwrap_or_default()
}

fn effective_client_id(mode: SpotifyAuthMode, custom_client_id: &str, env_id: &str) -> String {
    if !env_id.is_empty() {
        return env_id.to_string();
    }
    match mode {
        SpotifyAuthMode::Official => OFFICIAL_CLIENT_ID.to_string(),
        SpotifyAuthMode::Custom => custom_client_id.trim().to_string(),
    }
}

fn redirect_uri_for_mode(mode: SpotifyAuthMode) -> String {
    redirect_uri_for_mode_with(mode, env_redirect_uri().as_deref())
}

fn redirect_uri_for_mode_with(mode: SpotifyAuthMode, env_redirect: Option<&str>) -> String {
    match mode {
        SpotifyAuthMode::Official => OFFICIAL_REDIRECT_URI.to_string(),
        SpotifyAuthMode::Custom => env_redirect
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| CUSTOM_REDIRECT_URI.to_string()),
    }
}

fn apply_mode_to_config(config: &mut SpotifyConfig, mode: SpotifyAuthMode, env_id: &str) {
    config.auth_mode = mode;
    config.client_id = effective_client_id(mode, &config.custom_client_id, env_id);
    config.redirect_uri = redirect_uri_for_mode(mode);
}

fn oauth_scopes(mode: SpotifyAuthMode) -> &'static str {
    match mode {
        SpotifyAuthMode::Official => OFFICIAL_SPOTIFY_SCOPES,
        SpotifyAuthMode::Custom => CUSTOM_SPOTIFY_SCOPES,
    }
}

fn persist_client_file(spotify: &SpotifyState) -> Result<(), String> {
    let (store_path, file) = {
        let guard = spotify.config.lock().map_err(|e| e.to_string())?;
        let path = guard
            .client_store_path
            .clone()
            .ok_or_else(|| "Spotify paths not initialized.".to_string())?;
        (
            path,
            SpotifyClientFile {
                auth_mode: Some(guard.auth_mode),
                client_id: guard.custom_client_id.clone(),
            },
        )
    };
    let json = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    fs::write(store_path, json).map_err(|e| e.to_string())
}

fn migrate_legacy_spotify_files(home: &std::path::Path, new_base: &std::path::Path) {
    let old_base = if cfg!(windows) {
        home.join("AppData").join("Roaming").join("com.taptapdeck.app")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("com.taptapdeck.app")
    } else {
        home.join(".local").join("share").join("com.taptapdeck.app")
    };

    if old_base == new_base {
        return;
    }

    for file in ["spotify_tokens.json", "spotify_client.json"] {
        let old_file = old_base.join(file);
        let new_file = new_base.join(file);
        if !old_file.exists() || new_file.exists() {
            continue;
        }
        match fs::copy(&old_file, &new_file) {
            Ok(_) => log::info!("Migrated {} from legacy TapTapDeck app data", file),
            Err(err) => log::warn!("Failed to migrate {}: {}", file, err),
        }
    }
}

/// Load the Spotify service independently of the UI framework.
pub fn init_from_paths(
    spotify: &Arc<SpotifyState>,
    base: &std::path::Path,
    home: Option<&std::path::Path>,
    hooks: SpotifyHooks,
) -> Result<(), String> {
    fs::create_dir_all(base).map_err(|e| e.to_string())?;
    let _ = spotify.self_ref.set(Arc::downgrade(spotify));
    let _ = spotify.hooks.set(hooks);
    if let Some(home) = home {
        migrate_legacy_spotify_files(home, base);
    }

    let client_store_path = base.join("spotify_client.json");
    let token_path = base.join("spotify_tokens.json");
    let desktop_cache_path = base.join("spotify_desktop");

    let from_env = env_client_id();
    let stored = read_stored_client_file(&client_store_path);
    let auth_mode = resolve_auth_mode(stored.as_ref(), &from_env);
    let custom_client_id = stored_custom_client_id(stored.as_ref(), &from_env);
    let client_id = effective_client_id(auth_mode, &custom_client_id, &from_env);
    let redirect_uri = redirect_uri_for_mode(auth_mode);

    {
        let mut config = spotify.config.lock().map_err(|e| e.to_string())?;
        config.auth_mode = auth_mode;
        config.client_id = client_id;
        config.custom_client_id = custom_client_id;
        config.redirect_uri = redirect_uri;
        config.token_path = Some(token_path.clone());
        config.client_store_path = Some(client_store_path);
        config.desktop_cache_path = Some(desktop_cache_path);
        config.last_playback_path = Some(base.join(SPOTIFY_LAST_PLAYBACK_FILE));
        config.volume_path = Some(base.join(SPOTIFY_VOLUME_FILE));
        config.desktop_queue_path = Some(base.join(SPOTIFY_DESKTOP_QUEUE_FILE));
    }
    crate::spotify_desktop::restore_saved_queue(spotify);

    if let Some(path) = spotify
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .volume_path
        .clone()
    {
        if let Ok(contents) = fs::read_to_string(path) {
            if let Ok(volume) = contents.trim().parse::<u8>() {
                if let Ok(mut playback) = spotify.desktop_playback.lock() {
                    playback.volume_percent = volume.min(100);
                }
            }
        }
    }

    if token_path.exists() {
        match fs::read_to_string(&token_path) {
            Ok(contents) => match serde_json::from_str::<SpotifyTokens>(&contents) {
                Ok(tokens) => {
                    let mut stored = spotify.tokens.lock().map_err(|e| e.to_string())?;
                    *stored = Some(tokens);
                }
                Err(e) => {
                    log::warn!("Failed to parse stored Spotify tokens: {}", e);
                }
            },
            Err(e) => log::warn!("Failed to read stored Spotify tokens: {}", e),
        }
    }

    Ok(())
}

pub(crate) fn persist_volume(spotify: &SpotifyState, volume_percent: u8) {
    let path = spotify
        .config
        .lock()
        .ok()
        .and_then(|config| config.volume_path.clone());
    let Some(path) = path else {
        return;
    };
    if let Err(err) = fs::write(path, volume_percent.min(100).to_string()) {
        log::warn!("Failed to persist Spotify volume: {err}");
    }
}

pub fn get_client_config_for_ui(spotify: &SpotifyState) -> SpotifyClientConfigResponse {
    let locked_by_env = !env_client_id().is_empty();
    let (auth_mode, client_id) = spotify
        .config
        .lock()
        .map(|c| (c.auth_mode, c.custom_client_id.clone()))
        .unwrap_or_default();
    SpotifyClientConfigResponse {
        auth_mode,
        client_id,
        locked_by_env,
    }
}

pub fn set_auth_mode_from_settings(
    spotify: &SpotifyState,
    mode: SpotifyAuthMode,
) -> Result<(), String> {
    let env_id = env_client_id();
    if !env_id.is_empty() {
        return Err(
            "SPOTIFY_CLIENT_ID is set in the environment; unset it to change the Spotify login method."
                .to_string(),
        );
    }

    let previous_client_id = {
        let mut cfg = spotify.config.lock().map_err(|e| e.to_string())?;
        let previous = cfg.client_id.clone();
        apply_mode_to_config(&mut cfg, mode, "");
        previous
    };
    persist_client_file(spotify)?;
    log::info!("Spotify auth mode set to {}", mode.as_str());

    let next_client_id = spotify
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .client_id
        .clone();
    if previous_client_id != next_client_id && has_saved_tokens(spotify) {
        disconnect(spotify)?;
    }
    Ok(())
}

pub fn set_client_id_from_settings(
    spotify: &SpotifyState,
    client_id: &str,
) -> Result<(), String> {
    let env_id = env_client_id();
    if !env_id.is_empty() {
        return Err(
            "SPOTIFY_CLIENT_ID is set in the environment; unset it to save a Client ID from Settings."
                .to_string(),
        );
    }

    let trimmed = client_id.trim().to_string();
    let previous_client_id = {
        let mut cfg = spotify.config.lock().map_err(|e| e.to_string())?;
        let previous = cfg.client_id.clone();
        cfg.custom_client_id = trimmed.clone();
        apply_mode_to_config(&mut cfg, SpotifyAuthMode::Custom, "");
        previous
    };
    persist_client_file(spotify)?;

    let next_client_id = spotify
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .client_id
        .clone();
    if previous_client_id != next_client_id && has_saved_tokens(spotify) {
        disconnect(spotify)?;
    }
    Ok(())
}

fn preview_image_url(item: &PlaybackItem) -> Option<String> {
    item.album
        .as_ref()
        .and_then(|album| album.images.first())
        .map(|image| image.url.clone())
        .or_else(|| item.images.first().map(|image| image.url.clone()))
}

fn playback_item_to_preview(item: &PlaybackItem) -> Option<TrackPreview> {
    let item_id = item.id.clone()?;
    Some(TrackPreview {
        item_id,
        item_type: item.item_type.clone(),
        track_name: item.name.clone(),
        artist_name: item
            .artists
            .first()
            .map(|artist| artist.name.clone()),
        album_name: item.album.as_ref().and_then(|album| album.name.clone()),
        cover_art_url: preview_image_url(item),
        duration_ms: item.duration_ms,
    })
}

fn recently_played_album_line(
    context: &Option<RecentlyPlayedContext>,
    track: &PlaybackItem,
) -> Option<String> {
    if let Some(ctx) = context {
        if let Some(name) = ctx.name.as_ref().filter(|name| !name.is_empty()) {
            return Some(name.clone());
        }
    }
    track.album.as_ref().and_then(|album| album.name.clone())
}

fn idle_display_from_track(
    track: &PlaybackItem,
    context: Option<RecentlyPlayedContext>,
    played_at_ms: Option<u64>,
) -> Option<IdlePlaybackDisplay> {
    let preview = playback_item_to_preview(track)?;
    Some(IdlePlaybackDisplay {
        track_name: preview.track_name,
        artist_name: preview.artist_name,
        album_line: recently_played_album_line(&context, track),
        cover_art_url: preview.cover_art_url,
        item_id: Some(preview.item_id),
        item_type: Some(preview.item_type),
        duration_ms: preview.duration_ms,
        progress_ms: None,
        at_ms: played_at_ms,
    })
}

fn idle_display_from_playback(playback: &PlaybackSummary) -> Option<IdlePlaybackDisplay> {
    let track_name = playback.item_name.clone().filter(|name| !name.is_empty())?;
    Some(IdlePlaybackDisplay {
        track_name,
        artist_name: playback.artist_name.clone(),
        album_line: playback.album_name.clone(),
        cover_art_url: playback.cover_art_url.clone(),
        item_id: playback.item_id.clone(),
        item_type: playback.item_type.clone(),
        duration_ms: playback.duration_ms,
        progress_ms: playback.progress_ms,
        at_ms: None,
    })
}

fn idle_display_from_desktop(
    playback: &crate::spotify_desktop::OfficialPlayback,
) -> Option<IdlePlaybackDisplay> {
    let track_name = playback.track_name.clone().filter(|name| !name.is_empty())?;
    Some(IdlePlaybackDisplay {
        track_name,
        artist_name: playback.artist_name.clone(),
        album_line: playback.album_name.clone(),
        cover_art_url: playback.cover_url.clone(),
        item_id: playback.item_id.clone(),
        item_type: playback.item_type.clone(),
        duration_ms: playback.duration_ms,
        progress_ms: playback.progress_ms,
        at_ms: None,
    })
}

fn persist_idle_playback(spotify: &SpotifyState, display: &IdlePlaybackDisplay) {
    let path = spotify
        .config
        .lock()
        .ok()
        .and_then(|config| config.last_playback_path.clone());
    let Some(path) = path else {
        return;
    };
    let mut display = display.clone();
    display.at_ms = Some(unix_now_ms());
    match serde_json::to_string_pretty(&display) {
        Ok(json) => {
            if let Err(err) = fs::write(path, json) {
                log::warn!("Failed to persist Spotify last playback: {err}");
            }
        }
        Err(err) => log::warn!("Failed to encode Spotify last playback: {err}"),
    }
}

fn load_persisted_idle_playback(spotify: &SpotifyState) -> Option<IdlePlaybackDisplay> {
    let path = spotify
        .config
        .lock()
        .ok()
        .and_then(|config| config.last_playback_path.clone());
    let Some(path) = path else {
        return None;
    };
    if !path.exists() {
        return None;
    }
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn fetch_recently_played_display(spotify: &SpotifyState) -> Option<IdlePlaybackDisplay> {
    if !has_saved_tokens(spotify) {
        return None;
    }
    let access_token = get_access_token(spotify).ok()?;
    let client = spotify_http_client().ok()?;
    let response = client
        .get(SPOTIFY_RECENTLY_PLAYED_URL)
        .bearer_auth(&access_token)
        .send()
        .ok()?;
    if !response.status().is_success() {
        if response.status().as_u16() == 429 {
            apply_scope_rate_limit_from_response(
                spotify,
                RateLimitScope::PlaybackRead,
                &response,
            );
        }
        return None;
    }
    clear_scope_rate_limit(spotify, RateLimitScope::PlaybackRead);
    let payload: RecentlyPlayedResponse = response.json().ok()?;
    payload
        .items
        .first()
        .and_then(|item| {
            idle_display_from_track(
                &item.track,
                item.context.clone(),
                item.played_at.as_deref().and_then(parse_rfc3339_ms),
            )
        })
}

/// The newest entry in Spotify's listening history with the playlist, album or artist it was
/// played from, so AstroDeck can carry on from music last played in the Spotify apps.
pub(crate) fn last_played_with_context(spotify: &SpotifyState) -> Option<RecentPlay> {
    if !has_saved_tokens(spotify) || is_playback_read_rate_limited(spotify) {
        return None;
    }
    let access_token = get_access_token(spotify).ok()?;
    let client = spotify_http_client().ok()?;
    let response = client
        .get(SPOTIFY_RECENTLY_PLAYED_URL)
        .bearer_auth(&access_token)
        .send()
        .ok()?;
    if !response.status().is_success() {
        if response.status().as_u16() == 429 {
            apply_scope_rate_limit_from_response(
                spotify,
                RateLimitScope::PlaybackRead,
                &response,
            );
        }
        return None;
    }
    let payload: RecentlyPlayedResponse = response.json().ok()?;
    let item = payload.items.into_iter().next()?;
    if item.track.item_type != "track" {
        return None;
    }
    Some(RecentPlay {
        track_id: item.track.id.clone()?,
        context_uri: item.context.as_ref().and_then(resume_context_uri),
        played_at_ms: item.played_at.as_deref().and_then(parse_rfc3339_ms)?,
    })
}

/// The context URI AstroDeck's player can load for a history entry, or `None` for contexts it
/// cannot play from (shows, radio and the like).
fn resume_context_uri(context: &RecentlyPlayedContext) -> Option<String> {
    let uri = context.uri.as_deref()?;
    match context.context_type.as_deref() {
        Some("collection") => Some(LIKED_SONGS_URI.to_string()),
        Some("playlist") => uri
            .rsplit_once(":playlist:")
            .map(|(_, id)| format!("spotify:playlist:{id}")),
        Some("album") if uri.starts_with("spotify:album:") => Some(uri.to_string()),
        Some("artist") if uri.starts_with("spotify:artist:") => Some(uri.to_string()),
        _ => None,
    }
}

/// Unix milliseconds for an RFC 3339 time such as Spotify's `2026-10-11T12:34:56.789Z`.
fn parse_rfc3339_ms(value: &str) -> Option<u64> {
    let (date, time) = value.trim().split_once(['T', 't', ' '])?;
    let mut date_parts = date.splitn(3, '-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || time.len() < 8 {
        return None;
    }
    let hour: i64 = time.get(0..2)?.parse().ok()?;
    let minute: i64 = time.get(3..5)?.parse().ok()?;
    let second: i64 = time.get(6..8)?.parse().ok()?;
    let mut rest = &time[8..];
    let mut millis = 0i64;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.chars().take_while(char::is_ascii_digit).count();
        let padded = format!("{:0<3}", &fraction[..digits.min(3)]);
        millis = padded.parse().ok()?;
        rest = &fraction[digits..];
    }
    let offset_seconds = match rest {
        "" | "Z" | "z" => 0,
        zone => {
            let sign = match zone.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let hours: i64 = zone.get(1..3)?.parse().ok()?;
            let minutes: i64 = zone.get(4..6)?.parse().ok()?;
            sign * (hours * 3600 + minutes * 60)
        }
    };
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds;
    u64::try_from(seconds * 1000 + millis).ok()
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn cached_recently_played_display(
    spotify: &SpotifyState,
    force: bool,
) -> Option<IdlePlaybackDisplay> {
    if !force {
        let cache = spotify.recent_playback_cache.lock().ok()?;
        if let Some(fetched_at) = cache.fetched_at {
            if SystemTime::now()
                .duration_since(fetched_at)
                .unwrap_or(Duration::MAX)
                < RECENT_PLAYBACK_CACHE_TTL
            {
                return cache.display.clone();
            }
        }
    }

    let display = fetch_recently_played_display(spotify);
    if let Ok(mut cache) = spotify.recent_playback_cache.lock() {
        cache.display = display.clone();
        cache.fetched_at = Some(SystemTime::now());
    }
    display
}

/// The track to show when nothing plays: whichever was played last, in AstroDeck or in another
/// Spotify app, matching where play will carry on from.
fn idle_playback_display(spotify: &SpotifyState, fresh: bool) -> Option<IdlePlaybackDisplay> {
    let recent = cached_recently_played_display(spotify, fresh);
    let saved = load_persisted_idle_playback(spotify);
    match (recent, saved) {
        (Some(recent), Some(saved)) => {
            let saved_is_newer = match (recent.at_ms, saved.at_ms) {
                (Some(played), Some(saved_at)) => {
                    saved_at.saturating_add(crate::spotify_desktop::RESUME_HISTORY_SLACK_MS)
                        >= played
                }
                _ => false,
            };
            Some(if saved_is_newer { saved } else { recent })
        }
        (recent, saved) => recent.or(saved),
    }
}

fn apply_idle_playback(status: &mut SpotifyStatus, display: &IdlePlaybackDisplay) {
    status.current_track_name = Some(display.track_name.clone());
    status.current_artist_name = display.artist_name.clone();
    status.current_album_name = display.album_line.clone();
    status.current_cover_art_url = display.cover_art_url.clone();
    status.current_item_id = display.item_id.clone();
    status.current_item_type = display.item_type.clone();
    status.duration_ms = display.duration_ms;
    status.progress_ms = display.progress_ms;
    status.playback_state = "stopped".to_string();
    status.is_playing = false;
    status.message = "Last played on Spotify".to_string();
}

fn maybe_enrich_idle_status(spotify: &SpotifyState, status: &mut SpotifyStatus, fresh: bool) {
    if status.current_track_name.is_some() || !status.is_authenticated {
        return;
    }
    if let Some(display) = idle_playback_display(spotify, fresh) {
        apply_idle_playback(status, &display);
    }
}

pub(crate) fn last_played_track_id(spotify: &SpotifyState) -> Option<String> {
    let display = idle_playback_display(spotify, false)?;
    (display.item_type.as_deref() == Some("track"))
        .then_some(display.item_id)
        .flatten()
}

fn persist_active_playback_snapshot(spotify: &SpotifyState) {
    if uses_web_api(spotify) {
        if let Some(summary) = read_playback_cache_stale(spotify) {
            if let Some(display) = idle_display_from_playback(&summary) {
                persist_idle_playback(spotify, &display);
            }
        }
        return;
    }
    let playback = crate::spotify_desktop::playback_snapshot(spotify);
    if let Some(display) = idle_display_from_desktop(&playback) {
        persist_idle_playback(spotify, &display);
    }
}

fn playback_summary_to_preview(summary: &PlaybackSummary) -> Option<TrackPreview> {
    let item_id = summary.item_id.clone()?;
    Some(TrackPreview {
        item_id,
        item_type: summary.item_type.clone().unwrap_or_else(|| "track".to_string()),
        track_name: summary.item_name.clone().unwrap_or_default(),
        artist_name: summary.artist_name.clone(),
        album_name: summary.album_name.clone(),
        cover_art_url: summary.cover_art_url.clone(),
        duration_ms: summary.duration_ms,
    })
}

fn preview_to_playback_summary(preview: &TrackPreview, base: &PlaybackSummary) -> PlaybackSummary {
    PlaybackSummary {
        device_id: base.device_id.clone(),
        device_name: base.device_name.clone(),
        is_playing: base.is_playing,
        volume_percent: base.volume_percent,
        item_id: Some(preview.item_id.clone()),
        item_type: Some(preview.item_type.clone()),
        item_name: Some(preview.track_name.clone()),
        artist_name: preview.artist_name.clone(),
        album_name: preview.album_name.clone(),
        cover_art_url: preview.cover_art_url.clone(),
        progress_ms: Some(0),
        duration_ms: preview.duration_ms,
        shuffle_state: base.shuffle_state,
        context_playlist_id: base.context_playlist_id.clone(),
    }
}

fn dedupe_queue_previews(items: Vec<TrackPreview>) -> Vec<TrackPreview> {
    let mut deduped: Vec<TrackPreview> = Vec::new();
    for item in items {
        if deduped
            .last()
            .is_some_and(|last| last.item_id == item.item_id)
        {
            continue;
        }
        deduped.push(item);
    }
    deduped
}

fn push_playback_history(spotify: &SpotifyState, preview: TrackPreview) {
    let mut history = spotify.playback_history.lock().unwrap();
    if history.recent.first().map(|t| t.item_id.as_str()) == Some(preview.item_id.as_str()) {
        return;
    }
    history.recent.retain(|track| track.item_id != preview.item_id);
    history.recent.insert(0, preview);
    history.recent.truncate(PLAYBACK_HISTORY_MAX);
}

fn record_track_change(
    spotify: &SpotifyState,
    previous: &PlaybackSummary,
    next: &PlaybackSummary,
) {
    if previous.item_id == next.item_id {
        return;
    }
    if let Some(preview) = playback_summary_to_preview(previous) {
        push_playback_history(spotify, preview);
    }
}

fn next_preview_from_cache(spotify: &SpotifyState, current_id: Option<&str>) -> Option<TrackPreview> {
    let cache = spotify.queue_cache.lock().unwrap();
    cache
        .up_next
        .iter()
        .find(|track| Some(track.item_id.as_str()) != current_id)
        .cloned()
}

fn prev_preview_from_history(spotify: &SpotifyState, current_id: Option<&str>) -> Option<TrackPreview> {
    let history = spotify.playback_history.lock().unwrap();
    history
        .recent
        .iter()
        .find(|track| Some(track.item_id.as_str()) != current_id)
        .cloned()
}

fn consume_queue_preview(spotify: &SpotifyState, item_id: &str) {
    let mut cache = spotify.queue_cache.lock().unwrap();
    if let Some(index) = cache.up_next.iter().position(|track| track.item_id == item_id) {
        cache.up_next.remove(index);
    }
}

fn fetch_playback_queue(spotify: &SpotifyState) -> Result<Vec<TrackPreview>, String> {
    ensure_playback_read_available(spotify)?;
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let response = client
        .get(SPOTIFY_QUEUE_URL)
        .bearer_auth(&access_token)
        .send()
        .map_err(|e| format!("Spotify queue request failed: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        apply_scope_rate_limit_from_response(spotify, RateLimitScope::PlaybackRead, &response);
        let body = response.text().unwrap_or_default();
        return Err(format!("Spotify queue query failed: {} {}", status, body));
    }

    let queue: QueueResponse = response.json().map_err(|e| e.to_string())?;
    Ok(queue
        .queue
        .iter()
        .filter_map(playback_item_to_preview)
        .collect())
}

fn maybe_refresh_queue_cache(spotify: &SpotifyState, force: bool) {
    if !force {
        let cache = spotify.queue_cache.lock().unwrap();
        if let Some(fetched_at) = cache.fetched_at {
            if SystemTime::now()
                .duration_since(fetched_at)
                .unwrap_or(Duration::MAX)
                < QUEUE_CACHE_TTL
            {
                return;
            }
        }
    }

    if is_playback_read_rate_limited(spotify) {
        return;
    }

    match fetch_playback_queue(spotify) {
        Ok(items) => {
            let mut cache = spotify.queue_cache.lock().unwrap();
            cache.up_next = dedupe_queue_previews(items);
            cache.fetched_at = Some(SystemTime::now());
        }
        Err(err) => {
            log::debug!("Spotify queue prefetch skipped: {}", err);
        }
    }
}

const PREV_RESTART_THRESHOLD_MS: u64 = 3000;
const OPTIMISTIC_SKIP_HOLD: Duration = Duration::from_secs(5);

fn pin_optimistic_item(spotify: &SpotifyState, item_id: &str) {
    let mut cache = spotify.playback_cache.lock().unwrap();
    cache.optimistic_item_id = Some(item_id.to_string());
    cache.optimistic_until = Some(SystemTime::now() + OPTIMISTIC_SKIP_HOLD);
}

fn store_playback_from_api(spotify: &SpotifyState, summary: &PlaybackSummary) -> PlaybackSummary {
    {
        let mut cache = spotify.playback_cache.lock().unwrap();
        let pin_expired = cache
            .optimistic_until
            .map(|until| SystemTime::now() > until)
            .unwrap_or(true);
        if pin_expired {
            cache.optimistic_item_id = None;
            cache.optimistic_until = None;
        } else if let Some(pinned) = cache.optimistic_item_id.clone() {
            if summary.item_id.as_deref() == Some(pinned.as_str()) {
                cache.optimistic_item_id = None;
                cache.optimistic_until = None;
            } else if cache.summary.is_some() {
                if let Some(current) = cache.summary.as_mut() {
                    current.is_playing = summary.is_playing;
                    current.volume_percent = summary.volume_percent;
                    current.shuffle_state = summary.shuffle_state;
                    current.device_id = summary.device_id.clone();
                    current.device_name = summary.device_name.clone();
                }
                cache.fetched_at = Some(SystemTime::now());
                return cache.summary.clone().unwrap();
            }
        }
    }
    store_playback_cache(spotify, summary);
    summary.clone()
}

pub fn apply_optimistic_skip(spotify: &SpotifyState, direction: &str) -> Option<TrackPreview> {
    if !uses_web_api(spotify) && remote_playback_cached(spotify).is_none() {
        // AstroDeck's own player is the one skipping; it has no Web API queue to preview.
        return None;
    }
    maybe_refresh_queue_cache(spotify, false);
    let current = read_playback_cache_stale(spotify)?;
    let preview = match direction {
        "next" => next_preview_from_cache(spotify, current.item_id.as_deref())?,
        "prev" => {
            let progress_ms = current.progress_ms.unwrap_or(0);
            if progress_ms > PREV_RESTART_THRESHOLD_MS {
                let mut optimistic = current.clone();
                optimistic.progress_ms = Some(0);
                store_playback_cache(spotify, &optimistic);
                return None;
            }
            prev_preview_from_history(spotify, current.item_id.as_deref())?
        }
        _ => return None,
    };

    if direction == "next" {
        consume_queue_preview(spotify, &preview.item_id);
    }

    let optimistic = preview_to_playback_summary(&preview, &current);
    store_playback_cache(spotify, &optimistic);
    pin_optimistic_item(spotify, &preview.item_id);
    Some(preview)
}

pub fn get_status(spotify: &SpotifyState) -> Result<SpotifyStatus, String> {
    if !uses_web_api(spotify) {
        return official_desktop_status(spotify, false);
    }
    build_status(spotify, false)
}

pub fn get_status_fresh(spotify: &SpotifyState) -> Result<SpotifyStatus, String> {
    if !uses_web_api(spotify) {
        return official_desktop_status(spotify, true);
    }
    build_status(spotify, true)
}

pub(crate) fn publish_status(spotify: &SpotifyState) {
    persist_active_playback_snapshot(spotify);
    if !uses_web_api(spotify) {
        crate::spotify_desktop::persist_queue(spotify);
    }
    let Ok(status) = get_status(spotify) else {
        return;
    };
    if let Some(hooks) = spotify.hooks.get() {
        (hooks.publish_status)(&status);
    }
}

fn official_desktop_status(spotify: &SpotifyState, fresh: bool) -> Result<SpotifyStatus, String> {
    let stored_tokens = spotify.tokens.lock().map_err(|e| e.to_string())?.clone();
    let granted_scopes = stored_tokens
        .as_ref()
        .map(|tokens| parse_scopes(&tokens.scope))
        .unwrap_or_default();
    let authenticated = stored_tokens.is_some();
    let playback = crate::spotify_desktop::playback_snapshot(spotify);
    let needs_desktop_reconnect = authenticated
        && !granted_scopes.is_empty()
        && !granted_scopes.iter().any(|scope| scope == "streaming");

    if !authenticated {
        return Ok(SpotifyStatus {
            is_configured: true,
            is_authenticated: false,
            has_active_device: false,
            active_device_name: None,
            current_track_name: None,
            current_artist_name: None,
            current_cover_art_url: None,
            current_album_name: None,
            progress_ms: None,
            duration_ms: None,
            playback_state: "stopped".to_string(),
            is_playing: false,
            current_volume_percent: Some(playback.volume_percent),
            current_item_type: None,
            current_item_id: None,
            is_current_track_saved: None,
            is_shuffle: false,
            current_playlist_id: None,
            current_track_in_owned_playlist: false,
            granted_scopes,
            uses_web_api: false,
            next_track_preview: None,
            prev_track_preview: None,
            message: "Sign in with Spotify desktop login. AstroDeck streams playback itself — no developer app, no Web API, and the Spotify desktop app is not required. Premium is required.".to_string(),
        });
    }

    if let Some(remote) = remote_playback(spotify, fresh) {
        maybe_refresh_queue_cache(spotify, fresh);
        let message = format!(
            "Playing on {}. The controls here steer that device.",
            remote.device_name
        );
        return build_spotify_status_from_playback(
            spotify,
            &remote,
            granted_scopes,
            message,
            fresh,
        );
    }

    warm_library(spotify);

    let playback_state = if playback.is_playing {
        "playing"
    } else if playback.track_name.is_some() {
        "paused"
    } else {
        "stopped"
    };

    let mut status = SpotifyStatus {
        is_configured: true,
        is_authenticated: true,
        has_active_device: playback.player_ready,
        active_device_name: playback
            .player_ready
            .then(|| crate::spotify_desktop::OFFICIAL_DEVICE_NAME.to_string()),
        current_track_name: playback.track_name,
        current_artist_name: playback.artist_name,
        current_cover_art_url: playback.cover_url,
        current_album_name: playback.album_name,
        progress_ms: playback.progress_ms,
        duration_ms: playback.duration_ms,
        playback_state: playback_state.to_string(),
        is_playing: playback.is_playing,
        current_volume_percent: Some(playback.volume_percent),
        current_item_type: playback.item_type.clone(),
        current_item_id: playback.item_id.clone(),
        is_current_track_saved: if playback.item_type.as_deref() == Some("track") {
            playback
                .item_id
                .as_deref()
                .and_then(|track_id| resolve_official_saved_state(spotify, track_id, fresh))
        } else {
            None
        },
        is_shuffle: playback.shuffle,
        current_playlist_id: crate::spotify_desktop::current_playlist_id(spotify),
        current_track_in_owned_playlist: current_track_in_owned_playlist(spotify),
        granted_scopes,
        uses_web_api: false,
        next_track_preview: None,
        prev_track_preview: None,
        message: if needs_desktop_reconnect {
            "Spotify desktop login needs a fresh connect for playlists. Disconnect and connect again so the browser prompt can grant desktop access.".to_string()
        } else if playback.player_ready {
            "Spotify desktop login is connected. AstroDeck is the player — playlists, likes, volume, seek, and transport stream here. The Spotify app is not required.".to_string()
        } else {
            "Spotify desktop login is connected. Start a playlist to stream in AstroDeck — the Spotify app is not required.".to_string()
        },
    };
    maybe_enrich_idle_status(spotify, &mut status, fresh);
    Ok(status)
}

fn build_status(spotify: &SpotifyState, fresh_playback: bool) -> Result<SpotifyStatus, String> {
    let config = spotify.config.lock().map_err(|e| e.to_string())?.clone();
    let configured = !config.client_id.is_empty();
    let stored_tokens = spotify.tokens.lock().map_err(|e| e.to_string())?.clone();
    let authenticated = stored_tokens.is_some();
    let granted_scopes = stored_tokens
        .as_ref()
        .map(|tokens| parse_scopes(&tokens.scope))
        .unwrap_or_default();

    if !configured {
        return Ok(SpotifyStatus {
            is_configured: false,
            is_authenticated: false,
            has_active_device: false,
            active_device_name: None,
            current_track_name: None,
            current_artist_name: None,
            current_cover_art_url: None,
            current_album_name: None,
            progress_ms: None,
            duration_ms: None,
            playback_state: "stopped".to_string(),
            is_playing: false,
            current_volume_percent: None,
            current_item_type: None,
            current_item_id: None,
            is_current_track_saved: None,
            is_shuffle: false,
            current_playlist_id: None,
            current_track_in_owned_playlist: false,
            granted_scopes,
            uses_web_api: true,
            next_track_preview: None,
            prev_track_preview: None,
            message: "Spotify developer-app login needs a Client ID. Save one in Settings, or switch to Spotify desktop login."
                .to_string(),
        });
    }

    if !authenticated {
        return Ok(SpotifyStatus {
            is_configured: true,
            is_authenticated: false,
            has_active_device: false,
            active_device_name: None,
            current_track_name: None,
            current_artist_name: None,
            current_cover_art_url: None,
            current_album_name: None,
            progress_ms: None,
            duration_ms: None,
            playback_state: "stopped".to_string(),
            is_playing: false,
            current_volume_percent: None,
            current_item_type: None,
            current_item_id: None,
            is_current_track_saved: None,
            is_shuffle: false,
            current_playlist_id: None,
            current_track_in_owned_playlist: false,
            granted_scopes,
            uses_web_api: true,
            next_track_preview: None,
            prev_track_preview: None,
            message: "Spotify is not connected yet.".to_string(),
        });
    }

    maybe_refresh_queue_cache(spotify, fresh_playback);

    let playback_result = if fresh_playback {
        refresh_current_playback(spotify)
    } else {
        get_current_playback(spotify)
    };

    match playback_result {
        Ok(playback) => {
            let mut status = build_spotify_status_from_playback(
                spotify,
                &playback,
                granted_scopes,
                "Spotify is connected.".to_string(),
                fresh_playback,
            )?;
            maybe_enrich_idle_status(spotify, &mut status, fresh_playback);
            Ok(status)
        }
        Err(err) => {
            if let Some(playback) = read_playback_cache_stale(spotify) {
                let message = format!("{err} Showing last known playback.");
                let mut status = build_spotify_status_from_playback(
                    spotify,
                    &playback,
                    granted_scopes,
                    message,
                    false,
                )?;
                maybe_enrich_idle_status(spotify, &mut status, fresh_playback);
                Ok(status)
            } else if let Some(display) = idle_playback_display(spotify, fresh_playback) {
                let mut status = SpotifyStatus {
                    is_configured: true,
                    is_authenticated: true,
                    has_active_device: false,
                    active_device_name: None,
                    current_track_name: None,
                    current_artist_name: None,
                    current_cover_art_url: None,
                    current_album_name: None,
                    progress_ms: None,
                    duration_ms: None,
                    playback_state: "stopped".to_string(),
                    is_playing: false,
                    current_volume_percent: None,
                    current_item_type: None,
                    current_item_id: None,
                    is_current_track_saved: None,
                    is_shuffle: false,
            current_playlist_id: None,
            current_track_in_owned_playlist: false,
                    granted_scopes,
                    uses_web_api: true,
                    next_track_preview: None,
                    prev_track_preview: None,
                    message: err,
                };
                apply_idle_playback(&mut status, &display);
                Ok(status)
            } else {
                Ok(SpotifyStatus {
                    is_configured: true,
                    is_authenticated: true,
                    has_active_device: false,
                    active_device_name: None,
                    current_track_name: None,
                    current_artist_name: None,
                    current_cover_art_url: None,
                    current_album_name: None,
                    progress_ms: None,
                    duration_ms: None,
                    playback_state: "stopped".to_string(),
                    is_playing: false,
                    current_volume_percent: None,
                    current_item_type: None,
                    current_item_id: None,
                    is_current_track_saved: None,
                    is_shuffle: false,
            current_playlist_id: None,
            current_track_in_owned_playlist: false,
                    granted_scopes,
                    uses_web_api: true,
                    next_track_preview: None,
                    prev_track_preview: None,
                    message: err,
                })
            }
        }
    }
}

fn build_spotify_status_from_playback(
    spotify: &SpotifyState,
    playback: &PlaybackSummary,
    granted_scopes: Vec<String>,
    mut message: String,
    fresh_playback: bool,
) -> Result<SpotifyStatus, String> {
    if is_playback_read_rate_limited(spotify) {
        message.push_str(" Playback reads are temporarily rate-limited.");
    }

    let is_current_track_saved = if playback.item_type.as_deref() == Some("track") {
        if has_scope(spotify, "user-library-read")? {
            playback
                .item_id
                .as_deref()
                .map(|track_id| resolve_display_saved_state(spotify, track_id, fresh_playback))
                .unwrap_or(None)
        } else {
            message =
                "Spotify is connected. Reconnect Spotify to enable saved-track status.".to_string();
            None
        }
    } else {
        None
    };

    Ok(SpotifyStatus {
        is_configured: true,
        is_authenticated: true,
        has_active_device: true,
        active_device_name: Some(playback.device_name.clone()),
        current_track_name: playback.item_name.clone(),
        current_artist_name: playback.artist_name.clone(),
        current_cover_art_url: playback.cover_art_url.clone(),
        current_album_name: playback.album_name.clone(),
        progress_ms: playback.progress_ms,
        duration_ms: playback.duration_ms,
        playback_state: if playback.is_playing {
            "playing".to_string()
        } else {
            "paused".to_string()
        },
        is_playing: playback.is_playing,
        current_volume_percent: Some(playback.volume_percent),
        current_item_type: playback.item_type.clone(),
        current_item_id: playback.item_id.clone(),
        is_current_track_saved,
        is_shuffle: playback.shuffle_state,
        current_playlist_id: playback.context_playlist_id.clone(),
        current_track_in_owned_playlist: web_current_track_in_owned_playlist(
            spotify,
            playback.context_playlist_id.as_deref(),
            playback.item_id.as_deref(),
        ),
        granted_scopes,
        uses_web_api: true,
        next_track_preview: next_preview_from_cache(spotify, playback.item_id.as_deref()),
        prev_track_preview: prev_preview_from_history(spotify, playback.item_id.as_deref()),
        message,
    })
}

pub fn has_saved_tokens(spotify: &SpotifyState) -> bool {
    spotify
        .tokens
        .lock()
        .ok()
        .map(|guard| guard.is_some())
        .unwrap_or(false)
}

pub fn disconnect(spotify: &SpotifyState) -> Result<(), String> {
    let config = spotify.config.lock().map_err(|e| e.to_string())?.clone();
    if let Some(path) = config.token_path {
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
    }

    {
        let mut tokens = spotify.tokens.lock().map_err(|e| e.to_string())?;
        *tokens = None;
    }
    {
        let mut pending = spotify.auth_session.lock().map_err(|e| e.to_string())?;
        *pending = None;
    }
    {
        let mut cache = spotify.playlist_cache.lock().map_err(|e| e.to_string())?;
        *cache = PlaylistCache::default();
    }
    crate::spotify_desktop::clear_credentials(spotify);

    Ok(())
}

pub fn start_auth_flow(spotify: &SpotifyState) -> Result<String, String> {
    let config = spotify.config.lock().map_err(|e| e.to_string())?.clone();
    if config.client_id.is_empty() {
        return Err(match config.auth_mode {
            SpotifyAuthMode::Official => {
                "Official Spotify desktop login is not configured.".to_string()
            }
            SpotifyAuthMode::Custom => {
                "Save your Spotify Client ID in Settings, or switch to Spotify desktop login."
                    .to_string()
            }
        });
    }

    let state = random_string(24);
    let code_verifier = random_string(96);
    let code_challenge = build_code_challenge(&code_verifier);

    {
        let mut pending = spotify.auth_session.lock().map_err(|e| e.to_string())?;
        *pending = Some(PendingAuth {
            state: state.clone(),
            code_verifier,
        });
    }

    let mut url = Url::parse(SPOTIFY_AUTHORIZE_URL).map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("client_id", &config.client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &config.redirect_uri)
        .append_pair("scope", oauth_scopes(config.auth_mode))
        .append_pair("state", &state)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", &code_challenge)
        .append_pair("show_dialog", "true");

    Ok(url.to_string())
}

pub fn complete_auth_via_callback(spotify: &SpotifyState) -> Result<(), String> {
    let listener = bind_auth_callback(spotify)?;
    complete_auth_with_listener(spotify, listener)
}

/// Reserve the callback port before opening the browser.
pub fn bind_auth_callback(spotify: &SpotifyState) -> Result<TcpListener, String> {
    let config = spotify.config.lock().map_err(|e| e.to_string())?.clone();
    let redirect_uri = Url::parse(&config.redirect_uri).map_err(|e| e.to_string())?;
    let host = redirect_uri
        .host_str()
        .ok_or_else(|| "SPOTIFY_REDIRECT_URI must include a host".to_string())?;
    let port = redirect_uri
        .port_or_known_default()
        .ok_or_else(|| "SPOTIFY_REDIRECT_URI must include a port".to_string())?;
    let listener = TcpListener::bind((host, port)).map_err(|e| e.to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    listener
        .set_ttl(64)
        .map_err(|e| e.to_string())?;

    Ok(listener)
}

pub fn complete_auth_with_listener(
    spotify: &SpotifyState,
    listener: TcpListener,
) -> Result<(), String> {
    let config = spotify.config.lock().map_err(|e| e.to_string())?.clone();
    let expected_path = Url::parse(&config.redirect_uri)
        .map_err(|e| e.to_string())?
        .path()
        .to_string();
    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    let (mut stream, _) = loop {
        match listener.accept() {
            Ok(connection) => break connection,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return Err("Spotify sign-in timed out. Please try again.".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error.to_string()),
        }
    };
    stream.set_nonblocking(false).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| e.to_string())?;

    let mut request = [0_u8; 4096];
    let bytes_read = stream.read(&mut request).map_err(|e| e.to_string())?;
    let request_text = String::from_utf8_lossy(&request[..bytes_read]).to_string();
    let request_line = request_text
        .lines()
        .next()
        .ok_or_else(|| "Missing HTTP request line from Spotify callback".to_string())?;
    let path_with_query = request_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| "Missing callback path from Spotify redirect".to_string())?;

    let callback_url =
        Url::parse(&format!("http://localhost{}", path_with_query)).map_err(|e| e.to_string())?;
    if callback_url.path() != expected_path {
        write_html_response(&mut stream, false, "Unexpected callback path")?;
        return Err("Spotify callback path did not match redirect URI".to_string());
    }

    let code = callback_url
        .query_pairs()
        .find_map(|(k, v)| (k == "code").then(|| v.to_string()));
    let returned_state = callback_url
        .query_pairs()
        .find_map(|(k, v)| (k == "state").then(|| v.to_string()));
    let error = callback_url
        .query_pairs()
        .find_map(|(k, v)| (k == "error").then(|| v.to_string()));

    if let Some(error) = error {
        write_html_response(&mut stream, false, "Spotify authorization failed")?;
        return Err(format!("Spotify authorization error: {}", error));
    }

    let code = code.ok_or_else(|| "Spotify callback did not include an authorization code".to_string())?;
    let returned_state =
        returned_state.ok_or_else(|| "Spotify callback did not include a state value".to_string())?;

    let pending = spotify
        .auth_session
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "Spotify authorization session was not initialized".to_string())?;

    if pending.state != returned_state {
        write_html_response(&mut stream, false, "Spotify authorization state mismatch")?;
        return Err("Spotify callback state did not match the pending auth session".to_string());
    }

    let client = Client::new();
    let response = client
        .post(SPOTIFY_TOKEN_URL)
        .form(&[
            ("client_id", config.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", config.redirect_uri.as_str()),
            ("code_verifier", pending.code_verifier.as_str()),
        ])
        .send()
        .map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        write_html_response(&mut stream, false, "Spotify token exchange failed")?;
        return Err(format!("Spotify token exchange failed: {} {}", status, body));
    }

    let token_response: TokenResponse = response.json().map_err(|e| e.to_string())?;
    let tokens = tokens_from_response(token_response, None)?;
    persist_tokens(spotify, tokens)?;
    clear_pending_auth(spotify)?;
    write_html_response(&mut stream, true, "Spotify connected. You can close this tab now.")?;
    if uses_web_api(spotify) {
        if let Err(err) = list_playlists(spotify, 0, 50) {
            log::info!("Spotify playlist cache warm after login skipped: {err}");
        }
    } else {
        crate::spotify_desktop::clear_credentials(spotify);
        if let Err(err) = crate::spotify_desktop::ensure_session(spotify) {
            log::info!("Spotify desktop session after login skipped: {err}");
        }
        if let Err(err) = crate::spotify_desktop::list_playlists(spotify, 0, 50) {
            log::info!("Spotify desktop playlist cache warm after login skipped: {err}");
        }
    }
    Ok(())
}

pub fn toggle_current_track_saved(spotify: &SpotifyState) -> Result<bool, String> {
    if !uses_web_api(spotify) {
        let (item_id, item_type) = official_current_track(spotify)?;
        ensure_official_track_like(&item_type)?;
        let already_saved =
            resolve_official_saved_state(spotify, &item_id, true).unwrap_or(false);
        return apply_official_track_saved_state(spotify, &item_id, !already_saved);
    }
    ensure_scope(spotify, "user-library-modify")?;
    let playback = get_playback_for_mutation(spotify)?;
    let item_id = playback
        .item_id
        .ok_or_else(|| "Spotify has no current item to save".to_string())?;
    let item_type = playback
        .item_type
        .clone()
        .unwrap_or_else(|| "track".to_string());
    if item_type != "track" {
        return Err(format!(
            "Spotify like/dislike currently supports tracks only, but the active item type is '{}'",
            item_type
        ));
    }

    let already_saved = resolve_saved_track_state(spotify, &item_id);
    apply_track_saved_state(spotify, &item_id, !already_saved)
}

pub fn set_current_track_saved(
    spotify: &SpotifyState,
    should_save: bool,
) -> Result<bool, String> {
    if !uses_web_api(spotify) {
        let (item_id, item_type) = official_current_track(spotify)?;
        ensure_official_track_like(&item_type)?;
        return apply_official_track_saved_state(spotify, &item_id, should_save);
    }
    ensure_scope(spotify, "user-library-modify")?;
    let (item_id, item_type) = match cached_playback_item_id(spotify) {
        Some(item_id) => (item_id, "track".to_string()),
        None => {
            let playback = get_playback_for_mutation(spotify)?;
            let item_id = playback
                .item_id
                .ok_or_else(|| "Spotify has no current item to save".to_string())?;
            let item_type = playback
                .item_type
                .clone()
                .unwrap_or_else(|| "track".to_string());
            (item_id, item_type)
        }
    };
    if item_type != "track" {
        return Err(format!(
            "Spotify like/dislike currently supports tracks only, but the active item type is '{}'",
            item_type
        ));
    }

    apply_track_saved_state(spotify, &item_id, should_save)
}

fn apply_track_saved_state(
    spotify: &SpotifyState,
    item_id: &str,
    should_save: bool,
) -> Result<bool, String> {
    log::info!(
        "Spotify: attempting track library update for item_id='{}' should_save='{}'",
        item_id,
        should_save
    );

    let item_uri = library_track_uri(item_id);
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;

    match update_track_saved_state(spotify, &client, &access_token, item_id, &item_uri, should_save) {
        Ok(()) => {
            set_saved_track_cache(spotify, item_id, should_save);
            clear_scope_rate_limit(spotify, RateLimitScope::Library);
            log::info!(
                "Spotify: current track is now {} the library",
                if should_save {
                    "saved to"
                } else {
                    "removed from"
                }
            );
            Ok(should_save)
        }
        Err(err) => {
            log::warn!(
                "Spotify track library update failed for item_id='{}' should_save='{}': {}",
                item_id,
                should_save,
                err
            );
            Err(err)
        }
    }
}

fn library_update_error(
    track_id: &str,
    track_uri: &str,
    should_save: bool,
    status_code: u16,
    body: &str,
) -> String {
    format!(
        "Spotify track library update failed for track_id='{}' track_uri='{}' should_save='{}': {} {}",
        track_id, track_uri, should_save, status_code, body
    )
}

fn send_library_update_once(
    client: &Client,
    access_token: &str,
    track_uri: &str,
    should_save: bool,
) -> Result<reqwest::blocking::Response, String> {
    let response = send_library_track_update(client, access_token, track_uri, should_save)?;
    if response.status().is_success() {
        return Ok(response);
    }
    if response.status().as_u16() == 400 || response.status().as_u16() == 404 {
        return send_library_track_update_json(client, access_token, track_uri, should_save);
    }
    Ok(response)
}

fn update_track_saved_state(
    spotify: &SpotifyState,
    client: &Client,
    access_token: &str,
    track_id: &str,
    track_uri: &str,
    should_save: bool,
) -> Result<(), String> {
    wait_for_scope_rate_limit(spotify, RateLimitScope::Library, Some(SPOTIFY_MAX_RETRY_WAIT));

    let response = send_library_update_once(client, access_token, track_uri, should_save)?;
    if response.status().is_success() {
        return Ok(());
    }

    let status_code = response.status().as_u16();
    if status_code == 429 {
        apply_scope_rate_limit_from_response(spotify, RateLimitScope::Library, &response);
        let _body = response.text().unwrap_or_default();
        log::info!(
            "Spotify library update rate-limited; retrying once after Retry-After for track_id='{}'",
            track_id
        );
        wait_for_scope_rate_limit(spotify, RateLimitScope::Library, Some(SPOTIFY_MAX_RETRY_WAIT));

        let retry = send_library_update_once(client, access_token, track_uri, should_save)?;
        if retry.status().is_success() {
            return Ok(());
        }
        let retry_status = retry.status().as_u16();
        if retry_status == 429 {
            apply_scope_rate_limit_from_response(spotify, RateLimitScope::Library, &retry);
        }
        let retry_body = retry.text().unwrap_or_default();
        return Err(library_update_error(
            track_id,
            track_uri,
            should_save,
            retry_status,
            &retry_body,
        ));
    }

    let body = response.text().unwrap_or_default();
    Err(library_update_error(
        track_id,
        track_uri,
        should_save,
        status_code,
        &body,
    ))
}

fn send_library_track_update(
    client: &Client,
    access_token: &str,
    track_uri: &str,
    should_save: bool,
) -> Result<reqwest::blocking::Response, String> {
    let request = if should_save {
        client
            .put(SPOTIFY_LIBRARY_URL)
            .bearer_auth(access_token)
            .query(&[("uris", track_uri)])
            .body("")
    } else {
        client
            .delete(SPOTIFY_LIBRARY_URL)
            .bearer_auth(access_token)
            .query(&[("uris", track_uri)])
            .body("")
    };
    request
        .send()
        .map_err(|e| format!("Spotify /me/library request failed: {}", e))
}

fn send_library_track_update_json(
    client: &Client,
    access_token: &str,
    track_uri: &str,
    should_save: bool,
) -> Result<reqwest::blocking::Response, String> {
    let body = serde_json::to_string(&LibraryUrisBody {
        uris: vec![track_uri.to_string()],
    })
    .map_err(|e| e.to_string())?;
    let request = if should_save {
        client
            .put(SPOTIFY_LIBRARY_URL)
            .bearer_auth(access_token)
            .header("Content-Type", "application/json")
            .body(body)
    } else {
        client
            .delete(SPOTIFY_LIBRARY_URL)
            .bearer_auth(access_token)
            .header("Content-Type", "application/json")
            .body(body)
    };
    request
        .send()
        .map_err(|e| format!("Spotify /me/library JSON request failed: {}", e))
}

fn official_current_track(spotify: &SpotifyState) -> Result<(String, String), String> {
    if let Some(remote) = remote_playback_cached(spotify) {
        if let Some(item_id) = remote.item_id.filter(|id| !id.is_empty()) {
            return Ok((item_id, remote.item_type.unwrap_or_else(|| "track".to_string())));
        }
    }
    let playback = crate::spotify_desktop::playback_snapshot(spotify);
    let item_id = playback
        .item_id
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "Spotify has no current item to save".to_string())?;
    let item_type = playback
        .item_type
        .unwrap_or_else(|| "track".to_string());
    Ok((item_id, item_type))
}

fn ensure_official_track_like(item_type: &str) -> Result<(), String> {
    if item_type == "track" {
        Ok(())
    } else {
        Err(format!(
            "Spotify like/dislike currently supports tracks only, but the active item type is '{item_type}'"
        ))
    }
}

fn apply_official_track_saved_state(
    spotify: &SpotifyState,
    item_id: &str,
    should_save: bool,
) -> Result<bool, String> {
    log::info!(
        "Spotify desktop: attempting liked-songs update for item_id='{item_id}' should_save='{should_save}'"
    );
    crate::spotify_desktop::set_track_saved(spotify, item_id, should_save)?;
    set_saved_track_cache(spotify, item_id, should_save);
    publish_status(spotify);
    Ok(should_save)
}

fn resolve_official_saved_state(
    spotify: &SpotifyState,
    track_id: &str,
    force_refresh: bool,
) -> Option<bool> {
    if !force_refresh {
        if let Some(saved) = stale_cached_saved_track_state(spotify, track_id) {
            return Some(saved);
        }

        {
            let cache = spotify.saved_track_cache.lock().unwrap();
            if cache.saved_lookup_track_id.as_deref() == Some(track_id) {
                return cache.saved;
            }
        }
    }

    match crate::spotify_desktop::is_track_saved(spotify, track_id) {
        Ok(Some(saved)) => {
            set_saved_track_cache(spotify, track_id, saved);
            return Some(saved);
        }
        Ok(None) => {}
        Err(err) => {
            log::debug!("Spotify desktop liked-songs lookup skipped: {err}");
        }
    }

    if has_scope(spotify, "user-library-read").unwrap_or(false) {
        return resolve_display_saved_state(spotify, track_id, true);
    }

    mark_saved_lookup_attempted(spotify, track_id);
    None
}

fn resolve_saved_track_state(spotify: &SpotifyState, track_id: &str) -> bool {
    match get_track_saved_state(spotify, Some(track_id), false) {
        Ok(Some(saved)) => saved,
        _ => stale_cached_saved_track_state(spotify, track_id).unwrap_or(false),
    }
}

fn stale_cached_saved_track_state(spotify: &SpotifyState, track_id: &str) -> Option<bool> {
    let cache = spotify.saved_track_cache.lock().unwrap();
    if cache.track_id.as_deref() == Some(track_id) {
        cache.saved
    } else {
        None
    }
}

fn mark_saved_lookup_attempted(spotify: &SpotifyState, track_id: &str) {
    let mut cache = spotify.saved_track_cache.lock().unwrap();
    cache.saved_lookup_track_id = Some(track_id.to_string());
}

fn resolve_display_saved_state(
    spotify: &SpotifyState,
    track_id: &str,
    allow_network_fetch: bool,
) -> Option<bool> {
    if let Some(saved) = stale_cached_saved_track_state(spotify, track_id) {
        return Some(saved);
    }

    {
        let cache = spotify.saved_track_cache.lock().unwrap();
        if cache.saved_lookup_track_id.as_deref() == Some(track_id) {
            return cache.saved;
        }
    }

    if !allow_network_fetch || is_library_rate_limited(spotify) {
        return stale_cached_saved_track_state(spotify, track_id);
    }

    match fetch_track_saved_state(spotify, track_id) {
        Ok(saved) => {
            mark_saved_lookup_attempted(spotify, track_id);
            if let Some(value) = saved {
                set_saved_track_cache(spotify, track_id, value);
            }
            saved
        }
        Err(err) => {
            mark_saved_lookup_attempted(spotify, track_id);
            log::warn!("Spotify saved-state check unavailable: {}", err);
            stale_cached_saved_track_state(spotify, track_id)
        }
    }
}

fn cached_saved_track_state(
    spotify: &SpotifyState,
    cache: &SavedTrackCache,
    track_id: &str,
) -> Option<bool> {
    if cache.track_id.as_deref() != Some(track_id) {
        return None;
    }
    let saved = cache.saved?;
    let fresh = cache
        .checked_at
        .map(|checked_at| {
            SystemTime::now()
                .duration_since(checked_at)
                .unwrap_or_default()
                < SAVED_TRACK_CACHE_TTL
        })
        .unwrap_or(false);
    if fresh || is_library_rate_limited(spotify) {
        Some(saved)
    } else {
        None
    }
}

fn set_saved_track_cache(spotify: &SpotifyState, track_id: &str, saved: bool) {
    let mut cache = spotify.saved_track_cache.lock().unwrap();
    cache.track_id = Some(track_id.to_string());
    cache.saved = Some(saved);
    cache.checked_at = Some(SystemTime::now());
    cache.saved_lookup_track_id = Some(track_id.to_string());
}

pub fn get_track_saved_state(
    spotify: &SpotifyState,
    track_id: Option<&str>,
    force_refresh: bool,
) -> Result<Option<bool>, String> {
    let Some(track_id) = track_id else {
        return Ok(None);
    };

    if !force_refresh {
        let cache = spotify.saved_track_cache.lock().unwrap();
        if let Some(saved) = cached_saved_track_state(spotify, &cache, track_id) {
            return Ok(Some(saved));
        }
        if is_library_rate_limited(spotify) {
            return Ok(cache
                .track_id
                .as_deref()
                .filter(|id| *id == track_id)
                .and_then(|_| cache.saved));
        }
    } else if is_library_rate_limited(spotify) {
        return Ok(stale_cached_saved_track_state(spotify, track_id));
    }

    match fetch_track_saved_state(spotify, track_id) {
        Ok(saved) => {
            if let Some(value) = saved {
                set_saved_track_cache(spotify, track_id, value);
            }
            Ok(saved)
        }
        Err(err) => {
            if let Some(saved) = stale_cached_saved_track_state(spotify, track_id) {
                return Ok(Some(saved));
            }
            Err(err)
        }
    }
}

fn fetch_track_saved_state(spotify: &SpotifyState, track_id: &str) -> Result<Option<bool>, String> {
    ensure_library_read_available(spotify)?;

    let access_token = get_access_token(spotify)?;
    let track_uri = library_track_uri(track_id);
    let client = spotify_http_client()?;
    let response = client
        .get(SPOTIFY_LIBRARY_CONTAINS_URL)
        .bearer_auth(&access_token)
        .query(&[("uris", track_uri.as_str())])
        .send()
        .map_err(|e| format!("Spotify saved-track check request failed: {}", e))?;

    if response.status().is_success() {
        let values: Vec<bool> = response.json().map_err(|e| e.to_string())?;
        return Ok(values.into_iter().next());
    }

    let status = response.status();
    apply_scope_rate_limit_from_response(spotify, RateLimitScope::Library, &response);
    let body = response.text().unwrap_or_default();
    Err(format!(
        "Spotify saved-track check failed for track_id='{}' track_uri='{}': {} {}",
        track_id, track_uri, status, body
    ))
}

pub fn adjust_volume(spotify: &SpotifyState, delta: i32) -> Result<u8, String> {
    if !uses_web_api(spotify) && remote_playback_cached(spotify).is_none() {
        return crate::spotify_desktop::adjust_volume(spotify, delta);
    }
    let playback = get_playback_for_mutation(spotify)?;
    let device_id = playback.device_id;
    let current = playback.volume_percent as i32;
    let next_volume = (current + delta).clamp(0, 100) as u8;
    set_volume(spotify, next_volume, Some(device_id))
}

pub fn set_volume(spotify: &SpotifyState, volume_percent: u8, device_id: Option<String>) -> Result<u8, String> {
    if !uses_web_api(spotify) && remote_playback_cached(spotify).is_none() {
        return crate::spotify_desktop::set_volume(spotify, volume_percent);
    }
    let device_id = match device_id {
        Some(id) => id,
        None => get_playback_for_mutation(spotify)?.device_id,
    };
    let access_token = get_access_token(spotify)?;

    let client = spotify_http_client()?;
    let response = client
        .put(SPOTIFY_SET_VOLUME_URL)
        .bearer_auth(access_token)
        .query(&[
            ("volume_percent", volume_percent.to_string()),
            ("device_id", device_id),
        ])
        .body("")
        .send()
        .map_err(|e| e.to_string())?;

    if response.status().is_success() {
        update_playback_cache_fields(spotify, |summary| {
            summary.volume_percent = volume_percent;
        });
        if uses_web_api(spotify) {
            // Another device's volume must not become AstroDeck's own default.
            persist_volume(spotify, volume_percent);
        }
        Ok(volume_percent)
    } else {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        Err(format!("Spotify volume update failed: {} {}", status, body))
    }
}

pub fn seek(spotify: &SpotifyState, position_ms: u64) -> Result<(), String> {
    if !uses_web_api(spotify) && remote_playback_cached(spotify).is_none() {
        return crate::spotify_desktop::seek(spotify, position_ms);
    }
    let playback = get_playback_for_mutation(spotify)?;
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let response = client
        .put(SPOTIFY_SEEK_URL)
        .bearer_auth(access_token)
        .query(&[
            ("position_ms", position_ms.to_string()),
            ("device_id", playback.device_id),
        ])
        .body("")
        .send()
        .map_err(|e| e.to_string())?;

    if response.status().is_success() {
        update_playback_cache_fields(spotify, |summary| {
            summary.progress_ms = Some(position_ms);
        });
        Ok(())
    } else {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        Err(format!("Spotify seek failed: {} {}", status, body))
    }
}

pub fn get_current_playback(spotify: &SpotifyState) -> Result<PlaybackSummary, String> {
    get_current_playback_with_refresh(spotify, false)
}

pub fn refresh_current_playback(spotify: &SpotifyState) -> Result<PlaybackSummary, String> {
    get_current_playback_with_refresh(spotify, true)
}

fn get_current_playback_with_refresh(
    spotify: &SpotifyState,
    force_refresh: bool,
) -> Result<PlaybackSummary, String> {
    if !force_refresh {
        if let Some(cached) = read_playback_cache(spotify, PLAYBACK_CACHE_TTL) {
            return Ok(cached);
        }
    }

    if !is_playback_read_rate_limited(spotify) {
        match fetch_current_playback(spotify) {
            Ok(summary) => return Ok(summary),
            Err(err) => {
                if let Some(cached) = read_playback_cache_stale(spotify) {
                    return Ok(cached);
                }
                return Err(err);
            }
        }
    }

    read_playback_cache_stale(spotify).ok_or_else(|| {
        let seconds = scope_rate_limit_wait_remaining(spotify, RateLimitScope::PlaybackRead)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        format!(
            "{} Retry again in ~{} seconds.",
            scope_rate_limited_error(RateLimitScope::PlaybackRead),
            seconds
        )
    })
}

fn fetch_current_playback(spotify: &SpotifyState) -> Result<PlaybackSummary, String> {
    ensure_playback_read_available(spotify)?;
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let response = client
        .get(SPOTIFY_CURRENT_PLAYBACK_URL)
        .bearer_auth(&access_token)
        .send()
        .map_err(|e| e.to_string())?;

    if response.status().as_u16() == 204 {
        if !uses_web_api(spotify) {
            // Desktop-login mode only mirrors a device that is playing right now, so forget the old one.
            let mut cache = spotify.playback_cache.lock().unwrap();
            cache.summary = None;
            cache.fetched_at = None;
            cache.empty_at = Some(SystemTime::now());
        }
        return Err("Spotify has no active playback device right now.".to_string());
    }

    if !response.status().is_success() {
        let status = response.status();
        apply_scope_rate_limit_from_response(spotify, RateLimitScope::PlaybackRead, &response);
        let body = response.text().unwrap_or_default();
        return Err(format!("Spotify playback query failed: {} {}", status, body));
    }

    clear_scope_rate_limit(spotify, RateLimitScope::PlaybackRead);

    let playback: PlaybackResponse = response.json().map_err(|e| e.to_string())?;
    let device_id = playback
        .device
        .id
        .ok_or_else(|| "Spotify playback did not expose an active device id".to_string())?;

    let summary = PlaybackSummary {
        device_id,
        device_name: playback.device.name,
        is_playing: playback.is_playing,
        volume_percent: playback.device.volume_percent.unwrap_or(0),
        item_id: playback.item.as_ref().and_then(|item| item.id.clone()),
        item_type: playback.item.as_ref().map(|item| item.item_type.clone()),
        item_name: playback.item.as_ref().map(|item| item.name.clone()),
        artist_name: playback
            .item
            .as_ref()
            .and_then(|item| item.artists.first().map(|artist| artist.name.clone())),
        album_name: playback
            .item
            .as_ref()
            .and_then(|item| item.album.as_ref().and_then(|album| album.name.clone())),
        cover_art_url: playback.item.as_ref().and_then(playback_item_image_url),
        progress_ms: playback.progress_ms,
        duration_ms: playback
            .item
            .as_ref()
            .and_then(|item| item.duration_ms),
        shuffle_state: playback.shuffle_state,
        context_playlist_id: playback.context.as_ref().and_then(|context| {
            let uri = context.uri.as_deref()?;
            match context.context_type.as_deref() {
                Some("playlist") => uri.strip_prefix("spotify:playlist:").map(str::to_string),
                Some("collection") => Some(LIKED_SONGS_ID.to_string()),
                _ => None,
            }
        }),
    };
    Ok(store_playback_from_api(spotify, &summary))
}

/// In desktop-login mode AstroDeck is itself a player, but music can also be playing on another
/// Spotify device (the Spotify app on this PC, a phone). This says whether that device should be
/// the one shown and controlled: it is when it is playing, or when AstroDeck has nothing of its own.
fn prefer_remote(spotify: &SpotifyState, remote: &PlaybackSummary) -> bool {
    if remote.device_name == crate::spotify_desktop::OFFICIAL_DEVICE_NAME {
        return false;
    }
    let local = crate::spotify_desktop::playback_snapshot(spotify);
    if local.is_playing {
        return false;
    }
    remote.is_playing || local.track_name.is_none()
}

/// Cached view of playback on another device, without asking Spotify.
pub(crate) fn remote_playback_cached(spotify: &SpotifyState) -> Option<PlaybackSummary> {
    if uses_web_api(spotify) {
        return None;
    }
    read_playback_cache_stale(spotify).filter(|remote| prefer_remote(spotify, remote))
}

/// Playback on another Spotify device, refreshed from Spotify at most every few seconds
/// (or right away when `fresh`). `None` when nothing else is active or AstroDeck should win.
fn remote_playback(spotify: &SpotifyState, fresh: bool) -> Option<PlaybackSummary> {
    if uses_web_api(spotify) || !has_scope(spotify, "user-read-playback-state").unwrap_or(false) {
        return None;
    }
    if !fresh {
        if let Some(cached) = read_playback_cache(spotify, REMOTE_PLAYBACK_TTL) {
            return Some(cached).filter(|remote| prefer_remote(spotify, remote));
        }
        let recently_empty = spotify
            .playback_cache
            .lock()
            .unwrap()
            .empty_at
            .is_some_and(|at| at.elapsed().unwrap_or(Duration::MAX) < REMOTE_EMPTY_TTL);
        if recently_empty {
            return None;
        }
    }
    match refresh_current_playback(spotify) {
        Ok(remote) => Some(remote).filter(|remote| prefer_remote(spotify, remote)),
        Err(_) => {
            spotify.playback_cache.lock().unwrap().empty_at = Some(SystemTime::now());
            None
        }
    }
}

/// Play/pause, next or previous on the other Spotify device, if that is what is being shown.
/// `None` means AstroDeck's own player should handle the command.
pub fn try_remote_transport(spotify: &SpotifyState, command: &str) -> Option<Result<(), String>> {
    let remote = remote_playback(spotify, false)?;
    Some(send_remote_transport(spotify, command, &remote))
}

/// Control the active device using the API for custom login, or the desktop player otherwise.
pub fn transport(spotify: &SpotifyState, command: &str) -> Result<(), String> {
    if !matches!(command, "togglePlay" | "nextTrack" | "prevTrack") {
        return Err(format!("Unknown Spotify player command: {command}"));
    }
    if uses_web_api(spotify) {
        let remote = get_playback_for_mutation(spotify)?;
        return send_remote_transport(spotify, command, &remote);
    }
    if let Some(result) = try_remote_transport(spotify, command) {
        return result;
    }
    crate::spotify_desktop::handle_transport(spotify, command)
}

fn send_remote_transport(
    spotify: &SpotifyState,
    command: &str,
    remote: &PlaybackSummary,
) -> Result<(), String> {
    let (post, url) = match command {
        "togglePlay" if remote.is_playing => (false, SPOTIFY_PAUSE_URL),
        "togglePlay" => (false, SPOTIFY_PLAY_URL),
        "nextTrack" => (true, SPOTIFY_NEXT_URL),
        "prevTrack" => (true, SPOTIFY_PREVIOUS_URL),
        other => return Err(format!("Unknown Spotify player command: {other}")),
    };
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let request = if post { client.post(url) } else { client.put(url) };
    let response = request
        .bearer_auth(access_token)
        .query(&[("device_id", remote.device_id.as_str())])
        .body("")
        .send()
        .map_err(|e| format!("Spotify {command} request failed: {e}"))?;

    let status = response.status();
    if status.is_success() || status.as_u16() == 204 {
        if command == "togglePlay" {
            let playing = !remote.is_playing;
            update_playback_cache_fields(spotify, |summary| summary.is_playing = playing);
        } else {
            // The track changes a moment after Spotify accepts the skip; ask again for it.
            invalidate_playback_cache(spotify);
            invalidate_queue_cache(spotify);
        }
        log::info!("Spotify: {command} on {}", remote.device_name);
        return Ok(());
    }
    let body = response.text().unwrap_or_default();
    Err(match status.as_u16() {
        403 => format!("{} would not accept that command (Spotify Premium is required).", remote.device_name),
        404 => "Spotify has no active device to control.".to_string(),
        _ => format!("Spotify {command} failed: {status} {body}"),
    })
}

pub fn toggle_shuffle(spotify: &SpotifyState) -> Result<bool, String> {
    if !uses_web_api(spotify) && remote_playback_cached(spotify).is_none() {
        return crate::spotify_desktop::toggle_shuffle(spotify);
    }
    let playback = get_playback_for_mutation(spotify)?;
    let next_state = !playback.shuffle_state;
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let response = client
        .put(SPOTIFY_SHUFFLE_URL)
        .bearer_auth(access_token)
        .query(&[
            ("state", next_state.to_string()),
            ("device_id", playback.device_id),
        ])
        .body("")
        .send()
        .map_err(|e| e.to_string())?;

    if response.status().is_success() {
        update_playback_cache_fields(spotify, |summary| {
            summary.shuffle_state = next_state;
        });
        invalidate_queue_cache(spotify);
        maybe_refresh_queue_cache(spotify, true);
        Ok(next_state)
    } else {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        Err(format!("Spotify shuffle update failed: {} {}", status, body))
    }
}

/// What plays now and next. AstroDeck's own player shows its whole queue and can edit it; music
/// on another device shows Spotify's queue, which the Web API only lets apps read.
pub fn get_queue(
    spotify: &SpotifyState,
    offset: u32,
    limit: u32,
) -> Result<SpotifyQueueView, String> {
    if !uses_web_api(spotify) && remote_playback_cached(spotify).is_none() {
        return crate::spotify_desktop::queue_view(spotify, offset as usize, limit as usize);
    }
    let current = read_playback_cache_stale(spotify);
    let (up_next, message) = match fetch_playback_queue(spotify) {
        Ok(items) => {
            let items = dedupe_queue_previews(items);
            let mut cache = spotify.queue_cache.lock().unwrap();
            cache.up_next = items.clone();
            cache.fetched_at = Some(SystemTime::now());
            (items, None)
        }
        Err(err) => {
            log::debug!("Spotify queue read failed: {err}");
            let cached = spotify.queue_cache.lock().unwrap().up_next.clone();
            let message = if has_scope(spotify, "user-read-playback-state").unwrap_or(false) {
                "Spotify's queue could not be loaded right now.".to_string()
            } else {
                "Reconnect Spotify in Settings to see this device's queue.".to_string()
            };
            (cached, Some(message))
        }
    };
    let current_id = current.as_ref().and_then(|summary| summary.item_id.clone());
    let up_next: Vec<TrackPreview> = up_next
        .into_iter()
        .skip_while(|track| Some(&track.item_id) == current_id.as_ref())
        .collect();
    let total = up_next.len() as u32;
    let device = current
        .as_ref()
        .map(|summary| summary.device_name.clone())
        .unwrap_or_else(|| "the Spotify app".to_string());
    Ok(SpotifyQueueView {
        context_uri: None,
        context_name: None,
        current: current.as_ref().and_then(playback_summary_to_preview),
        up_next: up_next
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect(),
        total,
        offset,
        editable: false,
        message: message.or_else(|| {
            Some(format!(
                "Playing on {device}. Spotify only lets other apps read this queue, so reorder it there."
            ))
        }),
    })
}

fn queue_is_local(spotify: &SpotifyState) -> Result<(), String> {
    if uses_web_api(spotify) || remote_playback_cached(spotify).is_some() {
        return Err("Spotify only lets AstroDeck edit the queue of its own player.".to_string());
    }
    Ok(())
}

pub fn move_queue_item(
    spotify: &SpotifyState,
    from: usize,
    to: usize,
    item_id: &str,
) -> Result<(), String> {
    queue_is_local(spotify)?;
    crate::spotify_desktop::move_queue_item(spotify, from, to, item_id)
}

pub fn remove_queue_item(spotify: &SpotifyState, index: usize, item_id: &str) -> Result<(), String> {
    queue_is_local(spotify)?;
    crate::spotify_desktop::remove_queue_item(spotify, index, item_id)
}

pub fn play_queue_item(spotify: &SpotifyState, index: usize, item_id: &str) -> Result<(), String> {
    queue_is_local(spotify)?;
    crate::spotify_desktop::play_queue_item(spotify, index, item_id)
}

fn playlist_context_uri(id_or_uri: &str) -> Result<String, String> {
    let trimmed = id_or_uri.trim();
    if trimmed.is_empty() {
        return Err("Playlist id is required".to_string());
    }
    if trimmed.starts_with("spotify:playlist:") {
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("spotify:") {
        return Err(format!("Unsupported Spotify URI for playlist play: {trimmed}"));
    }
    Ok(format!("spotify:playlist:{trimmed}"))
}

fn playlist_wait_error(seconds: u64, cached: bool) -> String {
    if cached {
        format!(
            "Spotify is rate-limiting playlist reads. Showing saved playlists. Try refresh in about {seconds} seconds."
        )
    } else {
        format!(
            "Spotify is rate-limiting playlist reads. Try again in about {seconds} seconds."
        )
    }
}

fn read_playlist_cache(
    spotify: &SpotifyState,
    offset: u32,
    limit: u32,
    max_age: Duration,
) -> Option<SpotifyPlaylistPage> {
    let cache = spotify.playlist_cache.lock().unwrap();
    let page = cache.page.as_ref()?;
    if cache.offset != offset || cache.limit != limit {
        return None;
    }
    let fetched_at = cache.fetched_at?;
    let age = SystemTime::now()
        .duration_since(fetched_at)
        .unwrap_or(Duration::MAX);
    (age <= max_age).then(|| page.clone())
}

fn read_playlist_cache_stale(
    spotify: &SpotifyState,
    offset: u32,
    limit: u32,
) -> Option<SpotifyPlaylistPage> {
    let cache = spotify.playlist_cache.lock().unwrap();
    if cache.offset != offset || cache.limit != limit {
        return None;
    }
    cache.page.clone()
}

fn read_complete_playlist_cache(
    spotify: &SpotifyState,
    max_age: Duration,
) -> Option<SpotifyPlaylistPage> {
    let cache = spotify.playlist_cache.lock().unwrap();
    let page = cache.page.as_ref()?;
    let fetched_at = cache.fetched_at?;
    let age = SystemTime::now()
        .duration_since(fetched_at)
        .unwrap_or(Duration::MAX);
    (cache.offset == 0
        && page.next_offset.is_none()
        && page.items.len() as u32 == page.total
        && age <= max_age)
        .then(|| page.clone())
}

fn slice_playlist_page(
    complete: &SpotifyPlaylistPage,
    offset: u32,
    limit: u32,
) -> SpotifyPlaylistPage {
    let start = (offset as usize).min(complete.items.len());
    let end = start
        .saturating_add(limit as usize)
        .min(complete.items.len());
    SpotifyPlaylistPage {
        items: complete.items[start..end].to_vec(),
        offset,
        limit,
        total: complete.total,
        next_offset: (end < complete.items.len()).then_some(end as u32),
    }
}

fn store_playlist_cache(spotify: &SpotifyState, offset: u32, limit: u32, page: &SpotifyPlaylistPage) {
    let mut cache = spotify.playlist_cache.lock().unwrap();
    cache.offset = offset;
    cache.limit = limit;
    cache.page = Some(page.clone());
    cache.fetched_at = Some(SystemTime::now());
}

fn invalidate_playlist_cache(spotify: &SpotifyState) {
    let mut cache = spotify.playlist_cache.lock().unwrap();
    cache.page = None;
    cache.fetched_at = None;
}

fn playlists_rate_limited_error(spotify: &SpotifyState) -> String {
    let seconds = scope_rate_limit_wait_remaining(spotify, RateLimitScope::Playlists)
        .map(|duration| duration.as_secs().max(1))
        .unwrap_or(1);
    playlist_wait_error(seconds, false)
}

fn fetch_playlists_page(
    spotify: &SpotifyState,
    offset: u32,
    limit: u32,
) -> Result<SpotifyPlaylistPage, String> {
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let response = client
        .get(SPOTIFY_PLAYLISTS_URL)
        .bearer_auth(&access_token)
        .query(&[
            ("limit", limit.to_string()),
            ("offset", offset.to_string()),
            ("fields", SPOTIFY_PLAYLIST_FIELDS.to_string()),
        ])
        .send()
        .map_err(|e| format!("Spotify playlists request failed: {e}"))?;

    if response.status().as_u16() == 429 {
        apply_scope_rate_limit_from_response(spotify, RateLimitScope::Playlists, &response);
        return Err(playlists_rate_limited_error(spotify));
    }

    if !response.status().is_success() {
        let status = response.status();
        let backoff = retry_after_from_response(&response);
        let body = response.text().unwrap_or_default();
        if body.contains("API rate limit exceeded") {
            set_scope_rate_limit(spotify, RateLimitScope::Playlists, backoff);
            return Err(playlists_rate_limited_error(spotify));
        }
        return Err(format!("Spotify playlists query failed: {status} {body}"));
    }

    clear_scope_rate_limit(spotify, RateLimitScope::Playlists);
    let page: PlaylistsResponse = response.json().map_err(|e| e.to_string())?;
    let user_id = current_user_id(spotify).ok();
    let items = page
        .items
        .into_iter()
        .filter_map(|item| {
            let id = item.id?;
            let name = item.name.filter(|value| !value.is_empty())?;
            let owner_id = item.owner.as_ref().and_then(|owner| owner.id.clone());
            let owned = user_id
                .as_deref()
                .zip(owner_id.as_deref())
                .is_some_and(|(me, owner)| me == owner);
            Some(SpotifyPlaylist {
                uri: item
                    .uri
                    .unwrap_or_else(|| format!("spotify:playlist:{id}")),
                image_url: item.images.first().map(|image| image.url.clone()),
                track_count: item.tracks.map(|tracks| tracks.total).unwrap_or(0),
                owner_name: item.owner.and_then(|owner| owner.display_name),
                owned,
                id,
                name,
            })
        })
        .collect::<Vec<_>>();
    let fetched = items.len() as u32;
    let next_offset = (offset + fetched < page.total).then_some(offset + fetched);

    Ok(SpotifyPlaylistPage {
        items,
        offset: page.offset,
        limit: page.limit.max(limit),
        total: page.total,
        next_offset,
    })
}

/// Remembers a playlist started in AstroDeck so it moves to the top of the browser right away.
fn remember_played_playlist(spotify: &SpotifyState, playlist_id: &str) {
    let mut played = spotify.played_here.lock().unwrap();
    played.retain(|id| id != playlist_id);
    played.insert(0, playlist_id.to_string());
    played.truncate(50);
}

/// Playlists from Spotify's recently-played history, newest first.
fn fetch_recent_playlist_ids(spotify: &SpotifyState) -> Option<Vec<String>> {
    if !has_saved_tokens(spotify) || !has_scope(spotify, "user-read-recently-played").unwrap_or(false) {
        return None;
    }
    let access_token = get_access_token(spotify).ok()?;
    let client = spotify_http_client().ok()?;
    let response = client
        .get(SPOTIFY_RECENT_PLAYLISTS_URL)
        .bearer_auth(&access_token)
        .send()
        .ok()?;
    if !response.status().is_success() {
        if response.status().as_u16() == 429 {
            apply_scope_rate_limit_from_response(spotify, RateLimitScope::PlaybackRead, &response);
        }
        return None;
    }
    let payload: RecentlyPlayedResponse = response.json().ok()?;
    let mut ids: Vec<String> = Vec::new();
    for item in payload.items {
        let Some(id) = item.context.and_then(|context| context.uri).and_then(|uri| {
            if uri.ends_with(":collection") {
                Some(LIKED_SONGS_ID.to_string())
            } else {
                uri.rsplit_once(":playlist:").map(|(_, id)| id.to_string())
            }
        }) else {
            continue;
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Some(ids)
}

fn recent_playlist_history(spotify: &SpotifyState) -> Vec<String> {
    {
        let cache = spotify.recent_playlists.lock().unwrap();
        if let Some(fetched_at) = cache.fetched_at {
            if fetched_at.elapsed().unwrap_or(Duration::MAX) < RECENT_PLAYLISTS_TTL {
                return cache.ids.clone();
            }
        }
    }
    let fetched = fetch_recent_playlist_ids(spotify);
    let mut cache = spotify.recent_playlists.lock().unwrap();
    if let Some(ids) = fetched {
        cache.ids = ids;
    }
    // Also after a failure, so a rate limit or an offline moment is not retried on every page.
    cache.fetched_at = Some(SystemTime::now());
    cache.ids.clone()
}

/// The playlist playing right now, wherever it is playing.
fn current_playlist_anywhere(spotify: &SpotifyState) -> Option<String> {
    remote_playback_cached(spotify)
        .and_then(|remote| remote.context_playlist_id)
        .or_else(|| crate::spotify_desktop::current_playlist_id(spotify))
}

/// Orders playlists the way Spotify's own library does: pinned first, then the most recently
/// played, then the rest in library order.
fn order_playlists(spotify: &SpotifyState, items: Vec<SpotifyPlaylist>) -> Vec<SpotifyPlaylist> {
    let pinned = spotify
        .hooks
        .get()
        .map(|hooks| (hooks.pinned_playlists)())
        .unwrap_or_default();

    let mut recent: Vec<String> = Vec::new();
    recent.extend(current_playlist_anywhere(spotify));
    recent.extend(spotify.played_here.lock().unwrap().iter().cloned());
    recent.extend(recent_playlist_history(spotify));

    let rank = |playlist: &SpotifyPlaylist| -> (u8, usize) {
        if let Some(position) = pinned.iter().position(|id| *id == playlist.id) {
            (0, position)
        } else if playlist.id == LIKED_SONGS_ID {
            // Spotify keeps Liked Songs pinned by default; here it sits right after your own pins.
            (0, pinned.len())
        } else if let Some(position) = recent.iter().position(|id| *id == playlist.id) {
            (1, position)
        } else {
            (2, 0)
        }
    };
    let mut items = items;
    // A stable sort keeps the library order inside the last group.
    items.sort_by_key(rank);
    items
}

fn ordered_page(spotify: &SpotifyState, mut page: SpotifyPlaylistPage) -> SpotifyPlaylistPage {
    page.items = with_liked_songs(spotify, page.items);
    page.total = page.items.len() as u32;
    page.items = order_playlists(spotify, page.items);
    page
}

fn liked_songs_request(
    spotify: &SpotifyState,
    offset: u32,
    limit: u32,
) -> Result<(u32, Vec<String>), String> {
    #[derive(Deserialize)]
    struct LikedPage {
        total: u32,
        #[serde(default)]
        items: Vec<LikedItem>,
    }
    #[derive(Deserialize)]
    struct LikedItem {
        track: Option<LikedTrack>,
    }
    #[derive(Deserialize)]
    struct LikedTrack {
        id: Option<String>,
    }
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let response = client
        .get("https://api.spotify.com/v1/me/tracks")
        .bearer_auth(access_token)
        .query(&[
            ("limit", limit.to_string()),
            ("offset", offset.to_string()),
            ("fields", "total,items(track(id))".to_string()),
        ])
        .send()
        .map_err(|e| format!("Spotify Liked Songs request failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Spotify Liked Songs query failed: {}", response.status()));
    }
    let page: LikedPage = response.json().map_err(|e| e.to_string())?;
    let ids = page
        .items
        .into_iter()
        .filter_map(|item| item.track.and_then(|track| track.id))
        .collect();
    Ok((page.total, ids))
}

/// Number of Liked Songs, cheap to ask for and cached.
fn liked_total(spotify: &SpotifyState) -> Option<u32> {
    {
        let cache = spotify.liked_songs.lock().unwrap();
        if let Some((_, ids)) = cache.ids.as_ref().filter(|(at, _)| at.elapsed().unwrap_or(Duration::MAX) < LIKED_SONGS_TTL) {
            return Some(ids.len() as u32);
        }
        if let Some((at, total)) = cache.total {
            if at.elapsed().unwrap_or(Duration::MAX) < LIKED_SONGS_TTL {
                return Some(total);
            }
        }
    }
    let (total, _) = liked_songs_request(spotify, 0, 1).ok()?;
    spotify.liked_songs.lock().unwrap().total = Some((SystemTime::now(), total));
    Some(total)
}

/// Every Liked Songs track id, newest first. Cached, and fetched in parallel pages.
pub fn liked_track_ids(spotify: &SpotifyState) -> Result<Arc<Vec<String>>, String> {
    {
        let cache = spotify.liked_songs.lock().unwrap();
        if let Some((at, ids)) = cache.ids.as_ref() {
            if at.elapsed().unwrap_or(Duration::MAX) < LIKED_SONGS_TTL {
                return Ok(ids.clone());
            }
        }
    }
    let (total, mut ids) = liked_songs_request(spotify, 0, 50)?;
    let total = total.min(LIKED_SONGS_MAX);
    let offsets: Vec<u32> = (50..total).step_by(50).collect();
    let pages = Mutex::new(Vec::<(u32, Vec<String>)>::new());
    let queue = Mutex::new(offsets.into_iter());
    let failure = Mutex::new(None::<String>);
    std::thread::scope(|scope| {
        for _ in 0..LIBRARY_WARM_WORKERS {
            scope.spawn(|| loop {
                let next = queue.lock().unwrap().next();
                let Some(offset) = next else { break };
                match liked_songs_request(spotify, offset, 50) {
                    Ok((_, page)) => pages.lock().unwrap().push((offset, page)),
                    Err(err) => {
                        *failure.lock().unwrap() = Some(err);
                        break;
                    }
                }
            });
        }
    });
    if let Some(err) = failure.into_inner().unwrap() {
        return Err(err);
    }
    let mut pages = pages.into_inner().unwrap();
    pages.sort_by_key(|(offset, _)| *offset);
    for (_, page) in pages {
        ids.extend(page);
    }
    let ids = Arc::new(ids);
    let mut cache = spotify.liked_songs.lock().unwrap();
    cache.total = Some((SystemTime::now(), ids.len() as u32));
    cache.ids = Some((SystemTime::now(), ids.clone()));
    Ok(ids)
}

/// Puts Liked Songs in the list; Spotify's playlist list leaves it out because it is not a playlist.
fn with_liked_songs(spotify: &SpotifyState, mut items: Vec<SpotifyPlaylist>) -> Vec<SpotifyPlaylist> {
    if items.iter().any(|playlist| playlist.id == LIKED_SONGS_ID)
        || !has_scope(spotify, "user-library-read").unwrap_or(false)
    {
        return items;
    }
    let Some(total) = liked_total(spotify) else {
        return items;
    };
    items.insert(
        0,
        SpotifyPlaylist {
            id: LIKED_SONGS_ID.to_string(),
            name: "Liked Songs".to_string(),
            uri: LIKED_SONGS_URI.to_string(),
            image_url: Some(LIKED_SONGS_IMAGE.to_string()),
            track_count: total,
            owner_name: Some("You".to_string()),
            owned: true,
        },
    );
    items
}

pub fn list_playlists(
    spotify: &SpotifyState,
    offset: u32,
    limit: u32,
) -> Result<SpotifyPlaylistPage, String> {
    if !uses_web_api(spotify) {
        let limit = limit.clamp(1, 50);
        let _fetch = spotify
            .playlist_fetch
            .lock()
            .map_err(|e| e.to_string())?;
        // The library is cached for a while, but the order is applied on every read so a new
        // pin or a song just played shows up immediately.
        if let Some(complete) = read_complete_playlist_cache(spotify, PLAYLIST_CACHE_TTL) {
            return Ok(slice_playlist_page(&ordered_page(spotify, complete), offset, limit));
        }
        let complete = crate::spotify_desktop::list_playlists(spotify, 0, u32::MAX)?;
        store_playlist_cache(spotify, 0, u32::MAX, &complete);
        return Ok(slice_playlist_page(&ordered_page(spotify, complete), offset, limit));
    }

    if !has_scope(spotify, "playlist-read-private")?
        && !has_scope(spotify, "playlist-read-collaborative")?
    {
        return Err(
            "Spotify token is missing playlist access. Disconnect and reconnect Spotify."
                .to_string(),
        );
    }

    let limit = limit.clamp(1, 50);
    let _fetch = spotify
        .playlist_fetch
        .lock()
        .map_err(|e| e.to_string())?;

    if let Some(cached) = read_playlist_cache(spotify, offset, limit, PLAYLIST_CACHE_TTL) {
        return Ok(cached);
    }

    let blocking_scope = [
        RateLimitScope::Playlists,
        RateLimitScope::PlaybackRead,
        RateLimitScope::Library,
    ]
    .into_iter()
    .find(|scope| is_scope_rate_limited(spotify, *scope));
    if let Some(scope) = blocking_scope {
        if let Some(cached) = read_playlist_cache_stale(spotify, offset, limit) {
            log::info!("Spotify {:?} API is rate-limited; returning cached playlists", scope);
            return Ok(cached);
        }
        let remaining = scope_rate_limit_wait_remaining(spotify, scope)
            .unwrap_or(Duration::from_secs(1));
        if remaining > SPOTIFY_PLAYLIST_RETRY_WAIT {
            return Err(playlist_wait_error(remaining.as_secs().max(1), false));
        }
        log::info!(
            "Spotify {:?} API is rate-limited; waiting {}s before playlist fetch",
            scope,
            remaining.as_secs()
        );
        std::thread::sleep(remaining);
    }

    match fetch_playlists_page(spotify, offset, limit) {
        Ok(page) => {
            store_playlist_cache(spotify, offset, limit, &page);
            Ok(page)
        }
        Err(err) => {
            if is_scope_rate_limited(spotify, RateLimitScope::Playlists) {
                let remaining = scope_rate_limit_wait_remaining(spotify, RateLimitScope::Playlists)
                    .unwrap_or(Duration::from_secs(2));
                if remaining <= SPOTIFY_PLAYLIST_RETRY_WAIT {
                    log::info!(
                        "Spotify playlists 429; retrying once after {}s",
                        remaining.as_secs()
                    );
                    std::thread::sleep(remaining);
                    match fetch_playlists_page(spotify, offset, limit) {
                        Ok(page) => {
                            store_playlist_cache(spotify, offset, limit, &page);
                            return Ok(page);
                        }
                        Err(retry_err) => {
                            if let Some(cached) = read_playlist_cache_stale(spotify, offset, limit) {
                                log::warn!(
                                    "Spotify playlists retry failed ({retry_err}); returning cache"
                                );
                                return Ok(cached);
                            }
                            return Err(retry_err);
                        }
                    }
                }
                if let Some(cached) = read_playlist_cache_stale(spotify, offset, limit) {
                    log::info!("Spotify playlists still rate-limited; returning cached page");
                    return Ok(cached);
                }
                return Err(playlist_wait_error(remaining.as_secs().max(1), false));
            }
            Err(err)
        }
    }
}

pub fn get_track_lyrics(
    spotify: &SpotifyState,
    track_id: &str,
) -> Result<SpotifyTrackLyrics, String> {
    let track_id = track_id.trim();
    if track_id.is_empty() {
        return Err("Spotify has no current track for lyrics".to_string());
    }

    {
        let cache = spotify.lyrics_cache.lock().map_err(|e| e.to_string())?;
        if let Some(cached) = cache.as_ref() {
            if cached.track_id == track_id {
                return Ok(cached.clone());
            }
        }
    }

    let lyrics = if uses_web_api(spotify) {
        match crate::spotify_desktop::fetch_lyrics(spotify, track_id) {
            Ok(lyrics) => lyrics,
            Err(session_err) => {
                log::info!("Spotify session lyrics failed, trying Web API: {session_err}");
                match fetch_lyrics_http(spotify, track_id) {
                    Ok(lyrics) => lyrics,
                    Err(err) => return Err(friendly_lyrics_error(&err)),
                }
            }
        }
    } else {
        match crate::spotify_desktop::fetch_lyrics(spotify, track_id) {
            Ok(lyrics) => lyrics,
            Err(err) => {
                if lyrics_error_is_unavailable(&err) {
                    SpotifyTrackLyrics::unavailable(track_id)
                } else {
                    return Err(friendly_lyrics_error(&err));
                }
            }
        }
    };

    if lyrics.available {
        if let Ok(mut cache) = spotify.lyrics_cache.lock() {
            *cache = Some(lyrics.clone());
        }
    }
    Ok(lyrics)
}

fn fetch_lyrics_http(
    spotify: &SpotifyState,
    track_id: &str,
) -> Result<SpotifyTrackLyrics, String> {
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let url = format!("{SPOTIFY_COLOR_LYRICS_URL}/{track_id}");
    let response = client
        .get(&url)
        .bearer_auth(&access_token)
        .header("App-Platform", "WebPlayer")
        .header("Accept", "application/json")
        .query(&[
            ("format", "json"),
            ("vocalRemoval", "false"),
            ("market", "from_token"),
        ])
        .send()
        .map_err(|e| format!("Spotify lyrics request failed: {e}"))?;

    let status = response.status();
    if status.as_u16() == 404 {
        return Ok(SpotifyTrackLyrics::unavailable(track_id));
    }
    if !status.is_success() {
        let body = response.text().unwrap_or_default();
        return Err(format!("Spotify lyrics request failed: {status} {body}"));
    }

    let bytes = response.bytes().map_err(|e| e.to_string())?;
    parse_color_lyrics(track_id, &bytes)
}

pub(crate) fn parse_color_lyrics(track_id: &str, bytes: &[u8]) -> Result<SpotifyTrackLyrics, String> {
    if bytes.is_empty() {
        return Ok(SpotifyTrackLyrics::unavailable(track_id));
    }
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("Spotify lyrics could not be decoded: {e}"))?;
    let Some(lyrics) = value.get("lyrics") else {
        return Ok(SpotifyTrackLyrics::unavailable(track_id));
    };
    let sync_type = lyrics
        .get("syncType")
        .and_then(|value| value.as_str())
        .unwrap_or("UNSYNCED")
        .to_string();
    let lines = lyrics
        .get("lines")
        .and_then(|value| value.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let words = row
                        .get("words")
                        .and_then(|value| value.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if words.is_empty() {
                        return None;
                    }
                    Some(SpotifyLyricLine {
                        start_time_ms: json_time_ms(row.get("startTimeMs")),
                        words,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(SpotifyTrackLyrics {
        track_id: track_id.to_string(),
        available: !lines.is_empty(),
        sync_type,
        lines,
    })
}

fn json_time_ms(value: Option<&serde_json::Value>) -> u64 {
    match value {
        Some(serde_json::Value::Number(number)) => number.as_u64().unwrap_or(0),
        Some(serde_json::Value::String(text)) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

fn lyrics_error_is_unavailable(err: &str) -> bool {
    let lower = err.to_lowercase();
    lower.contains("404") || lower.contains("not found")
}

fn friendly_lyrics_error(err: &str) -> String {
    let lower = err.to_lowercase();
    if lower.contains("403")
        || lower.contains("forbidden")
        || lower.contains("permission denied")
    {
        "Spotify wouldn't share lyrics for this track.".to_string()
    } else {
        err.to_string()
    }
}

pub fn play_playlist(spotify: &SpotifyState, playlist: &str) -> Result<(), String> {
    if !uses_web_api(spotify) {
        let liked = playlist == LIKED_SONGS_URI || playlist == LIKED_SONGS_ID;
        let context_uri = if liked {
            LIKED_SONGS_URI.to_string()
        } else {
            playlist_context_uri(playlist)?
        };
        // Starting playback in AstroDeck should not leave the Spotify app playing as well.
        if let Some(remote) = remote_playback_cached(spotify).filter(|remote| remote.is_playing) {
            if let Err(err) = send_remote_transport(spotify, "togglePlay", &remote) {
                log::warn!("Could not pause {} before playing here: {err}", remote.device_name);
            }
        }
        if liked {
            crate::spotify_desktop::play_liked_songs(spotify)?;
            remember_played_playlist(spotify, LIKED_SONGS_ID);
        } else {
            crate::spotify_desktop::play_context_uri(spotify, &context_uri)?;
            if let Some(id) = context_uri.strip_prefix("spotify:playlist:") {
                remember_played_playlist(spotify, id);
            }
        }
        invalidate_playback_cache(spotify);
        return Ok(());
    }

    let context_uri = playlist_context_uri(playlist)?;
    let device_id = get_playback_for_mutation(spotify).ok().map(|p| p.device_id);
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let body = serde_json::to_string(&PlayContextBody {
        context_uri: context_uri.clone(),
    })
    .map_err(|e| e.to_string())?;

    for attempt in 0..2 {
        let mut request = client
            .put(SPOTIFY_PLAY_URL)
            .bearer_auth(&access_token)
            .header("Content-Type", "application/json")
            .body(body.clone());
        if let Some(device_id) = device_id.as_ref() {
            request = request.query(&[("device_id", device_id)]);
        }

        let response = request
            .send()
            .map_err(|e| format!("Spotify play playlist request failed: {e}"))?;

        if response.status().as_u16() == 429 {
            apply_scope_rate_limit_from_response(spotify, RateLimitScope::Playlists, &response);
            if attempt == 0 {
                let remaining = scope_rate_limit_wait_remaining(spotify, RateLimitScope::Playlists)
                    .unwrap_or(Duration::from_secs(2));
                if remaining <= SPOTIFY_PLAYLIST_RETRY_WAIT {
                    std::thread::sleep(remaining);
                    continue;
                }
            }
            return Err(playlists_rate_limited_error(spotify));
        }

        if response.status().is_success() || response.status().as_u16() == 204 {
            invalidate_playback_cache(spotify);
            invalidate_queue_cache(spotify);
            return Ok(());
        }

        let status = response.status();
        let body = response.text().unwrap_or_default();
        return Err(format!(
            "Spotify play playlist failed for {context_uri}: {status} {body}"
        ));
    }

    Err(playlists_rate_limited_error(spotify))
}

fn current_track_in_owned_playlist(spotify: &SpotifyState) -> bool {
    let Some(playlist_id) = crate::spotify_desktop::current_playlist_id(spotify) else {
        return false;
    };
    let Some(track_id) = crate::spotify_desktop::playback_snapshot(spotify).item_id else {
        return false;
    };
    if !cached_playlist_is_owned(spotify, &playlist_id) {
        return false;
    }
    crate::spotify_desktop::current_playlist_contains_track(spotify, &track_id)
}

fn web_current_track_in_owned_playlist(
    spotify: &SpotifyState,
    playlist_id: Option<&str>,
    track_id: Option<&str>,
) -> bool {
    let (Some(playlist_id), Some(track_id)) = (playlist_id, track_id) else {
        return false;
    };
    if !cached_playlist_is_owned(spotify, playlist_id) {
        return false;
    }
    web_playlist_contains_track(spotify, playlist_id, track_id).unwrap_or(false)
}

fn cached_playlist_is_owned(spotify: &SpotifyState, playlist_id: &str) -> bool {
    if let Some(complete) = read_complete_playlist_cache(spotify, PLAYLIST_CACHE_TTL) {
        return complete
            .items
            .iter()
            .any(|playlist| playlist.id == playlist_id && playlist.owned);
    }
    if let Some(page) = read_playlist_cache_stale(spotify, 0, 50) {
        return page
            .items
            .iter()
            .any(|playlist| playlist.id == playlist_id && playlist.owned);
    }
    false
}

fn current_user_id(spotify: &SpotifyState) -> Result<String, String> {
    if let Some(id) = spotify
        .current_user_id
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
    {
        return Ok(id);
    }
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let response = client
        .get(SPOTIFY_ME_URL)
        .bearer_auth(&access_token)
        .send()
        .map_err(|e| format!("Spotify profile request failed: {e}"))?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        return Err(format!("Spotify profile request failed: {status} {body}"));
    }
    #[derive(Deserialize)]
    struct MeResponse {
        id: String,
    }
    let me: MeResponse = response.json().map_err(|e| e.to_string())?;
    if let Ok(mut guard) = spotify.current_user_id.lock() {
        *guard = Some(me.id.clone());
    }
    Ok(me.id)
}

pub fn list_add_playlists(
    spotify: &SpotifyState,
    track_id: &str,
) -> Result<Vec<SpotifyAddPlaylist>, String> {
    let owned = load_owned_playlists(spotify)?;
    let current_id = if uses_web_api(spotify) {
        read_playback_cache_stale(spotify)
            .and_then(|summary| summary.context_playlist_id)
            .or_else(|| {
                read_playback_cache(spotify, Duration::from_secs(30))
                    .and_then(|summary| summary.context_playlist_id)
            })
    } else {
        current_playlist_anywhere(spotify)
    };
    let local_current_id = crate::spotify_desktop::current_playlist_id(spotify);
    if !uses_web_api(spotify) && !track_id.is_empty() {
        // Usually everything is already cached by the background warm-up; this fills any gaps
        // in parallel instead of one playlist after another.
        let missing: Vec<String> = owned
            .iter()
            .filter(|playlist| local_current_id.as_deref() != Some(playlist.id.as_str()))
            .map(|playlist| playlist.id.clone())
            .filter(|id| cached_playlist_track_ids(spotify, id).is_none())
            .collect();
        fetch_track_sets_parallel(spotify, missing);
    }
    let mut items = Vec::new();
    for playlist in owned {
        let is_current = current_id.as_deref() == Some(playlist.id.as_str());
        let contains_track = if track_id.is_empty() {
            false
        } else if uses_web_api(spotify) {
            web_playlist_contains_track(spotify, &playlist.id, track_id).unwrap_or(false)
        } else if local_current_id.as_deref() == Some(playlist.id.as_str()) {
            crate::spotify_desktop::current_playlist_contains_track(spotify, track_id)
        } else {
            playlist_track_ids(spotify, &playlist.id)
                .map(|ids| ids.contains(track_id))
                .unwrap_or(false)
        };
        items.push(SpotifyAddPlaylist {
            id: playlist.id,
            name: playlist.name,
            uri: playlist.uri,
            image_url: playlist.image_url,
            track_count: playlist.track_count,
            contains_track,
            is_current,
        });
    }
    items.extend(liked_add_entry(
        spotify,
        track_id,
        current_id.as_deref() == Some(LIKED_SONGS_ID),
    ));
    // Liked Songs leads its group, like it does in Spotify's own library.
    items.sort_by_key(|playlist| {
        (
            !playlist.is_current,
            !playlist.contains_track,
            playlist.id != LIKED_SONGS_ID,
            playlist.name.clone(),
        )
    });
    Ok(items)
}

/// Liked Songs as a row of the add-to-playlist menu. It is a library collection rather than a
/// playlist, so a song is saved to it the same way the heart button does it.
fn liked_add_entry(
    spotify: &SpotifyState,
    track_id: &str,
    is_current: bool,
) -> Option<SpotifyAddPlaylist> {
    if !has_scope(spotify, "user-library-read").unwrap_or(false) {
        return None;
    }
    let contains_track = if track_id.is_empty() {
        false
    } else if uses_web_api(spotify) {
        resolve_saved_track_state(spotify, track_id)
    } else {
        resolve_official_saved_state(spotify, track_id, false).unwrap_or(false)
    };
    Some(SpotifyAddPlaylist {
        id: LIKED_SONGS_ID.to_string(),
        name: "Liked Songs".to_string(),
        uri: LIKED_SONGS_URI.to_string(),
        image_url: Some(LIKED_SONGS_IMAGE.to_string()),
        track_count: liked_total(spotify).unwrap_or(0),
        contains_track,
        is_current,
    })
}

fn set_liked_songs_track(spotify: &SpotifyState, track_id: &str, add: bool) -> Result<(), String> {
    if uses_web_api(spotify) {
        ensure_scope(spotify, "user-library-modify")?;
        apply_track_saved_state(spotify, track_id, add)?;
        publish_status(spotify);
    } else {
        apply_official_track_saved_state(spotify, track_id, add)?;
    }
    update_cached_liked_track(spotify, track_id, add);
    Ok(())
}

/// Keeps the cached Liked Songs in step after a song was saved or removed here.
fn update_cached_liked_track(spotify: &SpotifyState, track_id: &str, saved: bool) {
    let mut cache = spotify.liked_songs.lock().unwrap();
    let total = match cache.ids.as_mut() {
        Some((_, ids)) => {
            let mut updated = (**ids).clone();
            updated.retain(|id| id != track_id);
            if saved {
                // The list is newest first.
                updated.insert(0, track_id.to_string());
            }
            let total = updated.len() as u32;
            *ids = Arc::new(updated);
            Some((SystemTime::now(), total))
        }
        // Nothing cached to adjust: the count is looked up again when it is next needed.
        None => None,
    };
    cache.total = total;
}

pub fn set_playlist_track(
    spotify: &SpotifyState,
    playlist_id: &str,
    track_id: &str,
    add: bool,
) -> Result<Vec<SpotifyAddPlaylist>, String> {
    if playlist_id == LIKED_SONGS_ID {
        set_liked_songs_track(spotify, track_id, add)?;
        return list_add_playlists(spotify, track_id);
    }
    if uses_web_api(spotify) {
        web_set_playlist_track(spotify, playlist_id, track_id, add)?;
    } else {
        crate::spotify_desktop::set_playlist_track(spotify, playlist_id, track_id, add)?;
        update_cached_playlist_track(spotify, playlist_id, track_id, add);
    }
    invalidate_playlist_cache(spotify);
    list_add_playlists(spotify, track_id)
}

pub fn create_owned_playlist(
    spotify: &SpotifyState,
    name: &str,
    track_id: Option<&str>,
) -> Result<Vec<SpotifyAddPlaylist>, String> {
    if uses_web_api(spotify) {
        let created = web_create_playlist(spotify, name)?;
        invalidate_playlist_cache(spotify);
        if let Some(track_id) = track_id.filter(|id| !id.is_empty()) {
            web_set_playlist_track(spotify, &created.id, track_id, true)?;
            return list_add_playlists(spotify, track_id);
        }
        return list_add_playlists(spotify, "");
    }
    let created = crate::spotify_desktop::create_playlist(spotify, name)?;
    invalidate_playlist_cache(spotify);
    if let Some(track_id) = track_id.filter(|id| !id.is_empty()) {
        crate::spotify_desktop::set_playlist_track(spotify, &created.id, track_id, true)?;
        return list_add_playlists(spotify, track_id);
    }
    list_add_playlists(spotify, "")
}

fn cached_playlist_track_ids(spotify: &SpotifyState, playlist_id: &str) -> Option<Arc<HashSet<String>>> {
    let cache = spotify.playlist_tracks.lock().unwrap();
    let (fetched_at, ids) = cache.by_playlist.get(playlist_id)?;
    (fetched_at.elapsed().unwrap_or(Duration::MAX) < PLAYLIST_TRACKS_TTL).then(|| ids.clone())
}

/// Track ids of a playlist: from the cache when fresh, otherwise fetched and remembered.
fn playlist_track_ids(
    spotify: &SpotifyState,
    playlist_id: &str,
) -> Result<Arc<HashSet<String>>, String> {
    if let Some(ids) = cached_playlist_track_ids(spotify, playlist_id) {
        return Ok(ids);
    }
    let ids = Arc::new(crate::spotify_desktop::fetch_playlist_track_ids(spotify, playlist_id)?);
    spotify
        .playlist_tracks
        .lock()
        .unwrap()
        .by_playlist
        .insert(playlist_id.to_string(), (SystemTime::now(), ids.clone()));
    Ok(ids)
}

/// Keeps a cached playlist in step after a track was added or removed here.
fn update_cached_playlist_track(spotify: &SpotifyState, playlist_id: &str, track_id: &str, add: bool) {
    let mut cache = spotify.playlist_tracks.lock().unwrap();
    if let Some((_, ids)) = cache.by_playlist.get_mut(playlist_id) {
        let mut updated = (**ids).clone();
        if add {
            updated.insert(track_id.to_string());
        } else {
            updated.remove(track_id);
        }
        *ids = Arc::new(updated);
    }
}

fn fetch_track_sets_parallel(spotify: &SpotifyState, playlist_ids: Vec<String>) {
    if playlist_ids.is_empty() {
        return;
    }
    let queue = Mutex::new(playlist_ids.into_iter());
    std::thread::scope(|scope| {
        for _ in 0..LIBRARY_WARM_WORKERS {
            scope.spawn(|| loop {
                let next = queue.lock().unwrap().next();
                let Some(id) = next else { break };
                if let Err(err) = playlist_track_ids(spotify, &id) {
                    log::debug!("Spotify playlist {id} could not be cached: {err}");
                }
            });
        }
    });
}

/// Loads the playlist list and every owned playlist's tracks in the background, so the playlist
/// browser and the add-to-playlist menu open instantly. Cheap to call: it runs at most every few minutes.
pub fn warm_library(spotify: &SpotifyState) {
    if uses_web_api(spotify) || !has_saved_tokens(spotify) {
        return;
    }
    {
        let mut cache = spotify.playlist_tracks.lock().unwrap();
        if cache
            .warmed_at
            .is_some_and(|at| at.elapsed().unwrap_or(Duration::MAX) < LIBRARY_WARM_INTERVAL)
        {
            return;
        }
        cache.warmed_at = Some(SystemTime::now());
    }
    if spotify
        .library_warming
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        return;
    }
    let Some(spotify) = spotify.self_ref.get().and_then(Weak::upgrade) else {
        spotify
            .library_warming
            .store(false, std::sync::atomic::Ordering::SeqCst);
        return;
    };
    std::thread::spawn(move || {
        let spotify = spotify.as_ref();
        match load_owned_playlists(spotify) {
            Ok(owned) => {
                let stale = owned
                    .into_iter()
                    .map(|playlist| playlist.id)
                    .filter(|id| cached_playlist_track_ids(spotify, id).is_none())
                    .collect();
                fetch_track_sets_parallel(spotify, stale);
            }
            Err(err) => log::debug!("Spotify library warm-up skipped: {err}"),
        }
        if has_scope(spotify, "user-library-read").unwrap_or(false) {
            // Makes "play Liked Songs" start without first paging through the whole library.
            if let Err(err) = liked_track_ids(spotify) {
                log::debug!("Spotify Liked Songs warm-up skipped: {err}");
            }
        }
        spotify
            .library_warming
            .store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

fn load_owned_playlists(spotify: &SpotifyState) -> Result<Vec<SpotifyPlaylist>, String> {
    let mut owned = Vec::new();
    let mut offset = 0u32;
    loop {
        let page = list_playlists(spotify, offset, 50)?;
        owned.extend(
            page.items
                .into_iter()
                .filter(|playlist| playlist.owned && playlist.id != LIKED_SONGS_ID),
        );
        match page.next_offset {
            Some(next) => offset = next,
            None => break,
        }
        if offset > 1000 {
            break;
        }
    }
    Ok(owned)
}

fn web_playlist_contains_track(
    spotify: &SpotifyState,
    playlist_id: &str,
    track_id: &str,
) -> Result<bool, String> {
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let mut offset = 0u32;
    loop {
        let url = format!("https://api.spotify.com/v1/playlists/{playlist_id}/tracks");
        let response = client
            .get(&url)
            .bearer_auth(&access_token)
            .query(&[
                ("fields", "items(track(id)),next".to_string()),
                ("limit", "100".to_string()),
                ("offset", offset.to_string()),
            ])
            .send()
            .map_err(|e| format!("Spotify playlist tracks request failed: {e}"))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!(
                "Spotify playlist tracks request failed: {status} {body}"
            ));
        }
        #[derive(Deserialize)]
        struct PlaylistTracksPage {
            items: Vec<PlaylistTrackItem>,
            next: Option<String>,
        }
        #[derive(Deserialize)]
        struct PlaylistTrackItem {
            track: Option<PlaybackItem>,
        }
        let page: PlaylistTracksPage = response.json().map_err(|e| e.to_string())?;
        if page.items.iter().any(|item| {
            item.track
                .as_ref()
                .and_then(|track| track.id.as_deref())
                .is_some_and(|id| id.eq_ignore_ascii_case(track_id))
        }) {
            return Ok(true);
        }
        if page.next.is_none() || page.items.is_empty() {
            return Ok(false);
        }
        offset += page.items.len() as u32;
        if offset > 2000 {
            return Ok(false);
        }
    }
}

fn web_set_playlist_track(
    spotify: &SpotifyState,
    playlist_id: &str,
    track_id: &str,
    add: bool,
) -> Result<(), String> {
    if add {
        if has_scope(spotify, "playlist-modify-private")? {
            // either public or private modify is enough for owned lists
        } else {
            ensure_scope(spotify, "playlist-modify-public")?;
        }
    } else if !has_scope(spotify, "playlist-modify-private")?
        && !has_scope(spotify, "playlist-modify-public")?
    {
        return Err(
            "Spotify token is missing playlist edit access. Disconnect and reconnect Spotify."
                .to_string(),
        );
    }
    if add && web_playlist_contains_track(spotify, playlist_id, track_id).unwrap_or(false) {
        return Ok(());
    }
    if !add && !web_playlist_contains_track(spotify, playlist_id, track_id).unwrap_or(true) {
        return Ok(());
    }
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    let url = format!("https://api.spotify.com/v1/playlists/{playlist_id}/tracks");
    let uri = library_track_uri(track_id);
    let response = if add {
        #[derive(Serialize)]
        struct AddBody {
            uris: Vec<String>,
        }
        client
            .post(&url)
            .bearer_auth(&access_token)
            .json(&AddBody { uris: vec![uri] })
            .send()
            .map_err(|e| format!("Spotify playlist add failed: {e}"))?
    } else {
        #[derive(Serialize)]
        struct RemoveBody {
            tracks: Vec<RemoveTrack>,
        }
        #[derive(Serialize)]
        struct RemoveTrack {
            uri: String,
        }
        client
            .delete(&url)
            .bearer_auth(&access_token)
            .json(&RemoveBody {
                tracks: vec![RemoveTrack { uri }],
            })
            .send()
            .map_err(|e| format!("Spotify playlist remove failed: {e}"))?
    };
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        return Err(format!("Spotify playlist update failed: {status} {body}"));
    }
    Ok(())
}

fn web_create_playlist(spotify: &SpotifyState, name: &str) -> Result<SpotifyPlaylist, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Playlist name is required.".to_string());
    }
    let access_token = get_access_token(spotify)?;
    let client = spotify_http_client()?;
    #[derive(Serialize)]
    struct CreateBody {
        name: String,
        public: bool,
    }
    let response = client
        .post(SPOTIFY_PLAYLISTS_URL)
        .bearer_auth(&access_token)
        .json(&CreateBody {
            name: name.to_string(),
            public: false,
        })
        .send()
        .map_err(|e| format!("Spotify playlist create failed: {e}"))?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        return Err(format!("Spotify playlist create failed: {status} {body}"));
    }
    #[derive(Deserialize)]
    struct CreatedPlaylist {
        id: String,
        name: Option<String>,
        uri: Option<String>,
    }
    let created: CreatedPlaylist = response.json().map_err(|e| e.to_string())?;
    Ok(SpotifyPlaylist {
        uri: created
            .uri
            .unwrap_or_else(|| format!("spotify:playlist:{}", created.id)),
        image_url: None,
        track_count: 0,
        owner_name: Some("You".to_string()),
        owned: true,
        id: created.id,
        name: created.name.unwrap_or_else(|| name.to_string()),
    })
}

fn playback_item_image_url(item: &PlaybackItem) -> Option<String> {
    item.album
        .as_ref()
        .and_then(|album| album.images.first())
        .map(|image| image.url.clone())
        .or_else(|| item.images.first().map(|image| image.url.clone()))
}

pub(crate) fn get_access_token(spotify: &SpotifyState) -> Result<String, String> {
    maybe_refresh_token(spotify)?;
    spotify
        .tokens
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
        .map(|tokens| tokens.access_token.clone())
        .ok_or_else(|| "Spotify is not authenticated yet.".to_string())
}

fn ensure_scope(spotify: &SpotifyState, required_scope: &str) -> Result<(), String> {
    if has_scope(spotify, required_scope)? {
        Ok(())
    } else {
        Err(format!(
            "Spotify token is missing required scope '{}'. Disconnect and reconnect Spotify.",
            required_scope
        ))
    }
}

fn has_scope(spotify: &SpotifyState, required_scope: &str) -> Result<bool, String> {
    let scopes = current_scopes(spotify)?;
    Ok(scopes.iter().any(|scope| scope == required_scope))
}

fn library_track_uri(track_id: &str) -> String {
    format!("spotify:track:{}", track_id)
}

fn maybe_refresh_token(spotify: &SpotifyState) -> Result<(), String> {
    let needs_refresh = {
        let guard = spotify.tokens.lock().map_err(|e| e.to_string())?;
        match guard.as_ref() {
            Some(tokens) => tokens.expires_at <= now_unix_seconds() + 60,
            None => false,
        }
    };

    if !needs_refresh {
        return Ok(());
    }

    let config = spotify.config.lock().map_err(|e| e.to_string())?.clone();
    let current_tokens = spotify
        .tokens
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "Spotify is not authenticated yet.".to_string())?;

    let client_id = if current_tokens.client_id.trim().is_empty() {
        config.client_id.clone()
    } else {
        current_tokens.client_id.clone()
    };
    if client_id.trim().is_empty() {
        return Err(
            "Spotify has no Client ID for this login. Add one in Settings, then connect again."
                .to_string(),
        );
    }

    let client = Client::new();
    let response = client
        .post(SPOTIFY_TOKEN_URL)
        .form(&[
            ("client_id", client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", current_tokens.refresh_token.as_str()),
        ])
        .send()
        .map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        let expired = current_tokens.expires_at <= now_unix_seconds();
        if !expired {
            log::warn!(
                "Spotify token refresh failed ({status} {body}); using the current access token until it expires"
            );
            return Ok(());
        }
        return Err(spotify_refresh_error(config.auth_mode, &body, status));
    }

    let refreshed: TokenResponse = response.json().map_err(|e| e.to_string())?;
    let mut tokens = tokens_from_response(refreshed, Some(&current_tokens))?;
    tokens.client_id = client_id;
    persist_tokens(spotify, tokens)
}

fn spotify_refresh_error(mode: SpotifyAuthMode, body: &str, status: reqwest::StatusCode) -> String {
    if body.contains("invalid_client") {
        return match mode {
            SpotifyAuthMode::Official => {
                "Spotify rejected the built-in login. Open Settings, disconnect Spotify, and connect again. If that still fails, switch to a developer Client ID and connect with that."
                    .to_string()
            }
            SpotifyAuthMode::Custom => {
                "Spotify rejected the Client ID for this login. In Settings, check the Client ID, then disconnect and connect Spotify again."
                    .to_string()
            }
        };
    }
    format!("Spotify token refresh failed: {status} {body}")
}

fn persist_tokens(spotify: &SpotifyState, mut tokens: SpotifyTokens) -> Result<(), String> {
    let config = spotify.config.lock().map_err(|e| e.to_string())?.clone();
    if tokens.client_id.trim().is_empty() {
        tokens.client_id = config.client_id.clone();
    }
    if let Some(path) = config.token_path {
        let serialized = serde_json::to_string_pretty(&tokens).map_err(|e| e.to_string())?;
        fs::write(path, serialized).map_err(|e| e.to_string())?;
    }

    let mut stored = spotify.tokens.lock().map_err(|e| e.to_string())?;
    *stored = Some(tokens);
    Ok(())
}

fn clear_pending_auth(spotify: &SpotifyState) -> Result<(), String> {
    let mut pending = spotify.auth_session.lock().map_err(|e| e.to_string())?;
    *pending = None;
    Ok(())
}

fn tokens_from_response(
    response: TokenResponse,
    existing: Option<&SpotifyTokens>,
) -> Result<SpotifyTokens, String> {
    if response.token_type.to_lowercase() != "bearer" {
        return Err(format!("Unexpected Spotify token type: {}", response.token_type));
    }

    let scope = if response.scope.trim().is_empty() {
        existing.map(|tokens| tokens.scope.clone()).unwrap_or_default()
    } else {
        response.scope
    };

    Ok(SpotifyTokens {
        access_token: response.access_token,
        refresh_token: response
            .refresh_token
            .or_else(|| existing.map(|tokens| tokens.refresh_token.clone()))
            .ok_or_else(|| "Spotify did not return a refresh token".to_string())?,
        expires_at: now_unix_seconds() + response.expires_in,
        scope,
        client_id: existing
            .map(|tokens| tokens.client_id.clone())
            .unwrap_or_default(),
    })
}

fn build_code_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn random_string(length: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(length)
        .map(char::from)
        .collect()
}

fn write_html_response(stream: &mut std::net::TcpStream, success: bool, message: &str) -> Result<(), String> {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>AstroDeck Spotify</title></head><body style=\"font-family: sans-serif; background:#0b1020; color:#f8fafc; padding:32px;\"><h1>{}</h1><p>{}</p></body></html>",
        if success { "Spotify Connected" } else { "Spotify Authorization Error" },
        message
    );

    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream
        .write_all(response.as_bytes())
        .map_err(|e| e.to_string())
}

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn parse_scopes(scope_string: &str) -> Vec<String> {
    scope_string
        .split_whitespace()
        .filter(|scope| !scope.is_empty())
        .map(|scope| scope.to_string())
        .collect()
}

/// `None` if there is no token or Spotify omitted scopes; otherwise whether `streaming` was granted.
pub(crate) fn token_has_streaming_scope(spotify: &SpotifyState) -> Result<Option<bool>, String> {
    let guard = spotify.tokens.lock().map_err(|e| e.to_string())?;
    let Some(tokens) = guard.as_ref() else {
        return Ok(None);
    };
    if tokens.scope.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(
        parse_scopes(&tokens.scope)
            .iter()
            .any(|scope| scope == "streaming"),
    ))
}

fn current_scopes(spotify: &SpotifyState) -> Result<Vec<String>, String> {
    let tokens = spotify
        .tokens
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "Spotify is not authenticated yet.".to_string())?;
    Ok(parse_scopes(&tokens.scope))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_rejects_unknown_commands_before_network_access() {
        let spotify = SpotifyState::default();
        assert!(transport(&spotify, "unexpected").unwrap_err().contains("Unknown"));
    }

    #[test]
    fn reserved_auth_listener_rejects_unexpected_callback_path() {
        let spotify = Arc::new(SpotifyState::default());
        spotify.config.lock().unwrap().redirect_uri = "http://127.0.0.1:0/callback".into();
        let listener = bind_auth_callback(&spotify).unwrap();
        let address = listener.local_addr().unwrap();
        let worker_state = spotify.clone();
        let worker = std::thread::spawn(move || complete_auth_with_listener(&worker_state, listener));
        let mut client = std::net::TcpStream::connect(address).unwrap();
        client.write_all(b"GET /unexpected HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        assert!(worker.join().unwrap().unwrap_err().contains("path"));
    }

    #[test]
    fn status_can_be_published_without_a_tauri_handle() {
        let spotify = SpotifyState::default();
        let published = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed = published.clone();
        assert!(spotify.hooks.set(SpotifyHooks {
            publish_status: Box::new(move |_| {
                observed.store(true, std::sync::atomic::Ordering::SeqCst);
            }),
            pinned_playlists: Box::new(Vec::new),
        }).is_ok());
        publish_status(&spotify);
        assert!(published.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn official_status_describes_in_app_playback() {
        let spotify = SpotifyState::default();
        let status = official_desktop_status(&spotify, false).unwrap();
        assert!(!status.uses_web_api);
        assert!(status.message.contains("AstroDeck streams playback"));
        assert!(!status.message.contains("OS media"));
    }

    #[test]
    fn official_status_reports_cached_like_state() {
        let spotify = SpotifyState::default();
        {
            let mut playback = spotify.desktop_playback.lock().unwrap();
            playback.item_id = Some("4uLU6hMCjMI75M1A2tKUQC".to_string());
            playback.item_type = Some("track".to_string());
            playback.track_name = Some("Song".to_string());
            playback.player_ready = true;
        }
        {
            let mut tokens = spotify.tokens.lock().unwrap();
            *tokens = Some(SpotifyTokens {
                access_token: "token".to_string(),
                refresh_token: "refresh".to_string(),
                expires_at: u64::MAX,
                scope: "streaming".to_string(),
                client_id: String::new(),
            });
        }
        set_saved_track_cache(&spotify, "4uLU6hMCjMI75M1A2tKUQC", true);
        let status = official_desktop_status(&spotify, false).unwrap();
        assert_eq!(status.is_current_track_saved, Some(true));
        assert_eq!(status.current_track_name.as_deref(), Some("Song"));
    }

    #[test]
    fn new_install_defaults_to_official_desktop_login() {
        assert_eq!(resolve_auth_mode(None, ""), SpotifyAuthMode::Official);
        assert_eq!(
            effective_client_id(SpotifyAuthMode::Official, "", ""),
            OFFICIAL_CLIENT_ID
        );
        assert_eq!(
            redirect_uri_for_mode(SpotifyAuthMode::Official),
            OFFICIAL_REDIRECT_URI
        );
    }

    #[test]
    fn legacy_saved_client_id_stays_on_custom_api() {
        let stored = SpotifyClientFile {
            auth_mode: None,
            client_id: "user-app-id".to_string(),
        };
        assert_eq!(
            resolve_auth_mode(Some(&stored), ""),
            SpotifyAuthMode::Custom
        );
        assert_eq!(
            effective_client_id(SpotifyAuthMode::Custom, "user-app-id", ""),
            "user-app-id"
        );
        assert_eq!(
            redirect_uri_for_mode_with(SpotifyAuthMode::Custom, None),
            CUSTOM_REDIRECT_URI
        );
        assert_eq!(
            redirect_uri_for_mode_with(SpotifyAuthMode::Custom, Some("http://127.0.0.1:9/cb")),
            "http://127.0.0.1:9/cb"
        );
        assert_eq!(
            redirect_uri_for_mode_with(SpotifyAuthMode::Official, Some("http://127.0.0.1:9/cb")),
            OFFICIAL_REDIRECT_URI
        );
    }

    #[test]
    fn env_client_id_forces_custom_api() {
        let stored = SpotifyClientFile {
            auth_mode: Some(SpotifyAuthMode::Official),
            client_id: String::new(),
        };
        assert_eq!(
            resolve_auth_mode(Some(&stored), "env-app-id"),
            SpotifyAuthMode::Custom
        );
        assert_eq!(
            effective_client_id(SpotifyAuthMode::Official, "", "env-app-id"),
            "env-app-id"
        );
    }

    #[test]
    fn stored_official_mode_keeps_custom_id_for_later() {
        let stored = SpotifyClientFile {
            auth_mode: Some(SpotifyAuthMode::Official),
            client_id: "user-app-id".to_string(),
        };
        assert_eq!(
            resolve_auth_mode(Some(&stored), ""),
            SpotifyAuthMode::Official
        );
        assert_eq!(stored_custom_client_id(Some(&stored), ""), "user-app-id");
        assert_eq!(
            effective_client_id(SpotifyAuthMode::Official, "user-app-id", ""),
            OFFICIAL_CLIENT_ID
        );
    }

    #[test]
    fn official_mode_does_not_use_web_api() {
        let spotify = SpotifyState::default();
        assert!(!uses_web_api(&spotify));
        let mut config = spotify.config.lock().unwrap();
        config.auth_mode = SpotifyAuthMode::Custom;
        drop(config);
        assert!(uses_web_api(&spotify));
    }

    #[test]
    fn liked_songs_cache_follows_saves_and_removals() {
        let spotify = SpotifyState::default();
        spotify.liked_songs.lock().unwrap().ids = Some((
            SystemTime::now(),
            Arc::new(vec!["b".to_string(), "c".to_string()]),
        ));

        update_cached_liked_track(&spotify, "a", true);
        update_cached_liked_track(&spotify, "a", true);
        {
            let cache = spotify.liked_songs.lock().unwrap();
            assert_eq!(cache.ids.as_ref().unwrap().1.as_slice(), ["a", "b", "c"]);
            assert_eq!(cache.total.unwrap().1, 3);
        }

        update_cached_liked_track(&spotify, "b", false);
        let cache = spotify.liked_songs.lock().unwrap();
        assert_eq!(cache.ids.as_ref().unwrap().1.as_slice(), ["a", "c"]);
        assert_eq!(cache.total.unwrap().1, 2);
    }

    #[test]
    fn liked_songs_total_is_looked_up_again_when_nothing_is_cached() {
        let spotify = SpotifyState::default();
        spotify.liked_songs.lock().unwrap().total = Some((SystemTime::now(), 9));

        update_cached_liked_track(&spotify, "a", true);
        assert!(spotify.liked_songs.lock().unwrap().total.is_none());
    }

    #[test]
    fn rfc3339_times_parse_to_unix_ms() {
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_ms("2024-02-29T12:34:56.789Z"),
            Some(1_709_210_096_789)
        );
        assert_eq!(
            parse_rfc3339_ms("2024-02-29T14:34:56.7+02:00"),
            Some(1_709_210_096_700)
        );
        assert_eq!(parse_rfc3339_ms("not a time"), None);
    }

    #[test]
    fn history_contexts_map_to_playable_uris() {
        let context = |kind: &str, uri: &str| RecentlyPlayedContext {
            context_type: Some(kind.to_string()),
            name: None,
            uri: Some(uri.to_string()),
        };
        assert_eq!(
            resume_context_uri(&context("playlist", "spotify:user:alice:playlist:abc")).as_deref(),
            Some("spotify:playlist:abc")
        );
        assert_eq!(
            resume_context_uri(&context("collection", "spotify:user:alice:collection")).as_deref(),
            Some(LIKED_SONGS_URI)
        );
        assert_eq!(
            resume_context_uri(&context("album", "spotify:album:xyz")).as_deref(),
            Some("spotify:album:xyz")
        );
        assert_eq!(
            resume_context_uri(&context("artist", "spotify:artist:xyz")).as_deref(),
            Some("spotify:artist:xyz")
        );
        assert_eq!(resume_context_uri(&context("show", "spotify:show:xyz")), None);
    }

    #[test]
    fn client_file_round_trips_auth_mode() {
        let file = SpotifyClientFile {
            auth_mode: Some(SpotifyAuthMode::Official),
            client_id: "abc".to_string(),
        };
        let json = serde_json::to_string(&file).unwrap();
        let parsed: SpotifyClientFile = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.auth_mode, Some(SpotifyAuthMode::Official));
        assert_eq!(parsed.client_id, "abc");

        let legacy: SpotifyClientFile =
            serde_json::from_str(r#"{"client_id":"legacy-id"}"#).unwrap();
        assert_eq!(legacy.auth_mode, None);
        assert_eq!(legacy.client_id, "legacy-id");
    }

    #[test]
    fn playlist_context_uri_accepts_id_or_uri() {
        assert_eq!(
            playlist_context_uri("37i9dQZF1DXcBWIGoYBM5M").unwrap(),
            "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"
        );
        assert_eq!(
            playlist_context_uri("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M").unwrap(),
            "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"
        );
        assert!(playlist_context_uri("spotify:album:abc").is_err());
        assert!(playlist_context_uri("").is_err());
    }

    #[test]
    fn playlist_wait_error_hides_raw_429_json() {
        let message = playlist_wait_error(12, false);
        assert!(message.contains("12 seconds"));
        assert!(!message.contains("429"));
        assert!(!message.contains("API rate limit exceeded"));
        assert!(!message.contains("Spotify playlists query failed"));

        let cached = playlist_wait_error(8, true);
        assert!(cached.contains("Showing saved playlists"));
        assert!(!cached.contains("429"));
    }

    #[test]
    fn official_oauth_requests_streaming_and_library_scopes() {
        let scopes: Vec<&str> = oauth_scopes(SpotifyAuthMode::Official)
            .split_whitespace()
            .collect();
        assert!(scopes.contains(&"streaming"));
        assert!(scopes.contains(&"user-library-read"));
        assert!(scopes.contains(&"user-library-modify"));
        assert!(scopes.contains(&"user-read-recently-played"));
        assert!(scopes.contains(&"playlist-read-private"));
        assert!(scopes.contains(&"playlist-read-collaborative"));
        assert!(oauth_scopes(SpotifyAuthMode::Custom).contains("playlist-read-private"));
        assert!(oauth_scopes(SpotifyAuthMode::Custom)
            .contains("user-read-recently-played"));
        assert!(oauth_scopes(SpotifyAuthMode::Custom).contains("playlist-modify-private"));
        assert!(oauth_scopes(SpotifyAuthMode::Custom).contains("playlist-modify-public"));
        assert!(!oauth_scopes(SpotifyAuthMode::Custom)
            .split_whitespace()
            .any(|scope| scope == "streaming"));
    }

    #[test]
    fn recently_played_prefers_playlist_context_name() {
        let json = r#"{
            "items": [{
                "track": {
                    "id": "abc123",
                    "name": "Track One",
                    "type": "track",
                    "duration_ms": 180000,
                    "artists": [{ "name": "Artist" }],
                    "album": { "name": "Album Name", "images": [] }
                },
                "context": {
                    "type": "playlist",
                    "name": "Discover Weekly"
                }
            }]
        }"#;
        let payload: RecentlyPlayedResponse = serde_json::from_str(json).unwrap();
        let item = payload.items.first().unwrap();
        let display = idle_display_from_track(&item.track, item.context.clone(), None).unwrap();
        assert_eq!(display.track_name, "Track One");
        assert_eq!(display.artist_name.as_deref(), Some("Artist"));
        assert_eq!(display.album_line.as_deref(), Some("Discover Weekly"));
    }

    #[test]
    fn idle_status_uses_persisted_playback_when_desktop_is_empty() {
        let spotify = SpotifyState::default();
        let temp_dir = std::env::temp_dir().join(format!(
            "astrodeck-spotify-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&temp_dir).unwrap();
        let last_playback_path = temp_dir.join(SPOTIFY_LAST_PLAYBACK_FILE);
        {
            let mut config = spotify.config.lock().unwrap();
            config.last_playback_path = Some(last_playback_path.clone());
        }
        {
            let mut tokens = spotify.tokens.lock().unwrap();
            *tokens = Some(SpotifyTokens {
                access_token: "token".to_string(),
                refresh_token: "refresh".to_string(),
                expires_at: u64::MAX,
                scope: "streaming user-read-recently-played".to_string(),
                client_id: String::new(),
            });
        }
        persist_idle_playback(
            &spotify,
            &IdlePlaybackDisplay {
                track_name: "Saved Track".to_string(),
                artist_name: Some("Saved Artist".to_string()),
                album_line: Some("Saved Playlist".to_string()),
                cover_art_url: None,
                item_id: Some("track-id".to_string()),
                item_type: Some("track".to_string()),
                duration_ms: Some(200_000),
                progress_ms: Some(12_000),
                at_ms: None,
            },
        );
        {
            let mut playback = spotify.desktop_playback.lock().unwrap();
            playback.player_ready = true;
        }

        let status = official_desktop_status(&spotify, false).unwrap();
        assert_eq!(status.current_track_name.as_deref(), Some("Saved Track"));
        assert_eq!(status.current_artist_name.as_deref(), Some("Saved Artist"));
        assert_eq!(status.current_album_name.as_deref(), Some("Saved Playlist"));
        assert_eq!(status.message, "Last played on Spotify");

        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn refresh_keeps_existing_scope_when_token_omits_it() {
        let existing = SpotifyTokens {
            access_token: "old".to_string(),
            refresh_token: "refresh".to_string(),
            expires_at: 1,
            scope: "streaming".to_string(),
            client_id: String::new(),
        };
        let refreshed = tokens_from_response(
            TokenResponse {
                access_token: "new".to_string(),
                token_type: "Bearer".to_string(),
                expires_in: 3600,
                scope: String::new(),
                refresh_token: None,
            },
            Some(&existing),
        )
        .unwrap();
        assert_eq!(refreshed.access_token, "new");
        assert_eq!(refreshed.refresh_token, "refresh");
        assert_eq!(refreshed.scope, "streaming");
    }

    #[test]
    fn color_lyrics_parse_line_synced_rows() {
        let json = br#"{
            "lyrics": {
                "syncType": "LINE_SYNCED",
                "lines": [
                    {"startTimeMs": "0", "words": "First"},
                    {"startTimeMs": 1500, "words": "Second"},
                    {"startTimeMs": "2000", "words": "  "}
                ]
            }
        }"#;
        let lyrics = parse_color_lyrics("abc", json).unwrap();
        assert!(lyrics.available);
        assert_eq!(lyrics.sync_type, "LINE_SYNCED");
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].words, "First");
        assert_eq!(lyrics.lines[1].start_time_ms, 1500);
    }

    #[test]
    fn color_lyrics_empty_payload_is_unavailable() {
        let lyrics = parse_color_lyrics("abc", b"{}").unwrap();
        assert!(!lyrics.available);
        assert!(lyrics.lines.is_empty());
    }

    #[test]
    fn lyrics_forbidden_hides_raw_status() {
        assert_eq!(
            friendly_lyrics_error("Spotify lyrics request failed: 403 Forbidden"),
            "Spotify wouldn't share lyrics for this track."
        );
        assert!(lyrics_error_is_unavailable(
            "Spotify lyrics could not be loaded: 404"
        ));
        assert!(!lyrics_error_is_unavailable("403 Forbidden"));
    }
}
