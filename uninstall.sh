#!/usr/bin/env bash
set -euo pipefail

TARGET="$HOME/.local/share/pixel-traffic-light"
UNIT_DIR="$HOME/.config/systemd/user"
UNIT_NAME="pixel-traffic-light.service"
WAYBAR_CONFIG="$HOME/.config/waybar/config.jsonc"
WAYBAR_STYLE="$HOME/.config/waybar/style.css"

systemctl --user disable --now "$UNIT_NAME" >/dev/null 2>&1 || true
rm -f "$UNIT_DIR/$UNIT_NAME"
systemctl --user daemon-reload

python3 - <<'PY'
from pathlib import Path
import os
import re

config_path = Path(os.path.expanduser("~/.config/waybar/config.jsonc"))
style_path = Path(os.path.expanduser("~/.config/waybar/style.css"))

config_text = config_path.read_text(encoding="utf-8")
config_text = config_text.replace('"custom/voxtype", "custom/opencode-status",', '"custom/voxtype",', 1)
config_text = config_text.replace('"custom/opencode-status", ', '', 1)
config_text = re.sub(r'\n\s*// pixel-traffic-light:start.*?// pixel-traffic-light:end\n', '\n', config_text, flags=re.S)
config_path.write_text(config_text, encoding="utf-8")

style_text = style_path.read_text(encoding="utf-8")
style_text = re.sub(r'\n?/\* pixel-traffic-light:start \*/.*?/\* pixel-traffic-light:end \*/\n?', '\n', style_text, flags=re.S)
style_path.write_text(style_text.rstrip() + '\n', encoding="utf-8")
PY

rm -rf "$TARGET" "$HOME/.local/state/pixel-traffic-light"
omarchy restart waybar

printf 'Uninstalled pixel-traffic-light\n'
