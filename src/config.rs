use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct TrafficLightConfig {
    pub enabled: bool,
    pub icon_dir: String,
    pub size: i64,
}

impl Default for TrafficLightConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            icon_dir: "assets/traffic".into(),
            size: 32,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentConfig {
    pub enabled: bool,
    pub icon_dir: String,
    pub size: i64,
    pub frame_ms: i64,
    pub follow: String,
    pub state_map: HashMap<String, String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            icon_dir: "assets/agent".into(),
            size: 32,
            frame_ms: 400,
            follow: "main".into(),
            state_map: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BarConfig {
    pub traffic_light: TrafficLightConfig,
    pub agent: AgentConfig,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            traffic_light: TrafficLightConfig::default(),
            agent: AgentConfig::default(),
        }
    }
}

const AGENT_SIZES: [i64; 4] = [16, 32, 48, 64];

pub fn config_path() -> PathBuf {
    if let Ok(override_path) = std::env::var("BEEP_BOOP_BAR_CONFIG") {
        if !override_path.is_empty() {
            return PathBuf::from(override_path);
        }
    }
    let base = match std::env::var("XDG_CONFIG_HOME") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home_dir().join(".config"),
    };
    base.join("beep-boop-bar").join("config.json")
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn as_bool(value: &serde_json::Value, fallback: bool) -> bool {
    value.as_bool().unwrap_or(fallback)
}

fn as_int(value: &serde_json::Value, fallback: i64) -> i64 {
    if value.is_boolean() {
        return fallback;
    }
    if let Some(n) = value.as_i64() {
        return n;
    }
    if let Some(n) = value.as_u64() {
        return n as i64;
    }
    if let Some(f) = value.as_f64() {
        return f as i64;
    }
    fallback
}

fn merged_section(defaults: &serde_json::Value, raw: Option<&serde_json::Value>) -> serde_json::Value {
    let mut merged = defaults.clone();
    if let Some(serde_json::Value::Object(map)) = raw {
        if let Some(obj) = merged.as_object_mut() {
            for (key, value) in map {
                if obj.contains_key(key) {
                    obj.insert(key.clone(), value.clone());
                }
            }
        }
    }
    merged
}

pub fn parse_config(raw: &serde_json::Value) -> BarConfig {
    let defaults = serde_json::json!({
        "traffic_light": {"enabled": true, "icon_dir": "assets/traffic", "size": 32},
        "agent": {"enabled": false, "icon_dir": "assets/agent", "size": 32,
                  "frame_ms": 400, "follow": "main", "state_map": {}},
    });
    let empty = serde_json::Value::Null;
    let raw_obj = if raw.is_object() { raw } else { &empty };

    let traffic_raw = merged_section(&defaults["traffic_light"], raw_obj.get("traffic_light"));
    let agent_raw = merged_section(&defaults["agent"], raw_obj.get("agent"));

    let traffic = TrafficLightConfig {
        enabled: as_bool(&traffic_raw["enabled"], true),
        icon_dir: traffic_raw["icon_dir"].as_str().unwrap_or("assets/traffic").to_string(),
        size: (1i64).max(as_int(&traffic_raw["size"], 32)),
    };

    let mut size = as_int(&agent_raw["size"], 32);
    if !AGENT_SIZES.contains(&size) {
        size = AGENT_SIZES
            .iter()
            .copied()
            .min_by_key(|candidate| (candidate - size).abs())
            .unwrap_or(32);
    }
    let frame_ms = (100i64).max((2000i64).min(as_int(&agent_raw["frame_ms"], 400)));
    let mut state_map = HashMap::new();
    if let Some(map) = agent_raw.get("state_map").and_then(|v| v.as_object()) {
        for (key, value) in map {
            let k = key.as_str();
            if let Some(v) = value.as_str() {
                if !k.is_empty() && !v.is_empty() {
                    state_map.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
    let follow_raw = agent_raw.get("follow");
    let follow = match follow_raw.and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => "main".to_string(),
    };
    let agent = AgentConfig {
        enabled: as_bool(&agent_raw["enabled"], false),
        icon_dir: agent_raw["icon_dir"].as_str().unwrap_or("assets/agent").to_string(),
        size,
        frame_ms,
        follow,
        state_map,
    };
    BarConfig {
        traffic_light: traffic,
        agent,
    }
}

pub fn load_config(path: Option<PathBuf>) -> BarConfig {
    let path = path.unwrap_or_else(config_path);
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(raw) if raw.is_object() => parse_config(&raw),
            _ => BarConfig::default(),
        },
        Err(_) => BarConfig::default(),
    }
}

pub fn state_dir() -> PathBuf {
    let base = match std::env::var("XDG_STATE_HOME") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home_dir().join(".local/state"),
    };
    base.join("pixel-traffic-light")
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerConfig {
    pub hostname: String,
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            hostname: "127.0.0.1".into(),
            port: 4096,
        }
    }
}

impl ServerConfig {
    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.hostname, self.port)
    }

    pub fn from_env() -> Self {
        let config_path = home_dir().join(".config/opencode/opencode.json");
        let mut config = ServerConfig::default();
        if let Ok(text) = fs::read_to_string(&config_path) {
            if let Ok(payload) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(server) = payload.get("server") {
                    if let Some(h) = server.get("hostname").and_then(|v| v.as_str()) {
                        config.hostname = h.to_string();
                    }
                    if let Some(p) = server.get("port").and_then(|v| v.as_u64()) {
                        if p <= u16::MAX as u64 {
                            config.port = p as u16;
                        }
                    }
                }
            }
        }
        config
    }
}
