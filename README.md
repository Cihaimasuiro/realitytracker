# Reality Tracker — PR:BF2 Replay Viewer

A fast, pure-Rust rewrite of [yossizap/realitytracker](https://github.com/yossizap/realitytracker) with a modern **BF5 / BF6 dark tactical HUD** for viewing Project Reality: BF2 `.PRdemo` match recordings across **Desktop (Windows / macOS / Linux)**, **Android (`arm64-v8a`)**, and **Web / iOS Offline PWA (WASM)**.

## Highlights

- **Pure-Rust `.PRdemo` Engine (`prdemo-core`):** Bounds-checked binary Protocol v3 parser (supporting PR v1.9.0.x & legacy recordings), graceful truncated-EOF recovery, periodic keyframe snapshots for `< 1 ms` random scrubbing across 2-hour 100-player matches, and smooth 60 FPS position/yaw interpolation.
- **PR:BF2 v1.9.0.1 HD Assets (`prdemo-assets`):** 622-sprite HD atlas (`data/atlas_hd.png`, `1024×1088`) with 2,364 auto-extracted `.tweak`/`.con` vehicle & emplacement templates (zero boat fallbacks — static AA/SAMs, mortars, ATGMs, HMGs, ACVs, carriers, and hideouts all resolve cleanly), 2,635 humanized PR:BF2 weapon & projectile display names, 28 kit role sprites, 32 HD faction flags, 184 neutral-grayscale vehicle silhouettes, all 85 v1.9.0.1 map world sizes, and lazy single-map WebP loading (`35.5 MB` total for all 85 maps).
- **Combat Forensics & Responsive BF5 / BF6 Tactical HUD (`prdemo-app`):**
  - **Desktop (`>= 720 pt`):** Minimalist asymmetric home screen with PR server-browser sample list and full-window drag-and-drop overlay; centered top faction scoreboard with tabular elapsed match clock; full-bleed map canvas with exact PR `A–M`/`1–13` grid headers & live cursor `K11-kp5` readout; Placed Ordnance forensics separating stationary IEDs, AT/AP mines, claymores, grenade traps, and C4 from flying projectiles (`MINES/IED` layer, `ACTIVE MINES & IEDS` tracker, armed duration, and ±2 s detonation jump); live hover tooltips (vehicle crew, unified live-at-tick player stats, projectile/ordnance owner); bottom-left Selected-Entity Tactical Card (brightened vehicle silhouettes, clickable crew chips, Player Combat Profile with `-5s` death replay sightline); fading movement breadcrumb trails; `M` / right-click Tactical Ruler; `SQUADS` sidebar with fixed `16×16` PR kit role icons; fixed-column `Tab` Match Scoreboard; spoiler-free `LIVE` / `ALL` feed & destroyed-vehicles log; global solid non-overlapping scrollbars; and a zero-jitter fixed bottom playback bar with tabular numerals and `Order::Tooltip` event/time hover previews.
  - **Mobile & Touch (`< 720 pt`):** 2-finger pinch-to-zoom, 1-finger pan with tap-vs-drag protection, compact top ticket pill, thumb-friendly bottom playback dock strictly clearing Android/iOS `SafeInsets`, and 100% opaque `#080B0E` slide-up bottom sheet.
- **Direct `.PRdemo` Opening Everywhere:**
  - **Desktop:** Double-click `.PRdemo` files, drag-and-drop onto the window, CLI (`realitytracker match.PRdemo`), or fetch HTTP(S) URLs directly (no browser CORS limits).
  - **Android:** Storage Access Framework file picker (`OPEN`) + tap `.PRdemo` files directly from Files / Downloads / Discord / WhatsApp (`ACTION_VIEW`).
  - **Web / iOS PWA:** Supports `?demo=<url>&t=H:MM:SS&cx=&cy=&czoom=` deep links, local file picker, drag-and-drop, and Safari **Add to Home Screen** offline caching.

## Installation

Download installers from the **Releases** page:

| Platform | Recommended Offline Installer (All 85 Maps Included) | Portable / Alternative |
| --- | --- | --- |
| **Windows (`x86_64`)** | `realitytracker-<ver>-windows-x86_64-setup.exe` (wizard, per-user default) or `.msi` (Program Files) | `realitytracker-windows-x86_64-portable.zip` + `pr-tracker-maps-pack.zip` |
| **macOS (`arm64` / `x86_64`)** | `realitytracker-<ver>-macos-arm64.dmg` (Apple Silicon) or `-x86_64.dmg` (Intel) | `realitytracker-macos-*-portable.zip` + `pr-tracker-maps-pack.zip` |
| **Linux (`x86_64`)** | `.AppImage` (universal), `.deb` (Ubuntu/Debian), `.rpm` (Fedora/RHEL), `.pkg.tar.zst` (Arch) | `realitytracker-linux-x86_64-portable.tar.gz` + `pr-tracker-maps-pack.zip` |
| **Android (`arm64-v8a`)** | `realitytracker-<ver>-android-arm64.apk` (16 KB page-aligned offline APK) | Override individual maps in `Android/data/org.realitytracker.app/files/packed_maps/` |
| **Web / iOS** | Hosted GitHub Pages PWA (Safari → **Share → Add to Home Screen**) | `realitytracker-web-pwa.zip` + `pr-tracker-maps-pack.zip` |

> **First-Launch Notes (Unsigned Desktop Builds):**
> - **Windows:** SmartScreen may prompt once — click **More info** → **Run anyway**.
> - **macOS:** Right-click **RealityTracker.app** → **Open**, or run `xattr -cr /Applications/RealityTracker.app`.

### Map Override Priority

Per-map user overrides always take precedence over bundled maps:
1. `--maps-dir <dir>` CLI flag or `PR_MAPS_DIR` environment variable
2. OS user data folder:
   - Windows: `%APPDATA%\realitytracker\packed_maps\`
   - macOS: `~/Library/Application Support/realitytracker/packed_maps/`
   - Linux: `~/.local/share/realitytracker/packed_maps/`
   - Android: `Android/data/org.realitytracker.app/files/packed_maps/`
3. Bundled installation maps (`<exe_dir>/packed_maps`, `RealityTracker.app/Contents/Resources/packed_maps`, `/usr/share/realitytracker/packed_maps`, or APK `assets/`).

## Building From Source

```bash
# Run tests (pure Rust — zero Node.js required)
cargo test --workspace

# Run desktop viewer
cargo run --release -p prdemo-app -- examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo

# Build WASM PWA (requires trunk + wasm32-unknown-unknown target)
cd web && trunk build --release

# Regenerate HD atlas + WebP map pack from a local PR:BF2 install (read-only)
cargo run --release -p extract-tracker-assets -- --pr-dir "<path-to-PR-BF2>" --webp-quality 68
```

## Workspace Structure

- `crates/prdemo-core` — Zero-UI binary `.PRdemo` parser, keyframe snapshot index, interpolation, and event search engine.
- `crates/prdemo-assets` — Embedded HD sprite atlas/manifest catalog and lazy single-map WebP/PNG loader.
- `crates/prdemo-app` — Responsive BF5/BF6 `egui`/`eframe` viewer for Desktop and Web/WASM.
- `crates/prdemo-android` + `android/` — Android `arm64-v8a` `NativeActivity` entry point, SAF picker, `ACTION_VIEW` receiver, and 16 KB page-aligned Gradle project.
- `tools/extract-tracker-assets` — Repeatable read-only PR:BF2 asset extractor (`--pr-dir` / `PR_DIR`).
- `packaging/` — Windows Inno Setup & WiX v5, Linux `.desktop` / MIME XML / `nfpm.yaml` / `AppRun`.
- `web/` — Trunk WASM PWA shell and Service Worker.
- `docs/` — [PROTOCOL_SPEC.md](docs/PROTOCOL_SPEC.md), [LOCAL_GAMEFILES_AUDIT.md](docs/LOCAL_GAMEFILES_AUDIT.md), [REWRITE_PLAN.md](docs/REWRITE_PLAN.md).

## License & Attribution

Licensed under **GPL-3.0-only** — see [LICENSE](LICENSE).

Originally created by **Yossi Zap** ([yossizap/realitytracker](https://github.com/yossizap/realitytracker)) with PR v1.9 data updates by **Mats391** and contributions from the Project Reality community.
