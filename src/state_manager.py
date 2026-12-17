#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import subprocess
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path


WAYBAR_SIGNAL = 11
WAYBAR_PLACEHOLDER = "■"
FRAME_COUNT = 4
FRAME_INTERVAL = 0.4

SINGLE_TOOLTIPS = {
    "green": "Ready for a new prompt",
    "yellow": "Waiting for your input",
    "red": "OpenCode is working",
}
ICON_STATE = {
    "green": "idle",
    "yellow": "waiting",
    "red": "working",
}
SINGLE_ALT = {
    "green": "ready",
    "yellow": "waiting",
    "red": "working",
}
STATE_LABELS = (("red", "working"), ("yellow", "waiting"), ("green", "ready"))
PRIORITY = {"yellow": 3, "red": 2, "green": 1}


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

    @property
    def icon_state(self) -> str:
        if not self.colors:
            return "hidden"
        return ICON_STATE.get(self.color, "idle")

    def payload(self, frame: int = 0) -> dict[str, object]:
        if not self.colors:
            css_class = "hidden"
        else:
            css_class = f"{self.icon_state}-{frame % FRAME_COUNT}"
        return {
            # Waybar drops the widget when custom module text is empty.
            "text": WAYBAR_PLACEHOLDER,
            "alt": self.alt,
            "class": css_class,
            "tooltip": self.tooltip,
        }


GREEN = IndicatorState.from_colors(("green",))
YELLOW = IndicatorState.from_colors(("yellow",))
RED = IndicatorState.from_colors(("red",))
HIDDEN = IndicatorState((), "", "hidden")


class StateManager:
    def __init__(self, state_file: Path) -> None:
        self.state_file = state_file
        self.state_file.parent.mkdir(parents=True, exist_ok=True)
        self._current: IndicatorState | None = None
        self._frame = 0
        self._last_frame_at = 0.0

    def load(self) -> IndicatorState:
        try:
            payload = json.loads(self.state_file.read_text(encoding="utf-8"))
        except FileNotFoundError:
            return HIDDEN
        except json.JSONDecodeError:
            return HIDDEN

        color = str(payload.get("class", "hidden"))
        if color == "hidden":
            return HIDDEN
        if color in SINGLE_ALT:
            return IndicatorState.from_colors((color,))
        return GREEN

    def write(self, state: IndicatorState, *, force: bool = False) -> None:
        if not force and state == self._current:
            return

        self._current = state
        self._frame = 0
        self._last_frame_at = time.monotonic()
        self._emit()

    def next_frame_delay(self) -> float | None:
        if not self._current or not self._current.colors:
            return None
        return max(0.0, FRAME_INTERVAL - (time.monotonic() - self._last_frame_at))

    def tick(self) -> None:
        if not self._current or not self._current.colors:
            return
        elapsed = time.monotonic() - self._last_frame_at
        if elapsed < FRAME_INTERVAL:
            return
        steps = int(elapsed / FRAME_INTERVAL)
        self._frame = (self._frame + steps) % FRAME_COUNT
        self._last_frame_at = time.monotonic()
        self._emit()

    def _emit(self) -> None:
        state = self._current
        if state is None:
            return
        payload = state.payload(self._frame)
        temp_fd, temp_path = tempfile.mkstemp(prefix="state-", suffix=".json", dir=self.state_file.parent)
        try:
            with os.fdopen(temp_fd, "w", encoding="utf-8") as handle:
                json.dump(payload, handle)
                handle.write("\n")
            os.replace(temp_path, self.state_file)
        finally:
            if os.path.exists(temp_path):
                os.unlink(temp_path)

        subprocess.run(["pkill", f"-RTMIN+{WAYBAR_SIGNAL}", "waybar"], check=False)
