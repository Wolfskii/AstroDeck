//! AI status: what the assistants are doing and how much of their plans is used.
use super::{glyphs, kit::*, marks, text::*, SIDE_INSET};
use crate::{
    ai_status::{AiSession, Provider, UsageReport},
    locale, Home, Page,
};
use chrono::TimeZone;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, Div, ScrollHandle, Window};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const INK: u32 = 0xf4f7fb;
const GAP: f32 = 19.2;

struct Bar {
    width: Transition,
    color: ColorFade,
}

#[derive(Default)]
struct Card {
    scroll: ScrollHandle,
    bars: Vec<Bar>,
}

/// What only this view knows. It starts over each time the view opens.
#[derive(Default)]
pub struct AiState {
    /// When usage was asked for last.
    asked: Option<Instant>,
    /// For the whole page, when many cards are below each other.
    scroll: ScrollHandle,
    cards: HashMap<&'static str, Card>,
}

fn status_label(session: &AiSession) -> String {
    if session.status.is_empty() {
        return "Running".into();
    }
    if session.working() {
        return "Working".into();
    }
    let mut letters = session.status.chars();
    let first: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    first + &letters.as_str().to_lowercase()
}

fn entrypoint_label(entrypoint: &str) -> &str {
    match entrypoint {
        "claude-vscode" | "vscode" => "VS Code",
        "cli" | "exec" => "Terminal",
        "claude-desktop" | "desktop" => "Claude Desktop",
        "" => "App",
        other => other,
    }
}

fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect();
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

pub fn reset_text(at: Option<&str>, now: i64) -> String {
    let Some(target) = at.and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok()) else {
        return String::new();
    };
    let minutes = (target.timestamp_millis() - now + 30_000)
        .div_euclid(60_000)
        .max(0);
    match (minutes, minutes / 60) {
        (0, _) => "Resets any moment".into(),
        (..60, _) => format!("Resets in {minutes}m"),
        (_, hours @ ..24) => format!("Resets in {hours}h {}m", minutes % 60),
        _ => format!(
            "Resets {}",
            locale::short_date(target.with_timezone(&chrono::Local).date_naive())
        ),
    }
}

/// `text-transform: capitalize`
fn capitalize(text: &str) -> String {
    let mut start = true;
    let mut result = String::new();
    for letter in text.chars() {
        if start {
            result.extend(letter.to_uppercase())
        } else {
            result.push(letter)
        }
        start = letter.is_whitespace() || letter == '-';
    }
    result
}

/// Heights of stacked cards that share `room`: each gets the same, and small ones pass on the rest.
fn share(room: f32, wanted: &[f32]) -> Vec<f32> {
    let mut heights = wanted.to_vec();
    let mut large: Vec<usize> = (0..wanted.len()).collect();
    loop {
        let small: f32 = (0..wanted.len())
            .filter(|index| !large.contains(index))
            .map(|index| wanted[index])
            .sum();
        let each = ((room - small) / large.len().max(1) as f32).max(0.0);
        let before = large.len();
        large.retain(|&index| wanted[index] > each);
        if large.len() == before {
            large.iter().for_each(|&index| heights[index] = each);
            return heights;
        }
    }
}

/// Puts cards in columns: the first ones next to each other, each other one in the shortest.
fn columns(count: usize, heights: &[f32]) -> Vec<Vec<usize>> {
    let mut columns = vec![Vec::new(); count.min(heights.len())];
    for index in 0..heights.len() {
        let height =
            |column: &Vec<usize>| column.iter().map(|&card| heights[card] + GAP).sum::<f32>();
        let shortest =
            (0..columns.len()).min_by(|&a, &b| height(&columns[a]).total_cmp(&height(&columns[b])));
        columns[shortest.unwrap_or(0)].push(index);
    }
    columns
}

fn dim(opacity: f32) -> gpui::Hsla {
    alpha(INK, opacity)
}

fn note(text: impl Into<gpui::SharedString>) -> Txt {
    para(text).size(14.72).color(dim(0.62))
}

fn dot(color: u32, opacity: f32) -> Div {
    div()
        .flex_none()
        .size(px(10.4))
        .rounded_full()
        .bg(alpha(color, opacity))
}

fn head(provider: &Provider, plan: Option<String>) -> Div {
    let (mark, color) = marks::assistant(provider.id);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(11.2))
        .child(icon(mark, 25.6).color(rgb(color)))
        .child(txt(provider.name).size(21.6).weight(700.))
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

fn session_row(session: &AiSession, pulse: f32, now: i64) -> Div {
    let (_, color) = marks::assistant(&session.provider);
    let spot = match session.status.as_str() {
        _ if session.working() => dot(0xfbbf24, pulse),
        "waiting" => dot(0x60a5fa, pulse),
        "failed" => dot(0xf87171, 1.0),
        "stopped" => dot(0x6b7280, 1.0),
        _ => dot(0x4ade80, 1.0),
    };
    let meta = |text: String| {
        div()
            .mt(px(1.6))
            .child(txt(text).size(12.8).color(dim(0.62)))
    };
    div()
        .flex()
        .items_center()
        .gap(px(13.6))
        .px(px(14.4))
        .py(px(11.2))
        .rounded(px(16.))
        .bg(white(0.06))
        .child(spot)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(!session.name.is_empty(), |main| {
                    main.child(txt(session.name.clone()).weight(650.))
                })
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
                        .bg(alpha(color, if color == 0xd97757 { 0.22 } else { 0.12 }))
                        .child(
                            flat(entrypoint_label(&session.entrypoint).to_string())
                                .size(12.)
                                .weight(700.)
                                .color(rgb(mix(color, 0xffffff, 0.5))),
                        ),
                )
                .child(meta(format!(
                    "{} · {}",
                    status_label(session),
                    ago(session.updated_at, now)
                ))),
        )
}

impl Home {
    /// Milliseconds since 1970; captures use a fixed moment.
    fn now_ms(&self) -> i64 {
        let now = self
            .ui
            .now
            .and_then(|now| chrono::Local.from_local_datetime(&now).earliest());
        now.map_or_else(
            || chrono::Utc::now().timestamp_millis(),
            |now| now.timestamp_millis(),
        )
    }

    pub fn leave_ai_status(&mut self) {
        if self.page != Page::AiStatus && self.ui.ai.asked.is_some() {
            self.ui.ai = AiState::default();
        }
    }

    fn step_ai_status(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let asked = self.ui.ai.asked.get_or_insert(now);
        if now - *asked >= Duration::from_secs(60) {
            *asked = now;
            self.refresh_ai_usage(false, cx);
        }
        let Some(usage) = &self.ai_usage else { return };
        for (id, card) in &mut self.ui.ai.cards {
            let (bars, Some(report)) = (&mut card.bars, usage.reports.get(*id)) else {
                continue;
            };
            bars.truncate(report.windows.len());
            for (index, limit) in report.windows.iter().enumerate() {
                let used = limit.percent_used as f32;
                let color = if used >= 90.0 {
                    0xf87171
                } else if used >= 70.0 {
                    0xfbbf24
                } else {
                    0x4ade80
                };
                if index == bars.len() {
                    bars.push(Bar {
                        width: Transition::new(used),
                        color: ColorFade::new(color),
                    });
                }
                bars[index].width.set(used, Duration::from_millis(500));
                bars[index].color.set(color, Duration::from_millis(300));
            }
        }
    }

    /// The plan limits, or why there are none, as the next items of a card.
    fn usage_bars(&self, report: Option<&UsageReport>, which: &str, now: i64) -> Vec<AnyElement> {
        let Some(report) = report else {
            return vec![note("Loading usage…").into_any_element()];
        };
        let warning = report
            .error
            .clone()
            .map(|error| note(error).color(rgb(0xfcd34d)).into_any_element());
        if report.windows.is_empty() {
            return vec![
                warning.unwrap_or_else(|| note("No usage limits reported.").into_any_element())
            ];
        }
        let rows = report
            .windows
            .iter()
            .zip(
                self.ui
                    .ai
                    .cards
                    .get(which)
                    .map_or(&[][..], |card| &card.bars),
            )
            .map(|(limit, bar)| {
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
                            .child(
                                flat(format!("{}% used", limit.percent_used.round())).weight(650.),
                            ),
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
        let list = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(15.2))
            .children(rows)
            .into_any_element();
        [Some(list), warning].into_iter().flatten().collect()
    }

    fn sessions_of(&self, provider: &str) -> Vec<&AiSession> {
        let sessions = self.ai_sessions.iter().flat_map(|ai| &ai.sessions);
        sessions
            .filter(|session| session.provider == provider)
            .collect()
    }

    /// The list of tasks under its heading, or what to say when there are none.
    fn session_list(
        &self,
        sessions: &[&AiSession],
        none: &'static str,
        now: i64,
        pulse: f32,
    ) -> [AnyElement; 2] {
        let busy = sessions.iter().filter(|session| session.working()).count();
        let count = if busy > 0 {
            format!("{} · {busy} working", sessions.len())
        } else {
            sessions.len().to_string()
        };
        let heading = div()
            .flex()
            .flex_none()
            .gap(px(9.6))
            .mt(px(8.))
            .text_color(dim(0.62))
            .child(flat("SESSIONS").size(13.12).weight(700.).spacing(0.08))
            .child(flat(count).size(13.12).weight(600.));
        let list = if sessions.is_empty() {
            note(if self.ai_sessions.is_some() {
                none
            } else {
                "Looking for sessions…"
            })
            .into_any_element()
        } else {
            let rows = sessions
                .iter()
                .map(|session| session_row(session, pulse, now));
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(8.8))
                .children(rows)
                .into_any_element()
        };
        [heading.into_any_element(), list]
    }

    fn refresh_button(&self, turn: f32, cx: &mut Context<Self>) -> impl IntoElement {
        div()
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
            .child(icon(glyphs::REFRESH, 20.8).turned(turn))
    }

    fn provider_card(&self, provider: &Provider, now: i64, pulse: f32) -> (Div, Vec<AnyElement>) {
        let report = self
            .ai_usage
            .as_ref()
            .and_then(|usage| usage.reports.get(provider.id));
        let sessions = self.sessions_of(provider.id);
        let plan = report
            .and_then(|report| report.plan.as_ref())
            .map(|plan| plan.replace('_', " "));
        let mut items = Vec::new();
        match provider.id {
            "copilot" => {
                items.extend(self.copilot_usage(report, now));
                if !sessions.is_empty() {
                    items.extend(self.session_list(&sessions, "", now, pulse));
                }
            }
            "opencode" => {
                items.push(
                    note("OpenCode uses your own providers, so there are no plan limits.")
                        .into_any_element(),
                );
                items.extend(self.session_list(
                    &sessions,
                    "No OpenCode tasks. They show while OpenCode runs.",
                    now,
                    pulse,
                ));
            }
            "codex" => {
                items.extend(self.usage_bars(report, provider.id, now));
                items.extend(self.session_list(
                    &sessions,
                    "No Codex tasks in the last 24 hours.",
                    now,
                    pulse,
                ));
            }
            _ => {
                items.extend(self.usage_bars(report, provider.id, now));
                items.extend(self.session_list(
                    &sessions,
                    "No Claude Code sessions are running.",
                    now,
                    pulse,
                ));
                if self
                    .ai_sessions
                    .as_ref()
                    .is_some_and(|ai| ai.claude_desktop_running)
                {
                    items.push(app_line(0x4ade80, "Claude Desktop is running").into_any_element());
                }
            }
        }
        (head(provider, plan), items)
    }

    fn copilot_usage(&self, report: Option<&UsageReport>, now: i64) -> Vec<AnyElement> {
        let sessions = self.ai_sessions.as_ref();
        let installed = sessions.is_some_and(|ai| ai.copilot_installed);
        let editor = sessions.is_some_and(|ai| ai.vscode_running);
        let mut items = vec![app_line(
            if editor { 0x4ade80 } else { 0x6b7280 },
            match (sessions, installed, editor) {
                (None, ..) => "Looking for VS Code…",
                (_, false, _) => "Copilot extension not found",
                (.., true) => "Copilot is available in the running VS Code",
                _ => "Copilot installed · VS Code is not running",
            },
        )
        .into_any_element()];
        let token = self
            .ai_usage
            .as_ref()
            .is_some_and(|usage| usage.copilot_token_saved);
        if installed || token || report.is_some_and(|report| !report.windows.is_empty()) {
            items.extend(self.usage_bars(report, "copilot", now));
        } else {
            items
                .push(note("Install GitHub Copilot in VS Code to see it here.").into_any_element());
        }
        items
    }

    pub fn ai_status_view(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let providers = self.ai_providers();
        self.ui
            .ai
            .cards
            .retain(|id, _| providers.iter().any(|provider| provider.id == *id));
        for provider in &providers {
            self.ui.ai.cards.entry(provider.id).or_default();
        }
        self.step_ai_status(cx);
        if providers.is_empty() {
            let text = "No AI providers are turned on. Choose them in Settings → AI status.";
            return div()
                .flex()
                .size_full()
                .pl(px(SIDE_INSET))
                .child(super::centered_note(text))
                .into_any_element();
        }
        let now = self.now_ms();
        let fixed = self.ui.now.is_some();
        let seconds = if fixed {
            0.0
        } else {
            now.rem_euclid(3_600_000) as f32 / 1000.0
        };
        let at_work = self.ai_sessions.as_ref().is_some_and(|ai| {
            ai.sessions
                .iter()
                .any(|one| one.working() || one.status == "waiting")
        });
        let bars_move = self
            .ui
            .ai
            .cards
            .values()
            .flat_map(|card| &card.bars)
            .any(|bar| bar.width.active() || bar.color.active());
        if !fixed && (at_work || self.ai_usage_busy || bars_move) {
            window.request_animation_frame();
        }
        let turn = if self.ai_usage_busy {
            (seconds / 0.9).fract()
        } else {
            0.0
        };
        // Down to 0.35 halfway through 1.2 seconds and back.
        let half = (seconds / 0.6) % 2.0;
        let pulse = bezier(half.min(2.0 - half), 0.42, 0.0, 0.58, 1.0);
        let pulse = 1.0 - 0.65 * pulse;

        let room = view.h - 44.8;
        let width = view.w - SIDE_INSET - 35.2 - GAP;
        let fitting = if view.w <= 1100.0 {
            1
        } else {
            ((width + GAP) / (400.0 + GAP)).max(1.0) as usize
        };
        let wanted: Option<Vec<f32>> = providers
            .iter()
            .map(|provider| {
                let handle = &self.ui.ai.cards.get(provider.id)?.scroll;
                let height = f32::from(handle.bounds().size.height + handle.max_offset().height);
                (height > 1.0).then_some(height)
            })
            .collect();
        // The first frame only measures the cards.
        if wanted.is_none() {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let columns = columns(
            fitting,
            &wanted.clone().unwrap_or_else(|| vec![0.0; providers.len()]),
        );
        // More than two below each other would leave too little of each, so the page scrolls.
        let long = columns.len() == 1 && providers.len() > 2;
        // Of two, the first gets more room.
        let shares: &[f32] = if columns.len() == 2 {
            &[1.35, 1.0]
        } else {
            &[1.0; 4]
        };
        let total: f32 = shares[..columns.len()].iter().sum();
        let space = width - GAP * (columns.len() - 1) as f32;
        let frosted = self.preferences.performance_frosted;
        let columns = columns.into_iter().enumerate().map(|(at, cards)| {
            let heights = wanted.as_ref().map(|wanted| {
                let wanted: Vec<f32> = cards.iter().map(|&card| wanted[card]).collect();
                if long {
                    wanted
                } else {
                    share(room - GAP * (cards.len() - 1) as f32, &wanted)
                }
            });
            let cards = cards.into_iter().enumerate().map(|(row, index)| {
                let provider = providers[index];
                let (head, items) = self.provider_card(provider, now, pulse);
                let refresh = (index == 0).then(|| self.refresh_button(turn, cx));
                let head = head.when_some(refresh, |head, refresh| {
                    head.child(div().flex_1()).child(refresh)
                });
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .rounded(px(28.))
                    .bg(if frosted {
                        alpha(0x0a0e16, 0.38)
                    } else {
                        rgb(0x05060a).into()
                    })
                    .when(frosted, |card| {
                        card.child(outer_shadow(28., 12., 32., 0.22))
                    })
                    .when(heights.is_none(), |card| card.opacity(0.))
                    .child(
                        div()
                            .id(provider.id)
                            .flex()
                            .flex_col()
                            .when_some(heights.as_ref(), |card, heights| {
                                card.max_h(px(heights[row]))
                            })
                            .overflow_y_scroll()
                            .track_scroll(&self.ui.ai.cards[provider.id].scroll)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_none()
                                    .gap(px(14.4))
                                    .px(px(25.6))
                                    .pt(px(20.8))
                                    .pb(px(24.))
                                    .child(head)
                                    .children(items),
                            ),
                    )
            });
            let cards: Vec<_> = cards.collect();
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(GAP))
                .w(px(space * shares[at] / total))
                .children(cards)
        });
        let columns: Vec<_> = columns.collect();
        div()
            .id("ai-page")
            .size_full()
            .flex()
            .flex_col()
            .map(|page| {
                if long {
                    page.overflow_y_scroll().track_scroll(&self.ui.ai.scroll)
                } else {
                    page.justify_center()
                }
            })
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
                    .children(columns),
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
            [
                past(-5),
                past(9),
                past(59),
                past(60),
                past(3600),
                past(90_000)
            ],
            ["just now", "just now", "59s ago", "1m ago", "1h ago", "1d ago"]
        );
        assert_eq!(ago(0, now), "");
        let reset = |minutes: i64| {
            let at = chrono::DateTime::from_timestamp_millis(now + minutes * 60_000).unwrap();
            reset_text(Some(&at.to_rfc3339()), now)
        };
        assert_eq!(
            [reset(-3), reset(59), reset(95)],
            ["Resets any moment", "Resets in 59m", "Resets in 1h 35m"]
        );
        assert_eq!(reset_text(Some("soon"), now), "");
    }

    #[test]
    fn shortens_paths_and_labels() {
        assert_eq!(short_path(r"C:\Work\apps\portal"), "…/apps/portal");
        assert_eq!(short_path("/work"), "/work");
        let label = |status: &str| {
            let text = String::new;
            let (provider, status) = ("claude".into(), status.into());
            status_label(&AiSession {
                provider,
                session_id: text(),
                name: text(),
                cwd: text(),
                entrypoint: text(),
                status,
                updated_at: 0,
            })
        };
        assert_eq!(
            [label(""), label("busy"), label("WAITING")],
            ["Running", "Working", "Waiting"]
        );
        assert_eq!(capitalize("individual pro"), "Individual Pro");
    }

    #[test]
    fn stacked_cards_share_the_room() {
        assert_eq!(share(500.0, &[200.0, 100.0]), [200.0, 100.0]);
        assert_eq!(share(500.0, &[600.0, 180.0]), [320.0, 180.0]);
        assert_eq!(share(500.0, &[600.0, 400.0]), [250.0, 250.0]);
        assert_eq!(share(600.0, &[100.0, 900.0, 240.0]), [100.0, 260.0, 240.0]);
    }

    #[test]
    fn cards_fill_the_shortest_column() {
        assert_eq!(
            columns(4, &[500.0, 300.0, 200.0]),
            [vec![0], vec![1], vec![2]]
        );
        assert_eq!(
            columns(3, &[500.0, 300.0, 200.0, 100.0]),
            [vec![0], vec![1], vec![2, 3]]
        );
        assert_eq!(columns(1, &[500.0, 300.0]), [vec![0, 1]]);
    }
}
