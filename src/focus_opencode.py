#!/usr/bin/env python3

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path


# OpenCode rewrites its terminal title to "OC | <session title>", so title matching
# alone misses it — hence the process-based lookup below.
MATCHES = ("opencode", "open code", "oc |")


def hyprctl_json(command: str) -> list[dict[str, object]]:
    result = subprocess.run(
        ["hyprctl", "-j", command],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        return []
    try:
        data = json.loads(result.stdout)
    except json.JSONDecodeError:
        return []
    return data if isinstance(data, list) else []


def _ppid(pid: int) -> int:
    try:
        stat = (Path("/proc") / str(pid) / "stat").read_text(encoding="utf-8")
        after = stat.rsplit(")", 1)[1].split()
        return int(after[1])
    except (OSError, IndexError, ValueError):
        return 0


def _opencode_pids() -> set[int]:
    pids: set[int] = set()
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if (entry / "comm").read_text(encoding="utf-8").strip() == "opencode":
                pids.add(int(entry.name))
        except OSError:
            continue
    return pids


def _window_hosts() -> set[int]:
    """PIDs of the terminal windows that (transitively) contain an opencode process."""
    hosts: set[int] = set()
    for pid in _opencode_pids():
        cur = pid
        for _ in range(64):
            ppid = _ppid(cur)
            if ppid <= 1:
                break
            hosts.add(ppid)
            cur = ppid
    return hosts


def focus_existing_window() -> bool:
    hosts = _window_hosts()
    for client in hyprctl_json("clients"):
        title = str(client.get("title", "")).lower()
        klass = str(client.get("class", "")).lower()
        pid = int(client.get("pid") or 0)
        if pid not in hosts and not any(token in title or token in klass for token in MATCHES):
            continue
        address = client.get("address")
        if not address:
            continue
        result = subprocess.run(
            ["hyprctl", "dispatch", "focuswindow", f"address:{address}"],
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode == 0:
            return True
    return False


def launch_new_window() -> int:
    if shutil.which("uwsm-app") and shutil.which("alacritty"):
        command = ["uwsm-app", "--", "alacritty", "-T", "OpenCode", "-e", "opencode", "--continue"]
    elif shutil.which("alacritty"):
        command = ["alacritty", "-T", "OpenCode", "-e", "opencode", "--continue"]
    elif shutil.which("xdg-terminal-exec"):
        command = ["xdg-terminal-exec"]
    else:
        return 1

    return subprocess.run(command, check=False).returncode


def main() -> int:
    if focus_existing_window():
        return 0
    return launch_new_window()


if __name__ == "__main__":
    sys.exit(main())
