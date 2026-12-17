#!/usr/bin/env python3

from __future__ import annotations

from pathlib import Path

from config import load_config
from opencode_monitor import OpenCodeMonitor
from state_manager import StateManager


def main() -> None:
    state_dir = Path.home() / ".local/state/pixel-traffic-light"
    state_file = state_dir / "state.json"
    manager = StateManager(state_file, load_config())
    monitor = OpenCodeMonitor(manager)
    monitor.run()


if __name__ == "__main__":
    main()
