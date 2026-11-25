//! Experimental GPUI shell. It does not yet replace the Tauri app.

#[cfg(windows)]
use astrodeck_core::preferences::load_preferences;
use astrodeck_core::preferences::AppPreferences;
use astrodeck_core::system_stats::{get_system_stats, SystemSnapshot};
use chrono::Local;
use gpui::{
    div, point, prelude::*, px, rgb, size, App, AppContext, Application, Bounds, Context, Window,
    WindowBounds, WindowOptions,
};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

struct Home {
    preferences: AppPreferences,
    performance: Option<Receiver<SystemSnapshot>>,
    snapshot: Option<SystemSnapshot>,
}

fn parse_color(value: &str, fallback: u32) -> u32 {
    let value = value.trim();
    if value.len() != 7 || !value.starts_with('#') {
        return fallback;
    }
    u32::from_str_radix(&value[1..], 16).unwrap_or(fallback)
}

fn existing_preferences() -> AppPreferences {
    #[cfg(windows)]
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let path = std::path::PathBuf::from(local_app_data)
            .join("com.astrodeck.app")
            .join("preferences.json");
        return load_preferences(&path).unwrap_or_else(|error| {
            eprintln!("Unable to load AstroDeck preferences: {error}");
            AppPreferences::default()
        });
    }
    AppPreferences::default()
}

impl Home {
    fn show_performance(&mut self, cx: &mut Context<Self>) {
        if self.performance.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || loop {
            if tx.send(get_system_stats()).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        });
        self.performance = Some(rx);
        cx.notify();
    }

    fn show_home(&mut self, cx: &mut Context<Self>) {
        self.performance = None;
        self.snapshot = None;
        cx.notify();
    }
}

impl Render for Home {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(rx) = &self.performance {
            while let Ok(snapshot) = rx.try_recv() {
                self.snapshot = Some(snapshot);
            }
        }
        let now = Local::now();
        let background = if self.preferences.clock_bg_color_custom {
            parse_color(&self.preferences.clock_bg_color, 0x3b82f6)
        } else {
            0x000000
        };
        let clock = div()
            .flex()
            .flex_col()
            .items_end()
            .child(
                div()
                    .text_size(px(22.))
                    .text_color(rgb(0xf5f5f7))
                    .child(now.format("%A, %B %e").to_string()),
            )
            .child(
                div()
                    .text_size(px(120.))
                    .text_color(rgb(parse_color(
                        &self.preferences.clock_digit_color,
                        0xf3d37a,
                    )))
                    .child(now.format("%H:%M").to_string()),
            );
        let details = if let Some(stats) = &self.snapshot {
            let gpu = stats
                .gpu_percent
                .map(|v| format!("{v:.0}%"))
                .unwrap_or_else(|| "Unavailable".into());
            let memory = if stats.memory_total == 0 {
                0.0
            } else {
                stats.memory_used as f64 / stats.memory_total as f64 * 100.0
            };
            vec![
                format!("CPU  {:.0}%  ·  {}", stats.cpu_percent, stats.cpu_name),
                format!(
                    "Memory  {memory:.0}%  ·  {:.1} / {:.1} GiB",
                    stats.memory_used as f64 / 1073741824.0,
                    stats.memory_total as f64 / 1073741824.0
                ),
                format!("GPU  {gpu}  ·  {}", stats.gpu_name),
                format!(
                    "Network  ↓ {:.1}  ↑ {:.1} MiB/s",
                    stats.net_down_bps as f64 / 1048576.0,
                    stats.net_up_bps as f64 / 1048576.0
                ),
            ]
        } else {
            vec!["Collecting system statistics…".into()]
        };
        let panel = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .text_color(rgb(0xf5f5f7))
            .text_size(px(20.))
            .child(div().text_size(px(32.)).child("Performance"))
            .children(details.into_iter().map(|line| div().child(line)));
        div()
            .size_full()
            .flex()
            .bg(rgb(if self.performance.is_some() {
                0x101116
            } else {
                background
            }))
            .font_family("Segoe UI")
            .child(
                div()
                    .w(px(80.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .p(px(12.))
                    .text_color(rgb(0xf5f5f7))
                    .child(
                        div()
                            .id("home")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.show_home(cx)))
                            .child("Home"),
                    )
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "performance"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("performance")
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.show_performance(cx)),
                                    )
                                    .child("Stats"),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(self.performance.is_some(), |view| view.child(panel))
                    .when(self.performance.is_none(), |view| view.child(clock)),
            )
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(120.), px(80.)),
                    size(px(800.), px(600.)),
                ))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("AstroDeck GPUI experiment".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| {
                    cx.spawn(async move |this, cx| loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    })
                    .detach();
                    Home {
                        preferences: existing_preferences(),
                        performance: None,
                        snapshot: None,
                    }
                })
            },
        )
        .expect("open GPUI window");
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::parse_color;

    #[test]
    fn invalid_colors_fall_back() {
        assert_eq!(parse_color("#abcdef", 0), 0xabcdef);
        assert_eq!(parse_color("#xyzxyz", 42), 42);
        assert_eq!(parse_color("#fff", 42), 42);
        assert_eq!(parse_color("ééé", 42), 42);
    }
}
