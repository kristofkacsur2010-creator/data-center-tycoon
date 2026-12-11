# DataCenter Tycoon

First-person 3D garage datacenter builder — Rust + Bevy + WebAssembly.

Walk a detailed 3D garage, buy and place server racks at cyan floor pads,
install blades / storage / GPU nodes, connect power from the breaker panel,
and earn money every second while paying for electricity.

## Controls

| Key | Action |
|---|---|
| WASD / arrows | Move |
| Shift | Sprint |
| Mouse | Look (pointer lock; drag to look without lock) |
| E | Interact / buy / upgrade breaker |
| Click | Place ghost preview |
| R | Rotate ghost |
| Right-click / Esc | Cancel placement |
| F | Toggle targeted rack power |
| P | Pause |

Touch: on-screen D-pad (bottom-left) + drag look.

## Run

**Web (recommended):**
```bash
cargo install trunk   # once
trunk serve            # http://127.0.0.1:8000
trunk build --release  # static build in dist/
```

**Native (needs X11/Wayland dev libs):**
```bash
cargo run
```

Native build requires a winit backend (`x11`/`wayland` features are enabled
for non-wasm targets in Cargo.toml) plus system libs on Linux, e.g.
`sudo pacman -S libx11 libxcb libwayland alsa-lib` (Arch) or the distro
equivalents. The web build needs nothing extra.

## Versioning

`VERSION` at the repo root is the single source of truth, read at runtime
(never hardcoded in game code). See [VERSIONING.md](VERSIONING.md).

```bash
./tools/bump_version.sh bugfix "Fixed server placement collision"
```

## Layout

- `src/main.rs` — the whole game
- `index.html` — web shell; fetches `VERSION`, loads the wasm via Trunk
- `Trunk.toml` — Trunk build/serve config
- `tools/bump_version.*` — version bump tooling
- `src/version_display.js` / `.py` — standalone VERSION readers for web/other tooling
