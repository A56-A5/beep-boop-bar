#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import tempfile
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
        temp_fd, temp_path = tempfile.mkstemp(prefix="traffic-", suffix=".json", dir=self.state_file.parent)
        try:
            with os.fdopen(temp_fd, "w", encoding="utf-8") as handle:
                json.dump(payload, handle)
                handle.write("\n")
            os.replace(temp_path, self.state_file)
        finally:
            if os.path.exists(temp_path):
                os.unlink(temp_path)
