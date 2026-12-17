#!/usr/bin/env python3

from __future__ import annotations

import json
import os
from dataclasses import dataclass, field
from pathlib import Path


DEFAULT_CONFIG = {
    "traffic_light": {
        "enabled": True,
        "icon_dir": "assets/traffic",
        "size": 32,
    },
    "agent": {
        "enabled": False,
        "icon_dir": "assets/agent",
        "size": 32,
        "frame_ms": 400,
        "follow": "main",
        "state_map": {},
    },
}
AGENT_SIZES = (16, 32, 48, 64)


@dataclass(frozen=True)
class TrafficLightConfig:
    enabled: bool = True
    icon_dir: str = "assets/traffic"
    size: int = 32


@dataclass(frozen=True)
class AgentConfig:
    enabled: bool = False
    icon_dir: str = "assets/agent"
    size: int = 32
    frame_ms: int = 400
    follow: str = "main"
    state_map: dict[str, str] = field(default_factory=dict)


@dataclass(frozen=True)
class BarConfig:
    traffic_light: TrafficLightConfig
    agent: AgentConfig


def default_config() -> BarConfig:
    return BarConfig(TrafficLightConfig(), AgentConfig())


def config_path() -> Path:
    override = os.environ.get("BEEP_BOOP_BAR_CONFIG")
    if override:
        return Path(override).expanduser()
    config_home = os.environ.get("XDG_CONFIG_HOME")
    base = Path(config_home).expanduser() if config_home else Path.home() / ".config"
    return base / "beep-boop-bar" / "config.json"


def _merge_section(defaults: dict, raw: object) -> dict:
    merged = dict(defaults)
    if isinstance(raw, dict):
        for key, value in raw.items():
            if key in merged:
                merged[key] = value
    return merged


def _as_bool(value: object, fallback: bool) -> bool:
    return value if isinstance(value, bool) else fallback


def _as_int(value: object, fallback: int) -> int:
    if isinstance(value, bool):
        return fallback
    try:
        return int(value)
    except (TypeError, ValueError):
        return fallback


def parse_config(raw: dict) -> BarConfig:
    traffic_raw = _merge_section(DEFAULT_CONFIG["traffic_light"], raw.get("traffic_light"))
    agent_raw = _merge_section(DEFAULT_CONFIG["agent"], raw.get("agent"))

    traffic = TrafficLightConfig(
        enabled=_as_bool(traffic_raw["enabled"], True),
        icon_dir=str(traffic_raw["icon_dir"]),
        size=max(1, _as_int(traffic_raw["size"], 32)),
    )

    size = _as_int(agent_raw["size"], 32)
    if size not in AGENT_SIZES:
        size = min(AGENT_SIZES, key=lambda candidate: abs(candidate - size))
    frame_ms = max(100, min(2000, _as_int(agent_raw["frame_ms"], 400)))
    raw_map = agent_raw.get("state_map")
    state_map = {
        str(key): str(value)
        for key, value in raw_map.items()
        if isinstance(raw_map, dict) and key and value
    }
    agent = AgentConfig(
        enabled=_as_bool(agent_raw["enabled"], False),
        icon_dir=str(agent_raw["icon_dir"]),
        size=size,
        frame_ms=frame_ms,
        follow=str(agent_raw["follow"] or "main"),
        state_map=state_map,
    )
    return BarConfig(traffic_light=traffic, agent=agent)


def load_config(path: Path | None = None) -> BarConfig:
    path = path or config_path()
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except (FileNotFoundError, json.JSONDecodeError, OSError):
        return default_config()
    if not isinstance(raw, dict):
        return default_config()
    return parse_config(raw)
