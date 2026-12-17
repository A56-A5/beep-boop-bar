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
agent_module_name = '"custom/opencode-agent"'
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
  "custom/opencode-agent": {
    "exec": "~/.local/share/pixel-traffic-light/src/waybar_agent_module.py",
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
/* install.sh writes this block into ~/.config/waybar/style.css, expanding
   @HOME@ to your real home directory. Traffic light uses indicator.svg from
   state.json; the agent switches PNG frames from agent.json. */
#custom-opencode-status,
#custom-opencode-agent {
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

#custom-opencode-status {
  background-image: url("file://@HOME@/.local/state/pixel-traffic-light/indicator.svg");
}

#custom-opencode-agent.working-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/working-0.svg");
}
#custom-opencode-agent.working-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/working-1.svg");
}
#custom-opencode-agent.working-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/working-2.svg");
}
#custom-opencode-agent.working-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/working-3.svg");
}
#custom-opencode-agent.idle-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/idle-0.svg");
}
#custom-opencode-agent.idle-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/idle-1.svg");
}
#custom-opencode-agent.idle-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/idle-2.svg");
}
#custom-opencode-agent.idle-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/idle-3.svg");
}
#custom-opencode-agent.waiting-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/waiting-0.svg");
}
#custom-opencode-agent.waiting-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/waiting-1.svg");
}
#custom-opencode-agent.waiting-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/waiting-2.svg");
}
#custom-opencode-agent.waiting-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/waiting-3.svg");
}
#custom-opencode-agent.done-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/done-0.svg");
}
#custom-opencode-agent.done-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/done-1.svg");
}
#custom-opencode-agent.done-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/done-2.svg");
}
#custom-opencode-agent.done-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/done-3.svg");
}
#custom-opencode-agent.error-0 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/error-0.svg");
}
#custom-opencode-agent.error-1 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/error-1.svg");
}
#custom-opencode-agent.error-2 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/error-2.svg");
}
#custom-opencode-agent.error-3 {
  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/error-3.svg");
}

#custom-opencode-status.hidden,
#custom-opencode-agent.hidden {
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
if module_name not in config_text or agent_module_name not in config_text:
    shutil.copy2(config_path, config_path.with_suffix(config_path.suffix + f".bak.{stamp}"))
    if '"custom/voxtype",' in config_text:
        config_text = config_text.replace('"custom/voxtype",', '"custom/voxtype", "custom/opencode-status", "custom/opencode-agent",', 1)
    elif '"modules-center": [' in config_text:
        config_text = config_text.replace('"modules-center": [', '"modules-center": ["custom/opencode-status", "custom/opencode-agent", ', 1)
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
    style_text = re.sub(r'\n?/\* pixel-traffic-light:start \*/.*?/\* pixel-traffic-light:end \*/\n?', lambda _m: style_block, style_text, flags=re.S)
    style_path.write_text(style_text.rstrip() + "\n", encoding="utf-8")
PY

install -m 0644 "$TARGET/systemd/pixel-traffic-light.service" "$UNIT_DIR/$UNIT_NAME"
systemctl --user daemon-reload
systemctl --user enable --now "$UNIT_NAME"

printf 'Installed to %s\n' "$TARGET"
# always do this so only one instance of waybar is running
pkill waybar
omarchy restart waybar
