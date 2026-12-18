#!/usr/bin/env bash
set -euo pipefail

TARGET="$HOME/.local/share/pixel-traffic-light"
UNIT_DIR="$HOME/.config/systemd/user"
UNIT_NAME="pixel-traffic-light.service"

if command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; then
  systemctl --user disable --now "$UNIT_NAME" >/dev/null 2>&1 || true
  rm -f "$UNIT_DIR/$UNIT_NAME"
  systemctl --user daemon-reload
fi

python3 - <<'PY'
from pathlib import Path
import json
import os
import re

home = Path.home()
config_home = Path(os.environ.get("XDG_CONFIG_HOME") or home / ".config")

config_path = config_home / "waybar" / "config.jsonc"
style_path = config_home / "waybar" / "style.css"

if config_path.exists():
    config_text = config_path.read_text(encoding="utf-8")
    config_text = config_text.replace('"custom/voxtype", "custom/opencode-status", "custom/opencode-agent",', '"custom/voxtype",', 1)
    config_text = config_text.replace('"custom/voxtype", "custom/opencode-status",', '"custom/voxtype",', 1)
    config_text = config_text.replace('"custom/opencode-status", "custom/opencode-agent", ', '', 1)
    config_text = config_text.replace('"custom/opencode-status", ', '', 1)
    config_text = re.sub(r'\n\s*// pixel-traffic-light:start.*?// pixel-traffic-light:end\n', '\n', config_text, flags=re.S)
    config_path.write_text(config_text, encoding="utf-8")

if style_path.exists():
    style_text = style_path.read_text(encoding="utf-8")
    style_text = re.sub(r'\n?/\* pixel-traffic-light:start \*/.*?/\* pixel-traffic-light:end \*/\n?', '\n', style_text, flags=re.S)
    style_path.write_text(style_text.rstrip() + '\n', encoding="utf-8")

omarchy_config = config_home / "omarchy"
plugin_dst = omarchy_config / "plugins" / "alvi.opencode-agent"
if plugin_dst.exists():
    import shutil
    shutil.rmtree(plugin_dst)
status_qml = omarchy_config / "bar" / "modules" / "opencode-status.qml"
if status_qml.exists():
    status_qml.unlink()
shell_json = omarchy_config / "shell.json"
if shell_json.is_file():
    try:
        data = json.loads(shell_json.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        data = None
    if isinstance(data, dict):
        layout = data.get("bar", {}).get("layout", {})
        for section in ("left", "center", "centerBegin", "centerEnd", "right", "tray"):
            items = layout.get(section)
            if isinstance(items, list):
                items[:] = [
                    item for item in items
                    if not (isinstance(item, dict) and item.get("id") in ("alvi.opencode-agent", "opencode-status"))
                ]
        shell_json.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
PY

rm -rf "$TARGET" "$HOME/.local/state/pixel-traffic-light"

if [[ -d "$HOME/.config/omarchy" ]] && command -v omarchy >/dev/null 2>&1; then
  omarchy restart shell >/dev/null 2>&1 || true
fi
if pgrep -x waybar >/dev/null 2>&1; then
  pkill -SIGUSR2 -x waybar 2>/dev/null || true
fi

printf 'Uninstalled pixel-traffic-light\n'
