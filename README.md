# beep-boop-bar

Tiny pixel indicator for OpenCode on Omarchy / Hyprland. Two independent icons:
the colored **pixel traffic light** for every instance at once, and the cream
**pixel buddy** that animates what your main agent is doing.

![Pixel buddy states](docs/buddy-states.gif)

Live bar (clock + buddy, animated):

![Bar screenshot](docs/screenshot.gif)

Traffic light (3 instances: red / yellow / green wedges):

![Traffic light](docs/traffic-light.png)

## Icon Modes

Both icons are independent and configured in
`~/.config/beep-boop-bar/config.json` (see `config.example.json`):

| `traffic_light` | `agent` | Result |
|---|---|---|
| on | off | traffic light only (default) |
| off | on | pixel buddy only |
| on | on | both icons |
| off | off | neither icon |

```json
{
  "traffic_light": { "enabled": true, "icon_dir": "assets/traffic", "size": 32 },
  "agent": {
    "enabled": true,
    "icon_dir": "assets/agent",
    "size": 16,
    "frame_ms": 400,
    "follow": "main",
    "state_map": {}
  }
}
```

- **Traffic light**: one circle per instance, or one wedge per instance when
  several `opencode` processes are open. Colors: `green` ready, `yellow`
  waiting for input, `red` working. `done` renders green, `error` renders red.
- **Pixel buddy**: monochrome cream (`#d3c6aa`) SVG frames from
  `assets/agent/frames/` (18 states × 4 frames, swapped every `frame_ms`),
  plus self-looping SVGs in `assets/agent/animated/`.

## Buddy States

Core status:

| State | Trigger |
|---|---|
| `working` | agent busy (fallback when no specific activity is known) |
| `idle` | first open with no input, or 5+ minutes after `done` |
| `waiting` | question / permission prompt, or retry awaiting action |
| `done` | latest assistant reply completed within the last 5 minutes |
| `error` | latest assistant message ended with an error (quota limit, abort, …) |

Activities auto-detected from the running tool / server state:

| State | Trigger |
|---|---|
| `thinking` | assistant generating with no tool active, or server `busy` |
| `reading` | `read`, `grep`, `glob`, `webfetch`, `websearch` |
| `writing` | `edit`, `write`, `apply_patch`, `patch` |
| `using-tool` | `task`, `skill`, `todowrite`, other tools |
| `running-commands` | `bash` command |
| `testing` | `bash` running pytest / unittest / npm test / cargo test / … |
| `deploy` | `bash` running `git push` / deploy / publish / release |
| `coffee` | server `retry` with no action (rate-limit wait) |

Available via `agent.state_map` (not auto-detected):

| State | Look |
|---|---|
| `walking` | eyes forward, feet alternate |
| `greeting` | happy open mouth, waving paw |
| `dance` | sways and bounces, music note |
| `buffering` | progress bar fills under chin |
| `sleeping` | head dips, floating "z" |

`state_map` remaps a detected color/state to any icon state, e.g.
`{"red": "thinking", "green": "sleeping"}`. With several instances the buddy
picks by priority: `error` > `waiting` > `running-commands` > `using-tool` >
`testing` > `writing` > `reading` > `thinking` > `working` > `done` > `idle`.

## How It Works

- The systemd user service (`pixel-traffic-light.service`) monitors OpenCode
  through its local HTTP API first and falls back to the SQLite store at
  `~/.local/share/opencode/opencode.db` + log tailing.
- It writes `~/.local/state/pixel-traffic-light/state.json` (traffic light) and
  `agent.json` (buddy) in place so the bar widgets update live.
- **Omarchy Quattro (Quickshell)**: widget source lives in
  `plugins/alvi.opencode-agent/` and `quickshell/opencode-status.qml`; the
  running copy is under `~/.config/omarchy/plugins/` and
  `~/.config/omarchy/bar/modules/`. Omarchy disables Quickshell's file watcher,
  so plugin edits need `omarchy restart shell`.
- **Waybar**: `waybar/config.jsonc.example` and `waybar/style.css.example`
  define two custom modules (`custom/opencode-status`, `custom/opencode-agent`).

## Install

```bash
cd ~/Code/Projects/beep-boop-bar
./install.sh
```

The installer copies the project to `~/.local/share/pixel-traffic-light`,
installs the user service, patches Waybar config/CSS if present, and restarts
Waybar.

For Omarchy's Quickshell bar, copy the plugin and add the widget:

```bash
cp -r plugins/alvi.opencode-agent ~/.config/omarchy/plugins/
# add {"id": "alvi.opencode-agent"} to bar.layout.center in
# ~/.config/omarchy/shell.json, and {"id": "opencode-status", "type": "qml"}
# for the traffic light; copy quickshell/opencode-status.qml to
# ~/.config/omarchy/bar/modules/
omarchy restart shell
```

## Uninstall

```bash
./uninstall.sh
```

## Files Used At Runtime

- traffic state: `~/.local/state/pixel-traffic-light/state.json` + `indicator.svg`
- buddy state: `~/.local/state/pixel-traffic-light/agent.json`
- config: `~/.config/beep-boop-bar/config.json`
- logs: `journalctl --user -u pixel-traffic-light.service -f`

## Click Behavior

- If an OpenCode window is already open in Hyprland, clicking focuses it.
- Otherwise it launches `opencode --continue` in `alacritty` when available.

## Layout

```text
beep-boop-bar/
├── assets/agent/{frames,animated}/
├── assets/traffic/
├── docs/
├── plugins/alvi.opencode-agent/
├── quickshell/
├── src/
├── waybar/
├── config.example.json
├── install.sh
├── uninstall.sh
└── README.md
```

## Tests

```bash
python3 -m unittest discover -s tests
```
