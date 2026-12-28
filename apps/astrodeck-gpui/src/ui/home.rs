//! Home: the clock, what is playing and the weather.
use super::{glyphs, kit::*, player::Source, text::*, SIDE_INSET};
use crate::{clock_font_bytes, format_home_date, locale, weather, Home};
use chrono::Timelike;
use gpui::{
    canvas, div, point, prelude::*, px, rgb, size, AnyElement, Bounds, Context, Corners, Hsla,
    PathBuilder, RenderImage, SharedString, Window,
};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const WAVE_POINTS: usize = 57;

/// Where everything on the clock line sits, in pixels from its top left corner.
struct ClockFace {
    font_size: f32,
    hours: String,
    minutes: String,
    hours_width: f32,
    minutes_width: f32,
    colon_width: f32,
    meridian: &'static str,
    width: f32,
    /// Right edge of the last glyph, which reaches past the line because digits are stretched.
    ink_right: f32,
}

const DIGIT_MARGIN: f32 = 0.12;
const STRETCH: (f32, f32) = (1.46, 1.32);
const LINE: f32 = 0.8;

/// Width of a letter of the clock font, in ems.
fn advance(letter: char) -> f32 {
    static FONT: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    FONT.get_or_init(|| fontdue::Font::from_bytes(clock_font_bytes()?, Default::default()).ok())
        .as_ref()
        .map_or(0.4556, |font| {
            font.metrics(letter, 1000.0).advance_width / 1000.0
        })
}

impl ClockFace {
    /// In a narrow `room` the colon gives way, as far as its dots allow.
    fn new(now: chrono::NaiveDateTime, font_size: f32, room: f32) -> Self {
        let hour = now.hour();
        let (hours, meridian) = if locale::twelve_hour() {
            let shown = if hour.is_multiple_of(12) {
                12
            } else {
                hour % 12
            };
            (shown.to_string(), if hour < 12 { "AM" } else { "PM" })
        } else {
            (hour.to_string(), "")
        };
        let minutes = format!("{:02}", now.minute());
        let measure = |text: &str, size: f32| -> f32 {
            text.chars().map(|letter| advance(letter) * size).sum()
        };
        let digits = |text: &str| measure(text, font_size) - 0.01 * font_size * text.len() as f32;
        let (hours_width, minutes_width) = (digits(&hours), digits(&minutes));
        let small = font_size * 0.16;
        let meridian_width = if meridian.is_empty() {
            0.0
        } else {
            small * DIGIT_MARGIN + measure(meridian, small) + small * 0.08
        };
        let digits_width = hours_width + minutes_width + font_size * (DIGIT_MARGIN * 4.0 + 0.24);
        let colon_width =
            (room - digits_width - meridian_width).clamp(0.16 * font_size, 0.22 * font_size);
        let digits_width = digits_width + colon_width;
        let width = digits_width + meridian_width;
        let mut ink_right =
            digits_width - font_size * DIGIT_MARGIN + minutes_width * (STRETCH.0 - 1.0) / 2.0;
        if !meridian.is_empty() {
            ink_right = ink_right.max(width);
        }
        Self {
            font_size,
            hours,
            minutes,
            hours_width,
            minutes_width,
            colon_width,
            meridian,
            width,
            ink_right,
        }
    }

    /// Space around the line that the stretched digits and their outline may use.
    fn pad(&self) -> f32 {
        (self.font_size * 0.25).ceil() + 16.0
    }

    fn svg(&self, color: u32, outline: Option<(u32, f32)>) -> String {
        use std::fmt::Write;
        let f = self.font_size;
        let pad = self.pad();
        // Arial Narrow: 0.936 em above and 0.212 em below the baseline.
        let (ascent, descent) = ((0.936 * f).round(), (0.212 * f).round());
        let baseline = pad + ((LINE * f - ascent - descent) / 2.0).floor() + ascent;
        let middle = pad + LINE * f / 2.0;
        let (w, h) = (self.width + pad * 2.0, LINE * f + pad * 2.0);
        let stroke = outline.map_or(String::new(), |(color, width)| {
            format!(" stroke=\"#{color:06x}\" stroke-width=\"{width}\" paint-order=\"stroke\"")
        });
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" fill=\"#{color:06x}\" font-family=\"Arial Narrow, Segoe UI, sans-serif\" font-weight=\"700\">"
        );
        let mut digits = |text: &str, left: f32, width: f32| {
            let center = left + width / 2.0;
            let mut x = left;
            let mut places = String::new();
            for letter in text.chars() {
                let _ = write!(places, "{x} ");
                x += (advance(letter) - 0.01) * f;
            }
            let _ = write!(
                svg,
                "<g transform=\"translate({center} {middle}) scale({} {}) translate({} {})\"><text x=\"{places}\" y=\"{baseline}\" font-size=\"{f}\"{stroke}>{text}</text></g>",
                STRETCH.0, STRETCH.1, -center, -middle
            );
        };
        let left = pad + DIGIT_MARGIN * f;
        digits(&self.hours, left, self.hours_width);
        let colon = left + self.hours_width + f * (DIGIT_MARGIN * 2.0);
        let minutes = colon + self.colon_width + f * (DIGIT_MARGIN * 2.0);
        digits(&self.minutes, minutes, self.minutes_width);
        let x = colon + self.colon_width / 2.0;
        for y in [0.21, 0.55] {
            if let Some((color, width)) = outline {
                let _ = write!(
                    svg,
                    "<circle cx=\"{x}\" cy=\"{}\" r=\"{}\" fill=\"#{color:06x}\"/>",
                    pad + y * f,
                    0.08 * f + width
                );
            }
            let _ = write!(
                svg,
                "<circle cx=\"{x}\" cy=\"{}\" r=\"{}\"/>",
                pad + y * f,
                0.08 * f
            );
        }
        if !self.meridian.is_empty() {
            let small = f * 0.16;
            let x = minutes + self.minutes_width + f * DIGIT_MARGIN + small * DIGIT_MARGIN;
            // Bottom of the line, minus its margin and descent.
            let y = pad + LINE * f - small * (0.12 + 0.8 - (0.8 - 1.148) / 2.0 - 0.936);
            let _ = write!(svg, "<text x=\"{x}\" y=\"{y}\" font-size=\"{small}\" letter-spacing=\"{}\"{stroke}>{}</text>", small * 0.04, self.meridian);
        }
        svg.push_str("</svg>");
        svg
    }
}

/// Renders the clock at the window's pixel density, and keeps the last picture.
fn clock_image(svg: String, scale: f32) -> Option<Arc<RenderImage>> {
    use resvg::{tiny_skia, usvg};
    type Last = Option<(String, u32, Arc<RenderImage>)>;
    static LAST: OnceLock<Mutex<Last>> = OnceLock::new();
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    let mut last = LAST.get_or_init(Default::default).lock().ok()?;
    if let Some((key, density, image)) = last.as_ref() {
        if *key == svg && *density == scale.to_bits() {
            return Some(image.clone());
        }
    }
    let fonts = FONTS.get_or_init(|| {
        let mut fonts = usvg::fontdb::Database::new();
        match clock_font_bytes() {
            Some(bytes) => fonts.load_font_data(bytes),
            None => fonts.load_system_fonts(),
        }
        let family = fonts
            .faces()
            .next()
            .and_then(|face| face.families.first())
            .map(|family| family.0.clone());
        if let Some(family) = family {
            fonts.set_sans_serif_family(family);
        }
        Arc::new(fonts)
    });
    let options = usvg::Options {
        fontdb: fonts.clone(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&svg, &options).ok()?;
    let (w, h) = (tree.size().width() * scale, tree.size().height() * scale);
    let mut pixmap = tiny_skia::Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut bytes = Vec::with_capacity(pixmap.data().len());
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        bytes.extend([color.blue(), color.green(), color.red(), color.alpha()]);
    }
    let buffer = image::RgbaImage::from_raw(pixmap.width(), pixmap.height(), bytes)?;
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
    *last = Some((svg, scale.to_bits(), image.clone()));
    Some(image)
}

/// What Home shows under the clock.
pub struct NowPlaying {
    pub source: Source,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

impl Home {
    /// Without a colorful accent or a chosen background, Home slowly wanders through the hues.
    pub fn changing_hue(&self) -> bool {
        let [r, g, b] = [16, 8, 0].map(|shift| {
            (hex(&self.preferences.clock_digit_color, 0xf3d37a) >> shift & 255) as f32 / 255.0
        });
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        !self.preferences.clock_bg_color_custom && high > 0.82 && (high - low) / high < 0.14
    }

    /// Picks the next hue when it is time.
    pub fn step_hue(&mut self) {
        if self.page != crate::Page::Home
            || !self.changing_hue()
            || self
                .home_now_playing()
                .is_some_and(|playing| playing.playing)
        {
            self.home_hue_changed = Instant::now();
        } else if self.home_hue_changed.elapsed() >= Duration::from_secs(18) {
            let jump = 50 + (chrono::Local::now().timestamp_micros() % 160) as u16;
            self.home_hue = (self.home_hue + jump) % 360;
            self.home_hue_changed = Instant::now();
        }
    }

    fn home_track(&self, source: Source) -> Option<NowPlaying> {
        let track = self.track(source);
        let clean = |text: Option<String>| text.map(|t| t.trim().to_string()).unwrap_or_default();
        let (title, artist) = (clean(track.name), clean(track.artist));
        (!title.is_empty() || !artist.is_empty()).then_some(NowPlaying {
            source,
            title,
            artist,
            playing: track.playing,
        })
    }

    pub fn home_now_playing(&mut self) -> Option<NowPlaying> {
        let order = [Source::Spotify, Source::YouTube, Source::Media];
        let playing = order.into_iter().find(|&source| self.track(source).playing);
        if playing.is_some() {
            self.ui.home_source = playing;
        }
        match playing.or(self.ui.home_source) {
            Some(source) => self.home_track(source),
            None => order.into_iter().find_map(|source| self.home_track(source)),
        }
    }

    /// One step of the line. With audio analysis its height follows the frequency bands, bass in
    /// the middle; without it the line keeps a steady movement.
    fn step_wave(&mut self) -> Vec<(f32, f32)> {
        let elapsed = self.ui.wave_frame.elapsed().as_secs_f32().min(0.1);
        self.ui.wave_frame = Instant::now();
        // The web app moved the line once per 60 Hz frame.
        let steps = if self.ui.now.is_some() {
            1.0
        } else {
            elapsed * 60.0
        };
        self.ui.wave_phase += 0.11 * steps;
        let phase = self.ui.wave_phase;
        let audio = self.audio_frame.as_ref().filter(|frame| frame.active);
        let half = (WAVE_POINTS - 1) as f32 / 2.0;
        let mut points = Vec::with_capacity(WAVE_POINTS);
        for index in 0..WAVE_POINTS {
            let from_center = (index as f32 - half).abs() / half;
            let target = audio.map_or(0.84, |frame| {
                (sample_band(&frame.bands, from_center) * 1.1 + frame.beat * 0.25).min(1.0)
            });
            let level = &mut self.ui.wave_levels[index];
            let rate: f32 = if target > *level { 0.5 } else { 0.16 };
            *level += (target - *level) * (1.0 - (1.0 - rate).powf(steps));
            let scale = 0.2 + *level * 0.95;
            let t = phase + index as f32 * 0.62;
            let wave = t.sin() * 6.4 + (t * 2.15 + 0.8).sin() * 3.1 + (t * 0.45).sin() * 1.4;
            let y = (12.0 + wave * scale).clamp(1.0, 23.0);
            points.push((index as f32 / (WAVE_POINTS - 1) as f32, y / 24.0));
        }
        points
    }

    fn home_transport(
        &self,
        playing: bool,
        source: Source,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let button = |id: &'static str, svg: &'static str| {
            div()
                .id(id)
                .size(px(rem(3.4)))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(|style| style.bg(white(0.12)))
                .child(icon(svg, rem(2.15)))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(rem(0.35)))
            .text_color(color)
            .child(
                button("home-previous", glyphs::PREVIOUS)
                    .on_click(cx.listener(move |home, _, _, cx| home.player_previous(source, cx))),
            )
            .child(
                button(
                    "home-toggle",
                    if playing { glyphs::PAUSE } else { glyphs::PLAY },
                )
                .on_click(cx.listener(move |home, _, _, cx| home.player_toggle(source, cx))),
            )
            .child(
                button("home-next", glyphs::NEXT)
                    .on_click(cx.listener(move |home, _, _, cx| home.player_next(source, cx))),
            )
            .into_any_element()
    }

    fn home_playback(
        &mut self,
        playing: NowPlaying,
        width: f32,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let color: Hsla = rgb(hex(&self.preferences.clock_digit_color, 0xf3d37a)).into();
        let points = if playing.playing {
            window.request_animation_frame();
            self.step_wave()
        } else {
            let phase = self.ui.wave_phase;
            self.ui.wave_frame = Instant::now();
            let points = self.step_wave();
            self.ui.wave_phase = phase;
            points
        };
        let label = [playing.title.as_str(), playing.artist.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" - ");
        let (svg, tint) = match playing.source {
            Source::Spotify => (glyphs::app("spotify"), rgb(0x1db954).into()),
            Source::YouTube => (glyphs::app("youtubeMusic"), rgb(0xff0033).into()),
            Source::Media => (glyphs::app("media"), color),
        };
        let source = playing.source;
        div()
            .flex()
            .flex_col()
            .w(px(width))
            .gap(px(rem(0.85)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let mut path = PathBuilder::stroke(px(2.4));
                        for (index, (x, y)) in points.iter().enumerate() {
                            let at = bounds.origin
                                + point(bounds.size.width * *x, bounds.size.height * *y);
                            if index == 0 {
                                path.move_to(at)
                            } else {
                                path.line_to(at)
                            }
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    },
                )
                .w_full()
                .h(px(rem(2.1))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(rem(1.0)))
                    .w_full()
                    .child(
                        div()
                            .id("home-playing")
                            .group("home-playing")
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(rem(0.55)))
                            .cursor_pointer()
                            .on_click(
                                cx.listener(move |home, _, _, cx| home.open_app(source.app(), cx)),
                            )
                            .child(icon(svg, rem(2.15)).color(tint))
                            .child(
                                div()
                                    .min_w_0()
                                    .relative()
                                    .child(
                                        kit_label(label)
                                            .size(view.fluid(1.05, 1.7, 1.35))
                                            .weight(650.)
                                            .leading(1.2)
                                            .color(color),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .right_0()
                                            .bottom(px(1.))
                                            .h(px(1.))
                                            .group_hover("home-playing", move |style| {
                                                style.bg(color)
                                            }),
                                    ),
                            ),
                    )
                    .child(self.home_transport(playing.playing, source, color, cx)),
            )
            .into_any_element()
    }

    fn home_weather(&self, view: View, cx: &mut Context<Self>) -> AnyElement {
        let ink = rgb(0xf5f5f7);
        let Some(snapshot) = &self.weather else {
            return div()
                .max_w(px(rem(18.)))
                .child(
                    para(self.weather_status.clone())
                        .size(rem(1.35))
                        .weight(600.)
                        .leading(1.35)
                        .color(alpha(0xf5f5f7, 0.72)),
                )
                .into_any_element();
        };
        let enabled = self.app_enabled("weather");
        let card = self.preferences.clock_weather_card;
        let icon_size = view.fluid(3.7, 7., 5.7);
        let condition = view.fluid(1.65, 3.1, 2.55);
        div()
            .id("home-weather")
            .relative()
            .flex()
            .flex_col()
            .items_start()
            .min_w_0()
            .text_color(ink)
            .when(enabled, |card| {
                card.cursor_pointer()
                    .on_click(cx.listener(|home, _, _, cx| home.open_app("weather", cx)))
            })
            .when(card, |card| {
                card.child(outer_shadow(32., 12., 32., 0.22))
                    .rounded(px(32.))
                    .pt(px(rem(5.4)))
                    .pr(px(rem(8.2)))
                    .pb(px(rem(5.6)))
                    .pl(px(rem(5.4)))
                    .bg(alpha(0x0a0e16, 0.38))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(condition * 0.45))
                    .child(icon(weather::icon_svg(snapshot.icon), icon_size))
                    .child(
                        flat(snapshot.label)
                            .size(condition)
                            .weight(650.)
                            .spacing(-0.02)
                            .leading(1.),
                    ),
            )
            .child(
                flat(super::weather::degrees(snapshot.temperature))
                    .size(view.fluid(7.6, 18., 13.5))
                    .weight(700.)
                    .spacing(-0.045)
                    .leading(0.9),
            )
            .child(
                div().w_full().mt(px(10.)).child(
                    para(snapshot.city.clone())
                        .size(view.fluid(1.45, 2.5, 1.9))
                        .weight(600.)
                        .color(alpha(0xf5f5f7, 0.55)),
                ),
            )
            .into_any_element()
    }

    pub fn home_view(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.step_hue();
        let now = self.ui.now();
        let stacked = view.w <= 800.;
        let inner = view.w - SIDE_INSET;
        // `1.55fr 1fr` with an 8vw gap, or rows of `1.2fr 0.8fr` in small windows.
        let clock_column = if stacked {
            inner
        } else {
            (inner - view.vw(8.)) * 1.55 / 2.55
        };
        let clock_height = if stacked { view.h * 0.6 } else { view.h };
        let font_size = view.vh(60.).min(view.vw(17.));
        let room = clock_column - view.vw(7.);
        let face = ClockFace::new(now, font_size, room);
        let block = face.width.min(room);
        let left = view.vw(3.) + (room - block) / 2.;
        let top = (clock_height - LINE * font_size) / 2.;

        let color = hex(&self.preferences.clock_digit_color, 0xf3d37a);
        let outline = self.preferences.clock_digit_border.then(|| {
            (
                hex(&self.preferences.clock_digit_border_color, 0x111111),
                f32::from(self.preferences.clock_digit_border_width),
            )
        });
        let pad = face.pad();
        let digits = clock_image(face.svg(color, outline), window.scale_factor());
        let date_edge = (block - face.ink_right).round();
        let playing = self.home_now_playing();
        let playback =
            playing.map(|playing| self.home_playback(playing, block * 1.09, view, window, cx));

        let clock = div()
            .relative()
            .flex_none()
            .w(px(clock_column))
            .h(px(clock_height))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let Some(digits) = digits else { return };
                        let factor = window.scale_factor();
                        let source = digits.size(0);
                        let area = size(
                            px(source.width.0 as f32 / factor),
                            px(source.height.0 as f32 / factor),
                        );
                        let origin = bounds.origin - point(px(pad), px(pad));
                        let _ = window.paint_image(
                            Bounds::new(origin, area),
                            Corners::default(),
                            digits,
                            0,
                            false,
                        );
                    },
                )
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(block))
                .h(px(LINE * font_size)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(left - 600.))
                    .w(px(block + 600. - date_edge))
                    .bottom(px(clock_height - top + font_size * 0.2))
                    .child(
                        flat(format_home_date(now.date()))
                            .size(view.fluid(1.2, 2.15, 1.8))
                            .weight(450.)
                            .spacing(0.01)
                            .leading(1.2)
                            .right()
                            .color(rgb(color)),
                    ),
            )
            .children(playback.map(|playback| {
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top + LINE * font_size + rem(4.2)))
                    .child(playback)
            }));
        let weather = div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .map(|pane| {
                if stacked {
                    pane.items_start().px(px(28.)).pt(px(8.)).pb(px(36.))
                } else {
                    pane.items_center()
                        .py(px(48.))
                        .pl(px(view.vw(4.)))
                        .pr(px(view.vw(5.).clamp(28., 88.)))
                }
            })
            .child(self.home_weather(view, cx));
        let solid = !self.full_backdrop();
        div()
            .size_full()
            .pl(px(SIDE_INSET))
            .when(solid, |view| view.bg(rgb(0x000000)))
            .child(
                div()
                    .size_full()
                    .flex()
                    .map(|pane| {
                        if stacked {
                            pane.flex_col()
                        } else {
                            pane.gap(px(view.vw(8.)))
                        }
                    })
                    .child(clock)
                    .child(weather),
            )
            .into_any_element()
    }
}

fn kit_label(text: impl Into<SharedString>) -> Txt {
    label(text)
}

/// Loudness between bass (0) and treble (1), interpolated between the two nearest bands.
fn sample_band(bands: &[f32], position: f32) -> f32 {
    if bands.is_empty() {
        return 0.0;
    }
    let at = position.clamp(0.0, 1.0) * (bands.len() - 1) as f32;
    let low = at.floor() as usize;
    let high = (low + 1).min(bands.len() - 1);
    bands[low] + (bands[high] - bands[low]) * (at - low as f32)
}
