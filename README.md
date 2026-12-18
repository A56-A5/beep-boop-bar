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

## Buddy States (18 modes)

### 1. Event-driven — always real, never random

These override everything else:

| State | Trigger |
|---|---|
| `error` | latest assistant message ended with an error (quota limit, abort, …) |
| `waiting` | question / permission prompt, or retry awaiting action |
| `done` | latest assistant reply completed within the last 5 minutes |
| `greeting` | brief hello when a session starts or activity returns after idle/sleeping |
| `deploy` | real deploy / `git push` / publish / release command |

### 2. Idle pool — random interludes when nothing is happening

`idle` is the default face (also after 5 minutes of `done`). While idle:

- `coffee` plays a 5–10 s break every so often (also real state for rate-limit retry).
- `dance` is a rare treat, sometimes right after `done`.
- `sleeping` takes over after ~10–15 minutes of quiet and stays until something happens.
- Wake-up order: `sleeping` → `greeting` (brief) → real activity.
- Random interludes never interrupt `error`, `waiting` or `done`, never run while
  working, and the same interlude never repeats twice in a row.

### 3. Working pool — the busy variants

Follows what the agent is really doing:

| State | Trigger |
|---|---|
| `reading` | `read`, `grep`, `glob`, `websearch` |
| `writing` | `edit`, `write`, `apply_patch`, `patch` |
| `running-commands` | `bash` command |
| `using-tool` | `task`, `skill`, `todowrite`, other tools |
| `testing` | `bash` running pytest / unittest / npm test / cargo test / … |
| `thinking` | assistant generating with no tool active, or server `busy` |
| `buffering` | `bash` downloading/installing (curl, wget, pip/npm install, pacman -S, …) |
| `walking` | `webfetch`, `git clone`, `rsync`, `scp` |
| `working` | nothing specific known; rotates working → thinking → reading → writing every 4 s |

`state_map` can remap any detected color/state to another icon state, e.g.
`{"red": "writing", "green": "sleeping"}`. With several instances the buddy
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
├── src/            # Rust crate (lib + `bbbar` binary)
├── tests/          # cargo integration tests
├── waybar/
├── Cargo.toml
├── config.example.json
├── install.sh
├── uninstall.sh
└── README.md
```

## Distro Support

Works on any Linux distro (Arch, Debian/Ubuntu, Fedora, NixOS with systemd, …):

- **Requirements**: a Rust toolchain (`cargo`) to build; the installed binary
  is self-contained (no runtime dependencies, no Python), optional
  `systemd` user session, optional Waybar, optional Omarchy Quickshell.
- **Installer** builds with `cargo build --release`, copies the binary and
  assets, patches Waybar only if `~/.config/waybar/config.jsonc` is present,
  installs the Omarchy Quickshell plugin only if `~/.config/omarchy` exists,
  enables the systemd user service only when a user session bus is available,
  and reloads whichever bar is actually running. No distro-specific package
  manager commands are used.
- **No systemd?** Run the monitor directly:

  ```bash
  ~/.local/share/pixel-traffic-light/bin/bbbar monitor
  ```

- **Paths** honor `XDG_CONFIG_HOME`, `XDG_STATE_HOME` and `HOME`; state
  defaults to `~/.local/state/pixel-traffic-light` when `XDG_STATE_HOME` is
  unset.
- **Click-to-focus** uses `hyprctl` on Hyprland, falls back to `wmctrl` on X11,
  and otherwise launches the first available terminal (alacritty, kitty, foot,
  ghostty, wezterm, gnome-terminal, konsole, xterm, xdg-terminal-exec).
- Waybar CSS includes all 18 buddy states, generated by `install.sh` from
  `assets/agent/frames`.

## Tests

```bash
cargo test
```
