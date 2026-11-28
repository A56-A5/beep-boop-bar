#!/usr/bin/env python3

from __future__ import annotations

from pathlib import Path

from opencode_monitor import OpenCodeMonitor
from state_manager import StateManager


def main() -> None:
    state_dir = Path.home() / ".local/state/pixel-traffic-light"
    state_file = state_dir / "state.json"
    svg_file = state_dir / "indicator.svg"
    style_file = Path.home() / ".config/waybar/style.css"
    manager = StateManager(state_file, svg_file, style_file)
    monitor = OpenCodeMonitor(manager)
    monitor.run()


if __name__ == "__main__":
    main()
