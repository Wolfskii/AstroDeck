//! Experimental Teams connection with its own pairing token.
use astrodeck_core::teams::{self, TeamsState, TeamsStatus};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc},
};

pub struct TeamsJob {
    pub state: TeamsState,
    pub updates: mpsc::Receiver<TeamsStatus>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for TeamsJob {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

fn token_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("com.astrodeck.app").join("gpui-experiment"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|p| p.join("Library/Application Support/com.astrodeck.app/gpui-experiment"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|p| p.join(".local/share"))
            })
            .map(|p| p.join("com.astrodeck.app/gpui-experiment"))
    }
}

pub fn start() -> Result<TeamsJob, String> {
    let folder = token_folder().ok_or("Could not locate application data")?;
    let state = TeamsState::new();
    let token = teams::initialize(&state, &folder)?;
    let (updates_tx, updates) = mpsc::channel();
    let (stop, stop_rx) = tokio::sync::oneshot::channel();
    let worker_state = state.clone();
    std::thread::Builder::new()
        .name("teams-gpui".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let status = TeamsStatus {
                        message: format!("Teams runtime unavailable: {error}"),
                        ..TeamsStatus::default()
                    };
                    let _ = updates_tx.send(status);
                    return;
                }
            };
            let callback = Arc::new(move |status| {
                let _ = updates_tx.send(status);
            });
            runtime.block_on(async move {
                tokio::select! {
                    _ = teams::connection_loop(callback, worker_state, token) => {},
                    _ = stop_rx => {},
                }
            });
        })
        .map_err(|e| e.to_string())?;
    Ok(TeamsJob {
        state,
        updates,
        stop: Some(stop),
    })
}

pub fn enabled(status: &TeamsStatus, action: &str) -> bool {
    if matches!(action, "teams.goCalendar" | "teams.goActivity") {
        return true;
    }
    if !status.is_connected || !status.is_in_meeting {
        return false;
    }
    match action {
        "teams.toggleMute" => status.can_toggle_mute,
        "teams.toggleCamera" => status.can_toggle_video,
        "teams.raiseHand" => status.can_toggle_hand,
        "teams.shareScreen" => status.can_toggle_share_tray,
        "teams.chat" => status.can_toggle_chat,
        "teams.leaveMeeting" => status.can_leave,
        action if action.starts_with("teams.reaction.") => status.can_react,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actions_follow_connection_meeting_and_permissions() {
        let mut status = TeamsStatus::default();
        status.can_react = true;
        assert!(!enabled(&status, "teams.reaction.like"));
        assert!(enabled(&status, "teams.goCalendar"));
        assert!(enabled(&status, "teams.goActivity"));
        status.is_connected = true;
        status.is_in_meeting = true;
        assert!(enabled(&status, "teams.reaction.like"));
        assert!(!enabled(&status, "teams.chat"));
    }
}
