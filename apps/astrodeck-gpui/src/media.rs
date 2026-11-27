//! System media controls. Windows uses the same transport API as the Tauri app.
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Clone, Copy)]
pub enum Command {
    Toggle,
    Previous,
    Next,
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
        loop {
            if tx.send(read()).is_err() {
                break;
            }
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(command) => {
                    if let Err(error) = control(command) {
                        let _ = tx.send(Err(error));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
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

#[cfg(windows)]
thread_local! {
    static MANAGER: std::cell::RefCell<Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager>> = const { std::cell::RefCell::new(None) };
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
    let playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok())
        == Some(Status::Playing);
    if title.is_empty() && !playing {
        return Ok(None);
    }
    Ok(Some(Snapshot {
        title,
        artist,
        playing,
    }))
}

#[cfg(windows)]
fn control(command: Command) -> Result<(), String> {
    let session = select_session()?.ok_or("No local media session is available")?;
    let accepted = futures_lite::future::block_on(async {
        match command {
            Command::Toggle => session.TryTogglePlayPauseAsync(),
            Command::Previous => session.TrySkipPreviousAsync(),
            Command::Next => session.TrySkipNextAsync(),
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
}
