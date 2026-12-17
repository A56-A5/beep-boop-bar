#!/usr/bin/env python3

from __future__ import annotations

import json
import time
from pathlib import Path


FRAME_COUNT = 4
STATE_PRIORITY = {
    "error": 100,
    "waiting": 95,
    "running-commands": 90,
    "using-tool": 85,
    "testing": 80,
    "writing": 75,
    "reading": 70,
    "thinking": 65,
    "working": 60,
    "walking": 55,
    "greeting": 50,
    "buffering": 45,
    "deploy": 40,
    "coffee": 35,
    "dance": 34,
    "done": 30,
    "idle": 20,
    "sleeping": 10,
}
COLOR_TO_STATE = {
    "red": "working",
    "yellow": "waiting",
    "green": "idle",
}


def resolve_agent_state(colors: tuple[str, ...], state_map: dict[str, str] | None = None) -> str:
    if not colors:
        return "hidden"
    state_map = state_map or {}
    states = []
    for color in colors:
        state = color if color in STATE_PRIORITY else COLOR_TO_STATE.get(color, "idle")
        state = state_map.get(color, state_map.get(state, state))
        if state not in STATE_PRIORITY:
            state = "idle"
        states.append(state)
    return max(states, key=lambda state: STATE_PRIORITY.get(state, 0))


class AgentIcon:
    def __init__(
        self,
        state_file: Path,
        enabled: bool = False,
        frame_ms: int = 400,
        size: int = 32,
        icon_dir: str = "assets/agent",
        state_map: dict[str, str] | None = None,
    ) -> None:
        self.state_file = state_file
        self.enabled = enabled
        self.frame_ms = frame_ms
        self.interval = frame_ms / 1000.0
        self.size = size
        self.icon_dir = icon_dir
        self.state_map = state_map or {}
        self.frame = 0
        self.agent_state = "hidden"
        self._last_frame_at = 0.0
        self._current = None

    def set_state(self, state) -> None:
        if not self.enabled:
            if state == self._current:
                return
            self._current = state
            self.agent_state = "hidden"
            self._emit(state)
            return
        if state == self._current:
            return
        self._current = state
        self.agent_state = resolve_agent_state(state.colors, self.state_map)
        self.frame = 0
        self._last_frame_at = time.monotonic()
        self._emit(state)

    def next_frame_delay(self) -> float | None:
        if not self.enabled or self.agent_state == "hidden":
            return None
        return max(0.0, self.interval - (time.monotonic() - self._last_frame_at))

    def tick(self) -> bool:
        if not self.enabled or self.agent_state == "hidden" or self._current is None:
            return False
        elapsed = time.monotonic() - self._last_frame_at
        if elapsed < self.interval:
            return False
        steps = int(elapsed / self.interval)
        self.frame = (self.frame + steps) % FRAME_COUNT
        self._last_frame_at = time.monotonic()
        self._emit(self._current)
        return True

    def payload(self, state) -> dict[str, object]:
        if self.agent_state == "hidden":
            css_class = "hidden"
        else:
            css_class = f"{self.agent_state}-{self.frame % FRAME_COUNT}"
        return {
            "text": "■",
            "alt": self.agent_state,
            "class": css_class,
            "tooltip": state.tooltip,
            "state": self.agent_state,
            "frame": self.frame % FRAME_COUNT,
            "size": self.size,
            "frame_ms": self.frame_ms,
            "icon_dir": self.icon_dir,
        }

    def _emit(self, state) -> None:
        self.state_file.parent.mkdir(parents=True, exist_ok=True)
        payload = self.payload(state)
        self.state_file.write_text(json.dumps(payload) + "\n", encoding="utf-8")
