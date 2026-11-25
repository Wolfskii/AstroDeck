//! Experimental GPUI shell. It does not yet replace the Tauri app.

#[cfg(windows)]
use astrodeck_core::preferences::load_preferences;
use astrodeck_core::preferences::AppPreferences;
use chrono::Local;
use gpui::{
    div, point, prelude::*, px, rgb, size, App, AppContext, Application, Bounds, Context, Window,
    WindowBounds, WindowOptions,
};
use std::time::Duration;

struct Home {
    preferences: AppPreferences,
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

impl Render for Home {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let now = Local::now();
        let background = if self.preferences.clock_bg_color_custom {
            parse_color(&self.preferences.clock_bg_color, 0x3b82f6)
        } else {
            0x000000
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(background))
            .text_color(rgb(parse_color(
                &self.preferences.clock_digit_color,
                0xf3d37a,
            )))
            .font_family("Segoe UI")
            .child(
                div()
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
                            .child(now.format("%H:%M").to_string()),
                    ),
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
