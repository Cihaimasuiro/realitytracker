# Reality Tracker `.PRdemo` Binary Protocol Specification

> **Verified against:**
> - Legacy web viewer: `js/protocol.js`, `js/parser.js`, `js/loading.js`, `js/canvas.js`, `js/maprenderer.js`, `js/atlas.js`, `js/helperfunctions.js`
> - PR:BF2 **v1.9.0.1** server script: `mods/pr/python/game/realitytracker.pyc` (`PROTOCOL_VERSION = 3`, `realityconstants.pyc`, `realityconfig_tracker.py`)
> - Bundled replays: `tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo` and all 4 files in `examples/`

---

## 1. Container & Framing

### 1.1 Compression Envelope
Finished `.PRdemo` files are compressed by `realitytracker.py` (`Output.zipFile`) using Python `zlib.compressobj()` (default level 6, producing raw **zlib** RFC 1950 header `0x78 0x9C`, NOT gzip). Incomplete live/crash files (`.PRdemo.incomplete`) are uncompressed raw message streams.

- **Legacy JS bug:** `loading.js:checkIfGZAndInflate()` only checks `buf[0] == 0x78 && buf[1] == 0x9C`. Any valid zlib level (`0x78 0x01`, `0x78 0x5E`, `0x78 0xDA`) or gzip-wrapped file (`0x1F 0x8B`) fails.
- **Rust parser rule:** Auto-detect:
  1. Valid zlib header: `(b[0] & 0x0F) == 8 && (b[0] >> 4) <= 7 && (((b[0] as u16) << 8 | b[1] as u16) % 31 == 0)` → inflate with `flate2` zlib decoder (tolerating truncated trailing deflate stream gracefully if EOF is reached mid-stream).
  2. Gzip magic: `b[0] == 0x1F && b[1] == 0x8B` → inflate with gzip decoder.
  3. Otherwise → parse directly as raw uncompressed message stream.

### 1.2 Message Frame Format
All multi-byte integers and IEEE-754 floats are **little-endian (`<`)**. Strings are **null-terminated (`0x00`)** single-byte Latin-1/ASCII C-strings (`cstr`).

```text
+--------------------+--------------------+---------------------------------+
| length: u16 LE     | opcode: u8         | payload: [u8; length - 1]       |
+--------------------+--------------------+---------------------------------+
  <--- 2 bytes ---->   <----------- `length` bytes total ------------------>
```

- `Output.writeToFile()` packs `length = len(payload) + 1` via `struct.pack('<H', ...)`.
- **Legacy JS bug:** `parser.js:getNextMessage()` reads length with signed `getInt16(0, true)`, breaking packets > `32,767` bytes. Rust **must** read `u16`.
- **Termination & Crash Truncation:**
  - Normal end of file: `MESSAGETYPE_ROUNDEND (0xF0)` with `length == 1` (0 payload bytes).
  - Truncated / server-crash recordings (confirmed in root `tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo`, which ends with opcode `0x10` and `25` trailing truncated bytes):
    - Stop cleanly when `pos + 2 > len`, `length == 0`, or `pos + 2 + length > len`.
    - If the last complete message is not `0xF0`, drop the last message (matching legacy `messageArray.updateNewMessages()`), record a non-fatal `Diagnostic::TruncatedStream`, and keep all prior ticks playable.

### 1.3 Tick Ordering & Projectile Reordering
- The server writes state diff messages (`Player`, `Vehicle`, `SLOrders`, `Projectiles` via `SendDiffClasses`) plus asynchronous event messages (`Kill`, `Chat`, `FlagUpdate`, `Fob`, `Rally`, `Cache`, `Revive`, `KitAllocated`, `SquadName`, `Tickets`) followed by a `MESSAGETYPE_TICK (0xF1)` marker every `UPDATE_INTERVAL` (default `0.3s`, older demos `0.5s`).
- **Projectile Reordering Rule (`parser.js:messageArray.addMessage`):** When indexing messages, `PROJ_UPDATE (0x90)`, `PROJ_ADD (0x91)`, and `PROJ_REMOVE (0x92)` are spliced **immediately before the previous `TICK (0xF1)` message** (one tick earlier) so 60 FPS interpolation does not lag behind visual impacts. Preserve this behavior for golden parity.
- **Legacy JS bug:** `parser.js:1383` wrote `if (MessageType == MESSAGETYPE.TICK || MESSAGETYPE == MessageType.ROUNDEND)` (`MessageType` is a number, so `MessageType.ROUNDEND` is `undefined`). Rust breaks the tick loop cleanly on `0xF1 | 0xF0`.

### 1.4 Team ID Convention (Critical — Inverted Variable Names in Upstream)
In the BF2 / PR:BF2 engine and on the wire:

| Wire Team ID | Meaning | Standard HUD Faction Color | `ServerDetails` Order | `Tickets` Opcode |
|---:|---|---|---|---|
| `0` | Neutral / Unassigned | Gray | — | — |
| `1` | **OPFOR** (Team 1) | Red (`#E84545`) | 1st team string & 1st tickets field | `0x52` (`TICKETS_TEAM1`) |
| `2` | **BLUFOR** (Team 2) | Blue (`#4DB8FF`) | 2nd team string & 2nd tickets field | `0x53` (`TICKETS_TEAM2`) |

> **Warning:** `realitytracker.py` internally named its constants `BLUFOR = 1`, `OPFOR = 2` (inverted from BF2), and `js/canvas.js` similarly named `opSquadColors[0] = '#0000FF'` (blue) vs `bluSquadColors[0] = '#FF0000'` (red). On the wire, however, **Team 1 is ALWAYS OPFOR** (e.g., `RU`, `MEC`, `TALIBAN`) and **Team 2 is ALWAYS BLUFOR** (e.g., `US`, `USA`, `GB`, `CH` on Black Gold). Confirmed against `korengal` (`team1 = TALIBAN, tickets1 = 3 caches`; `team2 = USA, tickets2 = 650`) and `kashan_desert` (`team1 = MEC`, `team2 = US`).
> - Hotkeys: `1–9` selects Team 2 (BLUFOR) squads `1–9`; `Shift+1–9` selects Team 1 (OPFOR) squads `1–9`.
> - Team+Squad packed byte (`u8`) used in `RALLY_*`, `SQUADNAME`, `SLORDERS`:
>   `teamsquad = (team - 1) * 128 + squad` → `team = (teamsquad >> 7) + 1`, `squad = teamsquad & 0x7F` (squad `0` = Commander/Unassigned, `1..=9` = squads 1–9).

---

## 2. Complete Opcode Reference (PR:BF2 v1.9.0.1 — Protocol v3)

All 33 opcodes defined in `realitytracker.pyc` (`Output.MESSAGETYPE_*`) and `js/parser.js`:

| Opcode | Name | Cardinality / Payload Layout | Notes |
|---:|---|---|---|
| `0x00` | `SERVERDETAILS` | Single record (see §2.1) | Protocol version (`3`), map, mode, teams, start time, optional `map_size` |
| `0x01` | `DODLIST` | Repeated polygon records (see §2.2) | Combat area (Death-on-Departure) polygons |
| `0x10` | `PLAYER_UPDATE` | Repeated bitmask-delta player records (see §2.3) | Hot-path delta state per tick |
| `0x11` | `PLAYER_ADD` | Repeated: `id: u8`, `name: cstr`, `hash: cstr`, `ip: cstr` | `hash` / `ip` may be empty `""` depending on server privacy config |
| `0x12` | `PLAYER_REMOVE` | Repeated: `id: u8` | Disconnects player; remove from active vehicle passengers |
| `0x20` | `VEHICLE_UPDATE` | Repeated bitmask-delta vehicle records (see §2.4) | Hot-path delta state per tick |
| `0x21` | `VEHICLE_ADD` | Single/repeated? Server writes 1 per `newVehicle`, **concatenated in `sendAll`**: `id: i16`, `name: cstr`, `max_health: u16` | **Note:** Legacy JS only parses 1 record in `VehicleAdd`; Rust should loop `while pos < len` to support multi-vehicle `sendAll` frames safely! |
| `0x22` | `VEHICLE_REMOVE` (`VEHICLE_DESTROYED`) | `id: i16`, `attacker_known: u8`, `attacker_id: u8` | 4 bytes. `attacker_known == 0` for deployable teardown or unknown destroyer |
| `0x30` | `FOB_ADD` | Repeated: `id: i32`, `team: u8`, `x: i16`, `y: i16`, `z: i16` | 11 bytes/record (`outpost` asset) |
| `0x31` | `FOB_REMOVE` | Repeated: `id: i32` | 4 bytes/record |
| `0x40` | `FLAG_UPDATE` | `flag_id: i16` (`u16` in JS), `new_team: u8` | 3 bytes (`ControlPointID`, `0/1/2`) |
| `0x41` | `FLAG_LIST` | Repeated: `flag_id: i16`, `team: u8`, `x: i16`, `y: i16`, `z: i16`, `radius: u16` | 11 bytes/record |
| `0x50` | `KILL` | `attacker_id: u8`, `victim_id: u8`, `weapon: cstr` | `weapon` is `"?"` if `weaponObject` is `None` |
| `0x51` | `CHAT` | `channel: u8`, `player_id: u8`, `text: cstr` | See §2.5 for channel encoding |
| `0x52` | `TICKETS_TEAM1` | `tickets: i16` | Team 1 (OPFOR) remaining tickets (or caches in Insurgency) |
| `0x53` | `TICKETS_TEAM2` | `tickets: i16` | Team 2 (BLUFOR) remaining tickets |
| `0x60` | `RALLY_ADD` | Repeated: `teamsquad: u8`, `x: i16`, `y: i16`, `z: i16` | 7 bytes/record |
| `0x61` | `RALLY_REMOVE` | `teamsquad: u8` | 1 byte |
| `0x70` | `CACHE_ADD` | Repeated: `cache_id: u8`, `x: i16`, `y: i16`, `z: i16` | 7 bytes/record (Insurgency) |
| `0x71` | `CACHE_REMOVE` | Repeated: `cache_id: u8` | 1 byte/record (destroyed cache) |
| `0x72` | `CACHE_REVEAL` | Repeated: `cache_id: u8` | 1 byte/record (revealed to BLUFOR) |
| `0x73` | `INTEL_CHANGE` | `intel: i8` | 1 byte (Insurgency intel counter) |
| `0x80` | `MARKER_ADD` | `id: u16`, `team: u8`, `x: i16`, `y: i16`, `z: i16`, `marker_type: cstr` | **Dormant in v1.9.0.1** (`Markers.init` registers no handlers), but layout verified from `Markers.markAdd` (`template[len("marker_spotted_"):]`) |
| `0x81` | `MARKER_REMOVE` | `id: u16` | **Dormant in v1.9.0.1** (2 bytes, verified from `Markers.markDel`) |
| `0x90` | `PROJ_UPDATE` | Repeated: `id: u16`, `yaw: i16`, `x: i16`, `y: i16`, `z: i16` | 10 bytes/record (Note: legacy JS bug writes `proj.yaw` instead of `proj.rotation`) |
| `0x91` | `PROJ_ADD` | `id: u16`, `player_id: u8`, `proj_type: u8`, `template: cstr`, `yaw: i16`, `x: i16`, `y: i16`, `z: i16` | See §2.6 for `proj_type` enum |
| `0x92` | `PROJ_REMOVE` | `id: u16` | 2 bytes |
| `0xA0` | `REVIVE` | `medic_id: u8`, `revived_id: u8` | 2 bytes |
| `0xA1` | `KITALLOCATED` | `player_id: u8`, `kit_name: cstr` | Logged when a player requests/receives a limited kit |
| `0xA2` | `SQUADNAME` | Repeated: `teamsquad: u8`, `name: cstr` | Note: JS decoded `squad = teamsquad & 0x0F`, server writes `((team-1)*128 + squad)` |
| `0xA3` | `SLORDERS` | Repeated: `teamsquad: u8`, `order_type: i8`, `x: i16`, `y: i16`, `z: i16` | 8 bytes/record (`order_type == -1` clears order; see §2.7) |
| `0xF0` | `ROUNDEND` | Empty (0 payload bytes) | Marks clean end of match |
| `0xF1` | `TICK` | `delta_steps: u8` | **Elapsed time = `delta_steps * 0.04` seconds** (clamped to `255` = `10.20s` by server; legacy JS erroneously reads signed `i8`) |
| `0xFD` | `ADMINERROR` (`PRIVATEMESSAGE`) | Unimplemented in file mode (network-only) | Ignore gracefully + log diagnostic |
| `0xFE` | `ADMINMESSAGE` (`ERRORMESSAGE`) | Unimplemented in file mode (network-only) | Ignore gracefully + log diagnostic |

---

### 2.1 `SERVERDETAILS (0x00)` Wire Layout

| Offset | Field | Server Type (`realitytracker.pyc`) | Legacy JS Type | Description |
|---:|---|---|---|---|
| 0 | `protocol_version` | `i32` (`<i`) | `i32` | Currently `3` (unchanged from v1.5 through v1.9.0.1) |
| 4 | `demo_time_per_tick` | `f32` (`<f`) | `f32` | Nominal tick interval (`g_update_interval`, typically `0.3` or `0.5` s) |
| 8 | `ip_port` | `cstr` | `cstr` | `"{ip}:{port}\0"` |
| var | `server_name` | `cstr` | `cstr` | e.g. `"[PR v1.9.0.1] ..."`; PR version parsed from `[PR vX.Y.Z.W]` prefix |
| var | `max_players` | `u8` (`<B`) | `i8` (bug >127) | Server max player slots (typically `100`) |
| var | `round_length` | `u16` (`<H`) | `i16` (bug >32767) | Round time limit in seconds (`PRTIMELIMIT`, e.g. `14400` = 4h) |
| var | `briefing_time` | `u16` (`<H`) | `i16` | Warmup / start delay in seconds (`STARTDELAY`, e.g. `240` or `360`) |
| var | `map_name` | `cstr` | `cstr` | Lowercase level folder name (e.g. `kashan_desert`, `donbas`) |
| var | `gamemode` | `cstr` | `cstr` | e.g. `gpm_cq`, `gpm_insurgency`, `gpm_skirmish`, `gpm_cnc`, `gpm_vehicles`, `gpm_coop`, `gpm_gungame`, `gpm_tutorial` |
| var | `layer` | `u8` (`<B`) | `u8` | Layer ID (`16` Inf, `32` Alt, `64` Std, `128` Large) |
| var | `team1_name` (OPFOR) | `cstr` | `cstr` | Team 1 faction string (e.g. `"MEC"`, `"RU"`, `"TALIBAN"`) |
| var | `team2_name` (BLUFOR) | `cstr` | `cstr` | Team 2 faction string (e.g. `"US"`, `"USA"`, `"GB"`, `"CH"`) |
| var | `start_time` | `u32` (`<I`) | `i32` (Y2038 bug) | Unix epoch timestamp (seconds) of round start |
| var | `tickets1` | `u16` (`<H`) | `i16` | Starting Team 1 (OPFOR) tickets |
| var | `tickets2` | `u16` (`<H`) | `i16` | Starting Team 2 (BLUFOR) tickets |
| var | `map_size` *(optional)* | `f32` (`<f`) | `f32` | **Added Oct 2018.** `world_size_meters / 1024.0` (e.g., `0.5, 1.0, 2.0, 4.0, 8.0`). Absent on pre-Oct-2018 replays (`august18`, `black_gold`, `korengal`) → resolve from `data/maps.toml` lookup table. Clamped to `[0.25, 128.0]`. |

**Match Clock Formula:**
- Cumulative elapsed match time at tick `k`: `elapsed[k] = sum(delta_steps[1..=k] * 0.04)`.
- Countdown display clock (`main.js:getTimeStringOfTick`): `remaining = (round_length + briefing_time) - elapsed[k]` formatted as `H:MM:SS`.
- Gunner FOV support flag: `gunner_rotation_supported = (pr_major > 1) || (pr_major == 1 && pr_minor >= 4)` (or `true` when header lacks `[PR v...]` tag for modern replays).

---

### 2.2 `DODLIST (0x01)` Wire Layout
Repeated until end of message:
- `team: u8` (`0` = neutral, `1` = Team 1, `2` = Team 2)
- `inverted: u8` (server packs `int(not DOD.inverted)`; `1` = allowed combat area / inverted polygon, `0` = forbidden red-zone DOD polygon)
- `area_type: u8` (`DOD.vehicles` flag from `realityzones`)
- `num_points: u8`
- `points: [(f32, f32); num_points]` — world `(x, z)` vertex coordinates in meters (`<ff`)

---

### 2.3 `PLAYER_UPDATE (0x10)` Wire Layout & Bitmask Flags
Repeated until end of message:
1. `flags: u16` LE
2. `player_id: u8`
3. Conditional fields in strict ascending bit order:

| Bit | Hex | Constant | Wire Type | Size | Notes |
|---:|---:|---|---|---:|---|
| 0 | `0x0001` | `TEAM` | `u8` (`i8` in JS) | 1 | `0` = unassigned, `1` = OPFOR, `2` = BLUFOR |
| 1 | `0x0002` | `SQUAD` | `u8` | 1 | `is_squad_leader = (v >= 128)`, `squad = v % 128` (`squad == 0 && is_sl` → Commander) |
| 2 | `0x0004` | `VEHICLE` | `i16` + conditional `(cstr, u8)` | 2 or `3 + len` | `vehicle_id: i16`. **Only if `vehicle_id >= 0`:** read `seat_name: cstr`, `seat_slot: u8` (`0` = driver/pilot, `1` = gunner, `2` = passenger). Negative IDs: `-1` none, `-2` rope, `-1000` id failed, `-1001` uninit. |
| 3 | `0x0008` | `HEALTH` | `i8` (`<b` in diff, `<B` `% 256` in snapshot) | 1 | `0..=100` normal; `-1` wreck; `-2` out-of-range; `-128` (`HEALTH_ERROR`) unavailable |
| 4 | `0x0010` | `SCORE` | `i16` | 2 | Total score |
| 5 | `0x0020` | `TEAMWORKSCORE` | `i16` | 2 | `rplScore` |
| 6 | `0x0040` | `KILLS` | `i16` | 2 | Kills |
| 7 | `0x0080` | *(UNUSED — reserved)* | **NONE** | **0** | **CRITICAL:** `Player.getCurrentState()` sets `flags = 0xFFFF` (`PLAYERUPDATEFLAGS_ALL`) without writing bytes for bit 7 or bit 10! Parser **MUST NOT** read bytes for `0x0080` or `0x0400`. |
| 8 | `0x0100` | `DEATHS` | `i16` | 2 | Deaths |
| 9 | `0x0200` | `PING` | `i16` | 2 | Ping (ms) |
| 10 | `0x0400` | *(UNUSED — reserved)* | **NONE** | **0** | See bit 7 above. |
| 11 | `0x0800` | `ISALIVE` | `u8` | 1 | `1` = alive and not man-down (`isAlive() and not isManDown()`), `0` = dead/incap. When `1`, `is_joining` becomes `false`. |
| 12 | `0x1000` | `ISJOINING` | `u8` | 1 | 1 byte consumed on wire; legacy JS ignores value (derives `is_joining = false` once `ISALIVE == 1`). |
| 13 | `0x2000` | `POSITION` | `i16, i16, i16` | 6 | `(x, y, z)` meters clamped to `[-32766, 32766]`. `y` is altitude. |
| 14 | `0x4000` | `ROTATION` | `i16` | 2 | Camera yaw in degrees `[-179, 180]` (`0°` = North, clockwise). |
| 15 | `0x8000` | `KIT` | `cstr` | `len + 1` | Full kit template name, e.g. `us_rifleman_alt`, `mec_medic`. |

---

### 2.4 `VEHICLE_UPDATE (0x20)` Wire Layout & Bitmask Flags
Repeated until end of message:
1. `flags: u8` (`0xFF` in `getAllValues()` initial snapshot — upper bits `0xF0` unused and carry 0 bytes)
2. `vehicle_id: i16` LE
3. Conditional fields:
   - `0x01` (`TEAM`): `u8` (`0/1/2`)
   - `0x02` (`POSITION`): `x: i16, y: i16, z: i16` (6 bytes)
   - `0x04` (`ROTATION`): `yaw: i16` (2 bytes, degrees)
   - `0x08` (`HEALTH`): `health: i16` (2 bytes; `-1` = `HEALTH_WRECK`, `-128` = `HEALTH_ERROR`)

**Vehicle Classification Heuristics (`parser.js`):**
- **Container / Climbing (hidden from vehicle layer):** `grapplinghookropecontainer`, `laddercontainer`, `parachute`
- **Flying (shows altitude label `Y / 1000` km):** template contains `_the_`, `_ahe_`, `_jet_`, or starts with `spectator`
- **UAV (non-rotating icon):** template contains `uav_` or `static_uav`

---

### 2.5 `CHAT (0x51)` Channel Encoding
Verified from `realitytracker.pyc:Chat` (note: legacy JS had a copy-paste typo labeling `0x35` as `"Server Team1 Message"`):

| Channel Byte | Meaning |
|---:|---|
| `0x00` | Global / All Chat |
| `0x10` | Team 1 (OPFOR) Team Chat |
| `0x11..=0x19` | Team 1 Squad `1..=9` Chat (`(team << 4) \| squad`) |
| `0x20` | Team 2 (BLUFOR) Team Chat |
| `0x21..=0x29` | Team 2 Squad `1..=9` Chat |
| `0x30` | Server |
| `0x31` | Response |
| `0x32` | Admin Alert |
| `0x33` | Server Message |
| `0x34` | Server Team 1 Message |
| `0x35` | Server Team 2 Message |

---

### 2.6 `PROJ_ADD (0x91)` Projectile Type Enum (`realityconstants.pyc`)

| ID | Constant | Atlas Icon | Rotates |
|---:|---|---|---|
| `0` | `PROJECTILE_TYPE_UNKNOWN` | *(cross fallback)* | No |
| `1` | `PROJECTILE_TYPE_MINE_VICTIM_AT` | `proj_mineat` | No |
| `2` | `PROJECTILE_TYPE_MINE_VICTIM_AP` | `proj_mineap` | No |
| `3` | `PROJECTILE_TYPE_MINE_REMOTE_AT` | `proj_mineatremote` | No |
| `4` | `PROJECTILE_TYPE_MINE_REMOTE_AP` | `proj_mineap` | No |
| `5` | `PROJECTILE_TYPE_C4_SMALL` | `proj_c4` | No |
| `6` | `PROJECTILE_TYPE_C4_LARGE` | `proj_c4satchel` | No |
| `32` | `PROJECTILE_TYPE_AT_LIGHT` | `proj_lat` | Yes |
| `33` | `PROJECTILE_TYPE_AT_HEAVY` | `proj_hat` | Yes |
| `34` | `PROJECTILE_TYPE_ATGM` (`AT_TOW`) | `proj_tow` | Yes |
| `35` | `PROJECTILE_TYPE_AA` | `proj_aa` | Yes |
| `36` | `PROJECTILE_TYPE_GRENADIER` | `proj_grenadier` | Yes |
| `37` | `PROJECTILE_TYPE_MORTAR` | `proj_mortar` | Yes |
| `38` | `PROJECTILE_TYPE_GRENADEFRAG` | `proj_frag` | No |
| `39` | `PROJECTILE_TYPE_SMOKE` | `proj_smoke` | No |
| `40` | `PROJECTILE_TYPE_TANKSHELL` | *(cross fallback)* | Yes |
| `41` | `PROJECTILE_TYPE_SMOKE_IR` | `proj_smoke` | No |

*Fast projectile culling (`canvas.js:drawProj`):* Once a projectile moves > `40 m/s` (`dx² + dz² > 1600 * demo_time_per_tick`) it is flagged `is_fast`; when it subsequently stalls (`|dx|, |dy|, |dz| < 10`), hide it (impacted/awaiting engine cleanup).

---

### 2.7 `SLORDERS (0xA3)` Order Type Enum (`canvas.js:orderEnums`)

| `order_type` (`i8`) | Meaning | `squadorders` Sprite X | Legacy Color |
|---:|---|---:|---|
| `-1` | Cleared / None | — | — |
| `4` | Move | `0` | `#CBC337` |
| `5` | Target / Attack | `33` | `#FF9900` |
| `6` | Defend | `66` | `#CA32F2` |
| `7` | Build | `99` | `#CA32F2` |
| `8` | Destroy | `132` | `#FF9900` |
| `9` | Observe | `165` | `#FF9900` |

---

## 3. World-to-Map Coordinate Mapping & Asset Lookups

### 3.1 World Space `(x, y, z)` → Map UV `(u, v)`
PR:BF2 terrain is centered at `(0, 0)` with half-extent `H = (map_size_km * 1024.0) / 2.0`:
- `+X` = East, `-X` = West
- `+Y` = Up (altitude in meters)
- `+Z` = North, `-Z` = South (inverted relative to screen Y!)

```text
u = 0.5 + x / (map_size_km * 1024.0)    // 0.0 = West edge, 1.0 = East edge
v = 0.5 - z / (map_size_km * 1024.0)    // 0.0 = North edge, 1.0 = South edge
r_uv = radius_meters / (map_size_km * 1024.0)
```

Verified across all 85 PR:BF2 v1.9.0.1 maps: `Hud/Minimap/ingameMap.dds` and `Maps/<map>.png` share identical top-down North-up orientation (`0` Y-flip). Yaw `rot` in degrees rotates clockwise from North (`0°` = `-v`, `+90°` = `+u`).

### 3.2 `data.json`, `atlas.png`, and `Maps/` Schema
- **`data.json`** contains 4 top-level keys:
  1. `atlas`: `297` entries `name -> [x_px, width_px, height_px]` packed in a single horizontal strip (`y = 0`) inside `atlas.png` (`16384 × 64`, used width `9436 px`).
     - **Legacy JS bug:** `atlas.js:13` allocates a `16384 × 33` offscreen canvas, slicing off the bottom 31 px of `mini_shp_ssac` (`[7676, 64, 64]`).
  2. `vehicles`: `807` entries `template_name -> { HudName, MenuIcon, MiniMapIcon, Geometry }`.
     - Vehicle & projectile minimap sprites are white-keyed masks tinted at runtime into 4 variants: OPFOR (Team 1), BLUFOR (Team 2), Selected Squad, and Selected Entity.
  3. `kits`: `28` entries `role_subname -> atlas_key`. Lookup extracts `kit_template.split('_')[1]` (fallback: `rifleman`).
  4. `height`: `86` entries `map_name -> { fullsize, size, scale, bitresolution }` (used by the optional legacy 3D terrain mode and usable as authoritative fallback for `map_size_km = fullsize / 1024.0`).
- **Flag icons:** Resolved via `{team_name.to_lowercase()}_cp` in `atlas` (fallback: `neutral_cp`).
- **Map images:** Legacy viewer first attempts tiled loading from `https://mapgallery.realitymod.com/images/maps/{name}/tiles/{z+1}/{x}/{y}.jpg` (via `levels.json`), falling back to `Maps/{map_name}.png`.

---

## 4. Supported URL Query Parameters & Deep Linking

Preserved verbatim from `js/loading.js` and `js/helperfunctions.js` (`copyTrackerLink()`):

| Parameter | Format | Behavior |
|---|---|---|
| `?demo=<url>` | Absolute HTTP(S) URL or relative path (e.g. `examples/...`) | Auto-fetches and loads `.PRdemo` on startup. Retries with credentials on HTTP 401. |
| `&t=H:MM:SS` | Match countdown clock string (`(\d{0,2}):(\d{0,2}):(\d{0,2})`) | Seeks directly to the first tick where `elapsed > (round_length + briefing_time - t_seconds)`. |
| `&cx=<f32>` | World X coordinate (meters) | Initial camera center X. |
| `&cy=<f32>` | World Z coordinate (meters) | Initial camera center Z (named `cy` in legacy URLs). |
| `&czoom=<f32>` | Zoom multiplier (`0.2..=32.0`) | Initial camera zoom level. |
| `#<tick>` *(legacy README)* | Optional integer tick fragment | Optional fallback seek if `&t=` is absent (supports old PRT forum links like `...PRdemo#185`). |

---

## 5. Summary of Bundled `.PRdemo` Fixtures & Known Legacy JS Bugs

| File | PR Ver | Map / Mode / Layer | Size (raw → inflated) | Ticks | `map_size` | EOF |
|---|---|---|---:|---:|---|---|
| `examples/tracker_2018_04_05_20_49_09_black_gold_gpm_cq_64.PRdemo` | v1.5.3.3 | `black_gold` / `gpm_cq` / 64 | 3.33 → 6.85 MB | 9,803 | absent | Clean (`0xF0`) |
| `examples/tracker_2018_04_06_00_24_26_korengal_gpm_insurgency_64.PRdemo` | v1.5.3.3 | `korengal` / `gpm_insurgency` / 64 | 3.31 → 7.68 MB | 20,557 | absent | Clean (`0xF0`) |
| `examples/august18.PRdemo` | v1.5.5.1 | `xiangshan` / `gpm_cq` / 64 | 2.45 → 4.64 MB | 6,641 | absent | Clean (`0xF0`) |
| `examples/nov20.PRdemo` | v1.6.3.4 | `burning_sands` / `gpm_cq` / 64 | 2.59 → 5.76 MB | 19,737 | `4.0` | Clean (`0xF0`) |
| `tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo` | v1.6.6.1 | `kashan_desert` / `gpm_cq` / 128 | 1.01 → 2.08 MB | 3,444 | `4.0` | **Truncated** (`0x10`, 25 trailing B) |

**Legacy JS parser bugs fixed in `prdemo-core` (tracked explicitly in parity tests):**
1. Frame length read as signed `i16` instead of `u16`.
2. `TICK (0xF1)` delta read as signed `i8` instead of `u8`.
3. `ServerDetails` `maxPlayers`/`roundLength`/`briefingtime`/`StartTime` read signed instead of unsigned (`u8`/`u16`/`u16`/`u32`).
4. `ROUNDEND` break condition typo (`MESSAGETYPE == MessageType.ROUNDEND`).
5. `ProjUpdate` sets `proj.yaw` instead of `proj.rotation` (leaving projectile icon rotation frozen).
6. `VehicleAdd` parses only a single record instead of looping to end of frame.
7. `CHATCHANNELS[0x35]` mislabeled `"Server Team1 Message"` instead of Team 2.
8. `atlas.js` crops `atlas.png` to `height = 33`, clipping `64 × 64` `mini_shp_ssac`.
9. `checkIfGZAndInflate` only recognizes `0x78 0x9C` instead of all valid zlib/gzip headers.
10. `parser.js` calls `saveState()` before `Tick_Current++`, causing `goTo(t)` for `t >= 100` to land 1 tick ahead (`t + 1`) of sequential playback (`Update()`).
