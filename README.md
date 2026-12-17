# Beep Boop Bar

Tiny Waybar pixel-agent indicator for OpenCode on Omarchy/Hyprland.

## Icon Modes

Two independent icons can be enabled separately or together in
`~/.config/beep-boop-bar/config.json` (see `config.example.json`):

- **Pixel traffic light** (`traffic_light.enabled`, default on): the original
  colored status icon. Hidden when no `opencode` process runs; `green` ready,
  `yellow` waiting for input, `red` working. Several instances split the icon
  into one wedge per instance.
- **Pixel agent** (`agent.enabled`, default off): a monochrome cream (`#d3c6aa`)
  animated pixel-art robot for the main agent. States: `working`, `idle`,
  `waiting`, `done`, `error` (4 frames each, `frame_ms` default 400). With
  several instances its state is picked by priority:
  `error` > `waiting` > `working` > `done` > `idle`.

Both read the same status source and write independent files, so running both
at once shows two bar icons that never block each other:

| `traffic_light` | `agent` | Result |
|---|---|---|
| on | off | traffic light only (default) |
| off | on | animated agent only |
| on | on | both icons |
| off | off | neither icon |

The traffic light is written to `~/.local/state/pixel-traffic-light/state.json`
and `indicator.svg`; the agent to `~/.local/state/pixel-traffic-light/agent.json` (frame class
`<state>-<0..3>` pointing at `assets/agent/frames/`).

The monitor starts automatically as a systemd user service on login, so it survives full system restarts. It prefers OpenCode's local HTTP APIs when available and falls back to the durable SQLite store at `~/.local/share/opencode/opencode.db`. The fallback path is event-driven with inotify, with a small process-discovery interval so the indicator can appear/disappear automatically when the `opencode` process starts or exits.

The live state is rewritten under `~/.local/state/pixel-traffic-light/`, and the
bar re-reads it; the agent frames switch every `frame_ms`.

## Layout

```text
beep-boop-bar/
├── assets/agent/
├── assets/traffic/
├── quickshell/
├── src/
├── config.example.json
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
