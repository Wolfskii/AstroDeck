//! Which AI coding assistants there are, and how much of their plans is used. What they are doing
//! is read in `ai_sessions`.
//!
//! Claude usage comes from Anthropic's OAuth usage endpoint using the token Claude Code already
//! stores locally; it is sent only to Anthropic. Codex usage works the same way with OpenAI.
//! Copilot usage needs a GitHub token (saved in Settings, or from `gh`).

use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const USAGE_TTL: Duration = Duration::from_secs(60);
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);

/// An assistant that can be shown under AI status.
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// The name in short sentences.
    pub short: &'static str,
}

/// In the order they are shown.
pub const PROVIDERS: [Provider; 4] = [
    Provider {
        id: "claude",
        name: "Claude Code",
        short: "Claude",
    },
    Provider {
        id: "codex",
        name: "Codex",
        short: "Codex",
    },
    Provider {
        id: "copilot",
        name: "GitHub Copilot",
        short: "Copilot",
    },
    Provider {
        id: "opencode",
        name: "OpenCode",
        short: "OpenCode",
    },
];

pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|provider| provider.id == id)
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSession {
    pub provider: String,
    pub session_id: String,
    pub name: String,
    pub cwd: String,
    /// `claude-vscode`, `cli`, `claude-desktop`, ...
    pub entrypoint: String,
    /// `busy`, `idle`, `waiting`, `stopped`, `failed`, ...
    pub status: String,
    pub updated_at: u64,
}

impl AiSession {
    pub fn working(&self) -> bool {
        ["busy", "working", "running", "active"].contains(&self.status.to_lowercase().as_str())
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSessions {
    pub sessions: Vec<AiSession>,
    pub claude_desktop_running: bool,
    pub vscode_running: bool,
    pub copilot_installed: bool,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub label: String,
    /// Percent of the limit used, 0-100.
    pub percent_used: f64,
    /// Plain detail such as "120 of 300 left", when the API gives absolute numbers.
    pub detail: Option<String>,
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    pub plan: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsage {
    /// By the id of the provider.
    pub reports: BTreeMap<String, UsageReport>,
    pub copilot_token_saved: bool,
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// VS Code's per-user data folders (`Code`, `Code - Insiders`) for this platform.
fn vscode_user_dirs() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        Some(home.join("Library").join("Application Support"))
    } else {
        Some(home.join(".config"))
    };
    base.map(|base| {
        ["Code", "Code - Insiders"]
            .iter()
            .map(|name| base.join(name).join("User"))
            .collect()
    })
    .unwrap_or_default()
}

/// Recent VS Code builds ship Copilot Chat built in, so there is no folder in `~/.vscode/extensions`.
/// Its data folder under `globalStorage` exists either way, so check both places.
pub fn copilot_extension_installed() -> bool {
    let in_global_storage = vscode_user_dirs().iter().any(|user| {
        user.join("globalStorage")
            .join("github.copilot-chat")
            .is_dir()
    });
    if in_global_storage {
        return true;
    }
    let Some(home) = home_dir() else {
        return false;
    };
    [".vscode", ".vscode-insiders"].iter().any(|dir| {
        std::fs::read_dir(home.join(dir).join("extensions"))
            .map(|entries| {
                entries.flatten().any(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with("github.copilot")
                })
            })
            .unwrap_or(false)
    })
}

struct Cached {
    at: Instant,
    usage: AiUsage,
}

fn cache() -> &'static Mutex<Option<Cached>> {
    static CACHE: std::sync::OnceLock<Mutex<Option<Cached>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent("AstroDeck")
        .build()
        .map_err(|error| error.to_string())
}

fn failed(error: impl Into<String>) -> UsageReport {
    UsageReport {
        plan: None,
        windows: Vec::new(),
        error: Some(error.into()),
    }
}

fn claude_window_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "five_hour" => "5-hour session",
        "seven_day" => "Weekly",
        "seven_day_opus" => "Weekly · Opus",
        "seven_day_sonnet" => "Weekly · Sonnet",
        _ => return None,
    })
}

fn fetch_claude_usage() -> UsageReport {
    let Some(path) = home_dir().map(|home| home.join(".claude").join(".credentials.json")) else {
        return failed("Home folder not found");
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return failed("Claude Code is not signed in on this computer");
    };
    let Ok(credentials) = serde_json::from_str::<Value>(&raw) else {
        return failed("Claude Code credentials could not be read");
    };
    let oauth = &credentials["claudeAiOauth"];
    let Some(token) = oauth.get("accessToken").and_then(Value::as_str) else {
        return failed("Claude Code is not signed in with a Claude account");
    };
    let plan = oauth
        .get("subscriptionType")
        .and_then(Value::as_str)
        .map(str::to_string);
    if oauth
        .get("expiresAt")
        .and_then(Value::as_u64)
        .is_some_and(|expires| expires <= now_ms())
    {
        return UsageReport {
            plan,
            ..failed("Claude login expired. Open Claude Code once to refresh it")
        };
    }

    let client = match http() {
        Ok(client) => client,
        Err(error) => return failed(error),
    };
    let response = client
        .get("https://api.anthropic.com/api/oauth/usage")
        .bearer_auth(token)
        .header("anthropic-beta", "oauth-2025-04-20")
        .send();
    let body: Value = match response {
        Ok(response) if response.status().is_success() => match response.json() {
            Ok(body) => body,
            Err(_) => {
                return UsageReport {
                    plan,
                    ..failed("Unexpected usage response")
                }
            }
        },
        Ok(response) => {
            return UsageReport {
                plan,
                ..failed(format!("Usage request failed ({})", response.status()))
            }
        }
        Err(_) => {
            return UsageReport {
                plan,
                ..failed("Could not reach Anthropic")
            }
        }
    };

    let mut windows = Vec::new();
    if let Some(object) = body.as_object() {
        for (key, value) in object {
            let (Some(label), Some(percent)) = (
                claude_window_label(key),
                value.get("utilization").and_then(Value::as_f64),
            ) else {
                continue;
            };
            windows.push(UsageWindow {
                label: label.to_string(),
                percent_used: percent.clamp(0.0, 100.0),
                detail: None,
                resets_at: value
                    .get("resets_at")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
    }
    windows.sort_by_key(|window| match window.label.as_str() {
        "5-hour session" => 0,
        "Weekly" => 1,
        _ => 2,
    });
    UsageReport {
        plan,
        windows,
        error: None,
    }
}

fn github_cli_token() -> Option<String> {
    let mut command = Command::new("gh");
    command.args(["auth", "token"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command.output().ok()?;
    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !token.is_empty()).then_some(token)
}

fn copilot_window_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "premium_interactions" => "Premium requests",
        "chat" => "Chat",
        "completions" => "Completions",
        _ => return None,
    })
}

/// 19536 -> "19,536".
fn grouped(value: i64) -> String {
    let digits = value.abs().to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if value < 0 {
        out.insert(0, '-');
    }
    out
}

fn fetch_copilot_usage(saved_token: &str) -> UsageReport {
    let token = if saved_token.is_empty() {
        match github_cli_token() {
            Some(token) => token,
            None => return failed("Add a GitHub token in Settings → AI status"),
        }
    } else {
        saved_token.to_string()
    };

    let client = match http() {
        Ok(client) => client,
        Err(error) => return failed(error),
    };
    let response = client
        .get("https://api.github.com/copilot_internal/user")
        .header("Authorization", format!("token {token}"))
        .header("Accept", "application/json")
        .header("editor-version", "vscode/1.99.0")
        .header("editor-plugin-version", "copilot-chat/0.26.0")
        .send();
    let body: Value = match response {
        Ok(response) if response.status().is_success() => match response.json() {
            Ok(body) => body,
            Err(_) => return failed("Unexpected Copilot response"),
        },
        Ok(response) if response.status().as_u16() == 401 || response.status().as_u16() == 403 => {
            return failed("GitHub rejected the token, or it has no Copilot access")
        }
        Ok(response) => return failed(format!("Copilot request failed ({})", response.status())),
        Err(_) => return failed("Could not reach GitHub"),
    };

    let plan = body
        .get("copilot_plan")
        .and_then(Value::as_str)
        .map(str::to_string);
    let resets_at = body
        .get("quota_reset_date")
        .and_then(Value::as_str)
        .map(str::to_string);

    let mut windows = Vec::new();
    if let Some(snapshots) = body.get("quota_snapshots").and_then(Value::as_object) {
        for (key, value) in snapshots {
            let Some(mut label) = copilot_window_label(key) else {
                continue;
            };
            // Token-billed plans count credits instead of premium requests.
            let credits = value.get("token_based_billing").and_then(Value::as_bool) == Some(true)
                && key == "premium_interactions";
            if credits {
                label = "AI credits";
            }
            if value.get("unlimited").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(remaining_percent) = value.get("percent_remaining").and_then(Value::as_f64)
            else {
                continue;
            };
            let detail = match (
                value.get("remaining").and_then(Value::as_f64),
                value.get("entitlement").and_then(Value::as_f64),
            ) {
                (Some(remaining), Some(entitlement)) => Some(format!(
                    "{} of {}{} left",
                    grouped(remaining.round() as i64),
                    grouped(entitlement.round() as i64),
                    if credits { " credits" } else { "" }
                )),
                _ => None,
            };
            windows.push(UsageWindow {
                label: label.to_string(),
                percent_used: (100.0 - remaining_percent).clamp(0.0, 100.0),
                detail,
                resets_at: resets_at.clone(),
            });
        }
    }
    windows.sort_by_key(|window| {
        u8::from(!matches!(
            window.label.as_str(),
            "Premium requests" | "AI credits"
        ))
    });
    UsageReport {
        plan,
        windows,
        error: None,
    }
}

/// "5-hour session" and "Weekly" for the usual limits.
fn codex_window_label(seconds: i64) -> String {
    match seconds {
        18_000 => "5-hour session".into(),
        604_800 => "Weekly".into(),
        _ if seconds >= 86_400 => format!("{}-day limit", (seconds + 43_200) / 86_400),
        _ => format!("{}-hour limit", ((seconds + 1_800) / 3_600).max(1)),
    }
}

fn codex_window(
    used: Option<f64>,
    seconds: i64,
    resets_at: Option<i64>,
    now_ms: u64,
) -> Option<UsageWindow> {
    let reset = resets_at.and_then(|at| chrono::DateTime::from_timestamp(at, 0));
    // Numbers from before a reset no longer count.
    let over = reset.is_some_and(|at| at.timestamp_millis() <= now_ms as i64);
    Some(UsageWindow {
        label: codex_window_label(seconds),
        percent_used: if over { 0.0 } else { used?.clamp(0.0, 100.0) },
        detail: None,
        resets_at: reset.filter(|_| !over).map(|at| at.to_rfc3339()),
    })
}

fn codex_online(body: &Value, now_ms: u64) -> UsageReport {
    let limits = &body["rate_limit"];
    let windows = ["primary_window", "secondary_window"]
        .iter()
        .filter_map(|key| {
            let window = &limits[key];
            let seconds = window["limit_window_seconds"].as_i64()?;
            codex_window(
                window["used_percent"].as_f64(),
                seconds,
                window["reset_at"].as_i64(),
                now_ms,
            )
        });
    UsageReport {
        plan: body["plan_type"].as_str().map(str::to_string),
        windows: windows.collect(),
        error: None,
    }
}

/// The limits in one line of a Codex log.
fn codex_logged(line: &str, now_ms: u64) -> Option<UsageReport> {
    let event = serde_json::from_str::<Value>(line).ok()?;
    let limits = event["payload"]
        .get("rate_limits")
        .filter(|limits| limits.is_object())?;
    if limits["limit_id"].as_str().is_some_and(|id| id != "codex") {
        return None;
    }
    let windows = ["primary", "secondary"].iter().filter_map(|key| {
        let window = &limits[key];
        let seconds = window["window_minutes"].as_i64()? * 60;
        codex_window(
            window["used_percent"].as_f64(),
            seconds,
            window["resets_at"].as_i64(),
            now_ms,
        )
    });
    Some(UsageReport {
        plan: limits["plan_type"].as_str().map(str::to_string),
        windows: windows.collect(),
        error: None,
    })
}

/// What Codex wrote down the last time it was used on this computer.
fn codex_last_known() -> Option<UsageReport> {
    let mut logs = crate::ai_sessions::codex_logs(&crate::ai_sessions::codex_home()?);
    logs.sort_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|data| data.modified())
            .ok()
    });
    let mut file = std::fs::File::open(logs.last()?).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(1024 * 1024);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut end = Vec::new();
    file.read_to_end(&mut end).ok()?;
    let end = String::from_utf8_lossy(&end);
    end.lines()
        .rev()
        .filter(|line| line.contains("\"rate_limits\":{"))
        .find_map(|line| codex_logged(line, now_ms()))
}

fn fetch_codex_usage() -> UsageReport {
    let raw = crate::ai_sessions::codex_home()
        .and_then(|home| std::fs::read_to_string(home.join("auth.json")).ok());
    let Some(raw) = raw else {
        return failed("Codex is not signed in on this computer");
    };
    let Ok(login) = serde_json::from_str::<Value>(&raw) else {
        return failed("The Codex login could not be read");
    };
    let tokens = &login["tokens"];
    let Some(token) = tokens["access_token"].as_str() else {
        return failed("Codex is not signed in with a ChatGPT account");
    };
    let request = http().map(|client| {
        let request = client
            .get("https://chatgpt.com/backend-api/wham/usage")
            .bearer_auth(token);
        match tokens["account_id"].as_str() {
            Some(account) => request.header("ChatGPT-Account-Id", account),
            None => request,
        }
    });
    let error = match request.map(|request| request.send()) {
        Ok(Ok(response)) if response.status().is_success() => match response.json::<Value>() {
            Ok(body) => return codex_online(&body, now_ms()),
            Err(_) => "Unexpected usage response".into(),
        },
        Ok(Ok(response)) if response.status().as_u16() == 401 => {
            "Codex login expired. Open Codex once to refresh it".into()
        }
        Ok(Ok(response)) => format!("Usage request failed ({})", response.status()),
        Ok(Err(_)) => "Could not reach OpenAI".into(),
        Err(error) => error,
    };
    codex_last_known().unwrap_or_else(|| failed(error))
}

fn fetch(provider: &str, copilot_token: &str) -> UsageReport {
    match provider {
        "claude" => fetch_claude_usage(),
        "codex" => fetch_codex_usage(),
        "copilot" => fetch_copilot_usage(copilot_token),
        // OpenCode works with any provider, so it has no plan of its own.
        _ => UsageReport {
            plan: None,
            windows: Vec::new(),
            error: None,
        },
    }
}

/// When a request fails, the numbers from before are still the best guess.
fn keep_known(new: &mut UsageReport, old: Option<&UsageReport>) {
    if let (Some(_), true, Some(old)) = (&new.error, new.windows.is_empty(), old) {
        new.windows.clone_from(&old.windows);
        new.plan = new.plan.take().or_else(|| old.plan.clone());
    }
}

/// Fetches fresh numbers at most once a minute; callers in between get the previous result.
pub fn get_ai_usage(
    providers: &[String],
    saved_token: &str,
    force: bool,
) -> Result<AiUsage, String> {
    let known = cache().lock().map_err(|error| error.to_string())?;
    let before = known
        .as_ref()
        .map(|cached| cached.usage.reports.clone())
        .unwrap_or_default();
    if let Some(cached) = known.as_ref().filter(|_| !force) {
        let complete = providers
            .iter()
            .all(|provider| before.contains_key(provider));
        if complete && cached.at.elapsed() < USAGE_TTL {
            return Ok(cached.usage.clone());
        }
    }
    drop(known);

    let mut reports: BTreeMap<String, UsageReport> = std::thread::scope(|scope| {
        let asked: Vec<_> = providers
            .iter()
            .map(|provider| (provider, scope.spawn(|| fetch(provider, saved_token))))
            .collect();
        let answers = asked.into_iter().map(|(provider, answer)| {
            (
                provider.clone(),
                answer
                    .join()
                    .unwrap_or_else(|_| failed("Usage could not be read")),
            )
        });
        answers.collect()
    });
    for (provider, report) in &mut reports {
        keep_known(report, before.get(provider));
    }
    let usage = AiUsage {
        reports,
        copilot_token_saved: !saved_token.is_empty(),
    };

    *cache().lock().map_err(|error| error.to_string())? = Some(Cached {
        at: Instant::now(),
        usage: usage.clone(),
    });
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_limits_read_the_same_online_and_from_its_log() {
        let now = 1_795_817_000_000;
        let online = serde_json::json!({ "plan_type": "plus", "rate_limit": {
            "primary_window": { "used_percent": 16, "limit_window_seconds": 18000, "reset_at": 1795828616 },
            "secondary_window": { "used_percent": 29, "limit_window_seconds": 604800, "reset_at": 1796151614 } } });
        let line = r#"{"payload":{"type":"token_count","rate_limits":{"limit_id":"codex","plan_type":"plus",
            "primary":{"used_percent":16.0,"window_minutes":300,"resets_at":1795828616},
            "secondary":{"used_percent":29.0,"window_minutes":10080,"resets_at":1796151614}}}}"#;
        let shown = |report: UsageReport| -> Vec<_> {
            report
                .windows
                .into_iter()
                .map(|window| (window.label, window.percent_used, window.resets_at))
                .collect()
        };
        let read = shown(codex_online(&online, now));
        assert_eq!(read, shown(codex_logged(line, now).unwrap()));
        assert_eq!((read[0].0.as_str(), read[0].1), ("5-hour session", 16.0));
        assert_eq!((read[1].0.as_str(), read[1].1), ("Weekly", 29.0));
        // The session limit started over, the weekly one did not.
        let later = shown(codex_logged(line, 1_795_828_617_000).unwrap());
        assert_eq!(
            (later[0].1, later[0].2.as_ref(), later[1].1),
            (0.0, None, 29.0)
        );
        assert!(codex_logged(&line.replace("\"codex\"", "\"other\""), now).is_none());
        assert_eq!(
            [codex_window_label(86_400), codex_window_label(7_200)],
            ["1-day limit", "2-hour limit"]
        );
    }

    #[test]
    fn a_failed_request_keeps_the_numbers_from_before() {
        let window = UsageWindow {
            label: "Weekly".into(),
            percent_used: 40.0,
            detail: None,
            resets_at: None,
        };
        let old = UsageReport {
            plan: Some("max".into()),
            windows: vec![window],
            error: None,
        };
        let mut new = failed("Could not reach Anthropic");
        keep_known(&mut new, Some(&old));
        assert_eq!(
            (new.windows.len(), new.plan.as_deref(), new.error.is_some()),
            (1, Some("max"), true)
        );
        let mut empty = UsageReport {
            plan: None,
            windows: Vec::new(),
            error: None,
        };
        keep_known(&mut empty, Some(&old));
        assert!(empty.windows.is_empty());
    }

    /// Asks the real services with the logins on this computer:
    /// `cargo test real_usage -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_usage() {
        let show = |name: &str, report: Option<UsageReport>| {
            let Some(report) = report else {
                return println!("{name}: nothing");
            };
            println!("{name}: {:?} {:?}", report.plan, report.error);
            for window in report.windows {
                println!(
                    "  {} {}% {:?}",
                    window.label, window.percent_used, window.resets_at
                );
            }
        };
        show("claude", Some(fetch_claude_usage()));
        show("codex", Some(fetch_codex_usage()));
        show("codex, last known", codex_last_known());
    }
}
