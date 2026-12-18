use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::agent::{AgentIcon, STATE_PRIORITY};
use crate::config::BarConfig;
use crate::traffic::TrafficLightIcon;

pub const WAYBAR_SIGNAL: i32 = 11;
pub const WAYBAR_PLACEHOLDER: &str = "■";

// (tooltip, alt, label) — order matters for the multi-instance tooltip.
const STATE_META: [(&str, (&str, &str, &str)); 18] = [
    ("working", ("OpenCode is working", "working", "working")),
    ("idle", ("Idle — ready for a new prompt", "idle", "idle")),
    ("waiting", ("Waiting for your input", "waiting", "waiting")),
    ("done", ("Done — finished working", "done", "done")),
    ("error", ("OpenCode hit an error", "error", "error")),
    ("thinking", ("Thinking…", "thinking", "thinking")),
    ("reading", ("Reading files…", "reading", "reading")),
    ("writing", ("Writing files…", "writing", "writing")),
    ("using-tool", ("Using a tool…", "using-tool", "using-tool")),
    (
        "running-commands",
        ("Running commands…", "running-commands", "running-commands"),
    ),
    ("testing", ("Running tests…", "testing", "testing")),
    ("walking", ("Fetching…", "walking", "walking")),
    ("greeting", ("Hi!", "greeting", "greeting")),
    ("coffee", ("On a break…", "coffee", "coffee")),
    ("dance", ("Celebrating!", "dance", "dance")),
    ("buffering", ("Loading…", "buffering", "buffering")),
    ("deploy", ("Deploying…", "deploy", "deploy")),
    ("sleeping", ("Sleeping…", "sleeping", "sleeping")),
];

fn single_tooltips() -> HashMap<&'static str, &'static str> {
    let mut map: HashMap<&str, &str> = STATE_META.iter().map(|(k, v)| (*k, v.0)).collect();
    map.insert("red", "OpenCode is working");
    map.insert("yellow", "Waiting for your input");
    map.insert("green", "Idle — ready for a new prompt");
    map
}

fn single_alt() -> HashMap<&'static str, &'static str> {
    let mut map: HashMap<&str, &str> = STATE_META.iter().map(|(k, v)| (*k, v.1)).collect();
    map.insert("red", "working");
    map.insert("yellow", "waiting");
    map.insert("green", "idle");
    map
}

fn state_labels() -> Vec<(&'static str, &'static str)> {
    let mut labels: Vec<(&str, &str)> = STATE_META.iter().map(|(k, v)| (*k, v.2)).collect();
    labels.push(("red", "working"));
    labels.push(("yellow", "waiting"));
    labels.push(("green", "idle"));
    labels
}

fn dominant_priority() -> HashMap<&'static str, i32> {
    let mut map: HashMap<&str, i32> = STATE_PRIORITY.iter().copied().collect();
    map.insert("red", 60);
    map.insert("yellow", 95);
    map.insert("green", 20);
    map
}

#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorState {
    pub colors: Vec<String>,
    pub tooltip: String,
    pub alt: String,
}

impl IndicatorState {
    pub fn from_colors<I, S>(colors: I) -> IndicatorState
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let colors: Vec<String> = colors.into_iter().map(Into::into).collect();
        if colors.is_empty() {
            return hidden();
        }
        if colors.len() == 1 {
            let color = colors[0].clone();
            let tooltip = single_tooltips()
                .get(color.as_str())
                .copied()
                .unwrap_or("OpenCode is working")
                .to_string();
            let alt = single_alt()
                .get(color.as_str())
                .copied()
                .unwrap_or("working")
                .to_string();
            return IndicatorState {
                colors,
                tooltip,
                alt,
            };
        }

        let mut counts: HashMap<&str, i64> = HashMap::new();
        for color in &colors {
            *counts.entry(color.as_str()).or_insert(0) += 1;
        }
        let parts: Vec<String> = state_labels()
            .iter()
            .filter(|(label, _)| counts.get(label).copied().unwrap_or(0) > 0)
            .map(|(label, text)| format!("{} {}", counts[label], text))
            .collect();
        let alt = if counts.len() > 1 {
            "mixed".to_string()
        } else {
            colors[0].clone()
        };
        IndicatorState {
            tooltip: format!("{} OpenCode instances: {}", colors.len(), parts.join(", ")),
            colors,
            alt,
        }
    }

    pub fn color(&self) -> String {
        match self.colors.iter().max_by_key(|c| {
            dominant_priority()
                .get(c.as_str())
                .copied()
                .unwrap_or(0)
        }) {
            Some(color) => color.clone(),
            None => "hidden".to_string(),
        }
    }

    pub fn payload(&self) -> serde_json::Value {
        serde_json::json!({
            // Waybar drops the widget when custom module text is empty.
            "text": WAYBAR_PLACEHOLDER,
            "alt": self.alt,
            "class": self.color(),
            "tooltip": self.tooltip,
        })
    }
}

pub fn hidden() -> IndicatorState {
    IndicatorState {
        colors: Vec::new(),
        tooltip: String::new(),
        alt: "hidden".to_string(),
    }
}

pub fn green() -> IndicatorState {
    IndicatorState::from_colors(["green"])
}

pub fn yellow() -> IndicatorState {
    IndicatorState::from_colors(["yellow"])
}

pub fn red() -> IndicatorState {
    IndicatorState::from_colors(["red"])
}

pub fn write_json_inplace(path: &Path, value: &serde_json::Value) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let payload = format!("{}\n", value);
    if let Ok(mut handle) = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
    {
        let _ = handle.write_all(payload.as_bytes());
    }
}

pub struct StateManager {
    pub state_file: PathBuf,
    config: BarConfig,
    pub traffic_light: TrafficLightIcon,
    pub agent: AgentIcon,
    current: Option<IndicatorState>,
}

impl StateManager {
    pub fn new(state_file: PathBuf, config: BarConfig) -> StateManager {
        if let Some(parent) = state_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let dir = state_file
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let traffic_light = TrafficLightIcon::new(
            state_file.clone(),
            dir.join("indicator.svg"),
            config.traffic_light.enabled,
        );
        let agent = AgentIcon::new(
            dir.join("agent.json"),
            config.agent.enabled,
            config.agent.frame_ms,
            config.agent.size,
            config.agent.icon_dir.clone(),
            config.agent.state_map.clone(),
        );
        StateManager {
            state_file,
            config,
            traffic_light,
            agent,
            current: None,
        }
    }

    pub fn with_default_config(state_file: PathBuf) -> StateManager {
        StateManager::new(state_file, BarConfig::default())
    }

    pub fn write(&mut self, state: &IndicatorState, force: bool) {
        if !force && Some(state) == self.current.as_ref() {
            return;
        }
        self.current = Some(state.clone());
        let traffic_written = self.traffic_light.write(state);
        self.agent.set_state(state, now());
        if traffic_written || self.config.agent.enabled {
            signal_waybar();
        }
    }

    pub fn next_frame_delay(&self) -> Option<f64> {
        self.agent.next_frame_delay(now())
    }

    pub fn tick(&mut self) {
        if self.agent.tick(now()) {
            signal_waybar();
        }
    }
}

/// CLOCK_MONOTONIC seconds — matches Python's `time.monotonic()`.
pub fn now() -> f64 {
    unsafe {
        let mut ts: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
        ts.tv_sec as f64 + ts.tv_nsec as f64 / 1_000_000_000.0
    }
}

/// Wall-clock milliseconds — compared against SQLite `time.*` columns.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Deliver RTMIN+11 to every running waybar without forking (Python spawned
/// `pkill` on each animation frame). The /proc scan is rate-limited: when no
/// waybar exists (Omarchy's Quickshell bar) a negative result is cached for a
/// few seconds so per-frame signaling stays free.
pub fn signal_waybar() {
    // glibc SIGRTMIN is 34; waybar listens on RTMIN+11.
    const SIGRTMIN_BASE: i32 = 34;
    const NEGATIVE_TTL_MS: u128 = 3000;
    let signal = SIGRTMIN_BASE + WAYBAR_SIGNAL;

    static LAST_SCAN: std::sync::Mutex<(u128, bool)> = std::sync::Mutex::new((0, false));
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    {
        let mut last = LAST_SCAN.lock().unwrap();
        let (at, seen) = *last;
        if !seen && now_ms.saturating_sub(at) < NEGATIVE_TTL_MS {
            return;
        }
        *last = (now_ms, seen);
    }

    let entries = match fs::read_dir("/proc") {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let mut found = false;
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let comm_path = entry.path().join("comm");
        if let Ok(comm) = fs::read_to_string(&comm_path) {
            if comm.trim() == "waybar" {
                found = true;
                if let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() {
                    unsafe {
                        libc::kill(pid, signal);
                    }
                }
            }
        }
    }
    *LAST_SCAN.lock().unwrap() = (now_ms, found);
}
