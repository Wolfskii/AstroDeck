//! Follows AI assistants in the background: finished and waiting tasks, and limits that are
//! reached or start over become notifications.
use crate::{
    ai_sessions::Reader,
    ai_status::{self, now_ms, AiSession, AiSessions, AiUsage, UsageReport, UsageWindow},
    ui::{marks, notices::Notice},
    Home, Page,
};
use gpui::Context;
use std::{
    collections::HashMap,
    sync::{
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_secs(2);
/// Shorter answers are part of a conversation the user is in.
const SHORT_MS: u64 = 10_000;
/// How often limits are checked while an assistant is in use, and otherwise.
const LIMITS_BUSY: Duration = Duration::from_secs(5 * 60);
const LIMITS_CALM: Duration = Duration::from_secs(30 * 60);
const IN_USE: Duration = Duration::from_secs(10 * 60);
/// From this percentage on a limit is almost used up.
const NEARLY: f64 = 90.0;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum What {
    Finished { ms: u64 },
    Waiting,
    Failed,
}

#[derive(Default)]
struct Known {
    working_since: Option<u64>,
    /// It was not working the last time either. Assistants pause for a moment between steps.
    rested: bool,
    waiting: bool,
}

/// What every session was doing before.
#[derive(Default)]
struct Changes(HashMap<(String, String), Known>);

impl Changes {
    fn step(&mut self, sessions: &[AiSession], now: u64) -> Vec<(AiSession, What)> {
        let mut news = Vec::new();
        self.0.retain(|(provider, id), _| {
            sessions
                .iter()
                .any(|session| session.provider == *provider && session.session_id == *id)
        });
        for session in sessions {
            let key = (session.provider.clone(), session.session_id.clone());
            let first = !self.0.contains_key(&key);
            let known = self.0.entry(key).or_default();
            let waiting = session.status == "waiting";
            if waiting && !known.waiting && !first {
                news.push((session.clone(), What::Waiting));
            }
            known.waiting = waiting;
            if session.working() || waiting {
                known.working_since.get_or_insert(now);
                known.rested = false;
                continue;
            }
            let Some(since) = known.working_since else {
                continue;
            };
            match session.status.as_str() {
                // The user did this.
                "stopped" => known.working_since = None,
                "failed" => {
                    known.working_since = None;
                    news.push((session.clone(), What::Failed));
                }
                _ if known.rested => {
                    known.working_since = None;
                    let ms = now.saturating_sub(since);
                    if ms >= SHORT_MS {
                        news.push((session.clone(), What::Finished { ms }));
                    }
                }
                _ => known.rested = true,
            }
        }
        news
    }
}

pub struct Watch {
    updates: Receiver<(AiSessions, Vec<(AiSession, What)>)>,
    /// The assistants to follow. Nothing is read while there are none.
    wanted: Arc<Mutex<Vec<String>>>,
}

pub fn start() -> Watch {
    let (sender, updates) = mpsc::channel();
    let wanted = Arc::new(Mutex::new(Vec::<String>::new()));
    let providers = wanted.clone();
    std::thread::spawn(move || {
        let (mut reader, mut changes) = (Reader::default(), Changes::default());
        loop {
            let wanted = providers
                .lock()
                .map(|wanted| wanted.clone())
                .unwrap_or_default();
            if wanted.is_empty() {
                changes = Changes::default();
            } else {
                let found = reader.read(&wanted);
                let news = changes.step(&found.sessions, now_ms());
                if sender.send((found, news)).is_err() {
                    break;
                }
            }
            std::thread::sleep(LOOK);
        }
    });
    Watch { updates, wanted }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Limit {
    Nearly,
    Reached,
    Back,
}

/// The most important change for an assistant, if there is one.
fn limit_change<'a>(
    before: &UsageReport,
    after: &'a UsageReport,
) -> Option<(&'a UsageWindow, Limit)> {
    let level = |window: &UsageWindow| match window.percent_used {
        used if used >= 100.0 => 2,
        used if used >= NEARLY => 1,
        _ => 0,
    };
    let blocked = after.windows.iter().any(|window| level(window) == 2);
    let changes = after.windows.iter().filter_map(|window| {
        let old = level(
            before
                .windows
                .iter()
                .find(|old| old.label == window.label)?,
        );
        match (old, level(window)) {
            (0 | 1, 2) => Some((window, Limit::Reached)),
            (0, 1) if !blocked => Some((window, Limit::Nearly)),
            (2, 0 | 1) if !blocked => Some((window, Limit::Back)),
            _ => None,
        }
    });
    changes.min_by_key(|(_, limit)| match limit {
        Limit::Reached => 0,
        Limit::Back => 1,
        Limit::Nearly => 2,
    })
}

fn length(ms: u64) -> String {
    match ms / 1000 {
        seconds @ ..60 => format!("{seconds} s"),
        seconds @ ..3600 => format!("{} min", seconds / 60),
        seconds => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
    }
}

/// How long a notification stays. Others wait for it, so it is short.
const LASTS: Duration = Duration::from_secs(5);

fn notice(provider: &str, title: String, text: String) -> Notice {
    let (mark, color) = marks::assistant(provider);
    Notice {
        app: "aiStatus".into(),
        mark,
        color,
        title,
        text,
        lasts: LASTS,
    }
}

fn short_name(provider: &str) -> &str {
    ai_status::provider(provider).map_or(provider, |provider| provider.short)
}

fn session_notice(session: &AiSession, what: What) -> Notice {
    let name = short_name(&session.provider);
    let (title, text) = match what {
        What::Finished { ms } => (
            format!("{name} is done"),
            format!("{} · {}", length(ms), session.name),
        ),
        What::Waiting => (format!("{name} needs your answer"), session.name.clone()),
        What::Failed => (
            format!("{name} stopped with an error"),
            session.name.clone(),
        ),
    };
    notice(&session.provider, title, text)
}

fn limit_notice(provider: &str, window: &UsageWindow, limit: Limit, now: i64) -> Notice {
    let name = short_name(provider);
    let reset = crate::ui::ai::reset_text(window.resets_at.as_deref(), now);
    let with_reset = |text: String| {
        if reset.is_empty() {
            text
        } else {
            format!("{text} · {reset}")
        }
    };
    let label = &window.label;
    match limit {
        Limit::Reached => notice(
            provider,
            format!("{name} limit reached"),
            with_reset(format!("{label} used up")),
        ),
        Limit::Nearly => {
            let used = window.percent_used.round();
            notice(
                provider,
                format!("{name} limit almost reached"),
                with_reset(format!("{label} {used}% used")),
            )
        }
        Limit::Back => notice(
            provider,
            format!("{name} is available again"),
            format!("{label} started over"),
        ),
    }
}

/// When the limits have to be looked at, and since when nothing happened.
pub struct Limits {
    due: Instant,
    in_use: Option<Instant>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            due: Instant::now(),
            in_use: None,
        }
    }
}

impl Home {
    /// The assistants the user wants to see.
    pub fn ai_providers(&self) -> Vec<&'static ai_status::Provider> {
        let wanted = &self.preferences.ai_providers;
        ai_status::PROVIDERS
            .iter()
            .filter(|provider| wanted.iter().any(|id| id == provider.id))
            .collect()
    }

    /// Takes in what the assistants did.
    pub fn follow_ai(&mut self, cx: &mut Context<Self>) {
        let (done, limits) = (
            self.preferences.ai_notify_done,
            self.preferences.ai_notify_limits,
        );
        let enabled = self.app_enabled("aiStatus");
        let on_screen = self.shown && self.page == Page::AiStatus;
        let Some(watch) = &self.ai_watch else { return };
        let wanted = if on_screen || enabled && (done || limits) {
            self.ai_providers()
                .iter()
                .map(|provider| provider.id.to_string())
                .collect()
        } else {
            Vec::new()
        };
        if let Ok(mut now) = watch.wanted.lock() {
            if *now != wanted {
                *now = wanted;
            }
        }
        let updates: Vec<_> = watch.updates.try_iter().collect();
        for (found, news) in updates {
            if found.sessions.iter().any(AiSession::working) {
                self.ai_limits.in_use = Some(Instant::now());
            }
            self.ai_sessions = Some(found);
            for (session, what) in news {
                // It may have ended because a limit was reached.
                self.ai_limits.due = self
                    .ai_limits
                    .due
                    .min(Instant::now() + ai_status::USAGE_TTL);
                if done && enabled {
                    self.notify(session_notice(&session, what), cx);
                }
            }
        }
        if limits && enabled && self.ai_limits.due <= Instant::now() {
            let in_use = self
                .ai_limits
                .in_use
                .is_some_and(|at| at.elapsed() < IN_USE);
            self.ai_limits.due = Instant::now() + if in_use { LIMITS_BUSY } else { LIMITS_CALM };
            self.refresh_ai_usage(false, cx);
        }
    }

    pub fn ai_usage_arrived(&mut self, usage: AiUsage, cx: &mut Context<Self>) {
        let now = now_ms() as i64;
        let before = self.ai_usage.replace(usage.clone());
        if !self.preferences.ai_notify_limits || !self.app_enabled("aiStatus") {
            return;
        }
        for (provider, report) in &usage.reports {
            // Look again right after a limit that is used up starts over.
            let used_up = report
                .windows
                .iter()
                .filter(|window| window.percent_used >= 100.0);
            let resets = used_up.filter_map(|window| {
                let at = chrono::DateTime::parse_from_rfc3339(window.resets_at.as_deref()?).ok()?;
                u64::try_from(at.timestamp_millis() - now).ok()
            });
            if let Some(reset) = resets.min() {
                let due = Instant::now() + Duration::from_millis(reset) + Duration::from_secs(30);
                self.ai_limits.due = self.ai_limits.due.min(due);
            }
            let old = before
                .as_ref()
                .and_then(|before| before.reports.get(provider));
            if let Some((window, limit)) = old.and_then(|old| limit_change(old, report)) {
                self.notify(limit_notice(provider, window, limit, now), cx);
            }
        }
    }

    /// Shows what a notification looks like.
    pub fn show_example_notice(&mut self, cx: &mut Context<Self>) {
        let provider = self
            .ai_providers()
            .first()
            .map_or("claude", |provider| provider.id);
        let session = AiSession {
            provider: provider.into(),
            session_id: String::new(),
            name: "An example task".into(),
            cwd: String::new(),
            entrypoint: String::new(),
            status: "idle".into(),
            updated_at: 0,
        };
        self.notify(
            session_notice(&session, What::Finished { ms: 4 * 60_000 }),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(status: &str) -> Vec<AiSession> {
        vec![AiSession {
            provider: "claude".into(),
            session_id: "a".into(),
            name: "Fix the login".into(),
            cwd: String::new(),
            entrypoint: String::new(),
            status: status.into(),
            updated_at: 0,
        }]
    }

    fn run(steps: &[(u64, &str)]) -> Vec<What> {
        let mut changes = Changes::default();
        steps
            .iter()
            .flat_map(|(at, status)| changes.step(&session(status), at * 1000))
            .map(|(_, what)| what)
            .collect()
    }

    #[test]
    fn a_task_is_done_once_it_stays_idle() {
        let done = |ms| vec![What::Finished { ms }];
        assert_eq!(
            run(&[(0, "busy"), (60, "idle"), (62, "idle"), (64, "idle")]),
            done(62_000)
        );
        // A short pause between two steps is not the end.
        assert_eq!(
            run(&[
                (0, "busy"),
                (60, "idle"),
                (62, "busy"),
                (90, "idle"),
                (92, "idle")
            ]),
            done(92_000)
        );
        // Nothing is known about what happened before the app started.
        assert_eq!(run(&[(0, "idle"), (2, "idle")]), []);
        assert_eq!(
            run(&[(0, "busy"), (4, "idle"), (6, "idle")]),
            [],
            "a quick answer"
        );
        assert_eq!(
            run(&[(0, "busy"), (60, "stopped"), (62, "stopped")]),
            [],
            "stopped by the user"
        );
        assert_eq!(
            run(&[(0, "busy"), (5, "failed"), (7, "failed")]),
            [What::Failed]
        );
    }

    #[test]
    fn a_question_is_reported_once() {
        assert_eq!(
            run(&[(0, "busy"), (2, "waiting"), (4, "waiting")]),
            [What::Waiting]
        );
        assert_eq!(
            run(&[(0, "waiting"), (2, "waiting")]),
            [],
            "it was already waiting"
        );
        let answered = run(&[
            (0, "busy"),
            (2, "waiting"),
            (9, "busy"),
            (30, "idle"),
            (32, "idle"),
        ]);
        assert_eq!(answered, [What::Waiting, What::Finished { ms: 32_000 }]);
    }

    #[test]
    fn a_closed_session_is_not_done() {
        let mut changes = Changes::default();
        changes.step(&session("busy"), 0);
        assert!(changes.step(&[], 60_000).is_empty());
        assert!(changes.step(&session("idle"), 62_000).is_empty());
    }

    #[test]
    fn limits_are_reported_when_they_change() {
        let report = |used: &[f64]| UsageReport {
            plan: None,
            error: None,
            windows: used
                .iter()
                .enumerate()
                .map(|(index, &percent_used)| UsageWindow {
                    label: format!("limit {index}"),
                    percent_used,
                    detail: None,
                    resets_at: None,
                })
                .collect(),
        };
        let change = |before: &[f64], after: &[f64]| {
            limit_change(&report(before), &report(after))
                .map(|(window, limit)| (window.label.clone(), limit))
        };
        let first = |limit| Some(("limit 0".to_string(), limit));
        assert_eq!(change(&[50.0, 20.0], &[89.0, 21.0]), None);
        assert_eq!(change(&[89.0, 20.0], &[91.0, 21.0]), first(Limit::Nearly));
        assert_eq!(change(&[91.0, 20.0], &[95.0, 21.0]), None);
        assert_eq!(change(&[95.0, 20.0], &[100.0, 95.0]), first(Limit::Reached));
        assert_eq!(change(&[100.0, 20.0], &[0.0, 21.0]), first(Limit::Back));
        // The other limit is still used up.
        assert_eq!(change(&[100.0, 100.0], &[0.0, 100.0]), None);
        assert_eq!(change(&[], &[100.0]), None, "not known before");
        assert!(limit_change(&report(&[95.0]), &report(&[])).is_none());
    }

    #[test]
    fn notices_say_what_happened() {
        let one = &session("idle")[0];
        let done = session_notice(one, What::Finished { ms: 754_000 });
        assert_eq!(
            (done.title.as_str(), done.text.as_str()),
            ("Claude is done", "12 min · Fix the login")
        );
        assert_eq!(
            [length(42_000), length(3_600_000 * 2 + 60_000)],
            ["42 s", "2 h 1 min"]
        );
        let resets_at =
            chrono::DateTime::from_timestamp_millis(95 * 60_000).map(|at| at.to_rfc3339());
        let window = UsageWindow {
            label: "Weekly".into(),
            percent_used: 100.0,
            detail: None,
            resets_at,
        };
        let used_up = limit_notice("codex", &window, Limit::Reached, 0);
        assert_eq!(
            (used_up.title.as_str(), used_up.text.as_str()),
            ("Codex limit reached", "Weekly used up · Resets in 1h 35m")
        );
    }
}
