# Pixel Traffic Light

Tiny Waybar traffic light for OpenCode on Omarchy/Hyprland.

## What It Does

- hidden: no `opencode` process is running.
- `green`: OpenCode is open and ready for a new prompt.
- `yellow`: OpenCode is waiting on a real question or approval flow.
- `red`: OpenCode is actively generating or running tools.

When several OpenCode instances are open, the circle splits into one wedge per
instance (two halves, three thirds, four quarters, and so on), each wedge using
that instance's own color.

The monitor starts automatically as a systemd user service on login, so it survives full system restarts. It prefers OpenCode's local HTTP APIs when available and falls back to the durable SQLite store at `~/.local/share/opencode/opencode.db`. The fallback path is event-driven with inotify, with a small process-discovery interval so the indicator can appear/disappear automatically when the `opencode` process starts or exits.

The live SVG is rewritten at `~/.local/state/pixel-traffic-light/indicator.svg`,
and the Waybar style block is bumped with a revision comment so
`reload_style_on_change` re-reads it without restarting the bar.

## Layout

```text
pixel-traffic-light/
├── assets/
├── src/
├── systemd/
├── waybar/
├── install.sh
├── uninstall.sh
└── README.md
```

## Install

```bash
cd ~/Projects/pixel-traffic-light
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
cd ~/Projects/pixel-traffic-light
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
