#!/usr/bin/env python3

from __future__ import annotations

import json
from pathlib import Path

from state_manager import HIDDEN, WAYBAR_PLACEHOLDER


STATE_FILE = Path.home() / ".local/state/pixel-traffic-light/state.json"
LEGACY_CLASSES = {"red": "working-0", "yellow": "waiting-0", "green": "idle-0"}


def main() -> None:
    try:
        payload = json.loads(STATE_FILE.read_text(encoding="utf-8"))
    except (FileNotFoundError, json.JSONDecodeError):
        payload = HIDDEN.payload()
    if not str(payload.get("text", "")).strip():
        payload["text"] = WAYBAR_PLACEHOLDER
    payload["class"] = LEGACY_CLASSES.get(str(payload.get("class", "")), payload.get("class", "hidden"))
    print(json.dumps(payload))


if __name__ == "__main__":
    main()
