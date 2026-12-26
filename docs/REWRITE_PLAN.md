# Rust Rewrite Architecture & Implementation Plan (`Cihaimasuiro/realitytracker`)

> **Branch:** `rewrite-rust` (`master` remains untouched as an upstream mirror of `yossizap/realitytracker`).
> **License:** **GPL-3.0-only** (`LICENSE` retained intact with upstream attribution to `yossizap` and contributors).
> **Scope:** Complete rewrite of Reality Tracker in pure Rust (`egui` / `eframe` on `glow`) with a compact, zero-clutter **BF5 / BF6 Tactical Dark HUD** across **Desktop** (Windows / Linux / macOS), **Web / iOS WASM PWA** (GitHub Pages), and **Android** (`arm64-v8a`).

---

## 1. Guiding Principles & Constraints

1. **Zero Duplicated Logic:** One pure-Rust `.PRdemo` engine (`prdemo-core`) compiles unchanged to native x86_64/ARM64, `wasm32-unknown-unknown`, and `aarch64-linux-android`.
2. **Pragmatic Minimalism (YAGNI):** Keep crate boundaries sharp and small; avoid speculative traits, plugin layers, or unused 3D terrain engines until explicitly needed.
3. **Preserve Legacy Code Until Parity Is Proven:** Do not delete `js/`, `index.html`, or `examples/` until Phase 1 golden parity tests pass against the legacy JS parser via Node.
4. **No Personal Paths in Git:** Every extractor tool takes `--pr-dir <path>` or `PR_DIR` env var; never hardcode local Windows paths.
5. **Compact, Zero-Slop Tactical UI:** Dense, crisp typography and padding, `0px` corners, hairline borders, solid opaque drawers, zero decorative pills/ornaments.

---

## 2. Cargo Workspace Layout

Modeled directly on the proven cross-platform Rust layout used in `Project-Reality-Mortar-Calculator`:

```text
realitytracker/
├── Cargo.toml                       # Workspace manifest (default-members excludes prdemo-android)
├── LICENSE                          # GPL-3.0 (preserved verbatim)
├── crates/
│   ├── prdemo-core/                 # Pure Rust, zero UI/IO: parser, state machine, keyframes, events, search
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── wire.rs              # Bounds-checked LE binary reader + zlib/gzip/raw envelope auto-detect
│   │   │   ├── protocol.rs          # All 33 opcodes, PlayerUpdateFlags, VehicleUpdateFlags, enums
│   │   │   ├── state.rs             # WorldState (players, vehicles, flags, FOBs, rallies, caches, orders, proj)
│   │   │   ├── timeline.rs          # ReplayIndex: parsed frames, keyframe snapshots, O(1) seek, 60 FPS interp
│   │   │   ├── events.rs            # Indexed Kill, Revive, Chat, KitAlloc, VehicleDestroyed, FlagCap, Bookmark logs
│   │   │   └── diagnostics.rs       # Non-fatal ParseReport (truncated EOF, unknown opcodes/templates)
│   │   └── tests/
│   │       └── js_parity.rs         # Integration tests comparing against Node golden JSON snapshots
│   ├── prdemo-assets/               # Sprite atlas, vehicle/kit/map metadata, lazy MapProvider abstraction
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── catalog.rs           # Embedded data/maps.toml, data/vehicles.toml, data/kits.toml + legacy aliases
│   │   │   ├── atlas.rs             # 2D atlas slicing + 4-color team/selection tint cache
│   │   │   └── maps.rs              # MapProvider trait: LocalDir, HttpFetch (native/WASM), MapGallery tiles, Android AssetManager
│   ├── prdemo-app/                  # Shared egui/eframe BF5/BF6 viewer (Desktop + WASM + Mobile layout)
│   │   ├── src/
│   │   │   ├── lib.rs               # App state, playback loop, URL/CLI deep-link handling (?demo=&t=&cx=&cy=&czoom=)
│   │   │   ├── main.rs              # Native desktop entrypoint (+ .PRdemo CLI arg / file association)
│   │   │   ├── web.rs               # WASM entrypoint (eframe::WebRunner, drag-and-drop, query params, clipboard)
│   │   │   ├── fetch.rs             # Native CORS-free HTTP fetch (ureq/reqwest) + WASM fetch bridge
│   │   │   ├── theme.rs             # BF5/BF6 visual tokens (0px corners, obsidian surfaces, tactical faction colors)
│   │   │   ├── camera.rs            # World<->Screen transform, zoom-to-cursor, 2-finger pinch, 1-click Follow/Lock
│   │   │   ├── canvas.rs            # Interactive map renderer: minimap, DOD polygons, flags, FOBs, rallies, players, FOV, vehicles, kill lines, orders, projectiles
│   │   │   ├── hud_top.rs           # Top HUD strip (Desktop full bar / Mobile compact ticket+clock pill)
│   │   │   ├── hud_timeline.rs      # Bottom timeline scrubber with clickable event ticks, speed presets, transport
│   │   │   ├── inspector.rs         # Tabbed right panel (Desktop) / slide-up opaque sheet (Mobile): SQUADS, FEED, ASSETS, LAYERS
│   │   │   └── safe_insets.rs       # Android/iOS SafeInsets + responsive breakpoint (< 720 pt = Mobile)
│   └── prdemo-android/              # Android NativeActivity cdylib (libprdemo_android.so), SafeInsets JNI, SAF file picker
├── tools/
│   ├── extract-tracker-assets/      # Repeatable Python stdlib / Rust CLI (`--pr-dir` / `PR_DIR`) for v1.9.0.1+ assets
│   └── js-golden-export.mjs         # Node harness running legacy js/protocol.js + js/parser.js to dump reference JSON
├── data/                            # Generated compact metadata tracked in Git (< 300 KB total)
│   ├── maps.toml                    # All 85 PR v1.9.0.1 maps (size, dimensions) + legacy deleted-map aliases
│   ├── vehicles.toml                # All PR v1.9.0.1 vehicles + 10 missing deployables + legacy aliases
│   ├── kits.toml                    # 28 kit role mappings
│   └── atlas_hd.png + atlas.toml    # Clean 2D packed sprite atlas (unclipped 64×64, native 32×32, 33×33 flags)
├── web/                             # Trunk WASM PWA shell (index.html, Trunk.toml, manifest.webmanifest, sw.js)
├── android/                         # Gradle wrapper (16 KB page-aligned arm64-v8a APK)
├── packaging/                       # Desktop installers (WiX/NSIS + .PRdemo file association, .desktop, .dmg)
├── docs/                            # PROTOCOL_SPEC.md, LOCAL_GAMEFILES_AUDIT.md, REWRITE_PLAN.md
└── test-replays/                    # Gitignored folder for local PR v1.9.0.1+ real match `.PRdemo` files
```

---

## 3. Core Engine Design (`crates/prdemo-core`)

### 3.1 Zero-Panic Forward-Resilient Binary Parser
- **No `unwrap()` / unchecked indexing** anywhere in `prdemo-core`; every read goes through `ByteReader<'a>` returning `Result<T, ParseError>`.
- **Decompression:** Auto-detects any valid zlib header, gzip header, or uncompressed stream. Truncated deflate streams still yield all decoded bytes up to the truncation point.
- **Unknown Opcodes / Future PR Updates:**
  - Frame boundaries are length-prefixed (`u16 LE`), so any unknown future opcode is safely skipped without losing byte alignment for the rest of the match, and recorded in `ParseReport::unknown_opcodes`.
  - Unknown vehicle templates, kit names, faction flags, or map names never panic — `prdemo-assets` renders a clean fallback icon/label displaying the raw template string and logs it in `ParseReport`.
- **Correctness Fixes Over Legacy JS:** Uses `u16` frame lengths, `u8` tick deltas, unsigned `ServerDetails` fields, fixes `ProjUpdate` rotation, handles multi-vehicle `VEHICLE_ADD` frames, and fixes `0x35` chat channel label.

### 3.2 Memory-Efficient Keyframe Snapshot Index & O(1) Seeking
A 2-hour 100-player match (~24,000 ticks at `0.3 s/tick`, ~10 MB inflated):
- **Single-Pass Parse & Indexing:**
  1. Split decompressed buffer into lightweight zero-copy `(offset: u32, len: u16, opcode: u8)` frame slices (applying the legacy projectile 1-tick reorder rule), keeping only the single decompressed `Vec<u8>` buffer (~2–10 MB).
  2. Step through all ticks once to build:
     - `tick_to_time: Vec<f32>` (cumulative match seconds per tick)
     - `tick_frame_start: Vec<u32>` (frame index starting each tick)
     - **Periodic Keyframe Snapshots** every `64` ticks (~`19.2 s` at `0.3 s/tick`) → ~375 keyframes for a 2-hour match. Using compact integer IDs + interned `String` pool (`StringTable`) for player names, kit names, and vehicle templates, each keyframe is ~8–12 KB (**~3–5 MB total RAM** vs legacy JS's 150+ MB `JSON.stringify` clones!).
     - **Pre-indexed Event Streams** (kills, revives, chats, kit allocations, vehicle destructions, flag captures, FOB placements/removals) with `(tick, world_x, world_z)` so searching/filtering the feed and jumping to an incident is instantaneous without mutating DOM nodes.
- **Random Seek (`seek_to_tick(target)`):**
  - Jump to nearest keyframe `<= target` in O(1) (`target / 64`), then replay at most `63` ticks (`< 1 ms` native, `< 3 ms` WASM — well under the `< 10 ms` target).
- **60 FPS Interpolation:**
  - Maintain `prev_state` (tick `k`) and `curr_state` (tick `k+1`) positions/yaws for active players, vehicles, and projectiles, interpolating linearly (`lerp`) and shortest-arc angularly (`lerp_angle_deg`) at `alpha ∈ [0, 1]`. Reset interpolation history on respawn (`ISALIVE` transition) or seek.

---

## 4. Asset Pipeline & Map Hosting (`tools/extract-tracker-assets` + `prdemo-assets`)

### 4.1 Repeatable Asset Extractor (`--pr-dir <path>` / `PR_DIR`)
A self-contained Python 3 stdlib (or Rust workspace CLI) tool that reads `<PR_DIR>/mods/pr/` strictly read-only and regenerates:
1. **`data/maps.toml`:** Reads all 85 levels' `Heightdata.con` + `client.zip/Hud/Minimap/ingameMap.dds` dimensions, plus appends a preserved `[legacy_aliases]` table for the 14 pre-v1.9 removed maps (`bijar_canyons`, `jabal`, `qwai1`, etc.) so historical replays still know their exact `map_size_km`.
2. **`data/vehicles.toml`:** Scans `objects_vehicles_server.zip`, `objects_common_server.zip`, `objects_weapons_server.zip`, `objects_statics_server.zip`, and level `objects_server.zip`. For root deployables with `empty.tga` (`deployable_tow`, `deployable_milan`, `deployable_kornet`, `deployable_hj8`, `deployable_spike`, `deployable_50cal_tripod_*`, `deployable_agl_tripod_us`), resolves the child weapon PCO's `MiniMapIcon`/`HudName`. Merges a curated legacy alias table (`static_uav_{1,2}_{1,2,4}km`, `deployable_50cal_tripod_{mec,us,ch}`, `uav_pred`) so 2018–2021 demos render accurate icons instead of `mini_shp_light`.
3. **`data/kits.toml`:** Verifies all `Kit` templates in `objects_common_server.zip` against the 28 role icons and flags any new v1.9.x/v2.x roles immediately.
4. **`data/atlas_hd.png` + `data/atlas.toml`:** Packs all icons from `menu_client.zip` into a compact power-of-two 2D texture atlas (e.g. `1024 × 1024` instead of `16384 × 64`, avoiding WebGL/mobile `MAX_TEXTURE_SIZE = 4096` failures!) preserving full unclipped `64×64` icons (`mini_shp_ssac`, rally markers), `33×33` CP flags, `32×32` vehicle icons, and `30×30` kits.
5. **Map Pack (`packed_maps/*.webp` + `manifest.json`):** Converts all 85 `ingameMap.dds` minimaps to crisp lossy/near-lossless WebP (`2048×2048`, q88 → ~300–450 KB each, **~30 MB total** vs 346.7 MB PNGs!).

### 4.2 Lazy Map Loading & Hosting Strategy (Keeping Git & WASM Light)
- **Never bundle all 85 maps into the WASM binary or Git history.**
- **Host a dedicated `maps-v1.9.0.1` GitHub Release asset** (`prtracker-maps-v1.9.0.1.zip`, ~30 MB) plus individual static WebP files on GitHub Pages / CDN (`maps/{name}.webp`).
- **Single active map in memory:** Switching replays drops the previous minimap GPU texture immediately.
- **Resolution cascade in `prdemo-assets::MapProvider`:**
  1. Local extracted/cached `packed_maps/{map}.webp` (Desktop / Android cache, offline-capable).
  2. On-demand HTTPS fetch of `{map}.webp` (GitHub Pages / Release mirror) or PR MapGallery tiled fallback (`https://mapgallery.realitymod.com/...`), with legacy `Maps/{map}.png` compatibility.
  3. Graceful procedural tactical grid fallback if completely offline without cached map (still fully playable!).

---

## 5. BF5 / BF6 Tactical HUD Design (`crates/prdemo-app`)

### 5.1 Visual System (`theme.rs`)
Strict adherence to both the BF5/BF6 aesthetic and compact zero-slop UI rules:
- **Geometry:** `0px` rounding everywhere, `1px` hairline `#2A313A` dividers, tight compact padding (`4–6 px` desktop, `8 px` touch).
- **Surfaces:** Canvas `#06080B`, Primary HUD `#0A0D11`, Solid Opaque Drawers/Sheets `#080B0E` (100% opaque — zero bleed-through over bright desert maps), Active/Selected inverted `#F5F7FA` bg with `#080B0E` text.
- **Typography:** Condensed geometric uppercase headers (`11–12 pt`, tracked) + tabular monospace (`JetBrains Mono` / egui mono) for tickets, clock, speed, K/D, distances, and coordinates.
- **Tactical Palette:**
  - BLUFOR (Team 2): `#4DB8FF` | OPFOR (Team 1): `#E84545` | Neutral: `#8B95A1`
  - Selected Entity: `#F5F7FA` / `#FFD166` outline | Selected Squad: `#39E58C`
  - Squad Colors (1–9): High-contrast palette legible on both bright desert (`kashan_desert`) and dark/snow maps (`icebreaker`), white SL rings, subtle semi-transparent FOV cones, animated fading kill lines + death/revive pulse markers.
- **Zero AI Slop:** Plain tabular numbers and clean text labels; no decorative badges, count bubbles, or gradient wrappers.

### 5.2 Responsive Breakpoints (`< 720 pt` Mobile vs `>= 720 pt` Desktop)
- **Desktop (`>= 720 pt`):**
  - **Top HUD Strip (`32–36 pt`):** `MAP · LAYER · MODE` | `BLUFOR [Flag] TICKETS` vs `OPFOR TICKETS [Flag]` (with Insurgency Intel readout + live ticket delta) | `CLOCK` | `OPEN` / `URL` / `EXAMPLES` / `COPY LINK` / `INSPECTOR` toggle.
  - **Full-Bleed Map Canvas:** Smooth zoom-to-cursor, drag pan, double-click squad select, single-click entity select + **1-click Follow/Lock Camera** button, crisp atlas icons, optional PR gridlines (`A1–M13`), DOD polygons, flag cap radii, air altitude readouts, SL order vectors, projectiles, and live kill lines.
  - **Docked Collapsible Right Inspector (`300–340 pt`, zero floating jQuery popups):**
    - `SQUADS`: Team 2 (BLUFOR) & Team 1 (OPFOR) squad tree with K/D, kit icon, vehicle icon, alive/dead dim state; click squad to filter/highlight; `1–9` (BLUFOR) & `Shift+1–9` (OPFOR) hotkeys preserved.
    - `FEED`: Unified searchable/filterable **Kills / Revives / Chat / Kits / Vehicles Destroyed / Flag Caps** log. Clicking any row jumps timeline to `tick - 1`, highlights the coordinates, and pans camera to the incident.
    - `ASSETS`: Live occupied/empty vehicles (grouped by team with seat roster & HP bar), active FOBs, rallies, caches, and flags — click to locate or lock camera.
    - `LAYERS`: Clean compact checkboxes (DOD, Empty Vehicles, Flag Radius, Kill Lines, Kit Icons, FOV Cones, Player Names, Dead/Incap, Health Bars, Air Height, SL Orders, Projectiles, PR Grid, Clamp to Map, UI Scale) + Bookmarks manager.
  - **Bottom Cinematic Timeline Bar (`42 pt`):** Play/Pause (`Space`), Step Back/Forward (`←`/`→`, `Shift+←/→`), Speed selector (`0.5x`, `1x`, `2x`, `4x`, `8x`, `16x`, `32x`, `64x`), Add Bookmark, and a full-width scrubber with **clickable event tick marks** (bookmarks, flag caps, cache destroys, major vehicle kills) + hover timestamp tooltip.
- **Mobile (`< 720 pt`, respecting `SafeInsets`):**
  - Full-screen map canvas with **2-finger pinch-to-zoom** and **1-finger pan** (drag threshold prevents accidental icon taps).
  - Compact top bar below `SafeInsets.top`: `BLU TICKETS | HH:MM:SS | OPF TICKETS` + `OPEN`.
  - Bottom thumb dock above `SafeInsets.bottom`: large Play/Pause (`>= 44 pt`), wide scrub slider, speed cycle button (`1x→2x→4x→8x→16x`), and single `MENU` button.
  - Slide-up **100% opaque** bottom sheet (`SQUADS` / `FEED` / `ASSETS` / `LAYERS`) with `>= 40 pt` touch targets + compact tap-entity bottom detail card (`Follow` / `Stats` / `Close`).

### 5.3 Cross-Platform Demo Loading
- **Native Desktop & Android:** Direct HTTPS `.PRdemo` URL fetching (zero browser CORS failures on HOG/PRTA/SSG archive links!), local file picker (Android SAF / native dialog), drag-and-drop, and OS `.PRdemo` file association on Desktop.
- **Web / iOS WASM PWA:** `?demo=<url>&t=&cx=&cy=&czoom=` deep links, local drag-and-drop / `<input type="file">`, built-in `examples/` picker, clipboard share link (`copyTrackerLink`), and clear CORS diagnostic banner if a remote server lacks `Access-Control-Allow-Origin`.

---

## 6. Phased Execution Roadmap & Quality Gates

### Phase 1: Pure-Rust `.PRdemo` Core + Golden JS Parity + Asset Extractor
1. Scaffold Cargo workspace (`Cargo.toml`, `crates/prdemo-core`, `crates/prdemo-assets`).
2. Build `tools/js-golden-export.mjs` (runs legacy `js/protocol.js` + `js/parser.js` in Node on all 5 repo `.PRdemo` files, exporting reference JSON: `ServerDetails`, tick count, duration, sample-tick snapshots of players/positions/yaws/vehicles/tickets/flags/FOBs/rallies/caches, and full kill/revive/chat/kit/vehicle-destroy counts).
3. Implement `crates/prdemo-core` and pass `js_parity.rs` asserting exact/tolerance parity against all 5 bundled demos (+ any user-supplied v1.9.0.1 demos in `test-replays/`).
4. Benchmark parse time, `< 10 ms` random seek latency, and memory footprint (`cargo test --release`).
5. Implement `tools/extract-tracker-assets` (`--pr-dir`) and generate `data/maps.toml`, `data/vehicles.toml`, `data/kits.toml`, and `data/atlas_hd.png`.

### Phase 2: BF5 / BF6 Tactical HUD (`crates/prdemo-app`)
1. Implement `theme.rs`, `camera.rs`, `canvas.rs`, `hud_top.rs`, `hud_timeline.rs`, `inspector.rs`, `safe_insets.rs`, and `fetch.rs`.
2. Wire all keyboard hotkeys (`Space`, `←`/`→`, `1–9`, `Shift+1–9`, `Z/X/C/T/R/K/I/H`) and touch gestures (pinch zoom, pan, tap-to-inspect, follow camera).
3. Add headless UI regression tests rendering Desktop (`1440×900`) and Mobile (`390×844` with non-zero `SafeInsets`) viewports verifying zero overlap, readable contrast, and layout invariants.

### Phase 3: Cross-Platform Packaging, CI/CD & Legacy Cleanup
1. **Web PWA (`web/`):** Trunk WASM build (`< 2 MB` gzipped) + GitHub Pages deploy workflow, serving lazy `.webp` maps.
2. **Desktop Packaging (`packaging/`):** Windows (`setup.exe` + `.msi` + portable `.zip` with `.PRdemo` file association), macOS (`.dmg`), Linux (`.AppImage`, `.deb`, `.rpm`, `.pkg.tar.zst`).
3. **Android (`crates/prdemo-android` + `android/`):** Signed 16 KB page-aligned `arm64-v8a` APK with `SafeInsets` and SAF `.PRdemo` file picker.
4. **CI Quality Gates (`.github/workflows/`):**
   - `cargo test --workspace --locked`
   - 3-target `cargo clippy -- -D warnings`: native host, `wasm32-unknown-unknown`, and `aarch64-linux-android`
   - WASM gzip size budget check (`< 2 MB`)
   - Headless Desktop + Mobile UI regression suite
5. Archive/remove legacy jQuery frontend and raw 500 MB `Maps/`/`Heightmaps/`/`*.rawv` bloat on `rewrite-rust` once all parity and visual gates pass (`master` remains untouched).
