#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$HOME/.local/share/pixel-traffic-light"
STATE_DIR="$HOME/.local/state/pixel-traffic-light"
UNIT_DIR="$HOME/.config/systemd/user"
UNIT_NAME="pixel-traffic-light.service"
WAYBAR_CONFIG="$HOME/.config/waybar/config.jsonc"
WAYBAR_STYLE="$HOME/.config/waybar/style.css"
STAMP="$(date +%Y%m%d%H%M%S)"
export STAMP

mkdir -p "$TARGET" "$STATE_DIR" "$UNIT_DIR"
cp -r "$ROOT/assets" "$ROOT/src" "$ROOT/waybar" "$ROOT/systemd" "$ROOT/README.md" "$TARGET/"
chmod +x "$TARGET/src"/*.py

python3 - <<'PY'
from pathlib import Path
import os
import re
import shutil

config_path = Path(os.path.expanduser("~/.config/waybar/config.jsonc"))
style_path = Path(os.path.expanduser("~/.config/waybar/style.css"))
stamp = os.environ["STAMP"]

module_name = '"custom/opencode-status"'
module_block = """
  // pixel-traffic-light:start
  "custom/opencode-status": {
    "exec": "~/.local/share/pixel-traffic-light/src/waybar_module.py",
    "return-type": "json",
    "format": "{}",
    "tooltip": true,
    "signal": 11,
    "on-click": "~/.local/share/pixel-traffic-light/src/focus_opencode.py"
  },
  // pixel-traffic-light:end
""".rstrip()
home = Path.home()
style_block = """

/* pixel-traffic-light:start */
/* pixel-traffic-light:rev:0 */
#custom-opencode-status {
  min-width: 16px;
  min-height: 16px;
  margin: 0 3px 0 7.5px;
  padding: 0;
  color: transparent;
  background-color: transparent;
  background-position: center;
  background-repeat: no-repeat;
  background-size: 16px 16px;
}

#custom-opencode-status.working-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/working-0.png");
}
#custom-opencode-status.working-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/working-1.png");
}
#custom-opencode-status.working-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/working-2.png");
}
#custom-opencode-status.working-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/working-3.png");
}
#custom-opencode-status.idle-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/idle-0.png");
}
#custom-opencode-status.idle-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/idle-1.png");
}
#custom-opencode-status.idle-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/idle-2.png");
}
#custom-opencode-status.idle-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/idle-3.png");
}
#custom-opencode-status.waiting-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/waiting-0.png");
}
#custom-opencode-status.waiting-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/waiting-1.png");
}
#custom-opencode-status.waiting-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/waiting-2.png");
}
#custom-opencode-status.waiting-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/waiting-3.png");
}
#custom-opencode-status.done-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/done-0.png");
}
#custom-opencode-status.done-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/done-1.png");
}
#custom-opencode-status.done-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/done-2.png");
}
#custom-opencode-status.done-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/done-3.png");
}
#custom-opencode-status.error-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/error-0.png");
}
#custom-opencode-status.error-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/error-1.png");
}
#custom-opencode-status.error-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/error-2.png");
}
#custom-opencode-status.error-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/icons/16/error-3.png");
}

#custom-opencode-status.hidden {
  min-width: 0;
  min-height: 0;
  margin: 0;
  padding: 0;
  font-size: 0;
  opacity: 0;
  background-image: none;
}
/* pixel-traffic-light:end */
""".replace("@HOME@", str(home)).rstrip() + "\n"

config_text = config_path.read_text(encoding="utf-8")
if module_name not in config_text:
    shutil.copy2(config_path, config_path.with_suffix(config_path.suffix + f".bak.{stamp}"))
    if '"custom/voxtype",' in config_text:
        config_text = config_text.replace('"custom/voxtype",', '"custom/voxtype", "custom/opencode-status",', 1)
    elif '"modules-center": [' in config_text:
        config_text = config_text.replace('"modules-center": [', '"modules-center": ["custom/opencode-status", ', 1)
    config_text = config_text.rstrip()
    if config_text.endswith("}"):
        config_text = config_text[:-1] + module_block + "\n}\n"
    config_path.write_text(config_text, encoding="utf-8")
else:
    config_text = re.sub(r'\n\s*// pixel-traffic-light:start.*?// pixel-traffic-light:end', "\n" + module_block, config_text, flags=re.S)
    config_path.write_text(config_text, encoding="utf-8")

style_text = style_path.read_text(encoding="utf-8")
if 'pixel-traffic-light:start' not in style_text:
    shutil.copy2(style_path, style_path.with_suffix(style_path.suffix + f".bak.{stamp}"))
    style_path.write_text(style_text.rstrip() + style_block, encoding="utf-8")
else:
    style_text = re.sub(r'\n?/\* pixel-traffic-light:start \*/.*?/\* pixel-traffic-light:end \*/\n?', style_block, style_text, flags=re.S)
    style_path.write_text(style_text.rstrip() + "\n", encoding="utf-8")
PY

install -m 0644 "$TARGET/systemd/pixel-traffic-light.service" "$UNIT_DIR/$UNIT_NAME"
systemctl --user daemon-reload
systemctl --user enable --now "$UNIT_NAME"

printf 'Installed to %s\n' "$TARGET"
# always do this so only one instance of waybar is running
pkill waybar
omarchy restart waybar
