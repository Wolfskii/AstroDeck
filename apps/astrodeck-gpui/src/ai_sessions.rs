//! Tasks of AI coding assistants on this computer.
//!
//! Every assistant keeps its own files, and those are only read: Claude Code a small file per
//! session, Codex and Copilot a log per session, OpenCode a database.
use crate::ai_status::{home_dir, now_ms, AiSession, AiSessions};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant, UNIX_EPOCH},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Assistants that do not say which sessions are open show those of the last day.
const RECENT_MS: u64 = 24 * 60 * 60 * 1000;
/// A task that has not written anything for this long was cut off.
const SILENT_MS: u64 = 60 * 60 * 1000;
/// Logs grow to 100 MB; what happens now is at the end.
const TAIL: u64 = 1024 * 1024;
/// Most permissions are granted by a rule right away. Only slower ones wait for the user.
const ANSWER_MS: u64 = 5_000;

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

fn number(value: &Value, key: &str) -> u64 {
    value[key].as_u64().unwrap_or(0)
}

fn folder_name(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .find(|part| !part.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn modified_ms(path: &Path) -> u64 {
    let modified = std::fs::metadata(path)
        .and_then(|data| data.modified())
        .unwrap_or(UNIX_EPOCH);
    modified
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

fn event_ms(event: &Value) -> u64 {
    let at = event["timestamp"]
        .as_str()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok());
    at.map_or(0, |at| at.timestamp_millis().max(0) as u64)
}

/// What a log said so far.
#[derive(Default)]
struct Log {
    read: u64,
    status: &'static str,
    /// Questions about permissions, and when they were asked.
    asked: HashMap<String, u64>,
    cwd: String,
    entrypoint: String,
    /// Started by another task, not by the user.
    helper: bool,
}

impl Log {
    /// Reads what was added since the last time.
    fn follow(&mut self, path: &Path, take: fn(&mut Log, &str)) -> std::io::Result<()> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        if size < self.read {
            *self = Log::default();
        }
        if size == self.read {
            return Ok(());
        }
        let mut skip_part = false;
        if self.read == 0 {
            let mut first = String::new();
            BufReader::new(&mut file).take(TAIL).read_line(&mut first)?;
            take(self, &first);
            if size > TAIL {
                self.read = size - TAIL;
                skip_part = true;
            }
        }
        file.seek(SeekFrom::Start(self.read))?;
        let mut added = Vec::new();
        file.take(size - self.read).read_to_end(&mut added)?;
        // The last line may still be being written.
        let Some(end) = added.iter().rposition(|&byte| byte == b'\n') else {
            return Ok(());
        };
        for (index, line) in added[..end].split(|&byte| byte == b'\n').enumerate() {
            if index > 0 || !skip_part {
                take(self, &String::from_utf8_lossy(line));
            }
        }
        self.read += end as u64 + 1;
        Ok(())
    }

    /// The last thing in the log, or `busy` when a long task began before the part that was read.
    fn status(&self, now: u64) -> &'static str {
        match self.status {
            "busy" | ""
                if self
                    .asked
                    .values()
                    .any(|asked| now.saturating_sub(*asked) > ANSWER_MS) =>
            {
                "waiting"
            }
            "" => "busy",
            status => status,
        }
    }
}

/// Text inside strings has its quotes escaped, so this only finds real event names.
fn is_event(line: &str, names: &[&str]) -> bool {
    names
        .iter()
        .any(|name| line.contains(&format!("\"type\":\"{name}\"")))
}

fn codex_line(log: &mut Log, line: &str) {
    if !is_event(
        line,
        &[
            "session_meta",
            "task_started",
            "task_complete",
            "turn_aborted",
        ],
    ) {
        return;
    }
    let Ok(event) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let payload = &event["payload"];
    if event["type"] == "session_meta" {
        log.cwd = text(payload, "cwd");
        log.entrypoint = text(payload, "source");
        log.helper = payload["source"].is_object() || payload["thread_source"] == "subagent";
        return;
    }
    match payload["type"].as_str() {
        Some("task_started") => log.status = "busy",
        Some("task_complete") => log.status = "idle",
        Some("turn_aborted") => log.status = "stopped",
        _ => {}
    }
}

fn copilot_line(log: &mut Log, line: &str) {
    const NAMES: [&str; 9] = [
        "user.message",
        "assistant.turn_start",
        "permission.requested",
        "permission.completed",
        "session.usage_checkpoint",
        "session.error",
        "session.resume",
        "session.shutdown",
        "abort",
    ];
    if !is_event(line, &NAMES) {
        return;
    }
    let Ok(event) = serde_json::from_str::<Value>(line) else {
        return;
    };
    if event["agentId"].is_string() {
        return;
    }
    let request = text(&event["data"], "requestId");
    let status = match event["type"].as_str() {
        Some("user.message" | "assistant.turn_start") => "busy",
        Some("permission.requested") => {
            log.asked.insert(request, event_ms(&event));
            return;
        }
        Some("permission.completed") => {
            log.asked.remove(&request);
            return;
        }
        Some("session.usage_checkpoint" | "session.resume") => "idle",
        Some("session.error") => "failed",
        Some("abort") => "stopped",
        // What came before the end stays true.
        Some("session.shutdown") => {
            if log.status == "busy" {
                "stopped"
            } else {
                log.status
            }
        }
        _ => return,
    };
    log.status = status;
    log.asked.clear();
}

/// The top-level `key: value` lines of a simple YAML file.
fn yaml_value(yaml: &str, key: &str) -> String {
    let line = yaml
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'));
    let value = line.unwrap_or_default().trim();
    if value.starts_with('"') {
        return serde_json::from_str(value).unwrap_or_default();
    }
    match value
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        Some(quoted) => quoted.replace("''", "'"),
        None => value.to_string(),
    }
}

pub fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(home_dir()?.join(".codex")))
}

/// The logs of Codex, `sessions/<year>/<month>/<day>/rollout-*.jsonl`.
pub fn codex_logs(home: &Path) -> Vec<PathBuf> {
    fn collect(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if depth > 0 {
                collect(&path, depth - 1, found);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "jsonl")
            {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    collect(&home.join("sessions"), 3, &mut found);
    found
}

/// The name Codex gave every session; later lines replace earlier ones.
fn codex_names(home: &Path) -> HashMap<String, String> {
    let index = std::fs::read_to_string(home.join("session_index.jsonl")).unwrap_or_default();
    index
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|entry| (text(&entry, "id"), text(&entry, "thread_name")))
        .collect()
}

/// Reads the sessions again and again, and keeps what does not have to be read twice.
#[derive(Default)]
pub struct Reader {
    system: System,
    /// When all programs were looked at last, which takes much longer than reading the files.
    scanned: Option<Instant>,
    /// Programs that files still mention, but that were not there at the last look.
    gone: HashSet<u32>,
    logs: HashMap<PathBuf, Log>,
    codex_logs: Option<(Instant, Vec<PathBuf>)>,
    copilot: Option<(Instant, bool)>,
}

impl Reader {
    fn scan(&mut self) {
        self.scanned = Some(Instant::now());
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        // Asking every process for its path would take long too.
        let claude: Vec<_> = self
            .system
            .processes()
            .values()
            .filter(|process| process.exe().is_none() && named(process, &["claude"]))
            .map(|process| process.pid())
            .collect();
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&claude),
            false,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
    }

    /// The program with this number, if it still runs.
    fn program(&mut self, pid: u32) -> Option<&sysinfo::Process> {
        let id = sysinfo::Pid::from_u32(pid);
        if self.system.process(id).is_none() && !self.gone.contains(&pid) {
            // It may have started since the last look.
            if !self
                .scanned
                .is_some_and(|at| at.elapsed() < Duration::from_secs(1))
            {
                self.scan();
            }
            if self.system.process(id).is_none() {
                self.gone.insert(pid);
            }
        }
        self.system.process(id).filter(|_| pid != 0)
    }

    pub fn read(&mut self, providers: &[String]) -> AiSessions {
        if !self
            .scanned
            .is_some_and(|at| at.elapsed() < Duration::from_secs(10))
        {
            self.scan();
        }
        let home = home_dir().unwrap_or_default();
        let wanted = |id: &str| providers.iter().any(|provider| provider == id);
        let now = now_ms();
        let mut sessions = Vec::new();
        let mut used = HashSet::new();
        if wanted("claude") {
            sessions.extend(self.claude(&home.join(".claude").join("sessions")));
        }
        if let Some(home) = codex_home().filter(|_| wanted("codex")) {
            sessions.extend(self.codex(&home, now, &mut used));
        }
        if wanted("copilot") {
            sessions.extend(self.copilot(
                &home.join(".copilot").join("session-state"),
                now,
                &mut used,
            ));
        }
        if wanted("opencode") && self.runs(&["opencode"]) {
            let data = std::env::var_os("XDG_DATA_HOME")
                .map_or(home.join(".local").join("share"), PathBuf::from);
            sessions.extend(
                opencode(&data.join("opencode").join("opencode.db"), now).unwrap_or_default(),
            );
        }
        self.logs.retain(|path, _| used.contains(path));
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
        if !self
            .copilot
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(60))
        {
            self.copilot = Some((
                Instant::now(),
                crate::ai_status::copilot_extension_installed(),
            ));
        }
        AiSessions {
            sessions,
            claude_desktop_running: self.claude_desktop_runs(),
            vscode_running: self.runs(&["code", "code - insiders"]),
            copilot_installed: self.copilot.is_some_and(|(_, installed)| installed),
        }
    }

    fn runs(&self, names: &[&str]) -> bool {
        self.system
            .processes()
            .values()
            .any(|process| named(process, names))
    }

    /// The Claude Code CLI is also called claude.exe, so tell them apart by install path.
    fn claude_desktop_runs(&self) -> bool {
        self.system
            .processes()
            .values()
            .filter(|process| named(process, &["claude"]))
            .any(|process| {
                process.exe().is_some_and(|path| {
                    let path = path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .replace('/', "\\");
                    [
                        "\\windowsapps\\claude_",
                        "\\anthropicclaude\\",
                        "\\applications\\claude.app\\",
                    ]
                    .iter()
                    .any(|part| path.contains(part))
                })
            })
    }

    fn claude(&mut self, folder: &Path) -> Vec<AiSession> {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        files
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .filter_map(|raw| serde_json::from_str::<Value>(&raw).ok())
            .filter_map(|value| {
                let pid = number(&value, "pid") as u32;
                // The files outlive crashed sessions, so only list ones that are still running.
                self.program(pid)?;
                let cwd = text(&value, "cwd");
                let name = Some(text(&value, "name")).filter(|name| !name.is_empty());
                Some(AiSession {
                    provider: "claude".into(),
                    session_id: text(&value, "sessionId"),
                    name: name.unwrap_or_else(|| folder_name(&cwd)),
                    cwd,
                    entrypoint: text(&value, "entrypoint"),
                    status: text(&value, "status"),
                    updated_at: number(&value, "updatedAt"),
                })
            })
            .collect()
    }

    fn codex(&mut self, home: &Path, now: u64, used: &mut HashSet<PathBuf>) -> Vec<AiSession> {
        if !self
            .codex_logs
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(6))
        {
            self.codex_logs = Some((Instant::now(), codex_logs(home)));
        }
        let running = self.runs(&["codex"]);
        let logs = self.codex_logs.iter().flat_map(|(_, logs)| logs);
        let recent: Vec<_> = logs
            .map(|path| (path.clone(), modified_ms(path)))
            .filter(|(_, at)| now.saturating_sub(*at) < RECENT_MS)
            .collect();
        if recent.is_empty() {
            return Vec::new();
        }
        let names = codex_names(home);
        let mut sessions = Vec::new();
        for (path, updated_at) in recent {
            let log = self.logs.entry(path.clone()).or_default();
            let read = log.follow(&path, codex_line);
            used.insert(path.clone());
            if read.is_err() || log.helper {
                continue;
            }
            // rollout-2026-11-27T23-01-18-<id>
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let id = stem
                .get(stem.len().saturating_sub(36)..)
                .unwrap_or_default()
                .to_string();
            let cut_off = !running || now.saturating_sub(updated_at) > SILENT_MS;
            let status = match log.status(now) {
                "busy" if cut_off => "stopped",
                status => status,
            };
            sessions.push(AiSession {
                provider: "codex".into(),
                name: names
                    .get(&id)
                    .filter(|name| !name.is_empty())
                    .cloned()
                    .unwrap_or_else(|| folder_name(&log.cwd)),
                session_id: id,
                cwd: log.cwd.clone(),
                entrypoint: log.entrypoint.clone(),
                status: status.into(),
                updated_at,
            });
        }
        sessions
    }

    /// Copilot marks a session that is open with a file named after the process that has it.
    fn copilot(&mut self, folder: &Path, now: u64, used: &mut HashSet<PathBuf>) -> Vec<AiSession> {
        let mut sessions = Vec::new();
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let folder = entry.path();
            let open = std::fs::read_dir(&folder)
                .into_iter()
                .flatten()
                .flatten()
                .any(|file| {
                    let name = file.file_name().to_string_lossy().into_owned();
                    let pid = name
                        .strip_prefix("inuse.")
                        .and_then(|name| name.strip_suffix(".lock"));
                    let pid = pid.and_then(|pid| pid.parse().ok());
                    pid.and_then(|pid| self.program(pid))
                        .is_some_and(|process| {
                            let name = process.name().to_string_lossy().to_ascii_lowercase();
                            ["copilot", "node", "code"]
                                .iter()
                                .any(|start| name.starts_with(start))
                        })
                });
            let events = folder.join("events.jsonl");
            if !open || !events.is_file() {
                continue;
            }
            let log = self.logs.entry(events.clone()).or_default();
            let read = log.follow(&events, copilot_line);
            used.insert(events.clone());
            if read.is_err() {
                continue;
            }
            let about = std::fs::read_to_string(folder.join("workspace.yaml")).unwrap_or_default();
            let cwd = yaml_value(&about, "cwd");
            let name = Some(yaml_value(&about, "name")).filter(|name| !name.is_empty());
            sessions.push(AiSession {
                provider: "copilot".into(),
                session_id: entry.file_name().to_string_lossy().into_owned(),
                name: name.unwrap_or_else(|| folder_name(&cwd)),
                cwd,
                entrypoint: if yaml_value(&about, "client_name").contains("vscode") {
                    "vscode"
                } else {
                    "cli"
                }
                .into(),
                status: log.status(now).into(),
                updated_at: modified_ms(&events),
            });
        }
        sessions
    }
}

fn named(process: &sysinfo::Process, names: &[&str]) -> bool {
    let name = process.name().to_string_lossy().to_ascii_lowercase();
    names.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

fn opencode(path: &Path, now: u64) -> rusqlite::Result<Vec<AiSession>> {
    use rusqlite::{Connection, OpenFlags};
    let database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    database.busy_timeout(Duration::from_millis(200))?;
    // Every answer ends with a message of the type `idle`.
    let mut query = database.prepare(
        "SELECT id, coalesce(title, ''), directory, time_updated,
            (SELECT type FROM session_message WHERE session_id = session_v2.id
                AND type IN ('user', 'assistant', 'idle') ORDER BY seq DESC LIMIT 1),
            (SELECT data FROM session_message WHERE session_id = session_v2.id
                AND type = 'idle' ORDER BY seq DESC LIMIT 1)
        FROM session_v2
        WHERE parent_id IS NULL AND time_archived IS NULL AND time_updated > ?1
        ORDER BY time_updated DESC LIMIT 20",
    )?;
    let sessions = query.query_map([now.saturating_sub(RECENT_MS) as i64], |row| {
        let (title, cwd): (String, String) = (row.get(1)?, row.get(2)?);
        let updated_at = row.get::<_, i64>(3)?.max(0) as u64;
        let last: Option<String> = row.get(4)?;
        let end: Option<String> = row.get(5)?;
        let outcome = end
            .and_then(|end| serde_json::from_str::<Value>(&end).ok())
            .map(|end| text(&end, "outcome"));
        let status = match (last.as_deref(), outcome.as_deref()) {
            (Some("user" | "assistant"), _) if now.saturating_sub(updated_at) < SILENT_MS => "busy",
            (Some("idle"), Some("succeeded")) | (None, _) => "idle",
            (Some("idle"), Some("failed" | "error")) => "failed",
            _ => "stopped",
        };
        Ok(AiSession {
            provider: "opencode".into(),
            session_id: row.get(0)?,
            name: if title.is_empty() {
                folder_name(&cwd)
            } else {
                title
            },
            cwd,
            entrypoint: "cli".into(),
            status: status.into(),
            updated_at,
        })
    })?;
    sessions.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn logs_are_followed_as_they_grow() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_path_buf();
        let mut log = Log::default();
        let mut add = |log: &mut Log, text: &str| {
            file.write_all(text.as_bytes()).unwrap();
            log.follow(&path, codex_line).unwrap();
            log.status(0)
        };
        add(&mut log, "{\"type\":\"session_meta\",\"payload\":{\"cwd\":\"C:\\\\Work\",\"source\":\"vscode\"}}\n");
        assert_eq!(
            (log.cwd.as_str(), log.entrypoint.as_str(), log.helper),
            ("C:\\Work", "vscode", false)
        );
        let event = |name: &str| {
            format!("{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"{name}\"}}}}\n")
        };
        assert_eq!(add(&mut log, &event("task_started")), "busy");
        // Half a line counts once it is complete.
        let done = event("task_complete");
        assert_eq!(add(&mut log, &done[..30]), "busy");
        assert_eq!(add(&mut log, &done[30..]), "idle");
        assert_eq!(add(&mut log, &event("turn_aborted")), "stopped");
        let quoted =
            serde_json::json!({ "type": "item", "text": event("task_started") }).to_string() + "\n";
        assert_eq!(add(&mut log, &quoted), "stopped");
    }

    #[test]
    fn only_the_end_of_a_long_log_is_read() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, r#"{{"type":"session_meta","payload":{{"cwd":"/work","source":{{"subagent":"review"}}}}}}"#).unwrap();
        writeln!(
            file,
            r#"{{"type":"event_msg","payload":{{"type":"task_complete"}}}}"#
        )
        .unwrap();
        let filler = format!("{{\"type\":\"item\",\"text\":\"{}\"}}\n", "x".repeat(1000));
        file.write_all(filler.repeat(1200).as_bytes()).unwrap();
        let mut log = Log::default();
        log.follow(file.path(), codex_line).unwrap();
        assert!(log.helper);
        assert_eq!(log.cwd, "/work");
        assert_eq!(
            log.status(0),
            "busy",
            "it began before the part that was read"
        );
        assert_eq!(log.read, file.as_file().metadata().unwrap().len());
    }

    #[test]
    fn copilot_waits_for_answers_and_ends_with_a_checkpoint() {
        let mut log = Log::default();
        let line = |name: &str| {
            format!(
                r#"{{"type":"{name}","timestamp":"2026-12-01T22:00:00Z","data":{{"requestId":"r"}}}}"#
            )
        };
        let asked = event_ms(&serde_json::from_str(&line("abort")).unwrap());
        copilot_line(&mut log, &line("user.message"));
        copilot_line(&mut log, &line("permission.requested"));
        assert_eq!(
            [log.status(asked + 1000), log.status(asked + 6000)],
            ["busy", "waiting"]
        );
        copilot_line(&mut log, &line("permission.completed"));
        assert_eq!(log.status(asked + 6000), "busy");
        copilot_line(&mut log, &line("assistant.turn_end"));
        assert_eq!(log.status(asked), "busy", "one answer has many turns");
        copilot_line(&mut log, &line("session.usage_checkpoint"));
        copilot_line(&mut log, &line("session.shutdown"));
        assert_eq!(log.status(asked), "idle");
        copilot_line(&mut log, &line("user.message"));
        copilot_line(&mut log, &line("session.error"));
        assert_eq!(log.status(asked), "failed");
    }

    #[test]
    fn yaml_names_may_be_quoted() {
        let yaml = "id: 1\ncwd: c:\\Work\nuser_named: false\nname: \"Fix: the \\\"login\\\"\"\nother: 'it''s'\n";
        assert_eq!(yaml_value(yaml, "name"), "Fix: the \"login\"");
        assert_eq!(
            [
                yaml_value(yaml, "cwd"),
                yaml_value(yaml, "other"),
                yaml_value(yaml, "x")
            ],
            ["c:\\Work", "it's", ""]
        );
    }

    #[test]
    fn opencode_sessions_come_from_its_database() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("opencode.db");
        let database = rusqlite::Connection::open(&path).unwrap();
        let now = 10 * RECENT_MS;
        database
            .execute_batch(&format!(
                "CREATE TABLE session_v2 (id, title, directory, time_updated, time_archived, parent_id);
                CREATE TABLE session_message (session_id, type, seq, data);
                INSERT INTO session_v2 VALUES ('a', 'Busy', '/work/a', {now}, NULL, NULL), ('b', '', '/work/b', {now} - 1, NULL, NULL),
                    ('c', 'Cut short', '/work/c', {now} - 2, NULL, NULL), ('d', 'Helper', '/', {now}, NULL, 'a'), ('e', 'Old', '/', 5, NULL, NULL);
                INSERT INTO session_message VALUES ('a', 'idle', 1, '{{\"outcome\":\"succeeded\"}}'), ('a', 'user', 2, '{{}}'),
                    ('b', 'user', 1, '{{}}'), ('b', 'idle', 2, '{{\"outcome\":\"succeeded\"}}'), ('c', 'idle', 1, '{{\"outcome\":\"interrupted\"}}');"
            ))
            .unwrap();
        let found = opencode(&path, now).unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|one| (one.name.as_str(), one.status.as_str()))
            .collect();
        assert_eq!(
            found,
            [("Busy", "busy"), ("b", "idle"), ("Cut short", "stopped")]
        );
    }

    /// Run by hand on a computer with assistants: `cargo test real_sessions -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_sessions() {
        let all = ["claude", "codex", "copilot", "opencode"].map(String::from);
        let mut reader = Reader::default();
        for _ in 0..3 {
            let from = Instant::now();
            let found = reader.read(&all);
            println!("{:?}, {} sessions", from.elapsed(), found.sessions.len());
        }
        for session in reader.read(&all).sessions {
            println!(
                "{} {} {} {}",
                session.provider, session.status, session.entrypoint, session.name
            );
        }
        let now = now_ms();
        let home = codex_home().unwrap();
        for path in codex_logs(&home) {
            let mut log = Log::default();
            log.follow(&path, codex_line).unwrap();
            println!(
                "codex log: {} {} helper {}",
                log.status(now),
                log.entrypoint,
                log.helper
            );
        }
        let folder = home_dir().unwrap().join(".copilot/session-state");
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let (mut log, path) = (Log::default(), entry.path().join("events.jsonl"));
            if log.follow(&path, copilot_line).is_ok() {
                println!("copilot log: {}", log.status(now));
            }
        }
        let database = home_dir()
            .unwrap()
            .join(".local/share/opencode/opencode.db");
        println!(
            "opencode: {:?}",
            opencode(&database, RECENT_MS).map(|found| found.len())
        );
    }
}
