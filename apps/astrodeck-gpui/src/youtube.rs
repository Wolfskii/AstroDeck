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
    Play(YouTubeSearchTrack),
    Toggle,
    Pause,
    Previous,
    Next,
    Volume(u8),
}

pub enum Update {
    Library(Result<YouTubeLocalLibrary, String>),
    Status(YouTubeStatus),
    Action(Result<(), String>),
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
            let state = YouTubeMusicState::default();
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
            while let Ok(command) = rx.recv() {
                match command {
                    Command::RefreshLibrary => {
                        let _ = tx.send(Update::Library(service::get_library(&state)));
                    }
                    action => {
                        let result = match action {
                            Command::Play(track) => service::play(&state, track, None),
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
                            Command::RefreshLibrary => unreachable!(),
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
}
