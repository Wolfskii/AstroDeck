//! Keeps the Spotify player on screen ahead of Spotify's answers, which arrive late and can still
//! be about the previous song.
use crate::{
    media::SystemTrack,
    spotify::{self, Command},
    ui::player::Source,
    Home,
};
use astrodeck_spotify::spotify::{SpotifyStatus, TrackPreview};
use gpui::Context;
use std::time::{Duration, Instant};

/// Holds on to the song after a skip for this long.
const PIN_FOR: Duration = Duration::from_secs(5);
/// "Previous" starts the song over when it is further than this.
const RESTART_AFTER_MS: f64 = 3000.0;
/// Changes are reported, so asking regularly is only a safety net.
const POLL_EVERY: Duration = Duration::from_secs(180);
/// Coming back to the window asks no more often than this.
const FOCUS_EVERY: Duration = Duration::from_secs(5);

struct Pin {
    /// The song before the skip.
    from: Option<String>,
    until: Instant,
}

#[derive(Default)]
pub struct Follow {
    /// The song a skip led to, shown before Spotify says so.
    pin: Option<Pin>,
    /// The system reported another song while Spotify still named this one.
    ahead_of: Option<Option<String>>,
    /// When to ask for the status again, and whether past an answer Spotify gave before.
    asks: Vec<(Instant, bool)>,
    polled: Option<Instant>,
    /// The playlists are looked up ahead of time, so the list opens without waiting.
    pub playlists_asked: bool,
}

fn keep_song(next: &mut SpotifyStatus, shown: &SpotifyStatus) {
    next.current_item_id = shown.current_item_id.clone();
    next.current_item_type = shown.current_item_type.clone();
    next.current_track_name = shown.current_track_name.clone();
    next.current_artist_name = shown.current_artist_name.clone();
    next.current_album_name = shown.current_album_name.clone();
    next.current_cover_art_url = shown.current_cover_art_url.clone();
    next.duration_ms = shown.duration_ms;
    next.progress_ms = shown.progress_ms;
    next.is_current_track_saved = shown.is_current_track_saved;
}

fn plain(text: Option<&str>) -> String {
    text.unwrap_or("").trim().to_lowercase()
}

impl Follow {
    /// What to show after Spotify answered `next`.
    fn merge(
        &mut self,
        shown: Option<&SpotifyStatus>,
        mut next: SpotifyStatus,
        now: Instant,
    ) -> SpotifyStatus {
        if let Some(pin) = self.pin.take_if(|pin| now < pin.until) {
            let late = next.current_item_id.is_none() || next.current_item_id == pin.from;
            if let (true, Some(shown)) = (late, shown) {
                keep_song(&mut next, shown);
                self.pin = Some(pin);
            }
        } else {
            self.pin = None;
        }
        if let (Some(previous), Some(shown)) = (&self.ahead_of, shown) {
            if next.current_item_id.is_some() && next.current_item_id != *previous {
                self.ahead_of = None;
            } else {
                keep_song(&mut next, shown);
            }
        }
        next
    }

    fn preview(&mut self, shown: &mut SpotifyStatus, song: TrackPreview, now: Instant) {
        let from = match &shown.current_item_id {
            Some(id) if *id != song.item_id => Some(id.clone()),
            _ => self.pin.take().and_then(|pin| pin.from),
        };
        self.pin = Some(Pin {
            from,
            until: now + PIN_FOR,
        });
        shown.current_item_id = Some(song.item_id);
        shown.current_item_type = Some(song.item_type);
        shown.current_track_name = Some(song.track_name);
        shown.current_artist_name = song.artist_name;
        shown.current_album_name = song.album_name;
        shown.current_cover_art_url = song.cover_art_url;
        shown.duration_ms = song.duration_ms;
        shown.progress_ms = Some(0);
        shown.is_current_track_saved = None;
    }

    /// Takes in what Spotify's own app told the system. Returns whether that is another song.
    fn system(&mut self, shown: &mut SpotifyStatus, track: &SystemTrack, now: Instant) -> bool {
        let title = track.title.trim();
        let progress = track.progress_ms.map(|ms| ms.max(0) as u64);
        let duration = track.duration_ms.filter(|ms| *ms > 0).map(|ms| ms as u64);
        let playing = |status: &mut SpotifyStatus| {
            status.is_playing = track.playing;
            status.playback_state = if track.playing { "playing" } else { "paused" }.into();
        };
        if title.is_empty() || plain(Some(title)) == plain(shown.current_track_name.as_deref()) {
            playing(shown);
            // The player ignores positions close to its own.
            shown.progress_ms = progress.or(shown.progress_ms);
            shown.duration_ms = duration.or(shown.duration_ms);
            return false;
        }
        if self.pin.as_ref().is_some_and(|pin| now < pin.until) {
            return false;
        }
        self.ahead_of = Some(shown.current_item_id.clone());
        shown.current_track_name = Some(title.into());
        let known = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
        shown.current_artist_name = known(&track.artist).or(shown.current_artist_name.take());
        shown.current_album_name = track
            .album
            .as_deref()
            .and_then(known)
            .or(shown.current_album_name.take());
        shown.progress_ms = Some(progress.unwrap_or(0));
        shown.duration_ms = duration.or(shown.duration_ms);
        playing(shown);
        true
    }

    fn ask_after_skip(&mut self, now: Instant) {
        self.asks = [0, 1500, 4000]
            .map(|ms| (now + Duration::from_millis(ms), true))
            .to_vec();
    }

    fn ask_after_shuffle(&mut self, now: Instant) {
        self.asks
            .extend([0, 1500].map(|ms| (now + Duration::from_millis(ms), false)));
    }

    fn ask_after_focus(&mut self, now: Instant) {
        let next = self.polled.map_or(now, |at| now.max(at + FOCUS_EVERY));
        self.asks.push((next, false));
    }

    /// Whether to ask now, and if so whether for a fresh answer.
    fn due(&mut self, now: Instant) -> Option<bool> {
        let fresh = self
            .asks
            .iter()
            .filter(|(at, _)| *at <= now)
            .map(|(_, fresh)| *fresh)
            .max();
        self.asks.retain(|(at, _)| *at > now);
        fresh
    }
}

impl Home {
    pub fn ask_spotify(&mut self, fresh: bool) {
        if let Some(job) = &self.spotify_job {
            self.follow.polled = Some(Instant::now());
            if let Err(error) = job.send(Command::Status { fresh }) {
                self.spotify_message = error;
            }
        }
    }

    /// Playback can have changed elsewhere while the window was in the background.
    pub fn window_focused(&mut self) {
        self.follow.ask_after_focus(Instant::now());
    }

    /// Sends the questions to Spotify that are due.
    pub fn follow_spotify(&mut self) {
        let now = Instant::now();
        let poll = self.scene == "spotify"
            && self
                .follow
                .polled
                .is_some_and(|at| now.duration_since(at) >= POLL_EVERY);
        if let Some(fresh) = self.follow.due(now).or(poll.then_some(false)) {
            self.ask_spotify(fresh);
        }
        let signed_in = self
            .spotify_status
            .as_ref()
            .is_some_and(|status| status.is_authenticated);
        if self.page == crate::Page::Spotify && signed_in && !self.follow.playlists_asked {
            self.follow.playlists_asked = true;
            if let Some(job) = &self.spotify_job {
                let _ = job.send(Command::Playlists(0));
            }
        }
    }

    pub fn spotify_status_arrived(&mut self, status: SpotifyStatus) {
        let status = self
            .follow
            .merge(self.spotify_status.as_ref(), status, Instant::now());
        if status.is_authenticated {
            if self.ui.settings.spotify_task.is_none() {
                self.ui.settings.spotify_hint = None;
            }
        } else {
            self.spotify_playlists = None;
        }
        self.spotify_status = Some(status);
        self.load_spotify_cover();
    }

    fn load_spotify_cover(&mut self) {
        let url = self
            .spotify_status
            .as_ref()
            .and_then(|status| status.current_cover_art_url.clone());
        if url == self.spotify_art_url {
            return;
        }
        self.spotify_art_url = url.clone();
        let known = url
            .as_ref()
            .and_then(|url| self.spotify_playlist_art.get(url))
            .cloned();
        self.spotify_palette = known.as_deref().map(crate::media::album_palette);
        let missing = url.filter(|_| known.is_none());
        self.spotify_art = known;
        if let (Some(url), Some(job)) = (missing, &self.spotify_job) {
            let _ = job.send(Command::Artwork(url, 1024));
        }
    }

    /// Spotify's own app started, paused or changed something.
    pub fn spotify_system_changed(&mut self, track: SystemTrack) {
        let Some(status) = self
            .spotify_status
            .as_mut()
            .filter(|status| status.is_authenticated)
        else {
            return;
        };
        if status.is_playing != track.playing {
            self.ui.player.forget_playing(Source::Spotify);
        }
        if self.follow.system(status, &track, Instant::now()) {
            if let Some(art) = track.artwork {
                self.spotify_palette = Some(crate::media::album_palette(&art));
                self.spotify_art = Some(art);
            }
        }
        if let Some(job) = &self.spotify_job {
            let _ = job.send(Command::Forget);
        }
        self.follow.ask_after_skip(Instant::now());
    }

    /// Shows the next or previous song at once, and asks Spotify to go there.
    pub fn skip_spotify(&mut self, forward: bool, cx: &mut Context<Self>) {
        let restarts = !forward && self.ui.player.position(Source::Spotify) > RESTART_AFTER_MS;
        let preview = self
            .spotify_status
            .as_ref()
            .filter(|_| !restarts)
            .and_then(|status| {
                if forward {
                    &status.next_track_preview
                } else {
                    &status.prev_track_preview
                }
                .clone()
            });
        match preview {
            Some(song) => self.spotify_preview_arrived(song),
            None => self.ui.player.restart(Source::Spotify),
        }
        self.send_spotify(
            Command::Transport(if forward { "nextTrack" } else { "prevTrack" }),
            cx,
        );
    }

    pub fn spotify_preview_arrived(&mut self, song: TrackPreview) {
        if let Some(status) = &mut self.spotify_status {
            self.follow.preview(status, song, Instant::now());
            self.load_spotify_cover();
        }
    }

    /// The outcome of a button or slider of the Spotify player.
    pub fn spotify_player_done(&mut self, command: &Command, result: Result<(), String>) {
        let now = Instant::now();
        let Err(error) = result else {
            match command {
                Command::Transport("nextTrack" | "prevTrack") => self.follow.ask_after_skip(now),
                Command::Shuffle => self.follow.ask_after_shuffle(now),
                // Several of these can come at once, like while the volume is dragged.
                _ => self.follow.asks.push((now, false)),
            }
            return;
        };
        let name = spotify::name(command);
        self.player_failed(Source::Spotify, name, &error);
        if matches!(command, Command::Transport("nextTrack" | "prevTrack")) {
            self.follow.pin = None;
            self.ask_spotify(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(id: &str) -> SpotifyStatus {
        serde_json::from_value(serde_json::json!({
            "isConfigured": true, "isAuthenticated": true, "hasActiveDevice": true,
            "activeDeviceName": null, "currentTrackName": format!("Song {id}"),
            "currentArtistName": "Artist", "currentCoverArtUrl": null, "currentAlbumName": null,
            "progressMs": 90_000, "durationMs": 200_000, "playbackState": "playing",
            "isPlaying": true, "currentVolumePercent": 50, "currentItemType": "track",
            "currentItemId": id, "isCurrentTrackSaved": true, "isShuffle": false,
            "currentPlaylistId": null, "currentTrackInOwnedPlaylist": false, "grantedScopes": [],
            "usesWebApi": true, "message": ""
        }))
        .unwrap()
    }

    fn song(id: &str) -> TrackPreview {
        serde_json::from_value(serde_json::json!({
            "itemId": id, "itemType": "track", "trackName": format!("Song {id}"),
            "artistName": "Artist", "albumName": null, "coverArtUrl": null, "durationMs": 180_000
        }))
        .unwrap()
    }

    fn system(title: &str, playing: bool) -> SystemTrack {
        SystemTrack {
            title: title.into(),
            artist: "Other".into(),
            album: None,
            playing,
            progress_ms: Some(1000),
            duration_ms: Some(100_000),
            artwork: None,
        }
    }

    fn id(status: &SpotifyStatus) -> &str {
        status.current_item_id.as_deref().unwrap_or("")
    }

    #[test]
    fn a_skip_shows_the_next_song_until_spotify_catches_up() {
        let (mut follow, now) = (Follow::default(), Instant::now());
        let mut shown = status("a");
        follow.preview(&mut shown, song("b"), now);
        assert_eq!((id(&shown), shown.progress_ms), ("b", Some(0)));
        // Spotify still names the old song.
        shown = follow.merge(Some(&shown), status("a"), now);
        assert_eq!(id(&shown), "b");
        shown = follow.merge(Some(&shown), status("b"), now);
        assert!(id(&shown) == "b" && follow.pin.is_none());
        shown = follow.merge(Some(&shown), status("a"), now);
        assert_eq!(id(&shown), "a");
    }

    #[test]
    fn skipping_twice_still_ignores_the_first_song() {
        let (mut follow, now) = (Follow::default(), Instant::now());
        let mut shown = status("a");
        follow.preview(&mut shown, song("b"), now);
        follow.preview(&mut shown, song("b"), now);
        shown = follow.merge(Some(&shown), status("a"), now);
        assert_eq!(id(&shown), "b");
    }

    #[test]
    fn a_skip_that_did_not_happen_is_undone() {
        let (mut follow, now) = (Follow::default(), Instant::now());
        let mut shown = status("a");
        follow.preview(&mut shown, song("b"), now);
        shown = follow.merge(Some(&shown), status("a"), now + PIN_FOR);
        assert_eq!(id(&shown), "a");
        // Neither does it hide that something else started.
        follow.preview(&mut shown, song("b"), now);
        shown = follow.merge(Some(&shown), status("c"), now);
        assert_eq!(id(&shown), "c");
    }

    #[test]
    fn the_system_knows_a_new_song_first() {
        let (mut follow, now) = (Follow::default(), Instant::now());
        let mut shown = status("a");
        assert!(follow.system(&mut shown, &system("New", true), now));
        shown = follow.merge(Some(&shown), status("a"), now);
        assert_eq!(shown.current_track_name.as_deref(), Some("New"));
        shown = follow.merge(Some(&shown), status("b"), now);
        assert_eq!(shown.current_track_name.as_deref(), Some("Song b"));
    }

    #[test]
    fn the_system_reports_a_pause_of_the_same_song() {
        let (mut follow, now) = (Follow::default(), Instant::now());
        let mut shown = status("a");
        assert!(!follow.system(&mut shown, &system(" song A ", false), now));
        assert!(!shown.is_playing && id(&shown) == "a");
    }

    #[test]
    fn questions_are_asked_when_due() {
        let (mut follow, now) = (Follow::default(), Instant::now());
        follow.ask_after_shuffle(now);
        assert_eq!(follow.due(now), Some(false));
        assert_eq!(follow.due(now), None);
        follow.ask_after_skip(now);
        assert_eq!(follow.due(now), Some(true));
        assert_eq!(follow.due(now + Duration::from_millis(1500)), Some(true));
        assert_eq!(follow.due(now + Duration::from_secs(9)), Some(true));
        assert_eq!(follow.due(now + Duration::from_secs(99)), None);
    }

    #[test]
    fn coming_back_to_the_window_asks_at_most_every_five_seconds() {
        let now = Instant::now();
        let mut follow = Follow::default();
        follow.ask_after_focus(now);
        assert_eq!(follow.due(now), Some(false));
        follow.polled = Some(now);
        follow.ask_after_focus(now + Duration::from_secs(1));
        assert_eq!(follow.due(now + Duration::from_secs(4)), None);
        assert_eq!(follow.due(now + Duration::from_secs(5)), Some(false));
    }
}
