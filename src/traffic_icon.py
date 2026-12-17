#!/usr/bin/env python3

from __future__ import annotations

import json
from pathlib import Path

from render import write_svg


class TrafficLightIcon:
    def __init__(self, state_file: Path, svg_file: Path, enabled: bool = True) -> None:
        self.state_file = state_file
        self.svg_file = svg_file
        self.enabled = enabled

    def write(self, state) -> bool:
        if not self.enabled:
            payload = {
                "text": "■",
                "alt": "hidden",
                "class": "hidden",
                "tooltip": "",
            }
            self._write_payload(payload)
            return False
        if state.colors:
            write_svg(self.svg_file, state.colors)
        self._write_payload(state.payload())
        return True

    def _write_payload(self, payload: dict[str, object]) -> None:
        self.state_file.parent.mkdir(parents=True, exist_ok=True)
        self.state_file.write_text(json.dumps(payload) + "\n", encoding="utf-8")
