use std::fs;
use std::path::PathBuf;

use crate::config::state_dir;
use crate::state::{hidden, WAYBAR_PLACEHOLDER};

pub fn payload_from(path: PathBuf, repair_hidden: bool) -> serde_json::Value {
    let mut payload = match fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
    {
        Some(value) if value.is_object() => value,
        _ => {
            let mut value = hidden().payload();
            if repair_hidden {
                value["class"] = serde_json::json!("hidden");
            }
            value
        }
    };
    let text_is_blank = payload
        .get("text")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if text_is_blank {
        payload["text"] = serde_json::json!(WAYBAR_PLACEHOLDER);
    }
    payload
}

pub fn waybar_status() {
    let payload = payload_from(state_dir().join("state.json"), false);
    println!("{}", payload);
}

pub fn waybar_agent() {
    let payload = payload_from(state_dir().join("agent.json"), true);
    println!("{}", payload);
}
