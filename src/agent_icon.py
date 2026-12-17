#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import tempfile
import time
from pathlib import Path


FRAME_COUNT = 4
STATE_PRIORITY = {
    "error": 5,
    "waiting": 4,
    "working": 3,
    "done": 2,
    "idle": 1,
}
COLOR_TO_STATE = {
    "red": "working",
    "yellow": "waiting",
    "green": "idle",
}


def resolve_agent_state(colors: tuple[str, ...]) -> str:
    if not colors:
        return "hidden"
    states = [
        color if color in STATE_PRIORITY else COLOR_TO_STATE.get(color, "idle")
        for color in colors
    ]
    return max(states, key=lambda state: STATE_PRIORITY.get(state, 0))


class AgentIcon:
    def __init__(
        self,
        state_file: Path,
        enabled: bool = False,
        frame_ms: int = 400,
        size: int = 32,
        icon_dir: str = "assets/icons",
    ) -> None:
        self.state_file = state_file
        self.enabled = enabled
        self.frame_ms = frame_ms
        self.interval = frame_ms / 1000.0
        self.size = size
        self.icon_dir = icon_dir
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
        self.agent_state = resolve_agent_state(state.colors)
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
        temp_fd, temp_path = tempfile.mkstemp(prefix="agent-", suffix=".json", dir=self.state_file.parent)
        try:
            with os.fdopen(temp_fd, "w", encoding="utf-8") as handle:
                json.dump(payload, handle)
                handle.write("\n")
            os.replace(temp_path, self.state_file)
        finally:
            if os.path.exists(temp_path):
                os.unlink(temp_path)
