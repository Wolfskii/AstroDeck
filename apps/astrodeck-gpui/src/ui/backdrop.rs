//! The animated background of the whole window, or the glow around the cover.
use super::{kit::*, player::Source};
use crate::{home_shader_palette, media, scene, Home, Page};
use gpui::{canvas, prelude::*, AnyElement, Context, Corners, RenderImage, Window};
use std::{sync::Arc, time::Duration};

/// The style around the cover; the others fill the window.
pub const GLOW: &str = "pulsing-border";

pub struct BackdropState {
    worker: Option<scene::Scene>,
    sent: Option<scene::Look>,
    /// The last picture and its style.
    frame: Option<(String, Arc<RenderImage>)>,
    /// Colors and cover of the song shown last, which other screens keep using.
    colors: Vec<u32>,
    cover: Option<scene::Cover>,
    /// The cover the colors belong to.
    seen: Option<Arc<RenderImage>>,
    /// The size of the cover with the glow, while it is on screen.
    pub glow_size: Option<f32>,
    pub hidden: bool,
}

impl BackdropState {
    pub fn new() -> Self {
        Self {
            worker: None,
            sent: None,
            frame: None,
            colors: scene::DEFAULT_COLORS.to_vec(),
            cover: None,
            seen: None,
            glow_size: None,
            hidden: false,
        }
    }

    /// Whether a background or a glow is on screen.
    pub fn shows(&self) -> bool {
        self.sent.is_some()
    }

    /// Whether the picture that was asked for is there.
    #[cfg(all(windows, debug_assertions))]
    pub fn ready(&self) -> bool {
        self.sent.is_none() || self.frame.is_some()
    }
}

impl Home {
    /// Whether the background fills the window, so screens leave their own out.
    pub fn full_backdrop(&self) -> bool {
        !matches!(self.preferences.scene_background.as_str(), "off" | GLOW)
    }

    pub fn follow_cover(&mut self) {
        let (source, keep) = match self.page {
            Page::Spotify => (Source::Spotify, false),
            Page::YouTube => (Source::YouTube, false),
            Page::Media => (Source::Media, false),
            // Home only takes over a cover while the song plays.
            Page::Home => match self.home_now_playing() {
                Some(playing) if playing.playing => (playing.source, true),
                _ => return,
            },
            _ => return,
        };
        let track = self.track(source);
        let backdrop = &mut self.ui.backdrop;
        match track.art {
            Some(art) => {
                if backdrop
                    .seen
                    .as_ref()
                    .is_some_and(|seen| Arc::ptr_eq(seen, &art))
                {
                    return;
                }
                let palette = media::album_palette(&art);
                backdrop.seen = Some(art.clone());
                if !palette.is_empty() {
                    backdrop.colors = palette;
                } else if keep {
                    return;
                } else {
                    backdrop.colors = scene::DEFAULT_COLORS.to_vec();
                }
                backdrop.cover = Some(scene::Cover(art));
            }
            None if !track.has_art && !keep => {
                backdrop.colors = scene::DEFAULT_COLORS.to_vec();
                backdrop.cover = None;
                backdrop.seen = None;
            }
            None => {}
        }
    }

    fn backdrop_look(&mut self, view: View, scale: f32) -> Option<scene::Look> {
        self.follow_cover();
        let glow = self.preferences.scene_background == GLOW;
        let website = matches!(self.page, Page::CustomView(_));
        if self.ui.backdrop.hidden || self.page == Page::Settings || view.w < 1.0 || view.h < 1.0 {
            return None;
        }
        let size = match self.ui.backdrop.glow_size.filter(|_| glow) {
            Some(size) => (size, size),
            None if self.full_backdrop() && !website => (view.w, view.h),
            None => return None,
        };
        let home = self.page == Page::Home;
        let playing = if home { self.home_now_playing() } else { None };
        let (palette, cover) = if !home || playing.as_ref().is_some_and(|playing| playing.playing) {
            (
                self.ui.backdrop.colors.clone(),
                self.ui.backdrop.cover.clone(),
            )
        } else {
            (
                home_shader_palette(&self.preferences, self.home_hue).to_vec(),
                None,
            )
        };
        let fade = match (home, playing) {
            (true, Some(_)) => 6500,
            (true, None) if self.changing_hue() => 7000,
            _ => 700,
        };
        Some(scene::Look {
            style: self.preferences.scene_background.clone(),
            palette,
            cover,
            fade: Duration::from_millis(fade),
            size,
            scale,
            frozen: self.ui.now.map(|_| crate::scene::FROZEN),
        })
    }

    /// Tells the background what to show, and takes its newest picture.
    pub fn step_backdrop(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let look = self.backdrop_look(view, window.scale_factor());
        let backdrop = &mut self.ui.backdrop;
        if look != backdrop.sent {
            let worker = backdrop.worker.get_or_insert_with(|| {
                let drawn = Arc::new(tokio::sync::Notify::new());
                let ready = drawn.clone();
                cx.spawn(async move |home, cx| loop {
                    drawn.notified().await;
                    if home.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                })
                .detach();
                scene::Scene::start(move || ready.notify_one())
            });
            worker.show(look.clone());
            backdrop.sent = look;
        }
        if let Some(worker) = &backdrop.worker {
            if backdrop
                .sent
                .as_ref()
                .is_some_and(|look| look.style == "spectrum")
            {
                worker.hear(
                    self.audio_frame
                        .as_ref()
                        .filter(|frame| frame.active)
                        .map(|frame| frame.bands.to_vec()),
                );
            }
            if let Some(frame) = worker.take_frame() {
                if let Some((_, old)) = backdrop.frame.replace(frame) {
                    cx.drop_image(old, Some(window));
                }
            }
        }
        // A picture of another style, or from before the background was off, is out of date.
        let style = backdrop.sent.as_ref().map(|look| look.style.as_str());
        if backdrop
            .frame
            .as_ref()
            .is_some_and(|(shown, _)| Some(shown.as_str()) != style)
        {
            if let Some((_, old)) = backdrop.frame.take() {
                cx.drop_image(old, Some(window));
            }
        }
    }

    /// The newest picture, over the whole parent.
    pub fn backdrop_picture(&self) -> Option<AnyElement> {
        let (_, image) = self.ui.backdrop.frame.clone()?;
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let _ = window.paint_image(bounds, Corners::default(), image, 0, false);
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}
