//! System media controls. Windows uses the same transport API as the Tauri app.
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub playing: bool,
    pub progress_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub volume: Option<u8>,
    pub artwork: Option<std::sync::Arc<gpui::RenderImage>>,
}

impl Snapshot {
    /// Tells songs apart.
    pub fn key(&self) -> String {
        format!(
            "{}\0{}\0{}\0{}",
            self.source,
            self.title,
            self.artist,
            self.album.as_deref().unwrap_or("")
        )
    }
}

/// What Spotify's own app tells the system.
#[derive(Debug, Clone)]
pub struct SystemTrack {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub playing: bool,
    pub progress_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub artwork: Option<std::sync::Arc<gpui::RenderImage>>,
}

pub enum Update {
    /// What plays outside of Spotify.
    Local(Result<Option<Snapshot>, String>),
    /// Spotify's own app changed song, started, paused or jumped.
    Spotify(SystemTrack),
    Done(Command, Result<(), String>),
}

#[derive(Clone, Copy)]
pub enum Command {
    Toggle,
    Previous,
    Next,
    Seek(i64),
    Volume(u8),
}

pub struct MediaJob {
    pub commands: Sender<Command>,
    pub updates: Receiver<Update>,
}

pub fn start() -> MediaJob {
    let (commands, rx) = mpsc::channel();
    let (tx, updates) = mpsc::channel();
    std::thread::spawn(move || {
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let mut spotify = Seen::default();
        loop {
            if tx.send(Update::Local(read(false))).is_err() {
                break;
            }
            if let Ok(Some(track)) = read(true) {
                if spotify.changed(&track, Instant::now()) {
                    let track = SystemTrack {
                        title: track.title,
                        artist: track.artist,
                        album: track.album,
                        playing: track.playing,
                        progress_ms: track.progress_ms,
                        duration_ms: track.duration_ms,
                        artwork: track.artwork,
                    };
                    let _ = tx.send(Update::Spotify(track));
                }
            }
            match rx.recv_timeout(Duration::from_millis(750)) {
                Ok(command) => {
                    let _ = tx.send(Update::Done(command, control(command)));
                    // The player needs a moment before it reports the change.
                    std::thread::sleep(Duration::from_millis(80));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    MediaJob { commands, updates }
}

/// The last thing passed on, to tell a change from time going by.
#[derive(Default)]
struct Seen(Option<(String, bool, bool, i64, Instant)>);

impl Seen {
    fn changed(&mut self, track: &Snapshot, now: Instant) -> bool {
        let song = format!(
            "{}\0{}\0{}",
            track.title,
            track.artist,
            track.album.as_deref().unwrap_or("")
        );
        let cover = track.artwork.is_some();
        if let Some((last_song, last_playing, last_cover, last_ms, at)) = &self.0 {
            let same = *last_song == song && *last_playing == track.playing && *last_cover == cover;
            let jumped = track.progress_ms.is_some_and(|ms| {
                let passed = now.duration_since(*at).as_millis() as i64;
                let delta = ms - (last_ms + if *last_playing { passed } else { 0 });
                let behind = *last_playing && (-5000..0).contains(&delta);
                *last_ms >= 2500 && ms <= 1500 || !behind && delta.abs() >= 4000
            });
            if same && !jumped {
                return false;
            }
        }
        self.0 = Some((
            song,
            track.playing,
            cover,
            track.progress_ms.unwrap_or(0),
            now,
        ));
        true
    }
}

/// Spotify has a page of its own, so system media leaves it out.
fn is_spotify(source: &str) -> bool {
    source.to_ascii_lowercase().contains("spotify")
}

fn ignored_source(source: &str) -> bool {
    let source = source.to_ascii_lowercase();
    source.is_empty()
        || [
            "astrodeck",
            "tap-tap-deck",
            "shellexperiencehost",
            "textinputhost",
        ]
        .iter()
        .any(|name| source.contains(name))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn extrapolate_position(
    position: i64,
    duration: Option<i64>,
    playing: bool,
    elapsed_ms: i64,
) -> i64 {
    let elapsed_ms = if playing && (0..12 * 3_600_000).contains(&elapsed_ms) {
        elapsed_ms
    } else {
        0
    };
    let position = position.saturating_add(elapsed_ms).max(0);
    duration.map_or(position, |duration| position.min(duration))
}

#[cfg(windows)]
thread_local! {
    static MANAGER: std::cell::RefCell<Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager>> = const { std::cell::RefCell::new(None) };
    /// The last cover of system media and of Spotify.
    static ARTWORK: [std::cell::RefCell<Option<ArtworkCache>>; 2] = const { [const { std::cell::RefCell::new(None) }; 2] };
}

#[cfg(windows)]
struct ArtworkCache {
    key: (String, String, String, String),
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    checked_at: std::time::Instant,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn decode_artwork(bytes: &[u8]) -> Option<std::sync::Arc<gpui::RenderImage>> {
    decode_image(bytes, Some(1024))
}

pub(crate) fn decode_image(
    bytes: &[u8],
    max_size: Option<u32>,
) -> Option<std::sync::Arc<gpui::RenderImage>> {
    if bytes.is_empty() || bytes.len() > 4_000_000 {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let mut image = match max_size {
        Some(size) if decoded.width() > size || decoded.height() > size => {
            decoded.thumbnail(size, size).into_rgba8()
        }
        _ => decoded.into_rgba8(),
    };
    let image_bytes: &mut [u8] = image.as_mut();
    for pixel in image_bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(std::sync::Arc::new(gpui::RenderImage::new(vec![
        image::Frame::new(image),
    ])))
}

/// The picture at 64 by 64 with exactly the pixels a web canvas would have: two bilinear steps, the
/// first one to the last power of two above the target. The palette depends on those pixels.
fn shrink(source: &image::RgbaImage) -> image::RgbaImage {
    let halved = |side: u32| {
        let mut side = side;
        while side >= 128 {
            side = side.div_ceil(2);
        }
        side.max(1)
    };
    let step = bilinear(source, halved(source.width()), halved(source.height()));
    bilinear(&step, 64, 64)
}

/// Mixes the four nearest pixels, without averaging the ones in between.
fn bilinear(source: &image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    let place = |at: u32, target: u32, side: u32| {
        let at = (at as f32 + 0.5) * side as f32 / target as f32 - 0.5;
        let low = at.floor();
        let clamp = |at: f32| (at.max(0.0) as u32).min(side - 1);
        (clamp(low), clamp(low + 1.0), at - low)
    };
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (left, right, across) = place(x, width, source.width());
        let (top, bottom, down) = place(y, height, source.height());
        image::Rgba(std::array::from_fn(|part| {
            let value = |x, y| f32::from(source.get_pixel(x, y).0[part]);
            let upper = value(left, top) * (1.0 - across) + value(right, top) * across;
            let lower = value(left, bottom) * (1.0 - across) + value(right, bottom) * across;
            (upper * (1.0 - down) + lower * down).round() as u8
        }))
    })
}

/// Extract the same cover-driven colors used by the Tauri shader backgrounds.
/// GPUI stores rendered artwork in BGRA order, so swap red/blue while sampling.
/// Up to six cover colors, the most common one first. Samples a 64×64 copy.
pub(crate) fn album_colors(image: &gpui::RenderImage) -> Vec<u32> {
    let size = image.size(0);
    let Some(source) = image.as_bytes(0).and_then(|bytes| {
        image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes.to_vec())
    }) else {
        return Vec::new();
    };
    let small = shrink(&source);
    // Buckets stay in the order they were found, which decides ties.
    let mut order: Vec<(u16, u32, u8)> = Vec::new();
    let mut index = std::collections::HashMap::<u16, usize>::new();
    for pixel in small.pixels() {
        let [b, g, r, a] = pixel.0;
        if a < 128 {
            continue;
        }
        let luminance = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        if !(16.0..=252.0).contains(&luminance) {
            continue;
        }
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        let key = (u16::from(r >> 4) << 8) | (u16::from(g >> 4) << 4) | u16::from(b >> 4);
        let at = *index.entry(key).or_insert_with(|| {
            order.push((key, 0, 0));
            order.len() - 1
        });
        order[at].1 += 1;
        order[at].2 = order[at].2.max(chroma);
    }
    // `max_by_key` would take the last of equals.
    let mut common = None::<(u16, u32)>;
    for &(key, count, _) in &order {
        if common.is_none_or(|(_, most)| count > most) {
            common = Some((key, count));
        }
    }
    let Some((first, _)) = common else {
        return Vec::new();
    };
    let vividness =
        |count: u32, chroma: u8| (f32::from(chroma) / 255.0).powf(1.45) * (count as f32).sqrt();
    order.sort_by(|a, b| vividness(b.1, b.2).total_cmp(&vividness(a.1, a.2)));
    let mut keys = vec![first];
    let mut remaining: Vec<_> = order
        .into_iter()
        .filter(|(key, ..)| *key != first)
        .collect();
    while keys.len() < 6 && !remaining.is_empty() {
        let (mut best, mut best_score) = (0, -1.0);
        for (at, &(key, _, chroma)) in remaining.iter().enumerate() {
            let hue = palette_hue(palette_rgb(key));
            let distance = keys
                .iter()
                .map(|picked| {
                    let delta = (hue - palette_hue(palette_rgb(*picked))).abs() % 360.0;
                    delta.min(360.0 - delta)
                })
                .fold(360.0_f32, f32::min);
            let score = f32::from(chroma) / 255.0 * 1.15 + distance / 180.0 * 1.55;
            if score > best_score {
                (best, best_score) = (at, score);
            }
        }
        keys.push(remaining.remove(best).0);
    }
    keys.into_iter()
        .map(|key| {
            let (r, g, b) = palette_rgb(key);
            (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
        })
        .collect()
}

/// Cover colors for the backgrounds: slightly darkened, four or five of them.
pub(crate) fn album_palette(image: &gpui::RenderImage) -> Vec<u32> {
    let mut colors: Vec<_> = album_colors(image)
        .into_iter()
        .map(|color| crate::ui::kit::mix(color, 0, 0.18))
        .collect();
    while !colors.is_empty() && colors.len() < 4 {
        colors.push(colors[colors.len() - 1]);
    }
    colors.truncate(5);
    colors
}

fn palette_rgb(key: u16) -> (u8, u8, u8) {
    (
        (((key >> 8) & 0xf) * 17) as u8,
        (((key >> 4) & 0xf) * 17) as u8,
        ((key & 0xf) * 17) as u8,
    )
}

fn palette_hue((r, g, b): (u8, u8, u8)) -> f32 {
    let r = f32::from(r) / 255.0;
    let g = f32::from(g) / 255.0;
    let b = f32::from(b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.0) * 60.0
    } else if max == g {
        ((b - r) / delta + 2.0) * 60.0
    } else {
        ((r - g) / delta + 4.0) * 60.0
    }
}

#[cfg(windows)]
fn read_artwork(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<std::sync::Arc<gpui::RenderImage>> {
    use windows::core::Interface;
    use windows::Storage::Streams::{DataReader, IInputStream};
    let stream =
        futures_lite::future::block_on(async { props.Thumbnail()?.OpenReadAsync()?.await }).ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4_000_000 {
        return None;
    }
    let input = stream.cast::<IInputStream>().ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded =
        futures_lite::future::block_on(async { reader.LoadAsync(size as u32)?.await }).ok()?;
    if loaded == 0 || u64::from(loaded) > size {
        return None;
    }
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    decode_artwork(&bytes)
}

#[cfg(windows)]
fn select_session(
    spotify: bool,
) -> Result<Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession>, String> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let manager = MANAGER.with(|slot| {
        if let Some(manager) = slot.borrow().as_ref() {
            return Ok(manager.clone());
        }
        let manager = futures_lite::future::block_on(async { Manager::RequestAsync()?.await })
            .map_err(|e| e.to_string())?;
        *slot.borrow_mut() = Some(manager.clone());
        Ok::<_, String>(manager)
    })?;
    let sessions = manager.GetSessions().map_err(|e| e.to_string())?;
    let mut fallback = None;
    for index in 0..sessions.Size().map_err(|e| e.to_string())? {
        let Ok(session) = sessions.GetAt(index) else {
            continue;
        };
        let Ok(source) = session.SourceAppUserModelId() else {
            continue;
        };
        let source = source.to_string();
        if ignored_source(&source) || is_spotify(&source) != spotify {
            continue;
        }
        let playing = session
            .GetPlaybackInfo()
            .ok()
            .and_then(|i| i.PlaybackStatus().ok())
            == Some(Status::Playing);
        if playing {
            return Ok(Some(session));
        }
        if fallback.is_none() {
            fallback = Some(session);
        }
    }
    Ok(fallback)
}

#[cfg(windows)]
fn read(spotify: bool) -> Result<Option<Snapshot>, String> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let Some(session) = select_session(spotify)? else {
        return Ok(None);
    };
    let properties =
        futures_lite::future::block_on(async { session.TryGetMediaPropertiesAsync()?.await })
            .map_err(|e| e.to_string())?;
    let title = properties
        .Title()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let artist = properties
        .Artist()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let album = properties
        .AlbumTitle()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let source = session
        .SourceAppUserModelId()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let key = (source.clone(), title.clone(), artist.clone(), album.clone());
    let artwork = ARTWORK.with(|caches| {
        let cache = &caches[usize::from(spotify)];
        let cached = cache.borrow();
        if let Some(entry) = cached.as_ref() {
            if entry.key == key && entry.checked_at.elapsed() < Duration::from_secs(60) {
                return entry.image.clone();
            }
        }
        drop(cached);
        let image = read_artwork(&properties);
        *cache.borrow_mut() = Some(ArtworkCache {
            key,
            image: image.clone(),
            checked_at: std::time::Instant::now(),
        });
        image
    });
    let playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok())
        == Some(Status::Playing);
    if title.is_empty() && !playing {
        return Ok(None);
    }
    let (progress_ms, duration_ms) = session
        .GetTimelineProperties()
        .ok()
        .map(|timeline| {
            let start = timeline
                .StartTime()
                .ok()
                .map(|t| t.Duration / 10_000)
                .unwrap_or(0);
            let mut progress = timeline
                .Position()
                .ok()
                .map(|t| (t.Duration / 10_000 - start).max(0));
            let duration = timeline
                .EndTime()
                .ok()
                .map(|t| (t.Duration / 10_000 - start).max(0))
                .filter(|d| *d > 0);
            if let (Some(position), Ok(updated)) = (progress, timeline.LastUpdatedTime()) {
                const EPOCH_GAP_TICKS: i64 = 116_444_736_000_000_000;
                let now_ticks = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| (elapsed.as_nanos() / 100).min(i64::MAX as u128) as i64)
                    .unwrap_or(0)
                    .saturating_add(EPOCH_GAP_TICKS);
                let elapsed_ms = now_ticks.saturating_sub(updated.UniversalTime) / 10_000;
                if updated.UniversalTime > 0 {
                    progress = Some(extrapolate_position(
                        position, duration, playing, elapsed_ms,
                    ));
                }
            }
            (progress, duration)
        })
        .unwrap_or((None, None));
    Ok(Some(Snapshot {
        source,
        title,
        artist,
        album: Some(album).filter(|album| !album.is_empty()),
        playing,
        progress_ms,
        duration_ms,
        volume: output_volume().ok(),
        artwork,
    }))
}

#[cfg(windows)]
fn control(command: Command) -> Result<(), String> {
    if let Command::Volume(volume) = command {
        let endpoint = endpoint_volume()?;
        return unsafe {
            endpoint
                .SetMasterVolumeLevelScalar(f32::from(volume.min(100)) / 100.0, std::ptr::null())
        }
        .map_err(|e| e.to_string());
    }
    let session = select_session(false)?.ok_or("No local media session is available")?;
    let accepted = futures_lite::future::block_on(async {
        match command {
            Command::Toggle => session.TryTogglePlayPauseAsync(),
            Command::Previous => session.TrySkipPreviousAsync(),
            Command::Next => session.TrySkipNextAsync(),
            Command::Seek(position) => {
                session.TryChangePlaybackPositionAsync(position.max(0).saturating_mul(10_000))
            }
            Command::Volume(_) => unreachable!(),
        }?
        .await
    })
    .map_err(|e| e.to_string())?;
    if accepted {
        Ok(())
    } else {
        Err("The current player rejected that media command".into())
    }
}

#[cfg(windows)]
fn endpoint_volume() -> Result<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume, String>
{
    use windows::Win32::Media::Audio::{
        eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(|e| e.to_string())?;
        device.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
fn output_volume() -> Result<u8, String> {
    let level =
        unsafe { endpoint_volume()?.GetMasterVolumeLevelScalar() }.map_err(|e| e.to_string())?;
    Ok((level * 100.0).round().clamp(0.0, 100.0) as u8)
}

#[cfg(target_os = "linux")]
fn mpris_player(spotify: bool) -> Result<Option<mpris::Player>, String> {
    let mut finder = mpris::PlayerFinder::new().map_err(|error| error.to_string())?;
    finder.set_player_timeout_ms(500);
    let players = finder.find_all().map_err(|error| error.to_string())?;
    let mut fallback = None;
    for player in players {
        let source = player.identity();
        if ignored_source(source)
            || ignored_source(player.bus_name())
            || is_spotify(source) != spotify
        {
            continue;
        }
        if player.get_playback_status().ok() == Some(mpris::PlaybackStatus::Playing) {
            return Ok(Some(player));
        }
        if fallback.is_none()
            && player
                .get_metadata()
                .is_ok_and(|metadata| !metadata.is_empty())
        {
            fallback = Some(player);
        }
    }
    Ok(fallback)
}

/// The address, the picture and when it was looked at.
#[cfg(target_os = "linux")]
type CachedArtwork = (String, Option<std::sync::Arc<gpui::RenderImage>>, Instant);

#[cfg(target_os = "linux")]
thread_local! {
    static MPRIS_ARTWORK: std::cell::RefCell<Option<CachedArtwork>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "linux")]
fn mpris_artwork(url: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
    const MAX_BYTES: u64 = 4_000_000;
    MPRIS_ARTWORK.with(|cache| {
        if let Some((cached_url, image, checked_at)) = cache.borrow().as_ref() {
            if cached_url == url && checked_at.elapsed() < Duration::from_secs(60) {
                return image.clone();
            }
        }
        let image = (|| {
            let parsed = url::Url::parse(url).ok();
            let bytes = if let Some(parsed) = parsed.as_ref().filter(|url| url.scheme() == "file") {
                let path = parsed.to_file_path().ok()?;
                if std::fs::metadata(&path).ok()?.len() > MAX_BYTES {
                    return None;
                }
                std::fs::read(path).ok()?
            } else if let Some(parsed) = parsed
                .as_ref()
                .filter(|url| matches!(url.scheme(), "http" | "https"))
            {
                use std::io::Read;
                let response = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(4))
                    .build()
                    .ok()?
                    .get(parsed.clone())
                    .send()
                    .ok()?
                    .error_for_status()
                    .ok()?;
                if response
                    .content_length()
                    .is_some_and(|length| length > MAX_BYTES)
                {
                    return None;
                }
                let mut bytes = Vec::new();
                response
                    .take(MAX_BYTES.saturating_add(1))
                    .read_to_end(&mut bytes)
                    .ok()?;
                if bytes.len() as u64 > MAX_BYTES {
                    return None;
                }
                bytes
            } else if std::path::Path::new(url).is_absolute() {
                let path = std::path::Path::new(url);
                if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
                    return None;
                }
                std::fs::read(path).ok()?
            } else {
                return None;
            };
            decode_artwork(&bytes)
        })();
        *cache.borrow_mut() = Some((url.to_string(), image.clone(), Instant::now()));
        image
    })
}

#[cfg(target_os = "linux")]
fn read(spotify: bool) -> Result<Option<Snapshot>, String> {
    let Some(player) = mpris_player(spotify)? else {
        return Ok(None);
    };
    let source = player.identity().to_owned();
    let metadata = player.get_metadata().map_err(|error| error.to_string())?;
    let title = metadata.title().unwrap_or_default().to_string();
    let artist = metadata
        .artists()
        .map(|artists| artists.join(", "))
        .unwrap_or_default();
    let playing = player
        .get_playback_status()
        .map_err(|error| error.to_string())?
        == mpris::PlaybackStatus::Playing;
    if title.is_empty() && !playing {
        return Ok(None);
    }
    let progress_ms = player
        .checked_get_position()
        .ok()
        .flatten()
        .map(|position| position.as_millis().min(i64::MAX as u128) as i64);
    let duration_ms = metadata
        .length()
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .filter(|duration| *duration > 0);
    let volume = player
        .checked_get_volume()
        .ok()
        .flatten()
        .map(|volume| (volume * 100.0).round().clamp(0.0, 100.0) as u8);
    let artwork = metadata.art_url().and_then(mpris_artwork);
    Ok(Some(Snapshot {
        source,
        title,
        artist,
        album: metadata
            .album_name()
            .map(str::to_string)
            .filter(|album| !album.is_empty()),
        playing,
        progress_ms,
        duration_ms,
        volume,
        artwork,
    }))
}

#[cfg(target_os = "linux")]
fn control(command: Command) -> Result<(), String> {
    let player = mpris_player(false)?.ok_or("No MPRIS media player is available")?;
    match command {
        Command::Toggle => player.play_pause().map_err(|error| error.to_string()),
        Command::Previous => player.previous().map_err(|error| error.to_string()),
        Command::Next => player.next().map_err(|error| error.to_string()),
        Command::Seek(target_ms) => {
            let current = player
                .get_position_in_microseconds()
                .map_err(|error| error.to_string())?;
            let target = target_ms.max(0).saturating_mul(1_000) as u64;
            let offset = target as i128 - current as i128;
            let offset = offset.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            if player
                .checked_seek(offset)
                .map_err(|error| error.to_string())?
            {
                Ok(())
            } else {
                Err("The current media player does not support seeking".into())
            }
        }
        Command::Volume(volume) => {
            if player
                .checked_set_volume(f64::from(volume.min(100)) / 100.0)
                .map_err(|error| error.to_string())?
            {
                Ok(())
            } else {
                Err("The current media player does not expose volume control".into())
            }
        }
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    static MAC_NOW_PLAYING: std::cell::RefCell<Option<media_remote::prelude::NowPlaying>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "macos")]
fn mac_output_volume() -> Result<u8, String> {
    let output = std::process::Command::new("osascript")
        .args(["-e", "output volume of (get volume settings)"])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err("Failed to read macOS output volume".into());
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u8>()
        .map_err(|_| "Failed to parse macOS output volume".into())
}

#[cfg(target_os = "macos")]
fn set_mac_output_volume(percent: u8) -> Result<(), String> {
    let status = std::process::Command::new("osascript")
        .arg("-e")
        .arg(format!("set volume output volume {}", percent.min(100)))
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("osascript exited with status {status}"))
    }
}

#[cfg(target_os = "macos")]
fn mac_artwork(cover: &image::DynamicImage) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let resized = if cover.width() > 512 || cover.height() > 512 {
        cover.thumbnail(512, 512)
    } else {
        cover.clone()
    };
    let mut pixels = resized.into_rgba8();
    let bytes: &mut [u8] = pixels.as_mut();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(std::sync::Arc::new(gpui::RenderImage::new(vec![
        image::Frame::new(pixels),
    ])))
}

#[cfg(target_os = "macos")]
fn read(spotify: bool) -> Result<Option<Snapshot>, String> {
    MAC_NOW_PLAYING.with(|slot| {
        if slot.borrow().is_none() {
            *slot.borrow_mut() = Some(media_remote::prelude::NowPlaying::new());
        }
        let slot = slot.borrow();
        let now_playing = slot.as_ref().expect("initialized above");
        let info = now_playing.get_info();
        let Some(info) = info.as_ref() else {
            return Ok(None);
        };
        let source = info
            .bundle_id
            .clone()
            .or_else(|| info.bundle_name.clone())
            .unwrap_or_default();
        if ignored_source(&source) || is_spotify(&source) != spotify {
            return Ok(None);
        }
        let playing = info.is_playing.unwrap_or(false);
        let title = info.title.clone().unwrap_or_default();
        if title.is_empty() && !playing {
            return Ok(None);
        }
        Ok(Some(Snapshot {
            source,
            title,
            artist: info.artist.clone().unwrap_or_default(),
            album: info.album.clone().filter(|album| !album.is_empty()),
            playing,
            progress_ms: info
                .elapsed_time
                .map(|seconds| (seconds.max(0.0) * 1000.0).round() as i64),
            duration_ms: info
                .duration
                .map(|seconds| (seconds.max(0.0) * 1000.0).round() as i64)
                .filter(|duration| *duration > 0),
            volume: mac_output_volume().ok(),
            artwork: info.album_cover.as_ref().and_then(mac_artwork),
        }))
    })
}

#[cfg(target_os = "macos")]
fn control(command: Command) -> Result<(), String> {
    use media_remote::prelude::{Controller, NowPlaying};
    match command {
        Command::Volume(volume) => set_mac_output_volume(volume),
        Command::Seek(_) => Err("Seek is not available for this macOS media session".into()),
        Command::Toggle | Command::Previous | Command::Next => {
            let now_playing = NowPlaying::new();
            let accepted = match command {
                Command::Toggle => now_playing.toggle(),
                Command::Previous => now_playing.previous(),
                Command::Next => now_playing.next(),
                Command::Seek(_) | Command::Volume(_) => unreachable!(),
            };
            if accepted {
                Ok(())
            } else {
                Err("Failed to send macOS media command".into())
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn read(_: bool) -> Result<Option<Snapshot>, String> {
    Err("System media is not available on this platform yet".into())
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn control(_: Command) -> Result<(), String> {
    Err("System media is not available on this platform yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Colors a web canvas gave for the same picture: a circle and a square on a plain cover.
    #[test]
    fn palette_matches_the_web_canvas() {
        let cover = image::RgbaImage::from_fn(640, 640, |x, y| {
            let color = if (320..560).contains(&x) && (330..570).contains(&y) {
                [246, 178, 60]
            } else if (x as f32 - 250.0).hypot(y as f32 - 270.0) < 190.0 {
                [224, 69, 123]
            } else {
                [27, 42, 107]
            };
            // Blue first, like gpui.
            image::Rgba([color[2], color[1], color[0], 255])
        });
        let small = super::shrink(&cover);
        assert_eq!(small.dimensions(), (64, 64));
        // Two edges, one on a pixel border of the first step and one inside it.
        assert_eq!(small.get_pixel(32, 45).0, [60, 178, 246, 255]);
        assert_eq!(small.get_pixel(40, 32).0, [115, 83, 227, 255]);
    }

    #[test]
    fn excludes_only_own_and_shell_sessions() {
        assert!(!ignored_source("Spotify.exe"));
        assert!(ignored_source("AstroDeck"));
        assert!(ignored_source("ShellExperienceHost"));
        assert!(!ignored_source("Example.Player"));
    }

    #[test]
    fn time_going_by_is_no_change_but_a_jump_is() {
        let track = |title: &str, playing, ms| Snapshot {
            source: "Spotify.exe".into(),
            title: title.into(),
            artist: String::new(),
            album: None,
            playing,
            progress_ms: Some(ms),
            duration_ms: None,
            volume: None,
            artwork: None,
        };
        let (mut seen, start) = (Seen::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        assert!(seen.changed(&track("One", true, 10_000), at(0)));
        assert!(!seen.changed(&track("One", true, 15_000), at(5)));
        // Reports can lag behind.
        assert!(!seen.changed(&track("One", true, 10_000), at(4)));
        assert!(seen.changed(&track("One", true, 60_000), at(6)));
        assert!(seen.changed(&track("One", false, 60_000), at(6)));
        assert!(!seen.changed(&track("One", false, 60_000), at(60)));
        assert!(seen.changed(&track("One", false, 0), at(61)));
        assert!(seen.changed(&track("Two", false, 0), at(61)));
    }

    #[test]
    fn extrapolated_position_respects_play_state_and_duration() {
        assert_eq!(extrapolate_position(1000, Some(5000), true, 3000), 4000);
        assert_eq!(extrapolate_position(1000, Some(5000), true, 9000), 5000);
        assert_eq!(extrapolate_position(1000, None, false, 3000), 1000);
        assert_eq!(extrapolate_position(1000, None, true, -1), 1000);
    }

    #[test]
    fn artwork_decoder_converts_pixels_and_rejects_invalid_data() {
        let image = image::RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let image = decode_artwork(bytes.get_ref()).unwrap();
        assert_eq!(image.as_bytes(0).unwrap(), &[30, 20, 10, 255]);
        assert!(decode_artwork(b"not an image").is_none());
        assert!(decode_artwork(&vec![0; 4_000_001]).is_none());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the Windows media service"]
    fn windows_media_service_can_be_read() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        assert!(read(false).is_ok() && read(true).is_ok());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows audio output endpoint"]
    fn windows_volume_can_be_read() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        assert!(output_volume().unwrap() <= 100);
    }
}
