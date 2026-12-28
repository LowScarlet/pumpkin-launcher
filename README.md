# Pumpkin Launcher

Lightweight, portable, open-source **Minecraft: Java Edition** launcher built with **Rust**, **Tauri v2**, **React**, **Tailwind CSS**, and [`lighty-launcher`](https://crates.io/crates/lighty-launcher) for the **PumpkinCraft / Pumpkin Project** community ([pumpkinproject.my.id](https://pumpkinproject.my.id)).

## Key Features
- **Lightweight & Portable (Windows & Linux x86_64):** Native Tauri v2 desktop app (~11 MB) storing `configs/`, `instances/`, `jre/`, and `cache/` right alongside the executable — no installer required.
- **Independent Multi-Instance Manager (ATLauncher-style):** Isolated `instances/<id>/` folders with independent Minecraft versions, Fabric/Vanilla loaders, RAM allocation, Java runtime (Temurin/Zulu/GraalVM/Liberica), pinning, and last-played sorting.
- **Fabric Mod Manager & Modrinth Version Picker:** Built-in curated performance presets (*Sodium, Fabric API, Lithium, FerriteCore, ImmediatelyFast, Entity Culling, Mod Menu, Simple Voice Chat, Iris Shaders*), live Modrinth search, official mod icons, per-mod version pinning, and `.jar` ↔ `.jar.disabled` toggles.
- **3D Dressing Room & Multi-Account (Microsoft Premium + Offline):** 1-click Microsoft OAuth 2.0 PKCE browser login with OS keyring token storage (Windows Credential Manager / Linux Secret Service), accurate `skinview3d` previews, and persistent offline skin caching.
- **1-Click Self-Updater & Patch Notes:** Automated release checks with SHA-256 verification for both Windows and Linux, offline-cached patch notes, and live console logs.
- **UI Scaling, Collapsible Sidebar, System Tray & Discord Rich Presence:** Native WebView zoom (`75%`–`150%`), compact icon-only sidebar toggle, minimize-to-tray while playing, live world map tab, vote hub, and pure-Rust Discord IPC Rich Presence.

## Download
Official builds are published via [GitHub Releases](https://github.com/LowScarlet/pumpkin-launcher/releases) and the [Pumpkin Project Download Page](https://pumpkinproject.my.id/download/pumpkin-launcher).

## Code Signing Policy
Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

### Team Roles
- **Committers / Authors:** [@LowScarlet](https://github.com/LowScarlet) and open-source contributors (e.g. [@Acvetum](https://github.com/Acvetum))
- **Reviewers:** [@LowScarlet](https://github.com/LowScarlet)
- **Approvers:** [@LowScarlet](https://github.com/LowScarlet)

All official release binaries are built automatically from tagged commits in this public repository via [GitHub Actions](.github/workflows/release.yml) and published with `SHA256SUMS.txt` checksums.

## Privacy Policy
Pumpkin Launcher does not collect telemetry or transmit personal credentials to Pumpkin Project servers. Read the full [Privacy Policy](./PRIVACY.md).

## Build from Source
### Prerequisites
- [Node.js 20+](https://nodejs.org/)
- [Rust stable toolchain](https://rustup.rs/)
- On Linux: `libwebkit2gtk-4.1-dev`, `libxdo-dev`, `libssl-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `pkg-config`

### Commands
```bash
npm ci
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo build --release --manifest-path src-tauri/Cargo.toml --features custom-protocol
```

Windows local release helper:
```powershell
powershell -ExecutionPolicy Bypass -File .\release.ps1 -Version 1.0.5
```

## License
Released under the [MIT License](./LICENSE).
