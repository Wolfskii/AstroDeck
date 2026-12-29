//! Performance: gauges for the system, and the speed test.
use super::{kit::*, text::*, SIDE_INSET};
use crate::{speed_test::SpeedProgress, Home, Page};
use gpui::{
    canvas, div, point, prelude::*, px, rgb, AnyElement, Context, Div, Hsla, PathBuilder, Pixels,
    Point, Window,
};
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const INK: u32 = 0xf4f7fb;
const PADDING: (f32, f32) = (38.4, 18.4);
const DISK_COLORS: [u32; 4] = [0x7dffb3, 0x8ec5ff, 0xff8fa3, 0xf3d37a];
const FILL: Duration = Duration::from_secs(1);

/// What only this view knows. It starts over each time the view opens.
pub struct PerformanceState {
    pub ip: Option<String>,
    ip_updates: Option<Receiver<String>>,
    copied: Option<Instant>,
    speed: Transition,
    /// Memory, CPU, GPU, down, up, then ping, download, upload, loss and jitter.
    levels: [Transition; 10],
    disks: Vec<Transition>,
}

impl PerformanceState {
    pub fn new() -> Self {
        let level = Transition::new(0.0).curve([0.22, 0.61, 0.36, 1.0]);
        Self {
            ip: None,
            ip_updates: None,
            copied: None,
            speed: Transition::new(0.0),
            levels: [level; 10],
            disks: Vec::new(),
        }
    }

    fn moving(&self) -> bool {
        self.speed.active()
            || self
                .levels
                .iter()
                .chain(&self.disks)
                .any(Transition::active)
    }
}

fn public_ip() -> Option<String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let text = client
        .get("https://1.1.1.1/cdn-cgi/trace")
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .ok()?;
    let ip = text
        .lines()
        .find_map(|line| line.strip_prefix("ip="))?
        .trim();
    (!ip.is_empty()).then(|| ip.to_string())
}

fn bytes(bytes: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut value, mut unit) = (bytes, 0);
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let digits = if value >= 100.0 || unit <= 1 { 0 } else { 1 };
    format!("{value:.digits$} {}", units[unit])
}

fn mbps(value: Option<f64>) -> String {
    value.map_or("—".into(), |value| {
        if value >= 100.0 {
            format!("{value:.0}")
        } else {
            format!("{value:.1}")
        }
    })
}

/// "NVIDIA GeForce RTX 4080 SUPER" is "RTX 4080" here.
fn short_gpu_name(name: &str) -> String {
    let mut cleaned = name.to_string();
    for mark in ["(R)", "(r)", "(TM)", "(tm)", "®", "™"] {
        cleaned = cleaned.replace(mark, " ");
    }
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let series = ["rtx", "gtx", "rx", "arc", "uhd", "iris"];
    for pair in words.windows(2).enumerate() {
        let (at, [family, model]) = (pair.0, pair.1) else {
            continue;
        };
        if !series.contains(&family.to_lowercase().as_str()) {
            continue;
        }
        let digits = model
            .strip_prefix(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(model);
        let count = digits.chars().take_while(char::is_ascii_digit).count();
        if !(3..=5).contains(&count) {
            continue;
        }
        let end = model.len() - digits.len() + count;
        let glued = digits[count..].to_lowercase().starts_with("ti");
        let ti = if glued {
            &model[end..end + 2]
        } else if end == model.len()
            && words
                .get(at + 2)
                .is_some_and(|word| word.to_lowercase().starts_with("ti"))
        {
            return format!("{family} {model} {}", &words[at + 2][..2]);
        } else {
            ""
        };
        return format!("{family} {}{ti}", &model[..end]);
    }
    let brands = [
        "nvidia", "amd", "intel", "geforce", "radeon", "graphics", "super",
    ];
    let rest: Vec<&str> = words
        .into_iter()
        .filter(|word| !brands.contains(&word.to_lowercase().as_str()))
        .collect();
    if rest.is_empty() {
        "GPU".into()
    } else {
        rest.join(" ")
    }
}

/// Height of a line of Segoe UI or Arial with `line-height: normal`.
fn line(size: f32) -> f32 {
    (size * 1.079).round() + (size * 0.251).round()
}

fn arial_line(size: f32) -> f32 {
    (size * 0.905).round() + (size * 0.212).round() + (size * 0.0327).round()
}

type Place = std::rc::Rc<dyn Fn(f32, f32) -> (f32, f32)>;

/// The outline of an arc with round ends, in degrees. Zero length leaves a dot, like in CSS.
fn arc(center: (f32, f32), radius: f32, width: f32, start: f32, sweep: f32) -> Vec<(f32, f32)> {
    let at = |degrees: f32, radius: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        (center.0 + radius * cos, center.1 + radius * sin)
    };
    let half = width / 2.0;
    let steps = (sweep / 2.0).ceil().max(1.0) as usize;
    let along = |i: usize| start + sweep * i as f32 / steps as f32;
    let cap = |degrees: f32, from: f32| {
        let middle = at(degrees, radius);
        (1..12).map(move |i| {
            let (sin, cos) = (from + i as f32 * 15.0).to_radians().sin_cos();
            (middle.0 + half * cos, middle.1 + half * sin)
        })
    };
    let mut points: Vec<_> = (0..=steps).map(|i| at(along(i), radius + half)).collect();
    points.extend(cap(start + sweep, start + sweep));
    points.extend((0..=steps).rev().map(|i| at(along(i), radius - half)));
    points.extend(cap(start, start + 180.0));
    points
}

fn paint_shape(
    points: &[(f32, f32)],
    place: &Place,
    origin: Point<Pixels>,
    color: Hsla,
    window: &mut Window,
) {
    let mut path = PathBuilder::fill();
    for (index, &(x, y)) in points.iter().enumerate() {
        let (x, y) = place(x, y);
        let at = origin + point(px(x), px(y));
        if index == 0 {
            path.move_to(at)
        } else {
            path.line_to(at)
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

struct Dial {
    value: f32,
    color: u32,
    kicker: &'static str,
    number: String,
    unit: Option<&'static str>,
    detail: Option<String>,
}

impl Dial {
    /// A dial with its text, `width` wide, for the current window.
    fn draw(self, width: f32, hero: bool, view: View) -> Div {
        let height = width * 0.78;
        let (start, sweep, ticks) = if hero {
            (155.0, 230.0, 11)
        } else {
            (152.0, 236.0, 9)
        };
        // The large dial is `translateY(-2rem) scale(1.05, 0.98)`.
        let (sx, sy, dy) = if hero {
            (1.05, 0.98, -32.0)
        } else {
            (1.0, 1.0, 0.0)
        };
        let (cx, cy) = (width / 2.0, height / 2.0);
        let place: Place = std::rc::Rc::new(move |x, y| {
            let (x, y) = (x * width / 100.0, y * width / 100.0);
            (cx + (x - cx) * sx, cy + (y - cy) * sy + dy)
        });
        let (value, color) = (self.value.clamp(0.0, 100.0), rgb(self.color));
        let face = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let center = (50.0, 50.0);
                let mut shape = |points: Vec<_>, color: Hsla| {
                    paint_shape(&points, &place, bounds.origin, color, window)
                };
                shape(arc(center, 34.0, 3.2, start, sweep), white(0.14));
                for i in 0..ticks {
                    let degrees = start + sweep * i as f32 / (ticks - 1) as f32;
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let mut points = Vec::new();
                    for (radius, turn) in [(34.0 - 2.2, -90.0), (34.0 - 6.4, 90.0)] {
                        points.extend((0..=6).map(|step| {
                            let (s, c) =
                                (degrees + turn + step as f32 * 30.0).to_radians().sin_cos();
                            (
                                50.0 + radius * cos + 0.35 * c,
                                50.0 + radius * sin + 0.35 * s,
                            )
                        }));
                    }
                    shape(points, white(0.42));
                }
                shape(
                    arc(center, 34.0, 3.2, start, sweep * value / 100.0),
                    color.into(),
                );
            },
        )
        .absolute()
        .inset_0();

        let (kicker, number, detail) = if hero {
            (
                12.48,
                view.fluid(3.4, 7.0, 6.4),
                view.fluid(0.85, 1.4, 1.05),
            )
        } else {
            (
                10.88,
                view.fluid(1.85, 3.6, 3.15),
                view.fluid(0.72, 1.15, 0.9),
            )
        };
        let tall =
            line(kicker) + number * 1.12 + self.detail.as_ref().map_or(0.0, |_| line(detail));
        let box_width = width * if hero { 0.76 } else { 0.7 };
        let top = if hero {
            height * 0.6 - tall * 0.46
        } else {
            height * 0.57 - tall * 0.5
        };
        let top = cy + (top - cy) * sy + dy;
        // Text cannot be stretched, so the large dial's gets the size and spacing in between.
        let (grow, loose) = if hero { (1.01, 0.02) } else { (1.0, 0.0) };
        let ink = |opacity: f32| alpha(INK, opacity);
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .child(face)
            .child(
                div()
                    .absolute()
                    .left(px(cx - box_width / 2.0))
                    .top(px(top))
                    .w(px(box_width))
                    .flex()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .min_w(px(box_width))
                            .items_center()
                            .child(
                                flat(self.kicker.to_uppercase())
                                    .size(kicker * grow)
                                    .weight(650.)
                                    .spacing(0.14 + loose)
                                    .leading(line(kicker) * sy / (kicker * grow))
                                    .color(ink(0.55)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .mb(px(number * 0.22 * sy))
                                    .gap(px(number * 0.02))
                                    .child(
                                        flat(self.number)
                                            .size(number * grow)
                                            .weight(650.)
                                            .spacing(-0.04 + loose)
                                            .leading(0.9 * sy / grow),
                                    )
                                    .children(self.unit.map(|unit| {
                                        flat(unit)
                                            .size(number * grow)
                                            .weight(650.)
                                            .spacing(loose)
                                            .leading(0.9 * sy / grow)
                                    })),
                            )
                            .children(self.detail.map(|text| {
                                div().flex().max_w(px(box_width.min(256.))).child(
                                    txt(text)
                                        .size(detail * grow)
                                        .weight(600.)
                                        .spacing(loose / 2.0)
                                        .color(ink(0.72)),
                                )
                            })),
                    ),
            )
    }
}

const CIRCLE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36"><circle cx="18" cy="18" r="14" fill="none" stroke="currentColor" stroke-width="3.4"/></svg>"#;
const DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36"><path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M18 10.2v11.2M13.6 16.8 18 21.4l4.4-4.6"/></svg>"#;
const UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36"><path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M18 25.2V14M13.6 18.6 18 14l4.4 4.6"/></svg>"#;

fn ring(
    value: f32,
    color: u32,
    arrow: Option<&'static str>,
    number: String,
    name: &'static str,
    view: View,
) -> Div {
    let size = 43.2;
    let place: Place = std::rc::Rc::new(move |x, y| (x * size / 36.0, y * size / 36.0));
    let value = value.clamp(0.0, 100.0);
    div()
        .flex()
        .items_center()
        .gap(px(5.6))
        .min_w_0()
        .child(
            div()
                .relative()
                .flex_none()
                .size(px(size))
                .child(icon(CIRCLE, size).color(white(0.16)))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            let points = arc((18.0, 18.0), 14.0, 3.4, -90.0, 3.6 * value);
                            paint_shape(&points, &place, bounds.origin, rgb(color).into(), window);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .children(arrow.map(|arrow| {
                    div()
                        .absolute()
                        .inset_0()
                        .child(icon(arrow, size).color(rgb(INK)))
                })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .child(
                    flat(number)
                        .size(view.fluid(0.95, 1.6, 1.25))
                        .weight(700.)
                        .spacing(-0.03)
                        .leading(1.),
                )
                .child(
                    div()
                        .h(px(21.))
                        .pt(px(5.))
                        .child(flat(name).size(11.52).weight(650.).color(alpha(INK, 0.62))),
                ),
        )
}

fn rings(items: [Div; 2], width: f32) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(10.4))
        .w(px(width))
        .min_h(px(49.6))
        .mt(px(2.4))
        .children(items)
}

/// Column widths of the three gauges.
fn columns(width: f32) -> (f32, f32) {
    let shared = (width - 12.8).max(0.0) / 2.84;
    (shared * 0.72, shared * 1.4)
}

fn gauge_height(width: f32, ip: bool) -> f32 {
    let (side, middle) = columns(width);
    let ip = if ip {
        5.6 + arial_line(28.8) - 37.6
    } else {
        0.0
    };
    (side * 0.78 + 52.0).max(middle * 0.78 + ip)
}

fn running(progress: &SpeedProgress) -> bool {
    matches!(progress.phase.as_str(), "ping" | "download" | "upload")
}

fn pill(id: &'static str, name: &'static str, ghost: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .min_h(px(33.6))
        .px(px(13.6))
        .rounded_full()
        .cursor_pointer()
        .when(ghost, |button| {
            button.border_1().border_color(white(0.28)).px(px(12.6))
        })
        .when(!ghost, |button| button.bg(white(0.14)))
        .hover(|style| style.bg(white(0.22)))
        .child(
            label(name)
                .size(13.12)
                .weight(650.)
                .spacing(0.02)
                .color(rgb(INK)),
        )
}

impl Home {
    fn step_performance(&mut self) {
        let state = &mut self.ui.performance;
        if self.live && state.ip_updates.is_none() {
            let (tx, rx) = mpsc::channel();
            state.ip_updates = Some(rx);
            std::thread::spawn(move || loop {
                if public_ip().is_some_and(|ip| tx.send(ip).is_err()) {
                    break;
                }
                std::thread::sleep(Duration::from_secs(5 * 60));
            });
        }
        if let Some(ip) = state
            .ip_updates
            .as_ref()
            .and_then(|updates| updates.try_iter().last())
        {
            state.ip = Some(ip);
        }
        if state
            .copied
            .is_some_and(|at| at.elapsed() > Duration::from_millis(1400))
        {
            state.copied = None;
        }
        let mut targets = [0.0_f64; 10];
        if let Some(stats) = &self.snapshot {
            let rate = |bps: u64| bps as f64 / 12_500_000.0 * 100.0;
            targets[0] = if stats.memory_total > 0 {
                stats.memory_used as f64 / stats.memory_total as f64 * 100.0
            } else {
                0.0
            };
            targets[1] = stats.cpu_percent as f64;
            targets[2] = stats.gpu_percent.unwrap_or(0.0) as f64;
            targets[3] = rate(stats.net_down_bps);
            targets[4] = rate(stats.net_up_bps);
            let empty = Transition::new(0.0).curve([0.22, 0.61, 0.36, 1.0]);
            state.disks.resize(stats.disks.len(), empty);
            for (level, disk) in state.disks.iter_mut().zip(&stats.disks) {
                let used = if disk.total > 0 {
                    disk.used as f64 / disk.total as f64
                } else {
                    0.0
                };
                level.set(used.min(1.0) as f32, FILL);
            }
        }
        if let Some(speed) = &self.speed_progress {
            targets[5] = speed
                .ping_ms
                .map_or(0.0, |ping| (120.0 - ping).clamp(8.0, 100.0));
            targets[6] = speed.down_mbps.unwrap_or(0.0) / 5.0;
            targets[7] = speed.up_mbps.unwrap_or(0.0) / 5.0;
            targets[8] = speed.loss_percent.unwrap_or(0.0);
            targets[9] = speed.jitter_ms.unwrap_or(0.0) * 2.0;
        }
        for (level, target) in state.levels.iter_mut().zip(targets) {
            level.set(target.clamp(0.0, 100.0) as f32, FILL);
        }
        let shown = if self.speed_progress.is_some() {
            1.0
        } else {
            0.0
        };
        state.speed.set(shown, Duration::from_millis(380));
    }

    /// Drops what belongs to the view once it is no longer shown.
    pub fn leave_performance(&mut self) {
        if self.page != Page::Performance
            && (self.ui.performance.ip_updates.is_some() || self.speed_progress.is_some())
        {
            self.ui.performance = PerformanceState::new();
            self.stop_speed_test();
        }
    }

    fn system_panel(&self, width: f32, view: View, cx: &mut Context<Self>) -> Div {
        let state = &self.ui.performance;
        let stats = self.snapshot.as_ref();
        let level = |index: usize| state.levels[index].value();
        let (side, middle) = columns(width);
        let gauges = gauge_height(width, state.ip.is_some());
        let memory = Dial {
            value: level(0),
            color: 0xf7f8fb,
            kicker: "Memory",
            number: stats.map_or("—".into(), |stats| {
                bytes(stats.memory_used as f64).replace(' ', "")
            }),
            unit: None,
            detail: Some(stats.map_or("RAM".into(), |stats| {
                format!("of {}", bytes(stats.memory_total as f64))
            })),
        };
        let cpu = Dial {
            value: level(1),
            color: 0xf7f8fb,
            kicker: "CPU",
            number: stats.map_or("—".into(), |stats| {
                format!("{}", (stats.cpu_percent as f64).round())
            }),
            unit: stats.map(|_| "%"),
            detail: Some(stats.map_or("percent".into(), |stats| {
                format!("{:.2} GHz · {} cores", stats.cpu_ghz, stats.cpu_cores)
            })),
        };
        let load = stats.and_then(|stats| stats.gpu_percent);
        let gpu = Dial {
            value: level(2),
            color: 0xf7f8fb,
            kicker: "GPU",
            number: load.map_or("—".into(), |load| format!("{}", (load as f64).round())),
            unit: load.map(|_| "%"),
            detail: Some(match stats {
                Some(stats) if !stats.gpu_name.is_empty() => short_gpu_name(&stats.gpu_name),
                _ => "Graphics".into(),
            }),
        };
        let rate = |bps: Option<f64>| bps.map_or("—".into(), |bps| format!("{}/s", bytes(bps)));
        let network = rings(
            [
                ring(
                    level(3),
                    0x3dde7a,
                    Some(DOWN),
                    rate(stats.map(|stats| stats.net_down_bps as f64)),
                    "Down",
                    view,
                ),
                ring(
                    level(4),
                    INK,
                    Some(UP),
                    rate(stats.map(|stats| stats.net_up_bps as f64)),
                    "Up",
                    view,
                ),
            ],
            side,
        );
        let disks = stats.map_or(&[][..], |stats| &stats.disks[..]);
        let shelf = width.min(disks.len().max(1) as f32 * 288.0);
        let storage = div()
            .absolute()
            .left(px((width - shelf) / 2.0))
            .top(px(gauges + 3.2 - 54.4))
            .w(px(shelf))
            .flex()
            .gap(px(28.8))
            .when(disks.is_empty(), |row| {
                row.child(txt("Looking for storage…").color(alpha(INK, 0.62)))
            })
            .children(disks.iter().enumerate().map(|(index, disk)| {
                let text =
                    |text: String| flat(text).size(16.8).weight(650.).color(alpha(INK, 0.72));
                let used = state.disks.get(index).map_or(0.0, Transition::value);
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap(px(12.8))
                            .mb(px(8.))
                            .child(text(disk.name.clone()))
                            .child(text(format!(
                                "{} / {}",
                                bytes(disk.used as f64),
                                bytes(disk.total as f64)
                            ))),
                    )
                    .child(
                        div()
                            .h(px(10.))
                            .rounded_full()
                            .overflow_hidden()
                            .bg(white(0.12))
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(used))
                                    .rounded_full()
                                    .bg(rgb(DISK_COLORS[index % DISK_COLORS.len()])),
                            ),
                    )
            }));
        let ip_height = arial_line(28.8);
        let hero_top = if state.ip.is_some() {
            5.6 + ip_height - 37.6
        } else {
            0.0
        };
        let copied = state.copied.is_some();
        let ip = state.ip.clone().map(|ip| {
            let shown = if copied {
                "Copied".to_string()
            } else {
                ip.clone()
            };
            div()
                .absolute()
                .left(px(side + 6.4))
                .top(px(5.6))
                .w(px(middle))
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("public-ip")
                        .flex_none()
                        .cursor_pointer()
                        .text_color(if copied {
                            rgb(0x7dffb3).into()
                        } else {
                            alpha(INK, 0.88)
                        })
                        .when(!copied, |button| {
                            button.hover(|style| style.text_color(rgb(INK)))
                        })
                        .tooltip(move |_, cx| {
                            let text = if copied { "Copied" } else { "Copy IP" };
                            cx.new(|_| crate::NavTooltip(text.into())).into()
                        })
                        .on_click(cx.listener(move |home, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(ip.clone()));
                            home.ui.performance.copied = Some(Instant::now());
                            cx.notify();
                        }))
                        .child(label(shown).size(28.8).weight(650.).spacing(0.02)),
                )
        });
        let at = |left: f32, top: f32| div().absolute().left(px(left)).top(px(top));
        div()
            .relative()
            .w(px(width))
            .h(px(gauges + 3.2 - 54.4
                + if disks.is_empty() {
                    line(16.)
                } else {
                    line(16.8) + 18.0
                }))
            .child(storage)
            .child(
                at(0.0, 128.0)
                    .child(memory.draw(side, false, view))
                    .child(network),
            )
            .child(at(side + middle + 12.8, 128.0).child(gpu.draw(side, false, view)))
            .child(at(side + 6.4, hero_top).child(cpu.draw(middle, true, view)))
            .children(ip)
    }

    fn speed_panel(&self, width: f32, view: View) -> Div {
        let state = &self.ui.performance;
        let level = |index: usize| state.levels[index].value();
        let empty = SpeedProgress::idle();
        let speed = self.speed_progress.as_ref().unwrap_or(&empty);
        let (side, middle) = columns(width);
        let gauges = gauge_height(width, false);
        let color = |phase: &str| {
            if speed.phase == phase {
                0xf3d37a
            } else {
                0xf7f8fb
            }
        };
        let ping = Dial {
            value: level(5),
            color: color("ping"),
            kicker: "Ping",
            number: speed
                .ping_ms
                .map_or("—".into(), |ping| format!("{}", ping.round())),
            unit: speed.ping_ms.map(|_| "ms"),
            detail: None,
        };
        let transfer = |index: usize, phase: &str, kicker: &'static str, value: Option<f64>| Dial {
            value: level(index),
            color: color(phase),
            kicker,
            number: mbps(value),
            unit: None,
            detail: Some("Mbps".into()),
        };
        let loss = speed.loss_percent.map_or("—".into(), |loss| {
            if loss < 10.0 {
                format!("{loss:.1}%")
            } else {
                format!("{}%", loss.round())
            }
        });
        let jitter = speed
            .jitter_ms
            .map_or("—".into(), |jitter| format!("{} ms", jitter.round()));
        let quality = rings(
            [
                ring(level(8), 0xff8fa3, None, loss, "Loss", view),
                ring(level(9), 0x8ec5ff, None, jitter, "Jitter", view),
            ],
            side,
        );
        let place = [&speed.server, &speed.location]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        let failed = speed.phase == "error";
        let status = match speed.phase.as_str() {
            "ping" => "Measuring ping".to_string(),
            "download" => "Measuring download".into(),
            "upload" => "Measuring upload".into(),
            "error" => speed.error.clone().unwrap_or_default(),
            _ => format!(
                "Measured with {}",
                match self.preferences.speed_test_provider.as_str() {
                    "fast" => "Fast.com",
                    "bredbandskollen" => "Bredbandskollen",
                    _ => "Cloudflare",
                }
            ),
        };
        let lines = div()
            .absolute()
            .left_0()
            .top(px(gauges + 3.2 - 51.2))
            .w(px(width))
            .flex()
            .flex_col()
            .items_center()
            .when(!place.is_empty(), |lines| {
                lines.child(
                    div().mb(px(3.2 + 6.4)).child(
                        flat(place.clone())
                            .size(15.68)
                            .weight(650.)
                            .color(alpha(INK, 0.86)),
                    ),
                )
            })
            .child(if failed {
                para(status)
                    .size(12.48)
                    .weight(600.)
                    .center()
                    .color(rgb(0xffb4b4))
            } else {
                flat(status.to_uppercase())
                    .size(12.48)
                    .weight(600.)
                    .spacing(0.08)
                    .color(alpha(INK, 0.62))
            });
        let place_height = if place.is_empty() {
            0.0
        } else {
            line(15.68) + 9.6
        };
        let at = |left: f32, top: f32| div().absolute().left(px(left)).top(px(top));
        div()
            .relative()
            .w(px(width))
            .h(px(gauges + 3.2 - 51.2 + place_height + line(12.48) + 28.8))
            .child(lines)
            .child(
                at(0.0, 128.0)
                    .child(ping.draw(side, false, view))
                    .child(quality),
            )
            .child(
                at(side + middle + 12.8, 128.0)
                    .child(transfer(7, "upload", "Upload", speed.up_mbps).draw(side, false, view)),
            )
            .child(at(side + 6.4, 0.0).child(
                transfer(6, "download", "Download", speed.down_mbps).draw(middle, true, view),
            ))
    }

    pub fn performance_view(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.step_performance();
        if self.ui.performance.moving() || self.ui.performance.copied.is_some() {
            window.request_animation_frame();
        }
        let shown = self.speed_progress.is_some();
        let fade = self.ui.performance.speed.value();
        let width = view.w - SIDE_INSET - 19.2 - 35.2;
        let inner = width - PADDING.0 * 2.0;
        let frosted = self.preferences.performance_frosted;
        let place = |panel: Div, visible: bool, opacity: f32| {
            let (left, top) = if visible { PADDING } else { (0.0, 0.0) };
            let slide = 10.0 * (1.0 - opacity);
            div()
                .when(visible, Div::relative)
                .when(!visible, |layer| layer.absolute())
                .left(px(if visible { 0.0 } else { left }))
                .top(px(if visible { slide } else { top + slide }))
                .opacity(opacity)
                .child(panel)
        };
        let across = |visible: bool| if visible { inner } else { width };
        // The hidden half only draws while it fades.
        let system = (!shown || fade < 1.0).then(|| {
            place(
                self.system_panel(across(!shown), view, cx),
                !shown,
                1.0 - fade,
            )
        });
        let speed = (shown || fade > 0.0)
            .then(|| place(self.speed_panel(across(shown), view), shown, fade));
        let busy = self.speed_progress.as_ref().is_some_and(running);
        let start = |id: &'static str, name: &'static str, cx: &mut Context<Self>| {
            pill(id, name, false).on_click(cx.listener(|home, _, _, cx| home.start_speed_test(cx)))
        };
        let actions = div()
            .absolute()
            .top(px(13.6))
            .right(px(17.6))
            .flex()
            .gap(px(7.2))
            .map(|row| match (shown, busy) {
                (false, _) => row.child(start("speed-start", "Test speed", cx)),
                (true, true) => row.child(
                    div()
                        .min_h(px(33.6))
                        .px(px(13.6))
                        .py(px(5.6))
                        .rounded_full()
                        .bg(white(0.14))
                        .opacity(0.7)
                        .child(
                            flat("Testing…")
                                .size(13.12)
                                .weight(650.)
                                .spacing(0.02)
                                .color(rgb(INK)),
                        ),
                ),
                (true, false) => row.child(start("speed-again", "Run again", cx)),
            })
            .when(shown, |row| {
                row.child(
                    pill("speed-back", "Back", true)
                        .on_click(cx.listener(|home, _, _, cx| home.cancel_speed_test(cx))),
                )
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .text_color(rgb(INK))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .my(px(22.4))
                    .ml(px(SIDE_INSET + 19.2))
                    .w(px(width))
                    .when(frosted, |stage| {
                        stage.child(outer_shadow(32., 12., 32., 0.22))
                    })
                    .child(
                        div()
                            .relative()
                            .min_h_0()
                            .overflow_hidden()
                            .rounded(px(32.))
                            .bg(if frosted {
                                alpha(0x0a0e16, 0.38)
                            } else {
                                rgb(0x05060a).into()
                            })
                            .px(px(PADDING.0))
                            .pt(px(PADDING.1))
                            .pb(px(44.8))
                            .children(system)
                            .children(speed)
                            .child(actions),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_graphics_card_names() {
        for (name, short) in [
            ("NVIDIA GeForce RTX 4080 SUPER", "RTX 4080"),
            ("NVIDIA GeForce RTX 3060 Ti", "RTX 3060 Ti"),
            ("AMD Radeon RX 7900XT", "RX 7900"),
            ("Intel(R) Arc(TM) A770 Graphics", "Arc A770"),
            ("AMD Radeon(TM) Graphics", "GPU"),
            ("Apple M2", "Apple M2"),
        ] {
            assert_eq!(short_gpu_name(name), short, "{name}");
        }
    }

    #[test]
    fn formats_like_the_svelte_app() {
        assert_eq!(bytes(21474836480.0), "20.0 GB");
        assert_eq!(bytes(420000.0), "410 KB");
        assert_eq!(bytes(3400000.0), "3.2 MB");
        assert_eq!(mbps(Some(248.4)), "248");
        assert_eq!(mbps(None), "—");
    }
}
