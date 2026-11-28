//! System media controls. Windows uses the same transport API as the Tauri app.
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub progress_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub volume: Option<u8>,
    pub artwork: Option<std::sync::Arc<gpui::RenderImage>>,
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
    pub updates: Receiver<Result<Option<Snapshot>, String>>,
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
        let mut next_poll = Instant::now();
        loop {
            let now = Instant::now();
            if now >= next_poll {
                if tx.send(read()).is_err() {
                    break;
                }
                next_poll = now + Duration::from_secs(2);
            }
            let wait = next_poll
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(100));
            match rx.recv_timeout(wait) {
                Ok(command) => {
                    if let Err(error) = control(command) {
                        let _ = tx.send(Err(format!("Action failed: {error}")));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    MediaJob { commands, updates }
}

fn ignored_source(source: &str) -> bool {
    let source = source.to_ascii_lowercase();
    source.is_empty()
        || [
            "spotify",
            "astrodeck",
            "tap-tap-deck",
            "shellexperiencehost",
            "textinputhost",
        ]
        .iter()
        .any(|name| source.contains(name))
}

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
    static ARTWORK: std::cell::RefCell<Option<ArtworkCache>> = const { std::cell::RefCell::new(None) };
}

#[cfg(windows)]
struct ArtworkCache {
    key: (String, String, String, String),
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    checked_at: std::time::Instant,
}

pub(crate) fn decode_artwork(bytes: &[u8]) -> Option<std::sync::Arc<gpui::RenderImage>> {
    decode_image(bytes, Some(512))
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
        if ignored_source(&source.to_string()) {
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
fn read() -> Result<Option<Snapshot>, String> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let Some(session) = select_session()? else {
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
    let key = (source, title.clone(), artist.clone(), album);
    let artwork = ARTWORK.with(|cache| {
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
        title,
        artist,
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
    let session = select_session()?.ok_or("No local media session is available")?;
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

#[cfg(not(windows))]
fn read() -> Result<Option<Snapshot>, String> {
    Err("System media is not available on this platform yet".into())
}
#[cfg(not(windows))]
fn control(_: Command) -> Result<(), String> {
    Err("System media is not available on this platform yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_own_and_spotify_sessions() {
        assert!(ignored_source("Spotify.exe"));
        assert!(ignored_source("AstroDeck"));
        assert!(ignored_source("ShellExperienceHost"));
        assert!(!ignored_source("Example.Player"));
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
        assert!(read().is_ok());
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
