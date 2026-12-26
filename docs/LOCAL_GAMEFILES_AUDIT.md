# PR:BF2 v1.9.0.1 Compatibility & Local Game-Files Audit

> **Audit Scope:** Strictly read-only diff of `Cihaimasuiro/realitytracker` (`master` @ `cad9c5f`) against a local **Project Reality: BF2 `v1.9.0.1`** installation (`<PR_DIR>/mods/pr/mod.desc` → `<version> 1.9.0.1 </version>`).
> This single document covers both the upstream commit `cad9c5f` compatibility audit and the full local PR:BF2 v1.9.0.1 asset/protocol cross-check.

---

## 1. Executive Summary

| Subsystem | Upstream `cad9c5f` Status | Gap vs PR:BF2 v1.9.0.1 | Impact & Action |
|---|---|---|---|
| **Binary `.PRdemo` Protocol** | Unchanged since 2018–2021 (`PROTOCOL_VERSION = 3`) | **0 new opcodes / 0 new flags** in `realitytracker.pyc` (`mtime` May 2024) | 100% wire-compatible; fix 9 legacy JS decoding bugs in `prdemo-core` (see `PROTOCOL_SPEC.md` §5). |
| **Maps (`Maps/*.png`)** | Updated Feb 27, 2026 (`cad9c5f`) — 86 PNGs (346.7 MB) | **0 missing maps**, **0 outdated minimaps** (MAE ≤ 2.0 across all 85 maps); **1 orphan** (`test_botrange`) | Convert 85 maps to compact WebP/tile pack (~25–35 MB) hosted as a Release pack; drop 346 MB PNGs + 152 MB RAWs from active runtime bundle. |
| **Map Sizes (`mapSizeDict` vs `Heightdata.con`)** | `data.json['height']` matches all 85 maps; `loading.js` `mapSizeDict` only has 59 entries | **33 of 85 PR maps missing** from `loading.js` `mapSizeDict` | Replace `mapSizeDict` with generated `data/maps.toml` (all 85 v1.9.0.1 maps + deleted-map aliases for historical demos). |
| **Heightmaps (`Heightmaps/*.raw`)** | Updated in `cad9c5f` — 86 RAWs (152.7 MB) | **0 SHA-256 mismatches** across all 85 levels; **1 orphan** (`test_botrange`) | Not required for 2D tactical replay; keep optional/on-demand if 3D/elevation inspection is added later. |
| **Factions & Flags (`*_cp`)** | 33 flags in `atlas.png` (33×33) | **0 missing flags** (`32` factions + `neutral` exact 1:1 match with `faction_init.con` & `menu_client.zip`) | Extract optional HD `228×128` PNG faction banners from `menu_client.zip` (`flaglarge_*.png`) for the BF5/BF6 top HUD. |
| **Kits (`data.json['kits']`)** | 28 kit role subnames | **0 missing kit roles** across all `3,023` `Kit` templates in PR v1.9.0.1 | Preserve exact 28-role mapping + graceful fallback icon/badge for any future kit names. |
| **Vehicles & Deployables (`data.json['vehicles']`)** | 807 entries (`cad9c5f` added 86, removed 7) | **10 combat deployables missing** (`deployable_tow`, `deployable_milan`, `deployable_kornet`, `deployable_hj8`, `deployable_50cal_tripod_*`, etc.) + **7 legacy UAV/bipod templates deleted in `cad9c5f`** (breaking 2021 `kashan_desert` demo!) + `uav_pred` missing | Generate `data/vehicles.toml` from PR v1.9.0.1 **including** `objects_common_server.zip` deployables (resolving child turret icons!) **and** a curated legacy alias table (`static_uav_1_4km`, `deployable_50cal_tripod_mec`, etc.). |
| **Icons (`atlas.png` vs `menu_client.zip`)** | `16384 × 64` strip (297 entries, `16–32 px` + one `64×64`) | `mini_stw_mg` removed in `cad9c5f`; `atlas.js` clips `mini_shp_ssac` to `33 px`; `menu_client.zip` contains sharper **`80×35` vehicle HUD silhouettes**, **`64×64` rally icons**, and **`228×128` faction flags** | Build repeatable `tools/extract-tracker-assets` to pack a clean 2D texture atlas + optional HD UI icon pack directly from `<PR_DIR>`. |
| **Real v1.9.0.x `.PRdemo` Fixtures** | Newest bundled demo is **2021 (`PR v1.6.6.1`)** | **0 v1.9.0.x `.PRdemo` files** in repository | Request 1–2 recent v1.9.0.1 `.PRdemo` files in gitignored `test-replays/` before locking Phase 1. |

---

## 2. Audit of Upstream Commit `cad9c5f` & Repo History

Commit `cad9c5f` (*"Updated Tracker for 1.9"*, Feb 27, 2026, by `Mats391`) updated **data files only** (43 files changed; `js/`, `index.html`, `style.css` untouched since 2018–2024):
- **Added 3 maps & heightmaps:** `donbas`, `icebreaker`, `talbisah`.
- **Updated 2 map PNGs & 5 heightmaps:** `road_to_damascus`, `stalingrad` (PNGs); `adak`, `assault_on_grozny`, `operation_brunswick`, `operation_thunder`, `road_to_damascus` (RAWs).
- **Removed 14 deprecated maps/heightmaps:** `bijar_canyons`, `flat_earth`, `gaza_insurgency`, `hiberna`, `icebound`, `iron_thunder`, `jabal`, `khamisiyah_cnc`, `moon`, `operation_archer`, `operation_ghost_train`, `quan`, `qwai1`, `test_tutorial` (plus `wanda_shan_gg.raw`).
- **`data.json` changes:**
  - `atlas`: 292 → 297 (+12 including `saf_cp`, `mini_box_ww2`, `mini_jep_spg`, `mini_jet_9_*`, `mini_jet_11_attack`; **-7 removed**, including `mini_stw_mg`).
  - `vehicles`: 728 → 807 (+86 including `ch_jet_j11b`, `ch_tnk_ztl11`, `ch_the_mi171e`, `mec_ifv_saladin`, `deployable_zu232`, T-55 variants; **-7 removed**: `dp27_bipod` and `static_uav_{1,2}_{1,2,4}km`).
  - `kits`: 28 → 28 (unchanged).
  - `height`: 83 → 86 (+`donbas`, `icebreaker`, `talbisah`).
- **3D prototype bloat left in repo root:** `vertices.rawv` (27.15 MB), `indices.rawi` (6.02 MB), `heightmap.raw` (2.00 MB), `geomdata.json` (0.08 MB). Combined with `Maps/` (346.70 MB) and `Heightmaps/` (152.70 MB), the legacy repo carries **~535 MB of raw binary assets**.

---

## 3. Protocol, Gamemodes & Server Scripts Audit (`mods/pr/python/`)

Verified read-only against `<PR_DIR>/mods/pr/python/game/realitytracker.pyc`, `realityconfig_tracker.py`, `realityconstants.pyc`, and `gamemodes/gpm_*.py`:

- **Protocol Version:** `PROTOCOL_VERSION = 3` (identical to v1.5–v1.6).
- **Default Server Config (`realityconfig_tracker.py`):** `UPDATE_INTERVAL = 0.3`, `CHAT_ENABLE = True`, `CHAT_TEAM = True`, `CHAT_SQUAD = False`, `FILE_PRIVATEDATA_HASH = True`, `FILE_PRIVATEDATA_IP = False`, `SERVER_PORT = 6669` (networking still marked WIP/disabled).
- **All 9 Gamemodes in PR v1.9.0.1 (`gamemodes/gpm_*.py` & level layers):**
  - `gpm_cq` (AAS — 313 layers), `gpm_coop` (328), `gpm_skirmish` (185), `gpm_cnc` (91), `gpm_insurgency` (85), `gpm_vehicles` (38), `gpm_gungame` (20), `gpm_tutorial` (3), plus `gpm_objective` (`gpm_objective.py` exists, 0 active layers).
  - Layers observed across all 85 maps: `16` (217), `32` (188), `64` (236), `128` (105).
- **Projectile Constants (`realityconstants.pyc`):** Exact match with `loading.js` IDs `0..=6` and `32..=41` (no new projectile IDs added in v1.9.0.1).
- **Deployable Tracking (`Vehicle.assetCreated` in `realitytracker.pyc`):** Explicitly tracks `'tow'`, `'hmg'`, `'antiair'`, `'mortar'` assets by calling `bf2.objectManager.getRootParent(PhysicslObject)` and registering them as `Vehicle` records (flagging `tracker_isDeployable = True`), whereas `'outpost'` assets go to `FOB_ADD (0x30)`. This explains why `deployable_tow`, `deployable_milan`, `deployable_50cal_tripod_*` appear in `VEHICLE_ADD (0x21)`!

---

## 4. Maps, Sizes & Minimap Imagery Diff (`mods/pr/levels/*`)

- **Level Count:** `85` levels in PR:BF2 v1.9.0.1 vs `86` in repo `Maps/` and `Heightmaps/`.
  - **Missing from repo:** None (`0`).
  - **Extra orphan in repo (not in PR v1.9.0.1):** `test_botrange` (`Maps/test_botrange.png`, `Heightmaps/test_botrange.raw`, `data.json['height']['test_botrange']`).
- **World Size Distribution across all 85 PR v1.9.0.1 levels (`Heightdata.con`):**
  - `512 m` (`0.5 km`): `2` maps (`deagle5`, `shipment`)
  - `1024 m` (`1.0 km`): `11` maps
  - `2048 m` (`2.0 km`): `42` maps
  - `4096 m` (`4.0 km`): `29` maps
  - `8192 m` (`8.0 km`): `1` map (`the_falklands` — **must be included** in Reality Tracker, unlike Mortar Calculator)
- **Size & Heightmap Parity:**
  - `data.json['height']`: **0 size/scale/bit-resolution mismatches** across all 85 maps.
  - `Heightmaps/*.raw` vs `server.zip/HeightmapPrimary.raw`: **0 SHA-256 mismatches** across all 85 maps.
  - **`loading.js` `mapSizeDict` Gap:** Missing **33 of 85 maps** (`adak`, `ascheberg`, `battle_of_debrecen`, `battle_of_kerch`, `belyaevo`, `brecourt_assault`, `carentan`, `deagle5`, `donbas`, `fields_of_kassel`, `grostok`, `icebreaker`, `kafar_halab`, `korbach_offensive`, `krivaja_valley`, `kunar_province`, `masirah`, `merville`, `musa_qala`, `omaha_beach`, `operation_bobcat`, `operation_brunswick`, `operation_thunder`, `ras_el_masri_2`, `reichswald`, `road_to_damascus`, `rzhev`, `shipment`, `stalingrad`, `stalingrad_summer`, `talbisah`, `vung_ro`, `zakho`). Any pre-Oct-2018 or zero-size header demo on these maps fails in legacy JS.
- **Minimap Image Diff (`Maps/*.png` vs `client.zip/Hud/Minimap/ingameMap.dds`):**
  - Dimensions: `81` maps are `2048×2048` DXT1, `1` map is `2048×2048` DXT5, `3` maps are `1024×1024` DXT1 (`Maps/*.png` matches dimensions 85/85).
  - Pixel comparison (256-point grid sample decoding DXT1/DXT5 directly against PNG pixels): **0 maps exceeded MAE 2.0** — all 85 minimaps in `cad9c5f` are visually current with PR:BF2 v1.9.0.1 and share exact North-up orientation (`0` Y-flip).

---

## 5. Vehicles, Deployables, Kits, Factions & HUD Icons Diff

### 5.1 Vehicles & Deployables (Real Gaps Found!)
Cross-checking `data.json['vehicles']` (`807` entries) against `objects_vehicles_server.zip`, `objects_common_server.zip`, `objects_weapons_server.zip`, `objects_statics_server.zip`, and level `objects_server.zip`:

1. **10 Active Combat Deployables Missing from `data.json`:**
   Because `realitytracker.py` registers the **root parent** (`objects_common_server.zip`), these 10 deployables emit `VEHICLE_ADD` templates that are **absent from `data.json`** and erroneously render as a boat (`mini_shp_light`) in legacy Reality Tracker:
   - **ATGMs:** `deployable_tow`, `deployable_milan`, `deployable_milan_mira`, `deployable_kornet`, `deployable_hj8`, `deployable_spike`
   - **HMGs / GMGs:** `deployable_50cal_tripod_m2`, `deployable_50cal_tripod_dshk`, `deployable_50cal_tripod_kord`, `deployable_50cal_tripod_type85`, `deployable_agl_tripod_us`
   - *(Root cause: their root `.tweak` sets `MiniMapIcon = empty.tga` and mounts the actual weapon/icon on a child `addTemplate` PCO such as `ats_tow` / `ats_milan` / `50cal_tripod`. Our extractor will follow child templates to assign the true ATGM/HMG icon and HUD name!)*
2. **Legacy Regression from `cad9c5f` (7 Removed Templates + Old Deployable Aliases):**
   - `static_uav_1_1km`, `static_uav_1_2km`, `static_uav_1_4km`, `static_uav_2_1km`, `static_uav_2_2km`, `static_uav_2_4km` were deleted in `cad9c5f` (PR v1.9 renamed them to `static_uav_1` / `static_uav_2`), breaking `tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo` (`static_uav_1_4km` now renders as a boat!).
   - Legacy demos also reference `deployable_50cal_tripod_mec`, `deployable_50cal_tripod_us`, `deployable_50cal_tripod_ch` (renamed in PR v1.8/v1.9 to `_dshk`/`_m2`/`_type85`).
   - `uav_pred` (`objects_vehicles_server.zip`) and `50cal_tripod` (`mini_stw_mg`, removed from `atlas` in `cad9c5f`) are also absent.
3. **35 Repo Entries with Empty `MiniMapIcon` & 23 Stale Entries:**
   - 23 obsolete `*_acv_*` / carrier / static-obj templates (`arf_acv_technical`, `us_acv_lavc2`, `gb_carrier_illustrious`, etc.) no longer exist in v1.9.0.1 and have empty `MiniMapIcon` (falling back to `mini_shp_light`).
   - **0 broken atlas references** exist in `data.json['vehicles']` and **0 `MiniMapIcon` mismatches** among the ~780 shared combat vehicles.
4. **MenuIcon Naming Difference:**
   - PR `.tweak` `vehicleHud.vehicleIcon` points to `80×35` wide HUD silhouettes (`tnk_t62`, `jet_mirage`, `the_chinook`, etc.), whereas legacy `data.json['vehicles'][*].MenuIcon` mapped them to `32×32` `menuicon_*` squares. Our extractor can support **both** crisp `32×32` icons (for compact tables) and optional `80×35` silhouettes (for the inspector vehicle detail card).

### 5.2 Kits (`3,023` Templates)
- Every single one of the `3,023` `ObjectTemplate.create Kit` definitions across `objects_common_server.zip`, `objects_weapons_server.zip`, and `factions_server.zip` resolves cleanly via `kit.split('_')[1]` into the `28` entries already present in `data.json['kits']` (**0 missing roles**).

### 5.3 Factions & Flags (`32` Factions + `neutral`)
- All `32` unique `gameLogic.setTeamName` faction codes in `factions_server.zip/faction_init.con` (`arf`, `arg82`, `cf`, `ch`, `chechen90`, `chinsurgent`, `chinsurgent90`, `fr`, `fsa`, `gb`, `gb82`, `ger`, `hamas`, `idf`, `mec`, `meinsurgent`, `nl`, `pl`, `ru`, `ru90`, `saf`, `taliban`, `us`, `usa`, `vnnva`, `vnusa`, `vnusmc`, `ww2ger`, `ww2ger41`, `ww2rus`, `ww2rusearly`, `ww2usa`) plus `neutral` match `atlas.png` (`33/33` exact parity).

### 5.4 Higher-Resolution Icons Available in `menu_client.zip`
Compared to legacy `atlas.png` (where commit `03f8660` forced icons down to `16×16`–`32×32`):

| Asset Category | Legacy `atlas.png` | Available Native in `menu_client.zip` | Recommended Use in BF5/BF6 UI |
|---|---|---|---|
| **Faction Flags** | `33×33` CP icons | `33×33` `.tga` minimap CP + `16×16` nametag `.dds` + **`228×128` PNG** `flaglarge_<faction>.png` | Use `33×33` on map flags; optional crisp small flags in top ticket HUD |
| **Vehicle Minimap Icons** | `16–32 px` (`64×64` carrier clipped by JS bug!) | `32×32` (`160`), `64×64` (`2`), `32×128` (`27` multi-state strips) | Pack full unclipped native resolution (`32×32` / `64×64`) into 2D grid atlas |
| **Vehicle Menu Silhouettes** | `32×32` `menuicon_*` | **`80×35` (`205` wide silhouettes)** + `32×32` (`155`) | Use `32×32` in dense tables; optional `80×35` in selected-vehicle card |
| **Kit Icons** | `30×30` (drawn at `14×14` on map) | `30×30` (`52`), plus `150×45` / `255×68` banners | Keep crisp `30×30` native in atlas, scaled cleanly by DPI |
| **Rally / Commander / Orders** | Drawn as crude Canvas circles / `256×32` strip | **`64×64` `rallypoint_{1..9,commander}.dds`**, `32×32` `icon_buildfob.tga`, `32×32` `icon_mortarspotted.tga`, `32×64` order icons | Use crisp vector + native icons on map for unmistakable readability |

---

## 6. Verification Checklist Before Phase 1
- [x] `realitytracker.pyc` (v1.9.0.1) protocol opcodes & bitmasks verified 100% against `js/parser.js`.
- [x] All 85 PR:BF2 v1.9.0.1 maps, sizes, heightmaps, and minimaps audited.
- [x] All 887+ vehicles/deployables, 3,023 kits, and 33 faction flags audited.
- [ ] **Open Item:** Drop 1–2 real **PR:BF2 v1.9.0.1** `.PRdemo` replays (e.g. from HOG / PRTA / SSG public archives) into a local gitignored `test-replays/` folder to validate real v1.9.0.1 matches alongside the 5 legacy fixtures during Phase 1.
