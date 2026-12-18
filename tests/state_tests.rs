use std::collections::HashMap;
use std::path::PathBuf;

use beep_boop_bar::agent::{resolve_agent_state, AgentIcon, Rng};
use beep_boop_bar::config::{parse_config, AgentConfig, BarConfig, TrafficLightConfig};
use beep_boop_bar::state::{
    green, hidden, red, yellow, IndicatorState, StateManager, WAYBAR_PLACEHOLDER,
};
use beep_boop_bar::waybar::payload_from;

struct FixedRng {
    roll: f64,
}

impl FixedRng {
    fn new(roll: f64) -> Self {
        Self { roll }
    }
}

impl Rng for FixedRng {
    fn uniform(&mut self, low: f64, _high: f64) -> f64 {
        low
    }

    fn random(&mut self) -> f64 {
        self.roll
    }
}

fn make_icon(dir: &str, roll: f64) -> AgentIcon {
    let mut icon = AgentIcon::new(
        PathBuf::from(dir).join("agent.json"),
        true,
        400,
        32,
        "assets/agent".into(),
        HashMap::new(),
    );
    icon.rng = Box::new(FixedRng::new(roll));
    icon
}

// ---------- Waybar payload ----------

#[test]
fn indicator_payload_never_uses_empty_text() {
    for state in [green(), yellow(), red()] {
        let payload = state.payload();
        let text = payload["text"].as_str().unwrap();
        assert!(!text.trim().is_empty(), "empty text for {}", state.color());
    }
}

#[test]
fn waybar_module_default_output_has_visible_placeholder() {
    let dir = tempfile_dir("waybar-default");
    let payload = payload_from(dir.join("state.json"), false);
    assert!(!payload["text"].as_str().unwrap().trim().is_empty());
    assert_eq!(payload["class"], "hidden");
}

#[test]
fn waybar_module_repairs_legacy_empty_text_state() {
    let dir = tempfile_dir("waybar-repair");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("state.json"),
        r#"{"text": "", "alt": "working", "class": "red", "tooltip": "OpenCode is working"}"#,
    )
    .unwrap();
    let payload = payload_from(dir.join("state.json"), false);
    assert!(!payload["text"].as_str().unwrap().trim().is_empty());
    assert_eq!(payload["text"].as_str().unwrap(), WAYBAR_PLACEHOLDER);
    assert_eq!(payload["class"], "red");
}

#[test]
fn waybar_agent_module_hidden_fallback() {
    let dir = tempfile_dir("waybar-agent");
    let payload = payload_from(dir.join("agent.json"), true);
    assert_eq!(payload["class"], "hidden");
    assert!(!payload["text"].as_str().unwrap().trim().is_empty());
}

// ---------- Segment state ----------

#[test]
fn single_color_maps_to_agent_state() {
    let empty = HashMap::new();
    assert_eq!(resolve_agent_state(&["green".into()], &empty), "idle");
    assert_eq!(resolve_agent_state(&["yellow".into()], &empty), "waiting");
    assert_eq!(resolve_agent_state(&["red".into()], &empty), "working");
}

#[test]
fn agent_state_priority() {
    let empty = HashMap::new();
    let colors = |items: &[&str]| -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    };
    assert_eq!(resolve_agent_state(&colors(&["red", "yellow"]), &empty), "waiting");
    assert_eq!(
        resolve_agent_state(&colors(&["idle", "red", "error"]), &empty),
        "error"
    );
    assert_eq!(resolve_agent_state(&colors(&["done", "idle"]), &empty), "done");
    assert_eq!(resolve_agent_state(&colors(&["error", "yellow"]), &empty), "error");
    assert_eq!(resolve_agent_state(&colors(&["done"]), &empty), "done");
    let mut map = HashMap::new();
    map.insert("red".to_string(), "thinking".to_string());
    assert_eq!(resolve_agent_state(&colors(&["red"]), &map), "thinking");
    assert_eq!(
        resolve_agent_state(&colors(&["done", "coffee"]), &empty),
        "coffee"
    );
}

#[test]
fn state_keeps_all_segment_colors() {
    let state = IndicatorState::from_colors(["red", "green"]);
    assert_eq!(state.colors, vec!["red", "green"]);
    assert_eq!(state.color(), "red");
    assert!(state.tooltip.contains("2 OpenCode instances"));
}

#[test]
fn empty_state_is_hidden() {
    let state = IndicatorState::from_colors(Vec::<String>::new());
    assert_eq!(state, hidden());
    assert_eq!(state.payload()["class"], "hidden");
}

#[test]
fn icon_frames_exist_for_every_state() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let frames_dir = root.join("assets/agent/frames");
    let animated_dir = root.join("assets/agent/animated");
    let states = [
        "working",
        "idle",
        "waiting",
        "done",
        "error",
        "thinking",
        "reading",
        "writing",
        "using-tool",
        "running-commands",
        "testing",
        "walking",
        "greeting",
        "coffee",
        "dance",
        "buffering",
        "deploy",
        "sleeping",
    ];
    for state in states {
        assert!(
            animated_dir.join(format!("{}.svg", state)).is_file(),
            "missing animated/{}.svg",
            state
        );
        for frame in 0..4 {
            let path = frames_dir.join(format!("{}-{}.svg", state, frame));
            assert!(path.is_file(), "missing frames/{}-{}.svg", state, frame);
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains(r#"shape-rendering="crispEdges""#));
        }
    }
    let count = std::fs::read_dir(&frames_dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with("-0.svg"))
        .count();
    assert_eq!(count, states.len());
}

// ---------- Config ----------

#[test]
fn defaults_match_modes_guide() {
    let config = parse_config(&serde_json::json!({}));
    assert!(config.traffic_light.enabled);
    assert!(!config.agent.enabled);
    assert_eq!(config.agent.frame_ms, 400);
}

#[test]
fn all_four_combinations_parse() {
    for traffic in [true, false] {
        for agent in [true, false] {
            let config = parse_config(
                &serde_json::json!({
                    "traffic_light": {"enabled": traffic},
                    "agent": {"enabled": agent},
                }),
            );
            assert_eq!(config.traffic_light.enabled, traffic);
            assert_eq!(config.agent.enabled, agent);
        }
    }
}

#[test]
fn config_reads_state_map() {
    let config = parse_config(
        &serde_json::json!({"agent": {"state_map": {"red": "writing", "green": "sleeping"}}}),
    );
    assert_eq!(
        config.agent.state_map.get("red").map(String::as_str),
        Some("writing")
    );
    assert_eq!(
        config.agent.state_map.get("green").map(String::as_str),
        Some("sleeping")
    );
}

#[test]
fn config_clamps_agent_values() {
    let config = parse_config(&serde_json::json!({"agent": {"size": 30, "frame_ms": 50}}));
    assert_eq!(config.agent.size, 32);
    assert_eq!(config.agent.frame_ms, 100);
}

#[test]
fn manager_writes_independent_outputs() {
    let dir = tempfile_dir("manager-independent");
    let state_file = dir.join("state.json");
    let config = BarConfig {
        traffic_light: TrafficLightConfig::default(),
        agent: AgentConfig {
            enabled: true,
            ..AgentConfig::default()
        },
    };
    let mut manager = StateManager::new(state_file.clone(), config);
    manager.write(&red(), false);
    let traffic: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&state_file).unwrap()).unwrap();
    let agent: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("agent.json")).unwrap()).unwrap();
    assert_eq!(traffic["class"], "red");
    assert_eq!(agent["class"], "greeting-0");
    assert!(dir.join("indicator.svg").is_file());
}

#[test]
fn disabled_features_write_hidden_payloads() {
    let dir = tempfile_dir("manager-disabled");
    let state_file = dir.join("state.json");
    let config = BarConfig {
        traffic_light: TrafficLightConfig {
            enabled: false,
            ..TrafficLightConfig::default()
        },
        agent: AgentConfig {
            enabled: false,
            ..AgentConfig::default()
        },
    };
    let mut manager = StateManager::new(state_file.clone(), config);
    manager.write(&red(), false);
    let traffic: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&state_file).unwrap()).unwrap();
    let agent: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("agent.json")).unwrap()).unwrap();
    assert_eq!(traffic["class"], "hidden");
    assert_eq!(agent["class"], "hidden");
}

// ---------- Agent state machine ----------

#[test]
fn session_start_greets_then_works() {
    let dir = tempfile_dir("agent-greet");
    let mut icon = make_icon(&dir.to_string_lossy(), 0.1);
    icon.set_state(&red(), 100.0);
    assert_eq!(icon.agent_state, "greeting");
    icon.tick(102.0);
    assert_eq!(icon.agent_state, "working");
}

#[test]
fn generic_working_rotates_variants() {
    let dir = tempfile_dir("agent-rotate");
    let mut icon = make_icon(&dir.to_string_lossy(), 0.1);
    icon.set_state(&red(), 100.0);
    icon.tick(102.0);
    icon.tick(107.0);
    assert_eq!(icon.agent_state, "thinking");
}

#[test]
fn idle_coffee_interlude_then_back_to_idle() {
    let dir = tempfile_dir("agent-coffee");
    let mut icon = make_icon(&dir.to_string_lossy(), 0.1);
    icon.set_state(&green(), 100.0);
    icon.next_interlude_at = 101.0;
    icon.tick(102.0);
    assert_eq!(icon.agent_state, "coffee");
    icon.tick(120.0);
    assert_eq!(icon.agent_state, "idle");
}

#[test]
fn idle_never_repeats_same_interlude() {
    let dir = tempfile_dir("agent-norepeat");
    let mut icon = make_icon(&dir.to_string_lossy(), 0.81);
    icon.set_state(&green(), 100.0);
    icon.last_interlude = Some("coffee".into());
    icon.next_interlude_at = 101.0;
    icon.tick(102.0);
    assert_eq!(icon.agent_state, "dance");
}

#[test]
fn idle_falls_asleep_and_wakes_with_greeting() {
    let dir = tempfile_dir("agent-sleep");
    let mut icon = make_icon(&dir.to_string_lossy(), 0.1);
    icon.set_state(&green(), 100.0);
    icon.sleep_after = 10.0;
    icon.tick(115.0);
    assert_eq!(icon.agent_state, "sleeping");
    icon.set_state(&red(), 120.0);
    assert_eq!(icon.agent_state, "greeting");
}

#[test]
fn dance_may_follow_done_without_interrupting_it() {
    let dir = tempfile_dir("agent-dance");
    let mut icon = make_icon(&dir.to_string_lossy(), 0.1);
    icon.set_state(&green(), 100.0);
    icon.set_state(&IndicatorState::from_colors(["done"]), 100.0);
    assert_eq!(icon.agent_state, "done");
    icon.tick(105.0);
    assert_eq!(icon.agent_state, "done");
    icon.set_state(&green(), 110.0);
    assert_eq!(icon.agent_state, "dance");
}

#[test]
fn events_ignore_idle_timers() {
    let dir = tempfile_dir("agent-events");
    let mut icon = make_icon(&dir.to_string_lossy(), 0.1);
    icon.set_state(&IndicatorState::from_colors(["error"]), 100.0);
    icon.tick(5000.0);
    assert_eq!(icon.agent_state, "error");
}

fn tempfile_dir(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "bbbar-test-{}-{}-{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&base).unwrap();
    base
}
