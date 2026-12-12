# ShadeX

<p align="center">
  <img src="docs/assets/readme-cover.png" alt="ShadeX — an Xbox-to-PC compatibility platform for Windows" width="100%">
</p>

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**ShadeX** is an Xbox-to-PC compatibility platform for Windows. It runs compatible Xbox game versions you supply, with proprietary-style shader and host optimizations for stronger performance, cleaner image stability, and a smoother session — including on tighter GPUs.

Community: [Discord](https://discord.gg/h46HgH7Xd)

**This repository contains no game files, assets, or proprietary SDK binaries.** You supply your own game copy. ShadeX is independent of the game’s developer and publisher.

Public blurb: see [`DESCRIPTION.txt`](DESCRIPTION.txt). Internal map: [`SHADEX.md`](SHADEX.md).

---

## Quick start (play package)

1. Use your existing game package folder (the one with `series-x-pc.cmd`, `bin\`, `data\`, `cache\`).
2. Point `configure.cmd` at your game directory once if needed.
3. Play with **`series-x-pc.cmd`** only.
4. Saves live under `data\` — updating `bin\` never deletes them.

Series X PC profile reference: [`tools/shadex-series-x.env`](tools/shadex-series-x.env).

---

## Build from source

Requirements: Windows x64, Rust (see `rust-toolchain.toml`), MSVC Build Tools, Windows SDK (dxc).

```powershell
# From the ShadeX repo root, with vcvars64 loaded:
cargo build -p shadex --release
```

Install into your play package (example):

- Copy `target\release\shadex.exe` → `...\bin\shadex.exe`
- Copy `target\shader-replace\` → `...\bin\shader-replace\`

Do **not** copy over `data\` (saves) or wipe `cache\` unless you intend a cold shader rebuild.

---

## Shaders

- Active replacements: `shaders/replace/` (compiled into `target/shader-replace/` at build time).
- Held back until validated: `shaders/quarantine/`.
- Known-bad foliage meshes: `shaders/disabled/` (never ship active).

Emergency image reference: set `SHADEX_SHADER_REPLACE=0` for one run.

---

## License

GPL-3.0-or-later — see [`LICENSE`](LICENSE).
