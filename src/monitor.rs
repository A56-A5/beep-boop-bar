use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::fd::RawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use regex::Regex;
use rusqlite::Connection;
use serde_json::Value;

use crate::config::{home_dir, ServerConfig};
use crate::state::{hidden, IndicatorState, StateManager};

const IN_CLOSE_WRITE: u32 = 0x0000_0008;
const IN_CREATE: u32 = 0x0000_0100;
const IN_DELETE: u32 = 0x0000_0200;
const IN_MOVED_TO: u32 = 0x0000_0080;
const IN_ATTRIB: u32 = 0x0000_0004;
const IN_MODIFY: u32 = 0x0000_0002;
const DB_EVENTS: u32 =
    IN_CLOSE_WRITE | IN_CREATE | IN_DELETE | IN_MOVED_TO | IN_ATTRIB | IN_MODIFY;

const PROCESS_DISCOVERY_INTERVAL: f64 = 2.0;
const REFRESH_MIN_INTERVAL: f64 = 1.0;
const QUESTION_CACHE_TTL: f64 = 3.0;
/// Only `part` rows updated inside this window get their (large) `data`
/// column read for question detection; older pending questions are re-checked
/// per-session instead (cheap: session_id filters before any JSON parsing).
const QUESTION_WINDOW_MS: i64 = 120_000;
/// Full-table question scan cadence — catches questions older than the window
/// that were never observed (monitor restart, suspend).
const QUESTION_FULL_SCAN_INTERVAL: f64 = 600.0;
const DONE_WINDOW_MS: i64 = 5 * 60 * 1000;
const SESSION_FRESH_WINDOW_MS: i64 = 15 * 60 * 1000;
const LOG_TAIL_BYTES: u64 = 1_048_576;

fn tool_activity(tool: &str) -> &'static str {
    match tool {
        "read" | "glob" | "grep" | "websearch" => "reading",
        "webfetch" => "walking",
        "edit" | "write" | "apply_patch" | "patch" => "writing",
        "bash" => "running-commands",
        "task" | "skill" | "todowrite" => "using-tool",
        _ => "using-tool",
    }
}

fn test_command_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(pytest|unittest|npm (run )?test|bun test|cargo test|go test|make test|vitest|jest|rspec|bats|ctest)\b",
        )
        .unwrap()
    })
}

fn deploy_command_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(git push|deploy|publish|release)\b").unwrap())
}

fn buffering_command_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(curl|wget|pip install|npm install|pnpm install|bun install|yay -S|paru -S|pacman -S|apt install|docker pull|git fetch)\b",
        )
        .unwrap()
    })
}

fn walking_command_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(git clone|rsync|scp)\b").unwrap())
}

fn run_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\brun=([0-9A-Za-z]+)").unwrap())
}

fn session_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(?:session\.id|id)=(ses_[0-9A-Za-z]+)").unwrap())
}

fn permission_ask_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"message=asking id=(per_[0-9A-Za-z]+) permission=\S+ patterns=(.*)$").unwrap()
    })
}

fn permission_replied_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"message=replied requestID=(per_[0-9A-Za-z]+)").unwrap())
}

fn evaluated_pattern_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"pattern="([^"]*)"|pattern=(\S+)"#).unwrap())
}

const IGNORED_SUBCOMMANDS: [&str; 19] = [
    "attach",
    "completion",
    "db",
    "debug",
    "export",
    "github",
    "import",
    "mcp",
    "models",
    "plugin",
    "pr",
    "providers",
    "run",
    "serve",
    "session",
    "stats",
    "uninstall",
    "upgrade",
    "web",
];

pub struct InotifyWatcher {
    fd: RawFd,
}

impl InotifyWatcher {
    pub fn new(directory: &Path) -> std::io::Result<Self> {
        unsafe {
            let fd = libc::inotify_init1(libc::O_NONBLOCK | libc::O_CLOEXEC);
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let watch = libc::inotify_add_watch(
                fd,
                std::ffi::CString::new(directory.to_string_lossy().as_bytes())
                    .unwrap()
                    .as_ptr(),
                DB_EVENTS,
            );
            if watch < 0 {
                let err = std::io::Error::last_os_error();
                libc::close(fd);
                return Err(err);
            }
            Ok(Self { fd })
        }
    }

    pub fn fd(&self) -> RawFd {
        self.fd
    }

    /// Drain queued events; true when an opencode.db entry changed.
    pub fn drain(&self) -> bool {
        let mut changed = false;
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            let payload = &buf[..n as usize];
            let mut offset = 0usize;
            while offset + 16 <= payload.len() {
                let name_len = u32::from_ne_bytes(payload[offset + 12..offset + 16].try_into().unwrap()) as usize;
                let name_start = offset + 16;
                let name_end = (name_start + name_len).min(payload.len());
                let raw_name = &payload[name_start..name_end];
                let name = raw_name.split(|&b| b == 0).next().unwrap_or(b"");
                if name.starts_with(b"opencode.db") {
                    changed = true;
                }
                offset = name_end;
            }
        }
        changed
    }
}

impl Drop for InotifyWatcher {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

const PERMISSION_ASKED_EVENTS: [&str; 3] =
    ["permission.asked", "permission.updated", "permission.v2.asked"];
const PERMISSION_REPLIED_EVENTS: [&str; 2] = ["permission.replied", "permission.v2.replied"];

/// Shared keep-alive agent for the short JSON polls (connection pooling).
fn http_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(1))
                .timeout_read(Duration::from_secs(1))
                .build()
        })
        .clone()
}

pub struct ApiEventWatcher {
    pub config: ServerConfig,
    wake_fd: RawFd,
    stop_event: AtomicBool,
    pub available: AtomicBool,
    lock: Mutex<HashMap<String, HashSet<String>>>,
}

impl ApiEventWatcher {
    pub fn new(config: ServerConfig, wake_fd: RawFd) -> Self {
        Self {
            config,
            wake_fd,
            stop_event: AtomicBool::new(false),
            available: AtomicBool::new(false),
            lock: Mutex::new(HashMap::new()),
        }
    }

    pub fn stop(&self) {
        self.stop_event.store(true, Ordering::SeqCst);
    }

    fn poke(&self) {
        if self.wake_fd < 0 {
            return;
        }
        let byte = [1u8];
        unsafe {
            libc::write(self.wake_fd, byte.as_ptr().cast(), 1);
        }
    }

    pub fn pending_sessions(&self) -> HashSet<String> {
        let guard = self.lock.lock().unwrap();
        guard
            .iter()
            .filter(|(_, ids)| !ids.is_empty())
            .map(|(session, _)| session.clone())
            .collect()
    }

    pub fn clear_pending(&self) {
        self.lock.lock().unwrap().clear();
    }

    pub fn track(&self, line: &str) {
        let payload_value: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => return,
        };
        let payload = match payload_value.get("payload") {
            Some(p) => p,
            None => return,
        };
        let kind = match payload.get("type").and_then(|v| v.as_str()) {
            Some(k) => k.to_string(),
            None => return,
        };
        let properties = match payload.get("properties") {
            Some(p) if p.is_object() => p,
            _ => return,
        };
        let session_id = match properties.get("sessionID").and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => return,
        };
        let request_id = properties
            .get("requestID")
            .or_else(|| properties.get("permissionID"))
            .or_else(|| properties.get("id"))
            .map(|v| v.to_string())
            .unwrap_or_else(|| session_id.clone());

        let mut guard = self.lock.lock().unwrap();
        if PERMISSION_ASKED_EVENTS.contains(&kind.as_str()) {
            guard
                .entry(session_id)
                .or_default()
                .insert(request_id);
        } else if PERMISSION_REPLIED_EVENTS.contains(&kind.as_str()) {
            if let Some(entries) = guard.get_mut(&session_id) {
                entries.remove(&request_id);
                if entries.is_empty() {
                    guard.remove(&session_id);
                }
            }
        }
    }

    fn http_agent() -> ureq::Agent {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(3))
            .build()
    }

    pub fn run(&self) {
        let url = format!("{}/global/event", self.config.base_url());
        while !self.stop_event.load(Ordering::SeqCst) {
            let result = Self::http_agent()
                .get(&url)
                .set("Accept", "text/event-stream")
                .call();
            let mut read_failed = false;
            match result {
                Ok(response) => {
                    self.available.store(true, Ordering::SeqCst);
                    self.poke();
                    let mut reader = BufReader::new(response.into_reader());
                    loop {
                        if self.stop_event.load(Ordering::SeqCst) {
                            return;
                        }
                        let mut line = String::new();
                        match reader.read_line(&mut line) {
                            // Clean EOF: reconnect immediately (Python behavior).
                            Ok(0) => break,
                            Ok(_) => {
                                if let Some(rest) = line.strip_prefix("data:") {
                                    self.track(rest);
                                    self.poke();
                                }
                            }
                            Err(_) => {
                                read_failed = true;
                                break;
                            }
                        }
                    }
                }
                Err(_) => read_failed = true,
            }
            if read_failed {
                if self.available.swap(false, Ordering::SeqCst) {
                    self.poke();
                }
                self.clear_pending();
                let mut waited = 0.0f64;
                while waited < 5.0 && !self.stop_event.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(100));
                    waited += 0.1;
                }
            }
        }
    }
}

fn py_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn sql_value_to_string(value: Option<rusqlite::types::Value>) -> Option<String> {
    use rusqlite::types::Value as SqlValue;
    match value {
        None | Some(SqlValue::Null) => None,
        Some(SqlValue::Integer(n)) => Some(n.to_string()),
        Some(SqlValue::Real(f)) => Some(f.to_string()),
        Some(SqlValue::Text(s)) => Some(s),
        Some(SqlValue::Blob(_)) => None,
    }
}

pub fn derive_server_status(
    statuses: &Value,
    questions: &Value,
    permissions: &Value,
) -> HashMap<String, String> {
    let statuses_map: HashMap<String, Value> = if let Some(map) = statuses.as_object() {
        map.iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    } else {
        HashMap::new()
    };

    let mut waiting = collect_session_ids(questions);
    waiting.extend(collect_session_ids(permissions));
    let mut colors: HashMap<String, String> = HashMap::new();
    for (session_id, raw_state) in &statuses_map {
        let kind = raw_state.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if waiting.contains(session_id) {
            colors.insert(session_id.clone(), "yellow".to_string());
        } else if kind == "busy" {
            colors.insert(session_id.clone(), "thinking".to_string());
        } else if kind == "retry" {
            let color = if py_truthy(raw_state.get("action")) {
                "waiting"
            } else {
                "coffee"
            };
            colors.insert(session_id.clone(), color.to_string());
        } else {
            colors.insert(session_id.clone(), "green".to_string());
        }
    }
    for session_id in &waiting {
        colors
            .entry(session_id.clone())
            .or_insert_with(|| "yellow".to_string());
    }
    colors
}

fn collect_session_ids(items: &Value) -> HashSet<String> {
    let list: Vec<Value> = match items {
        Value::Object(map) => map.values().cloned().collect(),
        Value::Array(arr) => arr.clone(),
        _ => return HashSet::new(),
    };
    let mut session_ids = HashSet::new();
    for item in list {
        if !item.is_object() {
            continue;
        }
        for key in ["sessionID", "session_id"] {
            if let Some(value) = item.get(key).and_then(|v| v.as_str()) {
                if !value.is_empty() {
                    session_ids.insert(value.to_string());
                }
            }
        }
        if let Some(value) = item.get("session").and_then(|s| s.get("id")).and_then(|v| v.as_str()) {
            if !value.is_empty() {
                session_ids.insert(value.to_string());
            }
        }
    }
    session_ids
}

#[derive(Default)]
pub struct TestOverrides {
    pub live_pids: Option<Vec<i32>>,
    pub cwds: HashMap<i32, String>,
    pub server_status: Option<Option<HashMap<String, String>>>,
}

pub struct Monitor {
    pub state_manager: StateManager,
    pub db_path: PathBuf,
    pub db_dir: PathBuf,
    pub opencode_config: PathBuf,
    pub server_config: ServerConfig,
    pub wake_r: RawFd,
    pub wake_w: RawFd,
    pub api_watcher: Arc<ApiEventWatcher>,
    pub log_path: PathBuf,
    pub log_inode: Option<u64>,
    pub log_offset: u64,
    pub log_partial: Vec<u8>,
    pub run_sessions: HashMap<String, String>,
    pub pending_perms: HashMap<String, String>,
    pub pending_perm_patterns: HashMap<String, Vec<String>>,
    pub run_pending_perms: HashMap<String, Vec<String>>,
    pub question_sessions: HashSet<String>,
    pub question_sessions_at: f64,
    pub question_full_scan_at: f64,
    pub overrides: TestOverrides,
}

impl Monitor {
    pub fn new(state_manager: StateManager) -> Self {
        let db_path = home_dir().join(".local/share/opencode/opencode.db");
        let db_dir = db_path.parent().unwrap().to_path_buf();
        let server_config = ServerConfig::from_env();
        let (wake_r, wake_w) = unsafe {
            let mut fds = [0i32; 2];
            if libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) != 0 {
                (-1, -1)
            } else {
                (fds[0], fds[1])
            }
        };
        let api_watcher = Arc::new(ApiEventWatcher::new(server_config.clone(), wake_w));
        Monitor {
            state_manager,
            db_path,
            db_dir,
            opencode_config: home_dir().join(".config/opencode/opencode.json"),
            server_config,
            wake_r,
            wake_w,
            api_watcher,
            log_path: home_dir().join(".local/share/opencode/log/opencode.log"),
            log_inode: None,
            log_offset: 0,
            log_partial: Vec::new(),
            run_sessions: HashMap::new(),
            pending_perms: HashMap::new(),
            pending_perm_patterns: HashMap::new(),
            run_pending_perms: HashMap::new(),
            question_sessions: HashSet::new(),
            question_sessions_at: 0.0,
            question_full_scan_at: 0.0,
            overrides: TestOverrides::default(),
        }
    }

    pub fn for_test(db_path: PathBuf, live_pids: Vec<i32>) -> Self {
        let dir = db_path.parent().unwrap().to_path_buf();
        let mut monitor = Monitor::new(StateManager::with_default_config(dir.join("state.json")));
        monitor.db_path = db_path.clone();
        monitor.db_dir = dir.clone();
        monitor.log_path = dir.join("opencode.log");
        monitor.overrides = TestOverrides {
            live_pids: Some(live_pids),
            cwds: HashMap::new(),
            server_status: Some(None),
        };
        monitor
    }

    fn request_json(&self, path: &str, params: &[(&str, &str)]) -> Result<Value, ()> {
        let mut url = format!("{}{}", self.server_config.base_url(), path);
        if !params.is_empty() {
            let query: Vec<String> = params
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect();
            url = format!("{}?{}", url, query.join("&"));
        }
        let response = http_agent().get(&url).call().map_err(|_| ())?;
        let text = response.into_string().map_err(|_| ())?;
        serde_json::from_str(&text).map_err(|_| ())
    }

    pub fn server_status(&self) -> Option<HashMap<String, String>> {
        if let Some(forced) = &self.overrides.server_status {
            return forced.clone();
        }
        self.request_json("/global/health", &[]).ok()?;
        let statuses = self.request_json("/session/status", &[]).ok()?;
        let questions = self.request_json("/question", &[]).ok()?;
        let permissions = self.request_json("/permission", &[]).ok()?;
        Some(derive_server_status(&statuses, &questions, &permissions))
    }

    fn connect_db(&self) -> Result<Connection, ()> {
        let uri = format!("file:{}?mode=ro", self.db_path.to_string_lossy());
        Connection::open_with_flags(&uri, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| ())
    }

    fn query_exists(connection: &Connection, query: &str, params: &[&dyn rusqlite::ToSql]) -> bool {
        connection
            .query_row(query, params, |_| Ok(()))
            .is_ok()
    }

    fn session_parents(connection: &Connection) -> HashMap<String, Option<String>> {
        let mut map = HashMap::new();
        let mut stmt = match connection.prepare("select id, parent_id from session") {
            Ok(stmt) => stmt,
            Err(_) => return map,
        };
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        });
        if let Ok(rows) = rows {
            for row in rows.flatten() {
                map.insert(row.0, row.1);
            }
        }
        map
    }

    fn root_session(session_id: &str, parents: &HashMap<String, Option<String>>) -> String {
        let mut seen: HashSet<String> = HashSet::new();
        let mut current = session_id.to_string();
        loop {
            if !seen.insert(current.clone()) {
                break;
            }
            match parents.get(&current) {
                Some(Some(parent)) => current = parent.clone(),
                _ => break,
            }
        }
        current
    }

    fn db_pending_question_sessions(connection: &Connection) -> HashSet<String> {
        let result = connection.prepare(
            r#"
            select distinct part.session_id
            from part
            join session on session.id = part.session_id
            where json_extract(part.data, '$.type') = 'tool'
              and json_extract(part.data, '$.tool') = 'question'
              and json_extract(part.data, '$.state.status') in ('pending', 'running')
              and session.time_archived is null
            "#,
        );
        let mut stmt = match result {
            Ok(stmt) => stmt,
            Err(_) => return HashSet::new(),
        };
        let rows = stmt.query_map([], |row| row.get::<_, String>(0));
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => HashSet::new(),
        }
    }

    /// Windowed variant: `time_updated` (a compact column) filters rows before
    /// SQLite reads the multi-KB `data` blob, so only recent rows pay the
    /// JSON/LIKE cost. The LIKE prefilter keeps json_extract off old blobs too.
    fn db_pending_question_sessions_recent(connection: &Connection, cutoff_ms: i64) -> HashSet<String> {
        let result = connection.prepare(
            r#"
            select distinct part.session_id
            from part
            join session on session.id = part.session_id
            where part.time_updated >= ?
              and (part.data like '%"tool":"question"%' or part.data like '%"tool": "question"%')
              and json_extract(part.data, '$.type') = 'tool'
              and json_extract(part.data, '$.tool') = 'question'
              and json_extract(part.data, '$.state.status') in ('pending', 'running')
              and session.time_archived is null
            "#,
        );
        let mut stmt = match result {
            Ok(stmt) => stmt,
            Err(_) => return HashSet::new(),
        };
        let rows = stmt.query_map([cutoff_ms], |row| row.get::<_, String>(0));
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => HashSet::new(),
        }
    }

    fn session_has_pending_question(connection: &Connection, session_id: &str) -> bool {
        Self::query_exists(
            connection,
            r#"
            select 1
            from part
            join session on session.id = part.session_id
            where part.session_id = ?
              and json_extract(part.data, '$.type') = 'tool'
              and json_extract(part.data, '$.tool') = 'question'
              and json_extract(part.data, '$.state.status') in ('pending', 'running')
              and session.time_archived is null
            limit 1
            "#,
            &[&session_id],
        )
    }

    fn cached_question_sessions(&mut self, connection: &Connection) -> HashSet<String> {
        let now = crate::state::now();
        let need_full = now - self.question_full_scan_at >= QUESTION_FULL_SCAN_INTERVAL;
        let need_window = now - self.question_sessions_at >= QUESTION_CACHE_TTL;
        if !need_full && !need_window {
            return self.question_sessions.clone();
        }

        let mut fresh = if need_full {
            Self::db_pending_question_sessions(connection)
        } else {
            let cutoff = crate::state::now_ms() - QUESTION_WINDOW_MS;
            let mut recent = Self::db_pending_question_sessions_recent(connection, cutoff);
            // Known questions that aged out of the window are re-verified with
            // a session_id-filtered probe (reads only that session's rows).
            for sid in self.question_sessions.clone() {
                if !recent.contains(&sid) && Self::session_has_pending_question(connection, &sid) {
                    recent.insert(sid);
                }
            }
            recent
        };
        if need_full {
            self.question_full_scan_at = now;
        }
        fresh.shrink_to_fit();
        self.question_sessions_at = now;
        self.question_sessions = fresh.clone();
        fresh
    }

    fn session_rows(connection: &Connection) -> Vec<(String, String, i64)> {
        let result = connection.prepare(
            r#"
            select id, directory, time_updated
            from session
            where parent_id is null
              and time_archived is null
            order by time_updated desc
            limit 200
            "#,
        );
        let mut stmt = match result {
            Ok(stmt) => stmt,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                row.get::<_, Option<i64>>(2)?.unwrap_or(0),
            ))
        });
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }

    fn realpath(path: &str) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
    }

    fn match_sessions(
        cwds: &[Option<String>],
        rows: &[(String, String, i64)],
    ) -> Vec<(usize, Option<String>)> {
        let targets: Vec<Option<PathBuf>> = cwds
            .iter()
            .map(|cwd| cwd.as_deref().map(Self::realpath))
            .collect();
        let mut used: HashSet<String> = HashSet::new();
        let mut matched: Vec<Option<(usize, Option<String>)>> = vec![None; cwds.len()];
        let cutoff = crate::state::now_ms() - SESSION_FRESH_WINDOW_MS;

        // Three claim passes, mirroring the Python `claim()` closures:
        // fresh cwd match, then most recently updated, then any cwd match.
        for mode in 0..3u8 {
            for instance_index in 0..targets.len() {
                if matched[instance_index].is_some() {
                    continue;
                }
                for (row_index, (row_id, directory, updated)) in rows.iter().enumerate() {
                    if used.contains(row_id) {
                        continue;
                    }
                    let target = targets[instance_index].as_ref();
                    let dir_real = if directory.is_empty() {
                        // Python realpath("") resolves to the process cwd.
                        std::env::current_dir().unwrap_or_default()
                    } else {
                        Self::realpath(directory)
                    };
                    let dir_match = match target {
                        Some(t) => dir_real.as_path() == t.as_path(),
                        None => false,
                    };
                    let ok = match mode {
                        0 => target.is_some() && !directory.is_empty() && dir_match && *updated >= cutoff,
                        1 => true,
                        2 => dir_match,
                        _ => unreachable!(),
                    };
                    if !ok {
                        continue;
                    }
                    used.insert(row_id.clone());
                    matched[instance_index] = Some((row_index, Some(row_id.clone())));
                    break;
                }
            }
        }

        matched
            .into_iter()
            .map(|item| item.unwrap_or((rows.len(), None)))
            .collect()
    }

    fn db_session_color(connection: &Connection, session_id: &str) -> String {
        let params: &[&dyn rusqlite::ToSql] = &[&session_id];
        let question_pending = Self::query_exists(
            connection,
            r#"
            select 1
            from part
            where json_extract(data, '$.type') = 'tool'
              and session_id = ?
              and json_extract(data, '$.tool') = 'question'
              and json_extract(data, '$.state.status') in ('pending', 'running')
            limit 1
            "#,
            params,
        );
        if question_pending {
            return "yellow".to_string();
        }

        let active_tool = connection
            .query_row(
                r#"
                select json_extract(data, '$.tool'),
                       json_extract(data, '$.state.input.command')
                from part
                where json_extract(data, '$.type') = 'tool'
                  and session_id = ?
                  and json_extract(data, '$.tool') != 'question'
                  and json_extract(data, '$.state.status') in ('pending', 'running')
                order by time_updated desc
                limit 1
                "#,
                params,
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                    ))
                },
            )
            .ok();
        if let Some((tool_name, command)) = active_tool {
            let tool = tool_name.unwrap_or_default();
            let mut activity = tool_activity(&tool).to_string();
            if activity == "running-commands" {
                if let Some(command) = command {
                    if test_command_re().is_match(&command) {
                        activity = "testing".to_string();
                    } else if deploy_command_re().is_match(&command) {
                        activity = "deploy".to_string();
                    } else if buffering_command_re().is_match(&command) {
                        activity = "buffering".to_string();
                    } else if walking_command_re().is_match(&command) {
                        activity = "walking".to_string();
                    }
                }
            }
            return activity;
        }

        let latest = connection
            .query_row(
                r#"
                select json_extract(data, '$.time.completed'),
                       json_extract(data, '$.error') is not null
                from message
                where session_id = ?
                  and json_extract(data, '$.role') = 'assistant'
                order by json_extract(data, '$.time.created') desc
                limit 1
                "#,
                params,
                |row| {
                    Ok((
                        row.get::<_, Option<rusqlite::types::Value>>(0)?,
                        row.get::<_, Option<bool>>(1)?,
                    ))
                },
            )
            .ok();

        let (completed_raw, has_error) = match latest {
            None => return "green".to_string(),
            Some(pair) => pair,
        };
        let completed = match sql_value_to_string(completed_raw) {
            None => return "thinking".to_string(),
            Some(v) => v,
        };
        if has_error.unwrap_or(false) {
            return "error".to_string();
        }
        let completed_ms: i64 = match completed.parse() {
            Ok(v) => v,
            Err(_) => return "green".to_string(),
        };
        if crate::state::now_ms() - completed_ms < DONE_WINDOW_MS {
            return "done".to_string();
        }
        "green".to_string()
    }

    pub fn parse_ask_patterns(raw: &str) -> Vec<String> {
        let text = raw.trim();
        let mut decoded: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };
        if let Value::String(s) = decoded {
            decoded = match serde_json::from_str(&s) {
                Ok(v) => v,
                Err(_) => return Vec::new(),
            };
        }
        match decoded {
            Value::Array(items) => items
                .into_iter()
                .map(|item| match item {
                    Value::String(s) => s,
                    other => other.to_string(),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn eval_resolves_permission(patterns: &[String], evaluated: &str) -> bool {
        if patterns.is_empty() || evaluated.is_empty() {
            return false;
        }
        let eval_norm = evaluated.trim_start_matches('/');
        let normalized: Vec<&str> = patterns
            .iter()
            .map(|p| p.trim_start_matches('/'))
            .collect();
        if normalized.contains(&eval_norm) {
            return true;
        }
        for pat in &normalized {
            if let Some(prefix) = pat.strip_suffix('*') {
                if !prefix.is_empty() && eval_norm.contains(prefix) {
                    return true;
                }
            } else if !pat.is_empty() && eval_norm.contains(*pat) {
                return true;
            }
        }
        false
    }

    fn clear_pending_perm(&mut self, per_id: &str) {
        self.pending_perms.remove(per_id);
        self.pending_perm_patterns.remove(per_id);
        for run_perms in self.run_pending_perms.values_mut() {
            run_perms.retain(|id| id != per_id);
        }
    }

    pub fn handle_log_line(&mut self, line: &str) {
        let run_match = match run_pattern().captures(line) {
            Some(caps) => caps[1].to_string(),
            None => return,
        };
        let run = run_match;

        if let Some(caps) = session_pattern().captures(line) {
            self.run_sessions.insert(run.clone(), caps[1].to_string());
        }

        if let Some(caps) = permission_replied_re().captures(line) {
            let per_id = caps[1].to_string();
            self.clear_pending_perm(&per_id);
            return;
        }

        if let Some(caps) = permission_ask_re().captures(line) {
            let per_id = caps[1].to_string();
            if let Some(session_id) = self.run_sessions.get(&run).cloned() {
                let patterns = Self::parse_ask_patterns(&caps[2]);
                self.pending_perms.insert(per_id.clone(), session_id);
                self.pending_perm_patterns.insert(per_id.clone(), patterns);
                let run_perms = self.run_pending_perms.entry(run).or_default();
                if !run_perms.contains(&per_id) {
                    run_perms.push(per_id);
                }
            }
            return;
        }

        // Parallel tools keep logging evaluated/loop lines while a permission
        // dialog is open. Only a matching evaluated pattern means the blocked
        // tool proceeded, i.e. that specific ask was answered.
        if line.contains("message=evaluated") {
            let caps = match evaluated_pattern_re().captures(line) {
                Some(caps) => caps,
                None => return,
            };
            let evaluated = match caps.get(1) {
                Some(m) => m.as_str().to_string(),
                None => caps.get(2).map(|m| m.as_str().to_string()).unwrap_or_default(),
            };
            let pending: Vec<String> = self
                .run_pending_perms
                .get(&run)
                .cloned()
                .unwrap_or_default();
            for per_id in pending {
                let patterns = self
                    .pending_perm_patterns
                    .get(&per_id)
                    .cloned()
                    .unwrap_or_default();
                if Self::eval_resolves_permission(&patterns, &evaluated) {
                    self.clear_pending_perm(&per_id);
                    break;
                }
            }
        }
    }

    fn log_pending_sessions(&mut self) -> HashSet<String> {
        let stats = match fs::metadata(&self.log_path) {
            Ok(stats) => stats,
            Err(_) => return self.pending_perms.values().cloned().collect(),
        };
        let inode = stats.ino();

        if self.log_inode != Some(inode) {
            self.log_inode = Some(inode);
            self.log_offset = stats.size().saturating_sub(LOG_TAIL_BYTES);
            self.log_partial.clear();
        }
        if stats.size() < self.log_offset {
            self.log_offset = 0;
            self.log_partial.clear();
        }

        if stats.size() > self.log_offset {
            let chunk = match fs::File::open(&self.log_path) {
                Ok(mut handle) => {
                    use std::io::{Seek, SeekFrom};
                    if handle.seek(SeekFrom::Start(self.log_offset)).is_err() {
                        return self.pending_perms.values().cloned().collect();
                    }
                    let mut buf = Vec::new();
                    match handle.read_to_end(&mut buf) {
                        Ok(_) => buf,
                        Err(_) => return self.pending_perms.values().cloned().collect(),
                    }
                }
                Err(_) => return self.pending_perms.values().cloned().collect(),
            };
            self.log_offset += chunk.len() as u64;
            let mut combined = std::mem::take(&mut self.log_partial);
            combined.extend_from_slice(&chunk);
            let mut lines: Vec<Vec<u8>> = combined.split(|&b| b == b'\n').map(|l| l.to_vec()).collect();
            if let Some(last) = lines.pop() {
                self.log_partial = last;
            }
            for raw_line in lines {
                let text = String::from_utf8_lossy(&raw_line).to_string();
                self.handle_log_line(&text);
            }
        }

        self.pending_perms.values().cloned().collect()
    }

    fn session_has_active_tool(connection: &Connection, session_id: &str) -> bool {
        let params: &[&dyn rusqlite::ToSql] = &[&session_id];
        if Self::query_exists(
            connection,
            r#"
            select 1
            from part
            where session_id = ?
              and json_extract(data, '$.type') = 'tool'
              and json_extract(data, '$.state.status') in ('pending', 'running')
            limit 1
            "#,
            params,
        ) {
            return true;
        }
        // A generating assistant message without completion also counts.
        Self::query_exists(
            connection,
            r#"
            select 1
            from message
            where session_id = ?
              and json_extract(data, '$.role') = 'assistant'
              and json_extract(data, '$.time.completed') is null
            limit 1
            "#,
            params,
        )
    }

    fn drop_stale_permission_asks(
        &mut self,
        connection: &Connection,
        parents: &HashMap<String, Option<String>>,
    ) {
        // Reject finishes the tool without a matching evaluated line. Drop asks
        // for sessions that are no longer executing anything so yellow can't stick.
        let pending: Vec<(String, String)> = self
            .pending_perms
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (per_id, session_id) in pending {
            let root = Self::root_session(&session_id, parents);
            let active = Self::session_has_active_tool(connection, &session_id)
                || (root != session_id && Self::session_has_active_tool(connection, &root));
            if !active {
                self.clear_pending_perm(&per_id);
            }
        }
    }

    fn proc_cwd(&self, pid: i32) -> Option<String> {
        if let Some(cwd) = self.overrides.cwds.get(&pid) {
            return Some(cwd.clone());
        }
        if self.overrides.live_pids.is_some() {
            // Fake mode: only injected cwds exist.
            return None;
        }
        fs::read_link(format!("/proc/{}/cwd", pid))
            .ok()
            .map(|p| p.to_string_lossy().to_string())
    }

    pub fn live_opencode_pids(&self) -> Vec<i32> {
        if let Some(pids) = &self.overrides.live_pids {
            return pids.clone();
        }
        let mut live = Vec::new();
        let entries = match fs::read_dir("/proc") {
            Ok(entries) => entries,
            Err(_) => return live,
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let raw = match fs::read(entry.path().join("cmdline")) {
                Ok(raw) => raw,
                Err(_) => continue,
            };
            if raw.is_empty() {
                continue;
            }
            let argv: Vec<String> = raw
                .split(|&b| b == 0)
                .filter(|chunk| !chunk.is_empty())
                .map(|chunk| String::from_utf8_lossy(chunk).to_string())
                .collect();
            if argv.is_empty() {
                continue;
            }
            let executable = argv[0].rsplit('/').next().unwrap_or(&argv[0]);
            if executable != "opencode" {
                continue;
            }
            if argv.len() > 1 && IGNORED_SUBCOMMANDS.contains(&argv[1].as_str()) {
                continue;
            }
            if let Ok(pid) = name.parse::<i32>() {
                live.push(pid);
            }
        }
        live.sort_unstable();
        live
    }

    fn instance_colors(&mut self, pids: &[i32]) -> Vec<String> {
        let cwds: Vec<Option<String>> = pids.iter().map(|pid| self.proc_cwd(*pid)).collect();
        let server_status = self.server_status();
        let _ = self.log_pending_sessions();

        let connection = match self.connect_db() {
            Ok(connection) => connection,
            Err(_) => return vec!["green".to_string(); pids.len()],
        };

        let parents = Self::session_parents(&connection);
        self.drop_stale_permission_asks(&connection, &parents);

        let mut pending_permissions: HashSet<String> = self.api_watcher.pending_sessions();
        pending_permissions.extend(self.pending_perms.values().cloned());

        let pending_roots: HashSet<String> = pending_permissions
            .iter()
            .map(|sid| Self::root_session(sid, &parents))
            .collect();
        // The full-table json_extract scan over `part` costs ~0.5s on a large
        // opencode.db; the server's /question endpoint already reports pending
        // questions as yellow, so only pay for the DB fallback when the API is
        // down (server_status is None).
        let question_roots: HashSet<String> = if server_status.is_none() {
            let question_ids = self.cached_question_sessions(&connection);
            question_ids
                .iter()
                .map(|sid| Self::root_session(sid, &parents))
                .collect()
        } else {
            HashSet::new()
        };
        let yellow_roots: HashSet<String> = server_status
            .as_ref()
            .map(|status| {
                status
                    .iter()
                    .filter(|(_, color)| color.as_str() == "yellow")
                    .map(|(sid, _)| Self::root_session(sid, &parents))
                    .collect()
            })
            .unwrap_or_default();

        let rows = Self::session_rows(&connection);
        let mut matched = Self::match_sessions(&cwds, &rows);
        matched.sort_by_key(|(row_index, _)| *row_index);

        let mut colors: Vec<String> = Vec::new();
        for (_, session_id) in matched {
            let session_id = match session_id {
                Some(id) => id,
                None => {
                    colors.push("green".to_string());
                    continue;
                }
            };
            let db_color = Self::db_session_color(&connection, &session_id);
            let server_color = server_status
                .as_ref()
                .and_then(|status| status.get(&session_id).cloned());

            // The server only reports `busy` while the model is generating, so
            // fall back to the durable DB to catch running tools and pending
            // questions. Questions and permission prompts raised by subagents
            // belong to child sessions, so their state is projected onto the root.
            if pending_roots.contains(&session_id)
                || question_roots.contains(&session_id)
                || yellow_roots.contains(&session_id)
            {
                colors.push("yellow".to_string());
            } else if !matches!(db_color.as_str(), "green" | "idle" | "done" | "error") {
                colors.push(db_color);
            } else if !matches!(server_color.as_deref(), None | Some("green") | Some("idle")) {
                colors.push(server_color.unwrap());
            } else if matches!(db_color.as_str(), "error" | "done") {
                colors.push(db_color);
            } else if server_color.is_some() {
                colors.push(server_color.unwrap());
            } else {
                colors.push("green".to_string());
            }
        }

        if colors.is_empty() {
            vec!["green".to_string(); pids.len()]
        } else {
            colors
        }
    }

    pub fn snapshot(&mut self) -> IndicatorState {
        let pids = self.live_opencode_pids();
        if pids.is_empty() {
            return hidden();
        }
        IndicatorState::from_colors(self.instance_colors(&pids))
    }

    fn sync_pidfds(&mut self, pidfds: &mut HashMap<i32, RawFd>) {
        let desired: HashSet<i32> = self.live_opencode_pids().into_iter().collect();
        let current: Vec<i32> = pidfds.keys().copied().collect();
        for pid in current {
            if !desired.contains(&pid) {
                if let Some(fd) = pidfds.remove(&pid) {
                    unsafe {
                        libc::close(fd);
                    }
                }
            }
        }
        for pid in desired {
            if pidfds.contains_key(&pid) {
                continue;
            }
            let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0i32) };
            if fd < 0 {
                continue;
            }
            pidfds.insert(pid, fd as RawFd);
        }
    }

    fn drain_wake(&self) {
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { libc::read(self.wake_r, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
        }
    }

    pub fn refresh(&mut self, pidfds: &mut HashMap<i32, RawFd>, force: bool) {
        self.server_config = ServerConfig::from_env();
        self.sync_pidfds(pidfds);
        let state = self.snapshot();
        self.state_manager.write(&state, force);
    }

    pub fn run(&mut self) -> ! {
        self.start_api_watcher();
        let watcher = InotifyWatcher::new(&self.db_dir).expect("inotify watch on opencode db dir");
        let mut pidfds: HashMap<i32, RawFd> = HashMap::new();
        self.refresh(&mut pidfds, true);
        let mut last_refresh = crate::state::now();
        let mut pending = false;

        loop {
            let mut timeout = if pending {
                (REFRESH_MIN_INTERVAL - (crate::state::now() - last_refresh)).max(0.0)
            } else {
                PROCESS_DISCOVERY_INTERVAL
            };
            if let Some(frame_delay) = self.state_manager.next_frame_delay() {
                timeout = timeout.min(frame_delay);
            }

            let mut fds: Vec<libc::pollfd> = Vec::with_capacity(pidfds.len() + 2);
            fds.push(libc::pollfd {
                fd: watcher.fd(),
                events: libc::POLLIN,
                revents: 0,
            });
            fds.push(libc::pollfd {
                fd: self.wake_r,
                events: libc::POLLIN,
                revents: 0,
            });
            for fd in pidfds.values() {
                fds.push(libc::pollfd {
                    fd: *fd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            }

            let timeout_ms = (timeout * 1000.0).ceil().clamp(0.0, i32::MAX as f64) as i32;
            let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };

            self.state_manager.tick();

            if n <= 0 && !pending {
                pending = true;
            }

            let mut db_changed = false;
            let mut woke = false;
            let mut pid_event = false;
            for pf in fds.iter() {
                if pf.revents == 0 {
                    continue;
                }
                if pf.fd == watcher.fd() {
                    db_changed = watcher.drain() || db_changed;
                } else if pf.fd == self.wake_r {
                    self.drain_wake();
                    woke = true;
                } else {
                    pid_event = true;
                }
            }
            if db_changed || woke || pid_event {
                pending = true;
            }

            if pending && crate::state::now() - last_refresh >= REFRESH_MIN_INTERVAL {
                self.refresh(&mut pidfds, false);
                last_refresh = crate::state::now();
                pending = false;
            }
        }
    }

    fn start_api_watcher(&self) {
        let watcher = Arc::clone(&self.api_watcher);
        std::thread::Builder::new()
            .name("api-event-watcher".into())
            .spawn(move || watcher.run())
            .expect("spawn api event watcher");
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.api_watcher.stop();
        if self.wake_r >= 0 {
            unsafe {
                libc::close(self.wake_r);
            }
        }
        if self.wake_w >= 0 {
            unsafe {
                libc::close(self.wake_w);
            }
        }
    }
}
