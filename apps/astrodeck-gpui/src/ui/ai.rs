//! AI status: Claude Code sessions and plan limits, and GitHub Copilot.
use super::{glyphs, kit::*, text::*, SIDE_INSET};
use crate::{
    ai_status::{ClaudeSession, UsageReport},
    locale, Home, Page,
};
use chrono::TimeZone;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, Div, ScrollHandle, Window};
use std::time::{Duration, Instant};

const INK: u32 = 0xf4f7fb;
const GAP: f32 = 19.2;

struct Bar {
    width: Transition,
    color: ColorFade,
}

/// What only this view knows. It starts over each time the view opens.
#[derive(Default)]
pub struct AiState {
    /// When sessions and usage were asked for last.
    asked: Option<(Instant, Instant)>,
    scroll: [ScrollHandle; 2],
    bars: [Vec<Bar>; 2],
}

fn working(status: &str) -> bool {
    ["busy", "working", "running", "active"].contains(&status.to_lowercase().as_str())
}

fn status_label(status: &str) -> String {
    if status.is_empty() {
        return "Running".into();
    }
    if working(status) {
        return "Working".into();
    }
    let mut letters = status.chars();
    let first: String = letters.next().into_iter().flat_map(char::to_uppercase).collect();
    first + &letters.as_str().to_lowercase()
}

fn entrypoint_label(entrypoint: &str) -> &str {
    match entrypoint {
        "claude-vscode" => "VS Code",
        "cli" => "Terminal",
        "claude-desktop" | "desktop" => "Claude Desktop",
        "" => "Claude Code",
        other => other,
    }
}

fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.split(['\\', '/']).filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [_, .., parent, folder] => format!("…/{parent}/{folder}"),
        _ => path.to_string(),
    }
}

fn ago(then: u64, now: i64) -> String {
    if then == 0 {
        return String::new();
    }
    let rounded = |value: i64, by: i64| (value + by / 2).div_euclid(by);
    let seconds = rounded(now - then as i64, 1000).max(0);
    let minutes = rounded(seconds, 60);
    let hours = minutes / 60;
    match (seconds, minutes, hours) {
        (..10, ..) => "just now".into(),
        (..60, ..) => format!("{seconds}s ago"),
        (_, ..60, _) => format!("{minutes}m ago"),
        (_, _, ..24) => format!("{hours}h ago"),
        _ => format!("{}d ago", hours / 24),
    }
}

fn reset_text(at: Option<&str>, now: i64) -> String {
    let Some(target) = at.and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok()) else {
        return String::new();
    };
    let minutes = (target.timestamp_millis() - now + 30_000).div_euclid(60_000).max(0);
    match (minutes, minutes / 60) {
        (0, _) => "Resets any moment".into(),
        (..60, _) => format!("Resets in {minutes}m"),
        (_, hours @ ..24) => format!("Resets in {hours}h {}m", minutes % 60),
        _ => format!("Resets {}", locale::short_date(target.with_timezone(&chrono::Local).date_naive())),
    }
}

/// `text-transform: capitalize`
fn capitalize(text: &str) -> String {
    let mut start = true;
    let mut result = String::new();
    for letter in text.chars() {
        if start { result.extend(letter.to_uppercase()) } else { result.push(letter) }
        start = letter.is_whitespace() || letter == '-';
    }
    result
}

/// Heights of stacked cards that share `room`: each gets the same, and small ones pass on the rest.
fn share(room: f32, wanted: [f32; 2]) -> [f32; 2] {
    let half = room / 2.0;
    let [a, b] = wanted;
    if a + b <= room {
        wanted
    } else if a <= half {
        [a, room - a]
    } else if b <= half {
        [room - b, b]
    } else {
        [half, half]
    }
}

fn dim(opacity: f32) -> gpui::Hsla {
    alpha(INK, opacity)
}

fn note(text: impl Into<gpui::SharedString>) -> Txt {
    para(text).size(14.72).color(dim(0.62))
}

fn dot(color: u32, opacity: f32) -> Div {
    div().flex_none().size(px(10.4)).rounded_full().bg(alpha(color, opacity))
}

fn head(name: &'static str, plan: Option<String>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(11.2))
        .child(txt(name).size(21.6).weight(700.))
        .children(plan.filter(|plan| !plan.is_empty()).map(|plan| {
            div()
                .flex_none()
                .px(px(10.4))
                .py(px(2.88))
                .rounded_full()
                .bg(white(0.1))
                .child(flat(capitalize(&plan)).size(12.48).weight(700.))
        }))
}

fn app_line(color: u32, text: &'static str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.6))
        .child(dot(color, 1.0))
        .child(para(text).size(14.72).color(dim(0.8)))
}

fn session_row(session: &ClaudeSession, pulse: f32, now: i64) -> Div {
    let meta = |text: String| div().mt(px(1.6)).child(txt(text).size(12.8).color(dim(0.62)));
    div()
        .flex()
        .items_center()
        .gap(px(13.6))
        .px(px(14.4))
        .py(px(11.2))
        .rounded(px(16.))
        .bg(white(0.06))
        .child(if working(&session.status) { dot(0xfbbf24, pulse) } else { dot(0x4ade80, 1.0) })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(!session.name.is_empty(), |main| main.child(txt(session.name.clone()).weight(650.)))
                .child(meta(short_path(&session.cwd))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .items_end()
                .gap(px(3.2))
                .child(
                    div()
                        .px(px(8.8))
                        .py(px(1.6))
                        .rounded_full()
                        .bg(alpha(0xd97757, 0.22))
                        .child(flat(entrypoint_label(&session.entrypoint).to_string()).size(12.).weight(700.).color(rgb(0xf3b9a4))),
                )
                .child(meta(format!("{} · {}", status_label(&session.status), ago(session.updated_at, now)))),
        )
}

impl Home {
    /// Milliseconds since 1970; captures use a fixed moment.
    fn now_ms(&self) -> i64 {
        let now = self.ui.now.and_then(|now| chrono::Local.from_local_datetime(&now).earliest());
        now.map_or_else(|| chrono::Utc::now().timestamp_millis(), |now| now.timestamp_millis())
    }

    pub fn leave_ai_status(&mut self) {
        if self.page != Page::AiStatus && self.ui.ai.asked.is_some() {
            self.ui.ai = AiState::default();
        }
    }

    fn step_ai_status(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let (sessions, usage) = self.ui.ai.asked.get_or_insert((now, now));
        let sessions_due = now - *sessions >= Duration::from_secs(3);
        let usage_due = now - *usage >= Duration::from_secs(60);
        if sessions_due {
            *sessions = now;
        }
        if usage_due {
            *usage = now;
        }
        if sessions_due {
            self.refresh_ai_sessions(cx);
        }
        if usage_due {
            self.refresh_ai_usage(false, cx);
        }
        let Some(usage) = &self.ai_usage else { return };
        for (bars, report) in self.ui.ai.bars.iter_mut().zip([&usage.claude, &usage.copilot]) {
            bars.truncate(report.windows.len());
            for (index, limit) in report.windows.iter().enumerate() {
                let used = limit.percent_used as f32;
                let color = if used >= 90.0 { 0xf87171 } else if used >= 70.0 { 0xfbbf24 } else { 0x4ade80 };
                if index == bars.len() {
                    bars.push(Bar { width: Transition::new(used), color: ColorFade::new(color) });
                }
                bars[index].width.set(used, Duration::from_millis(500));
                bars[index].color.set(color, Duration::from_millis(300));
            }
        }
    }

    /// The plan limits, or why there are none, as the next items of a card.
    fn usage_bars(&self, report: Option<&UsageReport>, which: usize, now: i64) -> Vec<AnyElement> {
        let Some(report) = report else {
            return vec![note("Loading usage…").into_any_element()];
        };
        let warning = report.error.clone().map(|error| note(error).color(rgb(0xfcd34d)).into_any_element());
        if report.windows.is_empty() {
            return vec![warning.unwrap_or_else(|| note("No usage limits reported.").into_any_element())];
        }
        let rows = report.windows.iter().zip(&self.ui.ai.bars[which]).map(|(limit, bar)| {
            let small = |text: String| txt(text).size(13.12).color(dim(0.62));
            let detail = limit.detail.clone().unwrap_or_default();
            let reset = reset_text(limit.resets_at.as_deref(), now);
            let blank = detail.is_empty() && reset.is_empty();
            div()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(16.))
                        .child(txt(limit.label.clone()).weight(650.))
                        .child(flat(format!("{}% used", limit.percent_used.round())).weight(650.)),
                )
                .child(
                    div()
                        .h(px(11.2))
                        .mt(px(6.4))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(white(0.1))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative((bar.width.value() / 100.0).clamp(0.0, 1.0)))
                                .rounded_full()
                                .bg(rgb(bar.color.value())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(16.))
                        .mt(px(4.8))
                        .min_h(px(14.43))
                        .when(!blank, |foot| foot.child(small(detail)).child(small(reset))),
                )
        });
        let list = div().flex().flex_none().flex_col().gap(px(15.2)).children(rows).into_any_element();
        [Some(list), warning].into_iter().flatten().collect()
    }

    fn claude_card(&self, now: i64, turn: f32, pulse: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let usage = self.ai_usage.as_ref().map(|usage| &usage.claude);
        let sessions = self.ai_sessions.as_ref().map_or(&[][..], |ai| &ai.claude_sessions);
        let busy = sessions.iter().filter(|session| working(&session.status)).count();
        let count = if busy > 0 { format!("{} · {busy} working", sessions.len()) } else { sessions.len().to_string() };
        let refresh = div()
            .id("ai-refresh")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(41.6))
            .rounded_full()
            .bg(white(0.08))
            .map(|button| match self.ai_usage_busy {
                true => button.opacity(0.6),
                false => button
                    .cursor_pointer()
                    .active(|style| style.bg(white(0.18)))
                    .on_click(cx.listener(|home, _, _, cx| home.refresh_ai_usage(true, cx))),
            })
            .child(icon(glyphs::REFRESH, 20.8).turned(turn));
        let mut items = vec![head("Claude Code", usage.and_then(|usage| usage.plan.clone()))
            .child(div().flex_1())
            .child(refresh)
            .into_any_element()];
        items.extend(self.usage_bars(usage, 0, now));
        items.push(
            div()
                .flex()
                .flex_none()
                .gap(px(9.6))
                .mt(px(8.))
                .text_color(dim(0.62))
                .child(flat("SESSIONS").size(13.12).weight(700.).spacing(0.08))
                .child(flat(count).size(13.12).weight(600.))
                .into_any_element(),
        );
        items.push(if sessions.is_empty() {
            note(match self.ai_sessions {
                Some(_) => "No Claude Code sessions are running.",
                None => "Looking for sessions…",
            })
            .into_any_element()
        } else {
            let rows = sessions.iter().map(|session| session_row(session, pulse, now));
            div().flex().flex_none().flex_col().gap(px(8.8)).children(rows).into_any_element()
        });
        if self.ai_sessions.as_ref().is_some_and(|ai| ai.claude_desktop_running) {
            items.push(app_line(0x4ade80, "Claude Desktop is running").into_any_element());
        }
        items
    }

    fn copilot_card(&self, now: i64) -> Vec<AnyElement> {
        let usage = self.ai_usage.as_ref();
        let report = usage.map(|usage| &usage.copilot);
        let sessions = self.ai_sessions.as_ref();
        let installed = sessions.is_some_and(|ai| ai.copilot_installed);
        let editor = sessions.is_some_and(|ai| ai.vscode_running);
        let mut items = vec![
            head("GitHub Copilot", report.and_then(|report| report.plan.as_ref()).map(|plan| plan.replace('_', " ")))
                .into_any_element(),
            app_line(
                if editor { 0x4ade80 } else { 0x6b7280 },
                match (sessions, installed, editor) {
                    (None, ..) => "Looking for VS Code…",
                    (_, false, _) => "Copilot extension not found",
                    (.., true) => "Copilot is available in the running VS Code",
                    _ => "Copilot installed · VS Code is not running",
                },
            )
            .into_any_element(),
        ];
        if installed || usage.is_some_and(|usage| usage.copilot_token_saved || !usage.copilot.windows.is_empty()) {
            items.extend(self.usage_bars(report, 1, now));
        } else {
            items.push(note("Install GitHub Copilot in VS Code to see it here.").into_any_element());
        }
        items
    }

    pub fn ai_status_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.step_ai_status(cx);
        let now = self.now_ms();
        let fixed = self.ui.now.is_some();
        let seconds = if fixed { 0.0 } else { now.rem_euclid(3_600_000) as f32 / 1000.0 };
        let at_work = self.ai_sessions.as_ref().is_some_and(|ai| ai.claude_sessions.iter().any(|one| working(&one.status)));
        let bars_move = self.ui.ai.bars.iter().flatten().any(|bar| bar.width.active() || bar.color.active());
        if !fixed && (at_work || self.ai_usage_busy || bars_move) {
            window.request_animation_frame();
        }
        let turn = if self.ai_usage_busy { (seconds / 0.9).fract() } else { 0.0 };
        // Down to 0.35 halfway through 1.2 seconds and back.
        let half = (seconds / 0.6) % 2.0;
        let pulse = bezier(half.min(2.0 - half), 0.42, 0.0, 0.58, 1.0);
        let pulse = 1.0 - 0.65 * pulse;

        let stacked = view.w <= 1100.0;
        let room = view.h - 44.8;
        let wanted = [0, 1].map(|index: usize| {
            let handle = &self.ui.ai.scroll[index];
            let height = f32::from(handle.bounds().size.height + handle.max_offset().height);
            (height > 1.0).then_some(height)
        });
        // The first frame only measures the cards.
        let heights = match wanted {
            [Some(a), Some(b)] if stacked => Some(share(room - GAP, [a, b])),
            [Some(a), Some(b)] => Some([a.min(room), b.min(room)]),
            _ => None,
        };
        if heights.is_none() {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let frosted = self.preferences.performance_frosted;
        let width = view.w - SIDE_INSET - 35.2 - GAP;
        let contents = [self.claude_card(now, turn, pulse, cx), self.copilot_card(now)];
        let cards = contents.into_iter().enumerate().map(|(index, items)| {
            let share = if index == 0 { 1.35 } else { 1.0 };
            div()
                .relative()
                .flex_none()
                .w(px(if stacked { width } else { (width - GAP) * share / 2.35 }))
                .rounded(px(28.))
                .bg(if frosted { alpha(0x0a0e16, 0.38) } else { rgb(0x05060a).into() })
                .when(frosted, |card| card.child(outer_shadow(28., 12., 32., 0.22)))
                .when(heights.is_none(), |card| card.opacity(0.))
                .child(
                    div()
                        .id(("ai-card", index))
                        .flex()
                        .flex_col()
                        .when_some(heights, |card, heights| card.max_h(px(heights[index])))
                        .overflow_y_scroll()
                        .track_scroll(&self.ui.ai.scroll[index])
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .gap(px(14.4))
                                .px(px(25.6))
                                .pt(px(20.8))
                                .pb(px(24.))
                                .children(items),
                        ),
                )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .pl(px(SIDE_INSET))
            .pr(px(35.2))
            .text_color(rgb(INK))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .gap(px(GAP))
                    .my(px(22.4))
                    .ml(px(GAP))
                    .when(stacked, |grid| grid.flex_col().overflow_hidden())
                    .children(cards),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_times_like_the_web_view() {
        let now = 1_000_000_000_000;
        let past = |seconds: i64| ago((now - seconds * 1000) as u64, now);
        assert_eq!(
            [past(-5), past(9), past(59), past(60), past(3600), past(90_000)],
            ["just now", "just now", "59s ago", "1m ago", "1h ago", "1d ago"]
        );
        assert_eq!(ago(0, now), "");
        let reset = |minutes: i64| {
            let at = chrono::DateTime::from_timestamp_millis(now + minutes * 60_000).unwrap();
            reset_text(Some(&at.to_rfc3339()), now)
        };
        assert_eq!([reset(-3), reset(59), reset(95)], ["Resets any moment", "Resets in 59m", "Resets in 1h 35m"]);
        assert_eq!(reset_text(Some("soon"), now), "");
    }

    #[test]
    fn shortens_paths_and_labels() {
        assert_eq!(short_path(r"C:\Work\apps\portal"), "…/apps/portal");
        assert_eq!(short_path("/work"), "/work");
        assert_eq!([status_label(""), status_label("busy"), status_label("WAITING")], ["Running", "Working", "Waiting"]);
        assert_eq!(capitalize("individual pro"), "Individual Pro");
    }

    #[test]
    fn stacked_cards_share_the_room() {
        assert_eq!(share(500.0, [200.0, 100.0]), [200.0, 100.0]);
        assert_eq!(share(500.0, [600.0, 180.0]), [320.0, 180.0]);
        assert_eq!(share(500.0, [600.0, 400.0]), [250.0, 250.0]);
    }
}
