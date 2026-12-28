//! What the buttons of a scene do. An action is `namespace.command`, like `teams.toggleMute`.
use crate::{editor, plugins, spotify, ui::player::Source, Home};
use astrodeck_core::ActionSpec;
use gpui::Context;

/// The outcome of an action that ran in the background.
pub struct Done {
    pub action: String,
    pub source: String,
    pub result: Result<(), String>,
}

impl Home {
    /// `spec` is what a plugin's own action does.
    pub fn run_action(
        &mut self,
        action: &str,
        label: &str,
        spec: Option<&ActionSpec>,
        cx: &mut Context<Self>,
    ) {
        let source = match self.scene.as_str() {
            "teams" => "Teams window".into(),
            "vscode" => "VS Code window".into(),
            scene => format!("{scene} window"),
        };
        if action.starts_with("core.") {
            self.core_action(action, label, cx);
        }
        self.log(&source, format!("Clicked {label} ({action})"));
        if let Some(spec) = spec.cloned() {
            self.in_background(action, source, move || plugins::execute(&spec));
        } else if let Err(error) = self.built_in_action(action, &source, cx) {
            self.action_done(Done {
                action: action.into(),
                source,
                result: Err(error),
            });
        }
        cx.notify();
    }

    pub fn action_done(&mut self, done: Done) {
        if let Err(error) = done.result {
            self.log_error(
                &done.source,
                format!("Action failed: {} ({error})", done.action),
            );
        }
    }

    fn in_background(
        &self,
        action: &str,
        source: String,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        let (tx, action) = (self.actions.0.clone(), action.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(Done {
                action,
                source,
                result: work(),
            });
        });
    }

    fn core_action(&mut self, action: &str, label: &str, cx: &mut Context<Self>) {
        match action {
            "core.settings" => {
                self.log(
                    "Settings window",
                    format!("Settings requested from button: {label}"),
                );
                self.open_app("settings", cx);
            }
            "core.refresh" => {
                self.log("Scenes", "Refresh requested from button");
                self.log("Scenes", format!("Active scene: {}", self.scene));
                self.resume_plugin_images();
            }
            "core.plugins" | "core.info" => {
                self.log(
                    "Core actions",
                    format!("Core action from button: {label} ({action})"),
                );
            }
            _ => {}
        }
    }

    fn built_in_action(
        &mut self,
        action: &str,
        source: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (namespace, command) = action
            .split_once('.')
            .ok_or_else(|| format!("Invalid action format: {action}"))?;
        let unknown = |name: &str| Err(format!("Unknown {name} command: {command}"));
        let player = match namespace {
            "spotify" => Source::Spotify,
            "youtubeMusic" => Source::YouTube,
            "media" => Source::Media,
            "core" if matches!(command, "settings" | "plugins" | "refresh" | "info") => {
                return Ok(())
            }
            "core" => return unknown("core"),
            "vscode" => {
                let shortcut = action.to_string();
                self.in_background(action, source.into(), move || editor::execute(&shortcut));
                return Ok(());
            }
            "teams" if command == "chat" || command.starts_with("reaction.") => {
                let job = self.teams_job.as_ref().ok_or("Teams is not connected")?;
                return astrodeck_core::teams::command(&job.state, command);
            }
            "teams" => {
                let shortcut = action.to_string();
                self.in_background(action, source.into(), move || editor::execute(&shortcut));
                return Ok(());
            }
            _ => return Err(format!("Unknown action namespace: {namespace}")),
        };
        match (command, player) {
            ("togglePlay", _) => self.player_toggle(player, cx),
            ("prevTrack", _) => self.player_previous(player, cx),
            ("nextTrack", _) => self.player_next(player, cx),
            ("toggleShuffle", Source::Spotify | Source::YouTube) => self.player_shuffle(player, cx),
            ("like", Source::Spotify | Source::YouTube) => self.player_like(player, cx),
            ("volumeUp", Source::Spotify) => {
                self.send_spotify(spotify::Command::ChangeVolume(6), cx)
            }
            ("volumeDown", Source::Spotify) => {
                self.send_spotify(spotify::Command::ChangeVolume(-6), cx)
            }
            (_, Source::Spotify) => return unknown("Spotify"),
            (_, Source::YouTube) => return unknown("YouTube Music"),
            (_, Source::Media) => return unknown("media"),
        }
        Ok(())
    }
}
