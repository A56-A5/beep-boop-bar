use std::path::PathBuf;

use crate::render::write_svg;
use crate::state::{write_json_inplace, IndicatorState};

pub struct TrafficLightIcon {
    state_file: PathBuf,
    svg_file: PathBuf,
    enabled: bool,
}

impl TrafficLightIcon {
    pub fn new(state_file: PathBuf, svg_file: PathBuf, enabled: bool) -> Self {
        Self {
            state_file,
            svg_file,
            enabled,
        }
    }

    pub fn write(&mut self, state: &IndicatorState) -> bool {
        if !self.enabled {
            let payload = serde_json::json!({
                "text": "■",
                "alt": "hidden",
                "class": "hidden",
                "tooltip": "",
            });
            write_json_inplace(&self.state_file, &payload);
            return false;
        }
        if !state.colors.is_empty() {
            let refs: Vec<&str> = state.colors.iter().map(String::as_str).collect();
            write_svg(&self.svg_file, &refs);
        }
        write_json_inplace(&self.state_file, &state.payload());
        true
    }
}
