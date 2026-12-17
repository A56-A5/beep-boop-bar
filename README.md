# Beep Boop Bar

Tiny Waybar pixel-agent indicator for OpenCode on Omarchy/Hyprland.

## What It Does

- hidden: no `opencode` process is running.
- idle (green): OpenCode is open and ready for a new prompt.
- waiting (yellow): OpenCode is waiting on a real question or approval flow.
- working (red): OpenCode is actively generating or running tools.

The bar shows a monochrome cream (`#d3c6aa`) animated pixel-art agent from
`assets/icons/` (16/32/48/64 px sets, 4 frames per state: working, idle,
waiting, done, error). Frames cycle every 400 ms and reset to frame 0 when the
state changes. When several OpenCode instances are open, the tooltip breaks
down each instance's state and the icon uses the highest-priority one.

The monitor starts automatically as a systemd user service on login, so it survives full system restarts. It prefers OpenCode's local HTTP APIs when available and falls back to the durable SQLite store at `~/.local/share/opencode/opencode.db`. The fallback path is event-driven with inotify, with a small process-discovery interval so the indicator can appear/disappear automatically when the `opencode` process starts or exits.

The live state is rewritten at `~/.local/state/pixel-traffic-light/state.json`,
and Waybar is signalled to re-read it so the CSS class switches between frames.

## Layout

```text
beep-boop-bar/
├── assets/icons/
├── src/
├── systemd/
├── waybar/
├── install.sh
├── uninstall.sh
└── README.md
```

## Install

```bash
cd ~/Code/Projects/beep-boop-bar
./install.sh
```

The installer:

- copies the project to `~/.local/share/pixel-traffic-light`
- installs a user service: `pixel-traffic-light.service`
- patches `~/.config/waybar/config.jsonc` if the module is missing
- appends the required CSS block if it is missing
- restarts Waybar

## Uninstall

```bash
cd ~/Code/Projects/beep-boop-bar
./uninstall.sh
```

## Files Used At Runtime

- state file: `~/.local/state/pixel-traffic-light/state.json`
- service logs: `journalctl --user -u pixel-traffic-light.service -f`

## Click Behavior

- If an OpenCode window is already open in Hyprland, clicking focuses it.
- Otherwise it launches `opencode --continue` in `alacritty` when available.

## Waybar Snippets

See `waybar/config.jsonc.example` and `waybar/style.css.example`.
