//! Experimental GPUI shell. It does not yet replace the Tauri app.

use chrono::Local;
use gpui::{
    div, point, prelude::*, px, rgb, size, App, AppContext, Application, Bounds, Context, Window,
    WindowBounds, WindowOptions,
};
use std::time::Duration;

struct Home;

impl Render for Home {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let now = Local::now();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x000000))
            .text_color(rgb(0xf3d37a))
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
                    Home
                })
            },
        )
        .expect("open GPUI window");
        cx.activate(true);
    });
}
