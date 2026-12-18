#!/usr/bin/env python3

from __future__ import annotations

import os
import signal
import subprocess
from dataclasses import dataclass
from pathlib import Path

from agent_icon import COLOR_TO_STATE, STATE_PRIORITY, AgentIcon
from config import BarConfig, default_config
from traffic_icon import TrafficLightIcon


WAYBAR_SIGNAL = 11
WAYBAR_PLACEHOLDER = "■"

STATE_META = {
    "working": ("OpenCode is working", "working", "working"),
    "idle": ("Idle — ready for a new prompt", "idle", "idle"),
    "waiting": ("Waiting for your input", "waiting", "waiting"),
    "done": ("Done — finished working", "done", "done"),
    "error": ("OpenCode hit an error", "error", "error"),
    "thinking": ("Thinking…", "thinking", "thinking"),
    "reading": ("Reading files…", "reading", "reading"),
    "writing": ("Writing files…", "writing", "writing"),
    "using-tool": ("Using a tool…", "using-tool", "using-tool"),
    "running-commands": ("Running commands…", "running-commands", "running-commands"),
    "testing": ("Running tests…", "testing", "testing"),
    "walking": ("Fetching…", "walking", "walking"),
    "greeting": ("Hi!", "greeting", "greeting"),
    "coffee": ("On a break…", "coffee", "coffee"),
    "dance": ("Celebrating!", "dance", "dance"),
    "buffering": ("Loading…", "buffering", "buffering"),
    "deploy": ("Deploying…", "deploy", "deploy"),
    "sleeping": ("Sleeping…", "sleeping", "sleeping"),
}
SINGLE_TOOLTIPS = {state: meta[0] for state, meta in STATE_META.items()}
SINGLE_TOOLTIPS.update({"red": STATE_META["working"][0], "yellow": STATE_META["waiting"][0], "green": STATE_META["idle"][0]})
SINGLE_ALT = {state: meta[1] for state, meta in STATE_META.items()}
SINGLE_ALT.update({"red": "working", "yellow": "waiting", "green": "idle"})
STATE_LABELS = tuple((state, meta[2]) for state, meta in STATE_META.items()) + (
    ("red", "working"),
    ("yellow", "waiting"),
    ("green", "idle"),
)
PRIORITY = dict(STATE_PRIORITY)
PRIORITY.update({"red": 60, "yellow": 95, "green": 20})


@dataclass(frozen=True)
class IndicatorState:
    colors: tuple[str, ...]
    tooltip: str
    alt: str

    @classmethod
    def from_colors(cls, colors: tuple[str, ...]) -> "IndicatorState":
        colors = tuple(colors)
        if not colors:
            return HIDDEN
        if len(colors) == 1:
            color = colors[0]
            return cls((color,), SINGLE_TOOLTIPS[color], SINGLE_ALT[color])

        counts: dict[str, int] = {}
        for color in colors:
            counts[color] = counts.get(color, 0) + 1
        breakdown = ", ".join(
            f"{counts[color]} {label}"
            for color, label in STATE_LABELS
            if counts.get(color)
        )
        alt = "mixed" if len(counts) > 1 else colors[0]
        return cls(colors, f"{len(colors)} OpenCode instances: {breakdown}", alt)

    @property
    def color(self) -> str:
        if not self.colors:
            return "hidden"
        return max(self.colors, key=lambda color: PRIORITY.get(color, 0))

    def payload(self) -> dict[str, object]:
        return {
            # Waybar drops the widget when custom module text is empty.
            "text": WAYBAR_PLACEHOLDER,
            "alt": self.alt,
            "class": self.color,
            "tooltip": self.tooltip,
        }


GREEN = IndicatorState.from_colors(("green",))
YELLOW = IndicatorState.from_colors(("yellow",))
RED = IndicatorState.from_colors(("red",))
HIDDEN = IndicatorState((), "", "hidden")


class StateManager:
    def __init__(self, state_file: Path, config: BarConfig | None = None) -> None:
        self.state_file = state_file
        self.state_file.parent.mkdir(parents=True, exist_ok=True)
        config = config or default_config()
        self.config = config
        self.traffic_light = TrafficLightIcon(
            state_file,
            state_file.parent / "indicator.svg",
            enabled=config.traffic_light.enabled,
        )
        self.agent = AgentIcon(
            state_file.parent / "agent.json",
            enabled=config.agent.enabled,
            frame_ms=config.agent.frame_ms,
            size=config.agent.size,
            icon_dir=config.agent.icon_dir,
            state_map=config.agent.state_map,
        )
        self._current: IndicatorState | None = None

    def write(self, state: IndicatorState, *, force: bool = False) -> None:
        if not force and state == self._current:
            return

        self._current = state
        traffic_written = self.traffic_light.write(state)
        self.agent.set_state(state)
        if traffic_written or self.config.agent.enabled:
            self._signal_waybar()

    def next_frame_delay(self) -> float | None:
        return self.agent.next_frame_delay()

    def tick(self) -> None:
        if self.agent.tick():
            self._signal_waybar()

    @staticmethod
    def _signal_waybar() -> None:
        try:
            subprocess.run(["pkill", f"-RTMIN+{WAYBAR_SIGNAL}", "waybar"], check=False)
            return
        except OSError:
            pass
        sig = getattr(signal, "SIGRTMIN", None)
        if sig is None:
            return
        for entry in Path("/proc").iterdir():
            if not entry.name.isdigit():
                continue
            try:
                comm = (entry / "comm").read_text(encoding="utf-8").strip()
                if comm == "waybar":
                    os.kill(int(entry.name), sig + WAYBAR_SIGNAL)
            except (OSError, ValueError):
                continue
