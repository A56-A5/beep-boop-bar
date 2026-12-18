#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$HOME/.local/share/pixel-traffic-light"
STATE_DIR="$HOME/.local/state/pixel-traffic-light"
UNIT_DIR="$HOME/.config/systemd/user"
UNIT_NAME="pixel-traffic-light.service"
STAMP="$(date +%Y%m%d%H%M%S)"
export STAMP TARGET

if ! command -v python3 >/dev/null 2>&1; then
  echo "python3 is required (3.10 or newer)" >&2
  exit 1
fi
python3 -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 10) else 1)' || {
  echo "python3 3.10 or newer is required" >&2
  exit 1
}

DISTRO="unknown"
if [[ -r /etc/os-release ]]; then
  # shellcheck disable=SC1091
  . /etc/os-release
  DISTRO="${PRETTY_NAME:-${ID:-unknown}}"
fi
echo "Installing beep-boop-bar on ${DISTRO}"

mkdir -p "$TARGET" "$STATE_DIR"
for item in assets src waybar systemd plugins quickshell README.md config.example.json; do
  [[ -e "$ROOT/$item" ]] && cp -r "$ROOT/$item" "$TARGET/"
done
chmod +x "$TARGET/src"/*.py

python3 - <<'PY'
from pathlib import Path
import json
import os
import re
import shutil

home = Path.home()
target = Path(os.environ["TARGET"])
stamp = os.environ["STAMP"]
config_home = Path(os.environ.get("XDG_CONFIG_HOME") or home / ".config")

# ---------- Waybar (optional) ----------
waybar_dir = config_home / "waybar"
config_path = waybar_dir / "config.jsonc"
style_path = waybar_dir / "style.css"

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

states = sorted({
    p.name.rsplit("-", 1)[0]
    for p in (target / "assets" / "agent" / "frames").glob("*-0.svg")
})
frame_rules = "\n".join(
    f'#custom-opencode-agent.{state}-{i} {{\n'
    f'  background-image: url("file://@HOME@/.local/share/pixel-traffic-light/assets/agent/frames/{state}-{i}.svg");\n'
    f'}}'
    for state in states
    for i in range(4)
)
style_block = """

/* pixel-traffic-light:start */
/* pixel-traffic-light:rev:0 */
/* install.sh writes this block into ~/.config/waybar/style.css, expanding
   @HOME@ to your real home directory. Traffic light uses indicator.svg from
   state.json; the agent switches SVG frames from agent.json. */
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

""" + frame_rules + """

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

if config_path.exists():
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
else:
    print("Waybar config not found; skipping Waybar setup")

if config_path.exists():
    style_text = style_path.read_text(encoding="utf-8") if style_path.exists() else ""
    if 'pixel-traffic-light:start' not in style_text:
        if style_path.exists():
            shutil.copy2(style_path, style_path.with_suffix(style_path.suffix + f".bak.{stamp}"))
        style_path.write_text(style_text.rstrip() + ("\n" if style_text.strip() else "") + style_block.lstrip("\n"), encoding="utf-8")
    else:
        style_text = re.sub(r'\n?/\* pixel-traffic-light:start \*/.*?/\* pixel-traffic-light:end \*/\n?', lambda _m: style_block, style_text, flags=re.S)
        style_path.write_text(style_text.rstrip() + "\n", encoding="utf-8")
    print(f"Waybar modules configured in {config_path}")

# ---------- Omarchy Quickshell (optional) ----------
omarchy_config = config_home / "omarchy"
if omarchy_config.is_dir():
    plugin_src = target / "plugins" / "alvi.opencode-agent"
    plugin_dst = omarchy_config / "plugins" / "alvi.opencode-agent"
    if plugin_src.is_dir():
        plugin_dst.parent.mkdir(parents=True, exist_ok=True)
        if plugin_dst.exists():
            shutil.rmtree(plugin_dst)
        shutil.copytree(plugin_src, plugin_dst)
    modules_dir = omarchy_config / "bar" / "modules"
    modules_dir.mkdir(parents=True, exist_ok=True)
    status_qml = target / "quickshell" / "opencode-status.qml"
    if status_qml.is_file():
        shutil.copy2(status_qml, modules_dir / "opencode-status.qml")
    shell_json = omarchy_config / "shell.json"
    if shell_json.is_file():
        try:
            data = json.loads(shell_json.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            data = None
        if isinstance(data, dict):
            layout = data.setdefault("bar", {}).setdefault("layout", {})
            for section in ("left", "center", "centerBegin", "centerEnd", "right", "tray"):
                items = layout.get(section)
                if isinstance(items, list):
                    items[:] = [
                        item for item in items
                        if not (isinstance(item, dict) and item.get("id") == "opencode-status" and section != "right")
                    ]
            center = layout.setdefault("center", [])
            if isinstance(center, list):
                if not any(isinstance(item, dict) and item.get("id") == "alvi.opencode-agent" for item in center):
                    center.append({"id": "alvi.opencode-agent"})
            right = layout.setdefault("right", [])
            if isinstance(right, list):
                if not any(isinstance(item, dict) and item.get("id") == "opencode-status" for item in right):
                    right.insert(0, {"id": "opencode-status", "type": "qml"})
            backup = shell_json.with_suffix(f".json.bak.{stamp}")
            shutil.copy2(shell_json, backup)
            shell_json.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
            print(f"Omarchy shell layout updated in {shell_json}")
    print("Omarchy Quickshell plugin installed")
PY

# ---------- systemd user service (optional) ----------
HAVE_SYSTEMD=0
if command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; then
  HAVE_SYSTEMD=1
  mkdir -p "$UNIT_DIR"
  install -m 0644 "$TARGET/systemd/pixel-traffic-light.service" "$UNIT_DIR/$UNIT_NAME"
  systemctl --user daemon-reload
  systemctl --user enable --now "$UNIT_NAME"
  printf 'Service enabled: %s\n' "$UNIT_NAME"
else
  echo "systemd user session not available; start it manually: python3 $TARGET/src/main.py &"
fi

# ---------- Reload bars (only what exists) ----------
if [[ -d "$HOME/.config/omarchy" ]] && command -v omarchy >/dev/null 2>&1; then
  omarchy restart shell >/dev/null 2>&1 || true
fi
if pgrep -x waybar >/dev/null 2>&1; then
  if command -v omarchy >/dev/null 2>&1; then
    omarchy restart waybar >/dev/null 2>&1 || pkill -SIGUSR2 -x waybar || true
  elif command -v systemctl >/dev/null 2>&1 && systemctl --user list-unit-files waybar.service >/dev/null 2>&1; then
    systemctl --user restart waybar >/dev/null 2>&1 || pkill -SIGUSR2 -x waybar || true
  else
    pkill -SIGUSR2 -x waybar || true
  fi
fi

printf 'Installed to %s\n' "$TARGET"
