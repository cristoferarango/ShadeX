# Contributing to ShadeX

Thank you for helping improve ShadeX.

## Pull request rules

1. Keep PRs small and focused.
2. Never break the Windows NVIDIA play path (`series-x-pc`).
3. State cache impact honestly for shader/host changes (`NONE` / `PARTIAL` / `FULL`).
4. Add tests where practical; say whether you verified in-game.
5. Do not commit `.exe`, `.dll`, game files, dumps, or keys.
6. Contributions are **GPL-3.0-or-later**.

## Local checks

```powershell
cargo test -p shadex-gpu --lib zero_gs
cargo test -p shadex-gpu --lib expand_rect
cargo build --release -p shadex
```

Community: [Discord](https://discord.gg/h46HgH7Xd)
