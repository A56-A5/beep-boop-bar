#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
from dataclasses import dataclass
from pathlib import Path

from render import write_svg


WAYBAR_SIGNAL = 11
STYLE_START = "/* pixel-traffic-light:start */"
STYLE_REVISION = re.compile(r"(/\* pixel-traffic-light:rev:)(\d+)( \*/)")
WAYBAR_PLACEHOLDER = "■"

SINGLE_TOOLTIPS = {
    "green": "Ready for a new prompt",
    "yellow": "Waiting for your input",
    "red": "OpenCode is working",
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
    def __init__(
        self,
        state_file: Path,
        svg_file: Path | None = None,
        style_file: Path | None = None,
    ) -> None:
        self.state_file = state_file
        self.state_file.parent.mkdir(parents=True, exist_ok=True)
        self.svg_file = svg_file
        self.style_file = style_file
        self._current: IndicatorState | None = None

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

        if self.svg_file is not None and state.colors:
            write_svg(self.svg_file, state.colors)

        payload = state.payload()
        temp_fd, temp_path = tempfile.mkstemp(prefix="state-", suffix=".json", dir=self.state_file.parent)
        try:
            with os.fdopen(temp_fd, "w", encoding="utf-8") as handle:
                json.dump(payload, handle)
                handle.write("\n")
            os.replace(temp_path, self.state_file)
        finally:
            if os.path.exists(temp_path):
                os.unlink(temp_path)

        self._current = state

        # Waybar caches CSS background images per URL and only reloads on a real
        # style change, so bump a revision comment to make it re-read the SVG.
        if state.colors:
            self._reload_style()

        subprocess.run(["pkill", f"-RTMIN+{WAYBAR_SIGNAL}", "waybar"], check=False)

    def _reload_style(self) -> None:
        if self.style_file is None:
            return
        try:
            text = self.style_file.read_text(encoding="utf-8")
        except OSError:
            return

        match = STYLE_REVISION.search(text)
        if match:
            updated = STYLE_REVISION.sub(
                lambda found: f"{found.group(1)}{int(found.group(2)) + 1}{found.group(3)}",
                text,
                count=1,
            )
        elif STYLE_START in text:
            updated = text.replace(STYLE_START, STYLE_START + "\n/* pixel-traffic-light:rev:1 */", 1)
        else:
            return

        if updated == text:
            return
        try:
            self.style_file.write_text(updated, encoding="utf-8")
        except OSError:
            pass
