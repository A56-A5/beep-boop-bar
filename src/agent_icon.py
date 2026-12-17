#!/usr/bin/env python3

from __future__ import annotations

import json
import random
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
EVENT_STATES = {"error", "waiting", "done"}
WORKING_STATES = {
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
}
WORKING_ROTATION = ("working", "thinking", "reading", "writing")
WORKING_ROTATE_SECONDS = 4.0
GREETING_SECONDS = 1.6
COFFEE_SECONDS = (5.0, 10.0)
IDLE_INTERLUDE_SECONDS = (25.0, 55.0)
SLEEP_SECONDS = (600.0, 900.0)
DANCE_CHANCE = 0.3
DANCE_SECONDS = 2.4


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
        self.base_state = "hidden"
        self._last_frame_at = 0.0
        self._current = None
        self._rng = random.Random()

        self._greeting_until = 0.0
        self._rotation_index = 0
        self._next_rotate_at = 0.0
        self._quiet_since: float | None = None
        self._sleep_after = 0.0
        self._next_interlude_at = 0.0
        self._interlude_until = 0.0
        self._last_interlude: str | None = None

    def _reset_pool_timers(self) -> None:
        self._greeting_until = 0.0
        self._rotation_index = 0
        self._next_rotate_at = 0.0
        self._quiet_since = None
        self._sleep_after = 0.0
        self._next_interlude_at = 0.0
        self._interlude_until = 0.0

    def _start_idle_pool(self, now: float) -> None:
        if self._quiet_since is None:
            self._quiet_since = now
            self._sleep_after = self._rng.uniform(*SLEEP_SECONDS)
            self._next_interlude_at = now + self._rng.uniform(*IDLE_INTERLUDE_SECONDS)

    def _set_display(self, state_name: str, now: float) -> None:
        if state_name != self.agent_state:
            self.agent_state = state_name
            self.frame = 0
            self._last_frame_at = now

    def set_state(self, state) -> None:
        if not self.enabled:
            if state == self._current:
                return
            self._current = state
            self.agent_state = "hidden"
            self.base_state = "hidden"
            self._emit(state)
            return
        if state == self._current:
            return

        prev_base = self.base_state
        self._current = state
        base = resolve_agent_state(state.colors, self.state_map)
        self.base_state = base
        now = time.monotonic()

        if base == "hidden":
            self._reset_pool_timers()
            self._set_display("hidden", now)
        elif base in EVENT_STATES:
            self._reset_pool_timers()
            self._set_display(base, now)
        elif base in WORKING_STATES:
            self._reset_pool_timers()
            waking = prev_base in ("hidden", "idle", "sleeping", "coffee", "dance", "done")
            if waking:
                self._set_display("greeting", now)
                self._greeting_until = now + GREETING_SECONDS
            else:
                self._set_display(base, now)
                self._rotation_index = 0
                self._next_rotate_at = now + WORKING_ROTATE_SECONDS
        elif base in ("idle", "sleeping"):
            self._greeting_until = 0.0
            self._rotation_index = 0
            self._next_rotate_at = 0.0
            if prev_base not in ("idle", "sleeping", "coffee", "dance"):
                self._quiet_since = None
            self._start_idle_pool(now)
            if prev_base == "done" and self._rng.random() < DANCE_CHANCE:
                self._interlude_until = now + DANCE_SECONDS
                self._last_interlude = "dance"
                self._set_display("dance", now)
            elif self.agent_state in ("coffee", "dance") and now < self._interlude_until:
                pass
            else:
                self._set_display(base, now)
        else:
            # Real activity such as rate-limit coffee.
            self._reset_pool_timers()
            self._set_display(base, now)

        self._last_frame_at = now
        self._emit(state)

    def next_frame_delay(self) -> float | None:
        if not self.enabled or self.agent_state == "hidden":
            return None
        return max(0.0, self.interval - (time.monotonic() - self._last_frame_at))

    def _update_display(self, now: float) -> None:
        base = self.base_state
        if base in EVENT_STATES or base == "hidden":
            self._set_display(base, now)
            return

        if base in WORKING_STATES:
            if self._greeting_until and now < self._greeting_until:
                self._set_display("greeting", now)
                return
            self._greeting_until = 0.0
            if base == "working":
                if now >= self._next_rotate_at:
                    if self._next_rotate_at:
                        self._rotation_index = (self._rotation_index + 1) % len(WORKING_ROTATION)
                    self._next_rotate_at = now + WORKING_ROTATE_SECONDS
                self._set_display(WORKING_ROTATION[self._rotation_index], now)
            else:
                self._set_display(base, now)
            return

        if base in ("idle", "sleeping"):
            self._start_idle_pool(now)
            if self._quiet_since is not None and now - self._quiet_since >= self._sleep_after:
                self._set_display("sleeping", now)
                return
            if self.agent_state in ("coffee", "dance"):
                if now < self._interlude_until:
                    return
                self._next_interlude_at = now + self._rng.uniform(*IDLE_INTERLUDE_SECONDS)
                self._set_display("idle", now)
                return
            if base == "sleeping":
                self._set_display("sleeping", now)
                return
            if now >= self._next_interlude_at:
                roll = self._rng.random()
                if self._last_interlude != "coffee" and roll < 0.75:
                    choice = "coffee"
                elif self._last_interlude != "dance" and 0.75 <= roll < 0.82:
                    choice = "dance"
                else:
                    choice = None
                if choice == "coffee":
                    self._interlude_until = now + self._rng.uniform(*COFFEE_SECONDS)
                    self._last_interlude = "coffee"
                    self._set_display("coffee", now)
                    return
                if choice == "dance":
                    self._interlude_until = now + DANCE_SECONDS
                    self._last_interlude = "dance"
                    self._set_display("dance", now)
                    return
                self._next_interlude_at = now + self._rng.uniform(*IDLE_INTERLUDE_SECONDS)
            self._set_display("idle", now)
            return

        self._set_display(base, now)

    def tick(self) -> bool:
        if not self.enabled or self.agent_state == "hidden" or self._current is None:
            return False
        now = time.monotonic()
        changed = False
        previous_display = self.agent_state
        self._update_display(now)
        if self.agent_state != previous_display:
            changed = True
        elapsed = now - self._last_frame_at
        if elapsed >= self.interval:
            steps = int(elapsed / self.interval)
            self.frame = (self.frame + steps) % FRAME_COUNT
            self._last_frame_at = now
            changed = True
        if changed:
            self._emit(self._current)
        return changed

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
