//! Weather: the forecast in front of a moving sky.
use super::{kit::*, scroll, text::*, SIDE_INSET};
use crate::{locale, weather, Home, Page};
use chrono::{Datelike, NaiveDate};
use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, size,
    AnyElement, Bounds, Context, Corners, Div, PathBuilder, RenderImage, ScrollHandle, Window,
};
use std::sync::Arc;
use std::time::Instant;

const INK: u32 = 0xf5f5f7;
/// The sky is soft, so it is drawn at a quarter of the resolution.
const COARSE: f32 = 4.0;

struct Drop {
    left: f32,
    delay: f32,
    duration: f32,
    length: f32,
    opacity: f32,
    drift: f32,
}

struct Cloud {
    left: f32,
    top: f32,
    /// Size of the picture with its soft edge.
    w: f32,
    h: f32,
    seconds: f32,
    back: bool,
    picture: Arc<RenderImage>,
}

/// The still parts of the sky for one weather and window size.
struct Sky {
    made_for: (&'static str, bool, u32, u32),
    wash: Arc<RenderImage>,
    clouds: Vec<Cloud>,
}

/// What only this view knows. It starts over each time the view opens.
#[derive(Default)]
pub struct WeatherState {
    opened: Option<Instant>,
    sky: Option<Sky>,
    drops: Vec<Drop>,
    scroll: ScrollHandle,
    /// Height of the forecast in a narrow window.
    tall: f32,
}

/// A color with alpha, not premultiplied, 0 to 1.
type Paint = [f32; 4];

fn paint(color: u32, alpha: f32) -> Paint {
    let part = |shift: u32| ((color >> shift) & 0xff) as f32 / 255.0;
    [part(16), part(8), part(0), alpha]
}

fn over(below: Paint, above: Paint) -> Paint {
    let a = above[3] + below[3] * (1.0 - above[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mix = |i: usize| (above[i] * above[3] + below[i] * below[3] * (1.0 - above[3])) / a;
    [mix(0), mix(1), mix(2), a]
}

fn stops(list: &[(f32, Paint)], at: f32) -> Paint {
    let last = list[list.len() - 1];
    if at <= list[0].0 {
        return list[0].1;
    }
    for pair in list.windows(2) {
        let ((from, a), (to, b)) = (pair[0], pair[1]);
        if at <= to {
            let t = (at - from) / (to - from).max(f32::EPSILON);
            // CSS mixes premultiplied colors.
            let alpha = a[3] + (b[3] - a[3]) * t;
            let mix = |i: usize| {
                if alpha <= 0.0 {
                    0.0
                } else {
                    (a[i] * a[3] * (1.0 - t) + b[i] * b[3] * t) / alpha
                }
            };
            return [mix(0), mix(1), mix(2), alpha];
        }
    }
    last.1
}

/// Rows of colors become a picture for the GPU, which wants blue first.
fn picture(w: usize, h: usize, pixel: impl Fn(usize, usize) -> Paint) -> Arc<RenderImage> {
    let buffer = image::RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let [r, g, b, a] = pixel(x as usize, y as usize)
            .map(|part| (part * 255.0).round().clamp(0.0, 255.0) as u8);
        image::Rgba([b, g, r, a])
    });
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

fn blur(values: &mut Vec<Paint>, w: usize, h: usize, sigma: f32) {
    let far = (sigma * 3.0).ceil() as isize;
    let weights: Vec<f32> = (-far..=far)
        .map(|at| (-(at as f32 / sigma).powi(2) / 2.0).exp())
        .collect();
    let total: f32 = weights.iter().sum();
    for value in values.iter_mut() {
        (0..3).for_each(|i| value[i] *= value[3]);
    }
    for sideways in [true, false] {
        let source = std::mem::take(values);
        *values = (0..w * h)
            .map(|index| {
                let (x, y) = ((index % w) as isize, (index / w) as isize);
                let mut sum = [0.0; 4];
                for (step, weight) in (-far..=far).zip(&weights) {
                    let (x, y) = if sideways {
                        (x + step, y)
                    } else {
                        (x, y + step)
                    };
                    if x >= 0 && y >= 0 && x < w as isize && y < h as isize {
                        let value = source[y as usize * w + x as usize];
                        (0..4).for_each(|i| sum[i] += value[i] * weight / total);
                    }
                }
                sum
            })
            .collect();
    }
    for value in values.iter_mut() {
        if value[3] > 0.0 {
            (0..3).for_each(|i| value[i] /= value[3]);
        }
    }
}

/// A blurred shape, `reach` larger than itself on every side. Returns the picture and its size.
fn soft(
    w: f32,
    h: f32,
    reach: f32,
    sigma: f32,
    shape: impl Fn(f32, f32) -> Paint,
) -> (Arc<RenderImage>, f32, f32) {
    let cells = |side: f32| ((side + reach * 2.0) / COARSE).ceil().max(1.0) as usize;
    let (cw, ch) = (cells(w), cells(h));
    let mut values: Vec<Paint> = (0..cw * ch)
        .map(|index| {
            let (x, y) = ((index % cw) as f32, (index / cw) as f32);
            shape((x + 0.5) * COARSE - reach, (y + 0.5) * COARSE - reach)
        })
        .collect();
    blur(&mut values, cw, ch, sigma / COARSE);
    (
        picture(cw, ch, |x, y| values[y * cw + x]),
        cw as f32 * COARSE,
        ch as f32 * COARSE,
    )
}

/// `radial-gradient(<rx>% <ry>% at <x>% <y>%, color, transparent <end>%)`
struct Glow(f32, f32, f32, f32, u32, f32, f32);

impl Glow {
    /// At a place given in fractions of the box.
    fn at(&self, x: f32, y: f32) -> Paint {
        let away = ((x * 100.0 - self.2) / self.0).hypot((y * 100.0 - self.3) / self.1);
        paint(
            self.4,
            self.5 * (1.0 - away / (self.6 / 100.0)).clamp(0.0, 1.0),
        )
    }
}

impl Sky {
    fn new(scene: &'static str, is_day: bool, view: View) -> Self {
        let solid = |stops: &[(f32, u32)]| {
            stops
                .iter()
                .map(|&(at, color)| (at, paint(color, 1.0)))
                .collect::<Vec<_>>()
        };
        let (glow, down) = match (scene, is_day) {
            ("clear", true) => (
                Some(Glow(70., 55., 78., 8., 0xffc45c, 0.45, 58.)),
                solid(&[(0.0, 0x1d4e89), (0.48, 0x0d2138), (1.0, 0x071018)]),
            ),
            ("clear", false) => (
                Some(Glow(50., 40., 80., 12., 0xd2dcff, 0.22, 60.)),
                solid(&[(0.0, 0x070b18), (1.0, 0x05070e)]),
            ),
            ("partly", _) => (
                Some(Glow(60., 45., 75., 10., 0xffd282, 0.28, 62.)),
                solid(&[(0.0, 0x24344a), (1.0, 0x121922)]),
            ),
            ("rain" | "thunder", _) => (None, solid(&[(0.0, 0x1c2430), (0.7, 0x0a0d12)])),
            ("snow", _) => (None, solid(&[(0.0, 0x2c3644), (1.0, 0x12161c)])),
            _ => (None, solid(&[(0.0, 0x2a313b), (1.0, 0x14181e)])),
        };
        let mist = [
            Glow(60., 40., 30., 70., 0xe6ecf2, 0.2, 70.),
            Glow(50., 35., 70., 60., 0xe6ecf2, 0.16, 72.),
        ];
        let cells = |side: f32| (side / COARSE).ceil().max(1.0) as usize;
        let (cw, ch) = (cells(view.w), cells(view.h));
        let wash = picture(cw, ch, |x, y| {
            let (x, y) = (
                (x as f32 + 0.5) * COARSE / view.w,
                (y as f32 + 0.5) * COARSE / view.h,
            );
            let mut color = stops(&down, y);
            if let Some(glow) = &glow {
                color = over(color, glow.at(x, y));
            }
            if scene == "fog" {
                color = over(over(color, mist[1].at(x, y)), mist[0].at(x, y));
            }
            color
        });

        let mut clouds = Vec::new();
        if matches!(scene, "clear" | "partly") {
            let side = view.vh(if is_day { 18.0 } else { 10.0 });
            let disc: Vec<(f32, Paint)> = if is_day {
                vec![
                    (0.0, paint(0xfff4c8, 1.0)),
                    (0.42, paint(0xf0c14a, 1.0)),
                    (0.7, [0.0; 4]),
                ]
            } else {
                vec![
                    (0.0, paint(0xf4f7ff, 1.0)),
                    (0.46, paint(0xc9d4ee, 1.0)),
                    (0.72, [0.0; 4]),
                ]
            };
            let radius = side / 2.0;
            let reach = if is_day { 12.0 } else { 72.0 };
            let shine = |x: f32, y: f32| {
                let away = (x - radius).hypot(y - radius);
                // `circle` reaches to the farthest corner, and the box is cut round.
                let mut color = stops(&disc, away / (radius * std::f32::consts::SQRT_2));
                color[3] *= (radius - away + 0.5).clamp(0.0, 1.0);
                color
            };
            let (disc, w, h) = soft(side, side, reach, 2.0, shine);
            let place = |picture, w, h| Cloud {
                left: view.w * 0.86 - side - reach,
                top: view.h * 0.08 - reach,
                w,
                h,
                seconds: 0.0,
                back: false,
                picture,
            };
            if !is_day {
                // The glow of the moon, only outside of it.
                let (halo, w, h) = soft(side, side, reach, 20.0, |x, y| {
                    paint(
                        0xdce6ff,
                        0.25 * (radius - (x - radius).hypot(y - radius) + 0.5).clamp(0.0, 1.0),
                    )
                });
                clouds.push(place(halo, w, h));
            }
            clouds.push(place(disc, w, h));
        }
        if scene != "clear" {
            let wet = matches!(scene, "rain" | "thunder");
            let (tone, sigma) = if wet {
                (paint(0x5a6676, 0.22 * 0.7), 28.0)
            } else {
                (paint(0xd2dce6, 0.16), 18.0)
            };
            let second = if wet { tone } else { paint(0xaab6c4, 0.2) };
            let height = |vh: f32| view.vh(if wet { 18.0 } else { vh });
            for (left, top, w, h, seconds, back, tone) in [
                (
                    -0.08 * view.w,
                    0.08,
                    view.vw(46.),
                    height(28.),
                    28.,
                    false,
                    tone,
                ),
                (
                    0.28 * view.w,
                    0.18,
                    view.vw(38.),
                    height(22.),
                    36.,
                    true,
                    second,
                ),
                (
                    1.1 * view.w - view.vw(42.),
                    0.04,
                    view.vw(42.),
                    height(28.),
                    42.,
                    false,
                    tone,
                ),
            ] {
                let reach = sigma * 3.0;
                let (picture, pw, ph) = soft(w, h, reach, sigma, |x, y| {
                    let away = ((x - w / 2.0) / (w / 2.0)).hypot((y - h / 2.0) / (h / 2.0));
                    let edge = (1.0 - away) * w.min(h) / 2.0 / COARSE;
                    [
                        tone[0],
                        tone[1],
                        tone[2],
                        tone[3] * (edge + 0.5).clamp(0.0, 1.0),
                    ]
                });
                clouds.push(Cloud {
                    left: left - reach,
                    top: top * view.h - reach,
                    w: pw,
                    h: ph,
                    seconds,
                    back,
                    picture,
                });
            }
        }
        Self {
            made_for: (scene, is_day, view.w.to_bits(), view.h.to_bits()),
            wash,
            clouds,
        }
    }

    fn forget(self, window: &mut Window, cx: &mut gpui::App) {
        for picture in self
            .clouds
            .into_iter()
            .map(|cloud| cloud.picture)
            .chain([self.wash])
        {
            cx.drop_image(picture, Some(window));
        }
    }
}

/// How bright the lightning is, `at` a point of its 8 seconds.
fn lightning(at: f32) -> f32 {
    let frames = [
        (0.0, 0.0),
        (0.88, 0.0),
        (0.89, 0.55),
        (0.9, 0.05),
        (0.92, 0.7),
        (0.93, 0.0),
        (1.0, 0.0),
    ];
    for pair in frames.windows(2) {
        let ((from, a), (to, b)) = (pair[0], pair[1]);
        if at <= to {
            return a + (b - a) * bezier((at - from) / (to - from), 0.25, 0.1, 0.25, 1.0);
        }
    }
    0.0
}

fn paint_rain(drops: &[Drop], seconds: f32, bounds: Bounds<gpui::Pixels>, window: &mut Window) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (sin, cos) = 16.0_f32.to_radians().sin_cos();
    for one in drops {
        let at = ((seconds - one.delay) / one.duration).fract();
        let x = w * one.left / 100.0 + 0.5 + w * one.drift / 100.0 * at;
        let y = h * (-0.08 - 0.12 + 1.24 * at) + one.length / 2.0;
        // The keyframes end with `rotate(16deg)`, so the drop leans while it falls straight.
        let half = one.length / 2.0;
        let mut path = PathBuilder::fill();
        for (index, (dx, dy)) in [(-0.5, -half), (0.5, -half), (0.5, half), (-0.5, half)]
            .into_iter()
            .enumerate()
        {
            let corner =
                bounds.origin + point(px(x + dx * cos - dy * sin), px(y + dx * sin + dy * cos));
            if index == 0 {
                path.move_to(corner)
            } else {
                path.line_to(corner)
            }
        }
        path.close();
        if let Ok(path) = path.build() {
            let water = |opacity: f32| alpha(0xe8f0f8, opacity * one.opacity);
            window.paint_path(
                path,
                linear_gradient(
                    180.,
                    linear_color_stop(water(0.0), 0.),
                    linear_color_stop(water(0.9), 1.),
                ),
            );
        }
    }
}

fn paint_snow(seconds: f32, bounds: Bounds<gpui::Pixels>, window: &mut Window) {
    for (w, h, period, opacity) in [(48.0, 64.0, 8.0, 0.85), (28.0, 40.0, 5.5, 0.85 * 0.7)] {
        let at = (seconds / period).fract();
        let (dx, dy) = ((16.0 * at) % w, (-40.0 + 160.0 * at).rem_euclid(h));
        let columns = (f32::from(bounds.size.width) / w) as i32 + 1;
        let rows = (f32::from(bounds.size.height) / h) as i32 + 1;
        for row in -1..=rows {
            for column in -1..=columns {
                let center = point(
                    px(dx + (column as f32 + 0.5) * w),
                    px(dy + (row as f32 + 0.5) * h),
                );
                let flake = Bounds::new(
                    bounds.origin + center - point(px(1.75), px(1.75)),
                    size(px(3.5), px(3.5)),
                );
                window.paint_quad(fill(flake, white(opacity)).corner_radii(Corners::all(px(1.75))));
            }
        }
    }
}

/// JavaScript rounds halves up.
pub fn degrees(value: f64) -> String {
    format!("{}°", (value + 0.5).floor() as i64)
}

fn percent(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

impl Home {
    pub fn leave_weather(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Weather && self.ui.weather.opened.is_some() {
            let old = std::mem::take(&mut self.ui.weather);
            if let Some(sky) = old.sky {
                sky.forget(window, cx);
            }
        }
    }

    fn sky(
        &mut self,
        scene: &'static str,
        is_day: bool,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let frozen = self.ui.now.is_some();
        let hue = self.home_hue;
        let state = &mut self.ui.weather;
        let opened = *state.opened.get_or_insert_with(Instant::now);
        let seconds = if frozen {
            1.9
        } else {
            opened.elapsed().as_secs_f32()
        };
        let wanted = (scene, is_day, view.w.to_bits(), view.h.to_bits());
        if state.sky.as_ref().is_none_or(|sky| sky.made_for != wanted) {
            if let Some(old) = state.sky.replace(Sky::new(scene, is_day, view)) {
                old.forget(window, cx);
            }
        }
        let raining = matches!(scene, "rain" | "thunder");
        if raining && state.drops.is_empty() {
            let chance = || {
                if frozen {
                    f32::from(hue) / 360.0
                } else {
                    crate::chance()
                }
            };
            state.drops = (0..140)
                .map(|_| Drop {
                    left: chance() * 108.0 - 4.0,
                    delay: -(chance() * 1.8),
                    duration: 0.42 + chance() * 0.55,
                    length: 7.0 + chance() * 12.0,
                    opacity: 0.22 + chance() * 0.38,
                    drift: -(6.0 + chance() * 10.0),
                })
                .collect();
        }
        if !frozen && scene != "clear" {
            window.request_animation_frame();
        }
        let sky = state.sky.as_ref().expect("made above");
        let wash = sky.wash.clone();
        let clouds: Vec<_> = sky
            .clouds
            .iter()
            .map(|cloud| {
                let along = if cloud.seconds > 0.0 {
                    (seconds / cloud.seconds).fract()
                } else {
                    0.0
                };
                let along = if cloud.back { 1.0 - along } else { along };
                (
                    cloud.picture.clone(),
                    cloud.left + view.vw(8.0) * along,
                    cloud.top,
                    cloud.w,
                    cloud.h,
                )
            })
            .collect();
        let drops = if raining {
            std::mem::take(&mut state.drops)
        } else {
            Vec::new()
        };
        let drops = std::rc::Rc::new(drops);
        let falling = drops.clone();
        let home = cx.weak_entity();
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let whole = Bounds::new(
                            bounds.origin,
                            wash.size(0).map(|side| px(i32::from(side) as f32 * COARSE)),
                        );
                        let _ = window.paint_image(whole, Corners::default(), wash, 0, false);
                        for (picture, x, y, w, h) in clouds {
                            let area = Bounds::new(
                                bounds.origin + point(px(x), px(y)),
                                size(px(w), px(h)),
                            );
                            let _ = window.paint_image(area, Corners::default(), picture, 0, false);
                        }
                        if raining {
                            paint_rain(&falling, seconds, bounds, window);
                            // The drops are kept for the next frame.
                            drop(falling);
                            if let Ok(drops) = std::rc::Rc::try_unwrap(drops) {
                                let _ = home.update(cx, |home, _| home.ui.weather.drops = drops);
                            }
                        }
                        if scene == "snow" {
                            paint_snow(seconds, bounds, window);
                        }
                        if scene == "thunder" {
                            window.paint_quad(fill(
                                bounds,
                                alpha(0xebf2ff, 0.72 * lightning((seconds / 8.0).fract())),
                            ));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(gradient(
                true,
                &[(0.0, black(0.42)), (0.45, black(0.18)), (1.0, black(0.4))],
            ))
    }

    pub fn weather_view(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = div()
            .relative()
            .size_full()
            .bg(rgb(0x10141c))
            .text_color(rgb(INK));
        let Some(weather) = self.weather.clone() else {
            return base
                .flex()
                .items_center()
                .justify_center()
                .p(px(32.))
                .pl(px(SIDE_INSET + 32.))
                .child(para(self.weather_status.clone()).size(rem(1.2)).center())
                .into_any_element();
        };
        let sky = self.sky(
            weather::scene(weather.code),
            weather.is_day,
            view,
            window,
            cx,
        );
        let stacked = view.w <= 980.0;
        let meta = view.fluid(1.0, 1.4, 1.2);
        let line = |text: String| flat(text).size(meta).weight(600.).color(alpha(INK, 0.78));
        let now_icon = view.fluid(6.5, 10., 9.);
        let now = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .max_w_full()
            .gap(px(17.6))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        para(weather.place.clone())
                            .center()
                            .size(view.fluid(1.0, 1.6, 1.35))
                            .weight(650.)
                            .color(alpha(INK, 0.72)),
                    )
                    .child(
                        div().mt(px(6.)).child(
                            flat(degrees(weather.temperature))
                                .size(view.fluid(5.5, 9., 8.5))
                                .weight(560.)
                                .spacing(-0.045)
                                .leading(0.9),
                        ),
                    )
                    .child(
                        div().mt(px(8.)).child(
                            flat(weather.label)
                                .size(view.fluid(1.35, 2., 1.8))
                                .weight(700.),
                        ),
                    )
                    .children(weather.rain_chance.map(|rain| {
                        div()
                            .mt(px(6.))
                            .child(line(format!("Chance of rain {}%", percent(rain))))
                    }))
                    .children(weather.humidity.map(|damp| {
                        div()
                            .mt(px(6.))
                            .child(line(format!("Humidity {}%", percent(damp))))
                    })),
            )
            .child(icon(weather::icon_svg(weather.icon), now_icon));
        let day_icon = view.fluid(3.2, 4.6, 4.2);
        let small = view.fluid(0.85, 1.15, 1.0);
        let days = weather.days.iter().map(|day| {
            let when = |text: String| {
                flat(text)
                    .size(view.fluid(0.95, 1.3, 1.15))
                    .weight(750.)
                    .spacing(0.04)
            };
            let date = NaiveDate::parse_from_str(&day.date, "%Y-%m-%d").unwrap_or_default();
            let weekday = locale::weekday(date).to_uppercase();
            let dim = |text: String| para(text).size(small).weight(600.).color(alpha(INK, 0.78));
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .map(|day| {
                    if stacked {
                        day.justify_between()
                    } else {
                        day.flex_col().flex_1().text_center()
                    }
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .when(!stacked, |when| when.items_center())
                        .child(when(date.day().to_string()))
                        .child(when(weekday)),
                )
                .child(icon(weather::icon_svg(day.icon), day_icon))
                .child(
                    flat(format!("{}/{}", degrees(day.low), degrees(day.high)))
                        .size(view.fluid(1.15, 1.7, 1.45))
                        .weight(700.),
                )
                .child(dim(day.label.to_string()))
                .children(
                    day.rain_chance
                        .map(|rain| dim(format!("Rain {}%", percent(rain)))),
                )
        });
        let gap = view.vw(2.).clamp(12., 28.);
        let (top, side) = (48., view.vw(4.));
        let forecast = div()
            .flex()
            .pt(px(top))
            .pb(px(top))
            .pl(px(SIDE_INSET + side))
            .pr(px(side))
            .gap(px(gap));
        if stacked {
            // Centered like `align-content: center`: what does not fit above cannot be reached.
            let handle = self.ui.weather.scroll.clone();
            let bar = scroll::Bar {
                thumb: rgb(0x8b8b8b).into(),
                track: rgb(0xfcfcfc).into(),
            };
            let home = cx.weak_entity();
            let measure = canvas(
                move |bounds, _, cx| {
                    let _ = home.update(cx, |home, cx| {
                        let tall = f32::from(bounds.size.height);
                        if (tall - home.ui.weather.tall).abs() > 0.5 {
                            home.ui.weather.tall = tall;
                            cx.notify();
                        }
                    });
                },
                |_, (), _, _| (),
            );
            let spare = (view.h - top * 2.0 - self.ui.weather.tall) / 2.0;
            let list = div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(gap))
                .w_full()
                .mt(px(spare))
                .child(div().flex().child(now))
                .children(days)
                .child(measure.absolute().inset_0());
            let content = div().id("weather-forecast").child(forecast.child(list));
            return base
                .child(sky)
                .child(
                    scroll::scroller("weather", &handle, bar, content, cx)
                        .absolute()
                        .inset_0(),
                )
                .into_any_element();
        }
        let room = view.w - SIDE_INSET - side * 2.0 - gap * 5.0;
        // `minmax(16rem, 1.45fr) repeat(5, minmax(0, 1fr))`
        let first = (room * 1.45 / 6.45).max(256.0);
        base.child(sky)
            .child(
                forecast
                    .relative()
                    .size_full()
                    .items_center()
                    .child(div().flex().flex_none().w(px(first)).child(now))
                    .children(days),
            )
            .into_any_element()
    }
}
