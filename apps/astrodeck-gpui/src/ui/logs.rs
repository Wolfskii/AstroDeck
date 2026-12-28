//! The activity log under Settings.
use super::{kit::*, scroll, text::*, SIDE_INSET};
use crate::{log_bus::LogEntry, Home};
use gpui::{
    div, prelude::*, px, rgb, AnyElement, ClipboardItem, Context, ScrollHandle, Stateful, Window,
};

const KEEP: usize = 300;
const TICK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" d="M3.5 8.5 6.5 11.5 12.5 4.8"/></svg>"##;

pub struct LogState {
    pub entries: Vec<LogEntry>,
    pub follow: bool,
    /// How many entries were there when the list was last scrolled to its end.
    seen: usize,
    scroll: ScrollHandle,
}

impl LogState {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            follow: true,
            seen: 0,
            scroll: ScrollHandle::new(),
        }
    }

    /// All entries as text, one per line.
    fn text(&self) -> String {
        if self.entries.is_empty() {
            return "No logs yet.".into();
        }
        let line = |entry: &LogEntry| {
            format!(
                "[{}] [{}] {} {}",
                entry.timestamp,
                entry.source,
                entry.level.to_uppercase(),
                entry.message
            )
        };
        self.entries.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    fn push(&mut self, entry: LogEntry) {
        self.entries.push(entry);
        if self.entries.len() > KEEP {
            self.entries.remove(0);
        }
        self.seen = 0;
    }
}

impl Home {
    pub fn log(&mut self, source: &str, message: impl Into<String>) {
        self.write_log("info", source, message.into());
    }

    pub fn log_error(&mut self, source: &str, message: impl Into<String>) {
        self.write_log("error", source, message.into());
    }

    fn write_log(&mut self, level: &'static str, source: &str, message: String) {
        let entry = LogEntry {
            level,
            message,
            timestamp: crate::locale::time_of_day(),
            source: source.into(),
        };
        crate::log_bus::broadcast(&entry);
        self.ui.logs.push(entry);
    }

    pub fn logs_view(
        &mut self,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let handle = self.ui.logs.scroll.clone();
        let count = self.ui.logs.entries.len();
        if self.ui.logs.follow && self.ui.logs.seen != count {
            // The list has its new length after one more frame.
            let end = handle.max_offset().height;
            handle.set_offset(gpui::point(px(0.), -end));
            self.ui.logs.seen = count;
            handle.scroll_to_bottom();
            window.request_animation_frame();
        }
        let follow = self.ui.logs.follow;
        let grown = self.step(
            "logs-follow",
            f32::from(u8::from(follow)),
            120,
            [0.25, 0.1, 0.25, 1.],
            window,
        );
        let button = |home: &Self,
                      id: &'static str,
                      text: &'static str,
                      cx: &mut Context<Self>|
         -> Stateful<gpui::Div> {
            let button = div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .min_h(px(44.))
                .px(px(16.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(0x262626))
                .cursor_pointer();
            home.lifted(button, id.into(), 1., cx)
                .hover(|style| style.bg(rgb(0x333333)))
                .child(label(text).size(14.4).weight(500.).color(rgb(0xf5f5f5)))
        };
        let toolbar = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .py(px(12.))
            .border_b_1()
            .border_color(white(0.08))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .flex_auto()
                    .child(flat("Logs").size(15.68).weight(600.).color(rgb(0xf5f5f5)))
                    .child(
                        div()
                            .mt(px(3.))
                            .child(flat("Live").size(12.8).weight(500.).color(rgb(0x4ade80))),
                    ),
            )
            .child(
                div()
                    .id("logs-follow")
                    .group("logs-follow")
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_h(px(44.))
                    .px(px(8.))
                    .cursor_pointer()
                    .on_click(cx.listener(|home, _, _, cx| {
                        home.ui.logs.follow ^= true;
                        home.ui.logs.seen = 0;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(28.))
                            .rounded(px(7.))
                            .border_2()
                            .border_color(rgb(if follow { 0x2563eb } else { 0x737373 }))
                            .bg(rgb(if follow { 0x2563eb } else { 0x262626 }))
                            .when(!follow, |check| {
                                check.group_hover("logs-follow", |style| {
                                    style.border_color(rgb(0xa3a3a3))
                                })
                            })
                            .when(grown > 0.01, |check| {
                                check.child(icon(TICK, 12. * grown).color(rgb(0xffffff)))
                            }),
                    )
                    .child(flat("Auto-scroll").size(14.4).color(rgb(0xe5e5e5))),
            )
            .child(
                button(self, "logs-copy", "Copy", cx).on_click(cx.listener(|home, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(home.ui.logs.text()));
                    home.log("Logs", "Copied logs to clipboard");
                    cx.notify();
                })),
            )
            .child(
                button(self, "logs-clear", "Clear", cx).on_click(cx.listener(|home, _, _, cx| {
                    home.ui.logs.entries.clear();
                    home.log("Logs", "Cleared logs");
                    cx.notify();
                })),
            );
        let mono = |text: Txt| text.family("Consolas").size(12.8).leading(1.55);
        let mut lines: Vec<_> = self
            .ui
            .logs
            .entries
            .iter()
            .map(|entry| {
                let color = if entry.level == "error" {
                    0xfca5a5
                } else {
                    0x93c5fd
                };
                div()
                    .flex()
                    .gap(px(10.))
                    .py(px(3.))
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(72.))
                            .child(mono(flat(entry.timestamp.clone())).color(rgb(0xa3a3a3))),
                    )
                    .child(
                        div().flex_none().min_w(px(88.)).child(
                            mono(flat(entry.source.clone()))
                                .weight(500.)
                                .color(rgb(0xd4d4d4)),
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            mono(para(entry.message.clone()))
                                .break_words()
                                .color(rgb(color)),
                        ),
                    )
            })
            .collect();
        if lines.is_empty() {
            let empty = mono(para("No logs yet. Interact with the deck to see activity."))
                .color(rgb(0xa3a3a3));
            lines.push(div().py(px(3.)).child(empty));
        }
        let list = div()
            .id("logs")
            .child(div().px(px(14.)).pt(px(10.)).pb(px(16.)).children(lines));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .h(px(height))
            .pt(px(12.))
            .pr(px(16.))
            .pb(px(16.))
            .pl(px(SIDE_INSET))
            .bg(rgb(0x0d0d0d))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(px(16.))
                    .border_1()
                    .border_color(white(0.08))
                    .bg(rgb(0x171717))
                    .shadow(vec![
                        shadow(1., 2., black(0.2)),
                        shadow(14., 40., black(0.28)),
                    ])
                    .child(toolbar)
                    .child(scroll::scroller("logs", &handle, log_bar(), list, cx).flex_1()),
            )
            .into_any_element()
    }
}

fn log_bar() -> scroll::Bar {
    scroll::Bar::dark()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_entries_are_dropped_and_the_rest_can_be_copied() {
        let mut logs = LogState::new();
        assert_eq!(logs.text(), "No logs yet.");
        for index in 0..KEEP + 2 {
            logs.push(LogEntry {
                level: "info",
                message: format!("m{index}"),
                timestamp: "1".into(),
                source: "App".into(),
            });
        }
        assert_eq!(logs.entries.len(), KEEP);
        assert!(logs.text().starts_with("[1] [App] INFO m2\n"));
    }
}
