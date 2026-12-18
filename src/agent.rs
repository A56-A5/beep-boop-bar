use std::collections::HashMap;
use std::path::PathBuf;

use crate::state::{write_json_inplace, IndicatorState};

pub const FRAME_COUNT: usize = 4;

pub const STATE_PRIORITY: [(&str, i32); 18] = [
    ("error", 100),
    ("waiting", 95),
    ("running-commands", 90),
    ("using-tool", 85),
    ("testing", 80),
    ("writing", 75),
    ("reading", 70),
    ("thinking", 65),
    ("working", 60),
    ("walking", 55),
    ("greeting", 50),
    ("buffering", 45),
    ("deploy", 40),
    ("coffee", 35),
    ("dance", 34),
    ("done", 30),
    ("idle", 20),
    ("sleeping", 10),
];

const COLOR_TO_STATE: [(&str, &str); 3] = [("red", "working"), ("yellow", "waiting"), ("green", "idle")];

const EVENT_STATES: [&str; 3] = ["error", "waiting", "done"];
const WORKING_STATES: [&str; 10] = [
    "working",
    "thinking",
    "reading",
    "writing",
    "using-tool",
    "running-commands",
    "testing",
    "walking",
    "buffering",
    "deploy",
];
const WORKING_ROTATION: [&str; 4] = ["working", "thinking", "reading", "writing"];
const WORKING_ROTATE_SECONDS: f64 = 4.0;
const GREETING_SECONDS: f64 = 1.6;
const COFFEE_SECONDS: (f64, f64) = (5.0, 10.0);
const IDLE_INTERLUDE_SECONDS: (f64, f64) = (25.0, 55.0);
const SLEEP_SECONDS: (f64, f64) = (600.0, 900.0);
const DANCE_CHANCE: f64 = 0.3;
const DANCE_SECONDS: f64 = 2.4;

pub fn resolve_agent_state(colors: &[String], state_map: &HashMap<String, String>) -> String {
    if colors.is_empty() {
        return "hidden".to_string();
    }
    let priority: HashMap<&str, i32> = STATE_PRIORITY.iter().copied().collect();
    let mut states = Vec::with_capacity(colors.len());
    for color in colors {
        let mut state = if priority.contains_key(color.as_str()) {
            color.clone()
        } else {
            COLOR_TO_STATE
                .iter()
                .find(|(c, _)| c == color)
                .map(|(_, s)| s.to_string())
                .unwrap_or_else(|| "idle".to_string())
        };
        if let Some(mapped) = state_map.get(color) {
            state = mapped.clone();
        } else if let Some(mapped) = state_map.get(&state) {
            state = mapped.clone();
        }
        if !priority.contains_key(state.as_str()) {
            state = "idle".to_string();
        }
        states.push(state);
    }
    states
        .into_iter()
        .max_by_key(|s| priority.get(s.as_str()).copied().unwrap_or(0))
        .unwrap_or_else(|| "idle".to_string())
}

pub trait Rng {
    fn uniform(&mut self, low: f64, high: f64) -> f64;
    fn random(&mut self) -> f64;
}

pub struct XorShiftRng {
    state: u64,
}

impl XorShiftRng {
    pub fn from_entropy() -> Self {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E3779B97F4A7C15);
        Self {
            state: nanos ^ (std::process::id() as u64).wrapping_mul(0x9E3779B97F4A7C15) | 1,
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }
}

impl Rng for XorShiftRng {
    fn uniform(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.random()
    }

    fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub struct AgentIcon {
    pub state_file: PathBuf,
    pub enabled: bool,
    pub frame_ms: i64,
    pub interval: f64,
    pub size: i64,
    pub icon_dir: String,
    pub state_map: HashMap<String, String>,
    pub frame: usize,
    pub agent_state: String,
    pub base_state: String,
    pub last_frame_at: f64,
    pub current: Option<IndicatorState>,
    pub rng: Box<dyn Rng>,
    pub greeting_until: f64,
    pub rotation_index: usize,
    pub next_rotate_at: f64,
    pub quiet_since: Option<f64>,
    pub sleep_after: f64,
    pub next_interlude_at: f64,
    pub interlude_until: f64,
    pub last_interlude: Option<String>,
}

impl AgentIcon {
    pub fn new(
        state_file: PathBuf,
        enabled: bool,
        frame_ms: i64,
        size: i64,
        icon_dir: String,
        state_map: HashMap<String, String>,
    ) -> Self {
        Self {
            state_file,
            enabled,
            frame_ms,
            interval: frame_ms as f64 / 1000.0,
            size,
            icon_dir,
            state_map,
            frame: 0,
            agent_state: "hidden".to_string(),
            base_state: "hidden".to_string(),
            last_frame_at: 0.0,
            current: None,
            rng: Box::new(XorShiftRng::from_entropy()),
            greeting_until: 0.0,
            rotation_index: 0,
            next_rotate_at: 0.0,
            quiet_since: None,
            sleep_after: 0.0,
            next_interlude_at: 0.0,
            interlude_until: 0.0,
            last_interlude: None,
        }
    }

    fn reset_pool_timers(&mut self) {
        self.greeting_until = 0.0;
        self.rotation_index = 0;
        self.next_rotate_at = 0.0;
        self.quiet_since = None;
        self.sleep_after = 0.0;
        self.next_interlude_at = 0.0;
        self.interlude_until = 0.0;
    }

    fn start_idle_pool(&mut self, now: f64) {
        if self.quiet_since.is_none() {
            self.quiet_since = Some(now);
            self.sleep_after = self.rng.uniform(SLEEP_SECONDS.0, SLEEP_SECONDS.1);
            self.next_interlude_at = now + self.rng.uniform(IDLE_INTERLUDE_SECONDS.0, IDLE_INTERLUDE_SECONDS.1);
        }
    }

    fn set_display(&mut self, state_name: &str, now: f64) {
        if state_name != self.agent_state {
            self.agent_state = state_name.to_string();
            self.frame = 0;
            self.last_frame_at = now;
        }
    }

    pub fn set_state(&mut self, state: &IndicatorState, now: f64) {
        if !self.enabled {
            if Some(state) == self.current.as_ref() {
                return;
            }
            self.current = Some(state.clone());
            self.agent_state = "hidden".to_string();
            self.base_state = "hidden".to_string();
            self.emit(state);
            return;
        }
        if Some(state) == self.current.as_ref() {
            return;
        }

        let prev_base = self.base_state.clone();
        self.current = Some(state.clone());
        let base = resolve_agent_state(&state.colors, &self.state_map);
        self.base_state = base.clone();

        if base == "hidden" {
            self.reset_pool_timers();
            self.set_display("hidden", now);
        } else if EVENT_STATES.contains(&base.as_str()) {
            self.reset_pool_timers();
            self.set_display(&base, now);
        } else if WORKING_STATES.contains(&base.as_str()) {
            self.reset_pool_timers();
            let waking = matches!(
                prev_base.as_str(),
                "hidden" | "idle" | "sleeping" | "coffee" | "dance" | "done"
            );
            if waking {
                self.set_display("greeting", now);
                self.greeting_until = now + GREETING_SECONDS;
            } else {
                self.set_display(&base, now);
                self.rotation_index = 0;
                self.next_rotate_at = now + WORKING_ROTATE_SECONDS;
            }
        } else if base == "idle" || base == "sleeping" {
            self.greeting_until = 0.0;
            self.rotation_index = 0;
            self.next_rotate_at = 0.0;
            if !matches!(prev_base.as_str(), "idle" | "sleeping" | "coffee" | "dance") {
                self.quiet_since = None;
            }
            self.start_idle_pool(now);
            if prev_base == "done" && self.rng.random() < DANCE_CHANCE {
                self.interlude_until = now + DANCE_SECONDS;
                self.last_interlude = Some("dance".to_string());
                self.set_display("dance", now);
            } else if matches!(self.agent_state.as_str(), "coffee" | "dance")
                && now < self.interlude_until
            {
                // keep the running interlude
            } else {
                self.set_display(&base, now);
            }
        } else {
            // Real activity such as rate-limit coffee.
            self.reset_pool_timers();
            self.set_display(&base, now);
        }

        self.last_frame_at = now;
        self.emit(state);
    }

    pub fn next_frame_delay(&self, now: f64) -> Option<f64> {
        if !self.enabled || self.agent_state == "hidden" {
            return None;
        }
        Some((self.interval - (now - self.last_frame_at)).max(0.0))
    }

    fn update_display(&mut self, now: f64) {
        let base = self.base_state.clone();
        if EVENT_STATES.contains(&base.as_str()) || base == "hidden" {
            self.set_display(&base, now);
            return;
        }

        if WORKING_STATES.contains(&base.as_str()) {
            if self.greeting_until > 0.0 && now < self.greeting_until {
                self.set_display("greeting", now);
                return;
            }
            self.greeting_until = 0.0;
            if base == "working" {
                if now >= self.next_rotate_at {
                    if self.next_rotate_at != 0.0 {
                        self.rotation_index = (self.rotation_index + 1) % WORKING_ROTATION.len();
                    }
                    self.next_rotate_at = now + WORKING_ROTATE_SECONDS;
                }
                let display = WORKING_ROTATION[self.rotation_index];
                self.set_display(display, now);
            } else {
                self.set_display(&base, now);
            }
            return;
        }

        if base == "idle" || base == "sleeping" {
            self.start_idle_pool(now);
            if let Some(quiet) = self.quiet_since {
                if now - quiet >= self.sleep_after {
                    self.set_display("sleeping", now);
                    return;
                }
            }
            if matches!(self.agent_state.as_str(), "coffee" | "dance") {
                if now < self.interlude_until {
                    return;
                }
                self.next_interlude_at = now + self.rng.uniform(IDLE_INTERLUDE_SECONDS.0, IDLE_INTERLUDE_SECONDS.1);
                self.set_display("idle", now);
                return;
            }
            if base == "sleeping" {
                self.set_display("sleeping", now);
                return;
            }
            if now >= self.next_interlude_at {
                let roll = self.rng.random();
                let choice = if self.last_interlude.as_deref() != Some("coffee") && roll < 0.75 {
                    Some("coffee")
                } else if self.last_interlude.as_deref() != Some("dance") && (0.75..0.82).contains(&roll)
                {
                    Some("dance")
                } else {
                    None
                };
                if choice == Some("coffee") {
                    self.interlude_until = now + self.rng.uniform(COFFEE_SECONDS.0, COFFEE_SECONDS.1);
                    self.last_interlude = Some("coffee".to_string());
                    self.set_display("coffee", now);
                    return;
                }
                if choice == Some("dance") {
                    self.interlude_until = now + DANCE_SECONDS;
                    self.last_interlude = Some("dance".to_string());
                    self.set_display("dance", now);
                    return;
                }
                self.next_interlude_at = now + self.rng.uniform(IDLE_INTERLUDE_SECONDS.0, IDLE_INTERLUDE_SECONDS.1);
            }
            self.set_display("idle", now);
            return;
        }

        self.set_display(&base, now);
    }

    pub fn tick(&mut self, now: f64) -> bool {
        if !self.enabled || self.agent_state == "hidden" || self.current.is_none() {
            return false;
        }
        let mut changed = false;
        let previous_display = self.agent_state.clone();
        self.update_display(now);
        if self.agent_state != previous_display {
            changed = true;
        }
        let elapsed = now - self.last_frame_at;
        if elapsed >= self.interval {
            let steps = (elapsed / self.interval) as usize;
            self.frame = (self.frame + steps) % FRAME_COUNT;
            self.last_frame_at = now;
            changed = true;
        }
        if changed {
            let current = self.current.clone().expect("checked above");
            self.emit(&current);
        }
        changed
    }

    pub fn payload(&self, state: &IndicatorState) -> serde_json::Value {
        let css_class = if self.agent_state == "hidden" {
            "hidden".to_string()
        } else {
            format!("{}-{}", self.agent_state, self.frame % FRAME_COUNT)
        };
        serde_json::json!({
            "text": "■",
            "alt": self.agent_state,
            "class": css_class,
            "tooltip": state.tooltip,
            "state": self.agent_state,
            "frame": self.frame % FRAME_COUNT,
            "size": self.size,
            "frame_ms": self.frame_ms,
            "icon_dir": self.icon_dir,
        })
    }

    fn emit(&mut self, state: &IndicatorState) {
        if let Some(parent) = self.state_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let payload = self.payload(state);
        write_json_inplace(&self.state_file, &payload);
    }
}
