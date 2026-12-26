//! PR:BF2 v1.9.0.1 map world-size catalog, vehicle/deployable fallback table, kit roles, and coordinate transforms.

/// Curated fallback metadata for combat deployables missing from legacy `data.json`
/// and legacy templates deleted in upstream commit `cad9c5f`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehicleFallbackMeta {
    pub template: &'static str,
    pub hud_name: &'static str,
    pub minimap_icon: &'static str,
    pub menu_icon: &'static str,
    pub category: VehicleCategory,
}

/// High-level tactical category for vehicles and deployables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleCategory {
    DeployableAtgm,
    DeployableHmg,
    DeployableGmg,
    DeployableAa,
    DeployableMortar,
    Uav,
    Bipod,
}

/// Replacement atlas icon key for `mini_stw_mg` (removed in upstream `cad9c5f`).
pub const ICON_FALLBACK_MINI_STW_MG: &str = "mini_stw_tripodmg";

/// Complete PR:BF2 v1.9.0.1 map size table (`map_name` -> world extent in km = `fullsize / 1024.0`).
///
/// Verified against all 85 levels in PR:BF2 v1.9.0.1 `Heightdata.con` (`0` mismatches).
pub const PR_V19_MAPS: &[(&str, f32)] = &[
    ("adak", 4.0),
    ("albasrah_2", 2.0),
    ("asad_khal", 1.0),
    ("ascheberg", 4.0),
    ("assault_on_grozny", 2.0),
    ("assault_on_mestia", 1.0),
    ("bamyan", 4.0),
    ("battle_of_debrecen", 2.0),
    ("battle_of_ia_drang", 2.0),
    ("battle_of_kerch", 4.0),
    ("beirut", 2.0),
    ("belyaevo", 4.0),
    ("black_gold", 4.0),
    ("brecourt_assault", 2.0),
    ("burning_sands", 4.0),
    ("carentan", 2.0),
    ("charlies_point", 2.0),
    ("deagle5", 0.5),
    ("donbas", 2.0),
    ("dovre", 2.0),
    ("dovre_winter", 2.0),
    ("dragon_fly", 2.0),
    ("fallujah_west", 1.0),
    ("fields_of_kassel", 4.0),
    ("fools_road", 2.0),
    ("gaza_2", 1.0),
    ("goose_green", 2.0),
    ("grostok", 1.0),
    ("hades_peak", 4.0),
    ("hill_488", 1.0),
    ("icebreaker", 4.0),
    ("iron_ridge", 2.0),
    ("kafar_halab", 2.0),
    ("karbala", 2.0),
    ("kashan_desert", 4.0),
    ("khamisiyah", 4.0),
    ("kokan", 2.0),
    ("korbach_offensive", 4.0),
    ("korengal", 1.0),
    ("kozelsk", 2.0),
    ("krivaja_valley", 2.0),
    ("kunar_province", 4.0),
    ("lashkar_valley", 2.0),
    ("masirah", 4.0),
    ("merville", 1.0),
    ("musa_qala", 2.0),
    ("muttrah_city_2", 2.0),
    ("nuijamaa", 2.0),
    ("omaha_beach", 2.0),
    ("op_barracuda", 2.0),
    ("operation_bobcat", 4.0),
    ("operation_brunswick", 2.0),
    ("operation_falcon", 2.0),
    ("operation_marlin", 2.0),
    ("operation_soul_rebel", 4.0),
    ("operation_thunder", 4.0),
    ("outpost", 2.0),
    ("pavlovsk_bay", 4.0),
    ("ramiel", 2.0),
    ("ras_el_masri_2", 2.0),
    ("reichswald", 1.0),
    ("road_to_damascus", 4.0),
    ("route", 2.0),
    ("rzhev", 2.0),
    ("saaremaa", 4.0),
    ("sahel", 2.0),
    ("sbeneh_outskirts", 2.0),
    ("shahadah", 2.0),
    ("shijiavalley", 4.0),
    ("shipment", 0.5),
    ("silent_eagle", 4.0),
    ("stalingrad", 2.0),
    ("stalingrad_summer", 2.0),
    ("tad_sae", 1.0),
    ("talbisah", 2.0),
    ("test_airfield", 4.0),
    ("test_bootcamp", 1.0),
    ("the_falklands", 8.0),
    ("ulyanovsk", 2.0),
    ("vadso_city", 4.0),
    ("vung_ro", 4.0),
    ("wanda_shan", 4.0),
    ("xiangshan", 4.0),
    ("yamalia", 4.0),
    ("zakho", 2.0),
];

/// Historical / removed pre-v1.9 maps preserved so old replays resolve their exact size without prompting.
pub const LEGACY_MAPS: &[(&str, f32)] = &[
    ("bijar_canyons", 4.0),
    ("flat_earth", 2.0),
    ("gaza_insurgency", 1.0),
    ("hiberna", 2.0),
    ("icebound", 4.0),
    ("iron_thunder", 4.0),
    ("jabal", 2.0),
    ("khamisiyah_cnc", 4.0),
    ("kokan_sp", 2.0),
    ("moon", 2.0),
    ("operation_archer", 2.0),
    ("operation_ghost_train", 1.0),
    ("quan", 2.0),
    ("qwai1", 2.0),
    ("test_botrange", 1.0),
    ("test_tutorial", 1.0),
];

/// Resolves world size in km (`fullsize / 1024.0`) for any PR v1.9.0.1 or legacy map name.
#[must_use]
pub fn lookup_map_size_km(map_name: &str) -> Option<f32> {
    let key = map_name.trim().to_ascii_lowercase();
    if let Ok(idx) = PR_V19_MAPS.binary_search_by_key(&key.as_str(), |&(name, _)| name) {
        return Some(PR_V19_MAPS[idx].1);
    }
    if let Ok(idx) = LEGACY_MAPS.binary_search_by_key(&key.as_str(), |&(name, _)| name) {
        return Some(LEGACY_MAPS[idx].1);
    }
    None
}

/// Curated entries for the 10 PR v1.9.0.1 combat deployables missing from `data.json`
/// plus backwards-compat aliases deleted in `cad9c5f` (`static_uav_*`, legacy HMGs, `50cal_tripod`, `uav_pred`).
pub const VEHICLE_FALLBACKS: &[VehicleFallbackMeta] = &[
    // --- 10 PR v1.9.0.1 combat deployables missing from legacy data.json ---
    VehicleFallbackMeta {
        template: "deployable_tow",
        hud_name: "TOW ATGM",
        minimap_icon: "mini_stw_atgm",
        menu_icon: "menuicon_stw_atgm",
        category: VehicleCategory::DeployableAtgm,
    },
    VehicleFallbackMeta {
        template: "deployable_milan",
        hud_name: "MILAN ATGM",
        minimap_icon: "mini_stw_atgm",
        menu_icon: "menuicon_stw_atgm",
        category: VehicleCategory::DeployableAtgm,
    },
    VehicleFallbackMeta {
        template: "deployable_milan_mira",
        hud_name: "MILAN MIRA ATGM",
        minimap_icon: "mini_stw_atgm",
        menu_icon: "menuicon_stw_atgm",
        category: VehicleCategory::DeployableAtgm,
    },
    VehicleFallbackMeta {
        template: "deployable_kornet",
        hud_name: "Kornet ATGM",
        minimap_icon: "mini_stw_atgm",
        menu_icon: "menuicon_stw_atgm",
        category: VehicleCategory::DeployableAtgm,
    },
    VehicleFallbackMeta {
        template: "deployable_hj8",
        hud_name: "HJ-8 ATGM",
        minimap_icon: "mini_stw_atgm",
        menu_icon: "menuicon_stw_atgm",
        category: VehicleCategory::DeployableAtgm,
    },
    VehicleFallbackMeta {
        template: "deployable_spike",
        hud_name: "Spike ATGM",
        minimap_icon: "mini_stw_atgm",
        menu_icon: "menuicon_stw_atgm",
        category: VehicleCategory::DeployableAtgm,
    },
    VehicleFallbackMeta {
        template: "deployable_50cal_tripod_m2",
        hud_name: "M2 .50cal Tripod",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "deployable_50cal_tripod_dshk",
        hud_name: "DShK Tripod",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "deployable_50cal_tripod_kord",
        hud_name: "Kord Tripod",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "deployable_50cal_tripod_type85",
        hud_name: "Type 85 Tripod",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "deployable_agl_tripod_us",
        hud_name: "Mk 19 AGL Tripod",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableGmg,
    },
    // --- Legacy demo aliases & templates deleted in cad9c5f ---
    VehicleFallbackMeta {
        template: "deployable_50cal_tripod_mec",
        hud_name: "DShK Tripod (MEC)",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "deployable_50cal_tripod_us",
        hud_name: "M2 .50cal Tripod (US)",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "deployable_50cal_tripod_ch",
        hud_name: "Type 85 Tripod (CH)",
        minimap_icon: "mini_stw_tripodmg",
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "50cal_tripod",
        hud_name: ".50cal Tripod",
        minimap_icon: ICON_FALLBACK_MINI_STW_MG,
        menu_icon: "menuicon_stw_tripodmg",
        category: VehicleCategory::DeployableHmg,
    },
    VehicleFallbackMeta {
        template: "static_uav_1_1km",
        hud_name: "UAV (1km)",
        minimap_icon: "icon_uav",
        menu_icon: "menuicon_uav",
        category: VehicleCategory::Uav,
    },
    VehicleFallbackMeta {
        template: "static_uav_1_2km",
        hud_name: "UAV (2km)",
        minimap_icon: "icon_uav",
        menu_icon: "menuicon_uav",
        category: VehicleCategory::Uav,
    },
    VehicleFallbackMeta {
        template: "static_uav_1_4km",
        hud_name: "UAV (4km)",
        minimap_icon: "icon_uav",
        menu_icon: "menuicon_uav",
        category: VehicleCategory::Uav,
    },
    VehicleFallbackMeta {
        template: "static_uav_2_1km",
        hud_name: "UAV (1km)",
        minimap_icon: "icon_uav",
        menu_icon: "menuicon_uav",
        category: VehicleCategory::Uav,
    },
    VehicleFallbackMeta {
        template: "static_uav_2_2km",
        hud_name: "UAV (2km)",
        minimap_icon: "icon_uav",
        menu_icon: "menuicon_uav",
        category: VehicleCategory::Uav,
    },
    VehicleFallbackMeta {
        template: "static_uav_2_4km",
        hud_name: "UAV (4km)",
        minimap_icon: "icon_uav",
        menu_icon: "menuicon_uav",
        category: VehicleCategory::Uav,
    },
    VehicleFallbackMeta {
        template: "uav_pred",
        hud_name: "MQ-1 Predator UAV",
        minimap_icon: "icon_uav",
        menu_icon: "menuicon_uav",
        category: VehicleCategory::Uav,
    },
    VehicleFallbackMeta {
        template: "dp27_bipod",
        hud_name: "DP-27 Bipod",
        minimap_icon: "empty",
        menu_icon: "",
        category: VehicleCategory::Bipod,
    },
];

/// Looks up curated fallback metadata for missing v1.9.0.1 deployables and restored legacy vehicles.
#[must_use]
pub fn lookup_vehicle_fallback(template: &str) -> Option<&'static VehicleFallbackMeta> {
    let key = template.trim().to_ascii_lowercase();
    VEHICLE_FALLBACKS.iter().find(|m| m.template == key)
}

/// All 28 PR:BF2 v1.9.0.1 kit role subnames (`kit.split('_')[1]`) -> atlas icon keys.
pub const KIT_ROLE_ICONS: &[(&str, &str)] = &[
    ("aa", "kit_aa"),
    ("aiat", "kit_ataa"),
    ("arg1", "kit_marksman"),
    ("assault", "kit_grenadier"),
    ("at", "kit_ataa"),
    ("camera", "kit_commander"),
    ("civilian", "kit_civilian"),
    ("engineer", "kit_engineer"),
    ("insurgent1", "kit_battle_rifle_assault"),
    ("insurgent2", "kit_insurgent_assault"),
    ("insurgent3", "kit_carbine_assault"),
    ("insurgent4", "kit_rifle"),
    ("marksman", "kit_marksman"),
    ("medic", "kit_medic"),
    ("mg", "kit_mg"),
    ("ninja", "kit_civilian"),
    ("officer", "kit_officer"),
    ("pilot", "kit_pilot"),
    ("rifleman", "kit_insurgent_assault"),
    ("riflemanap", "kit_claymore"),
    ("riflemanat", "kit_at"),
    ("sapper", "kit_specops"),
    ("sniper", "kit_sniper"),
    ("specialist", "kit_mountaineer"),
    ("spotter", "kit_spotter"),
    ("support", "kit_heavy_assault"),
    ("tanker", "kit_crewman"),
    ("unarmed", "kit_civilian"),
];

/// Resolves a kit template name (e.g. `"us_rifleman_alt"`) to its atlas icon key and whether
/// the role subname was recognized. Unknown kits safely fall back to `"kit_rifle"`.
#[must_use]
pub fn resolve_kit_icon(kit_template: &str) -> (&'static str, bool) {
    let Some(sub) = kit_template.split('_').nth(1) else {
        return ("kit_rifle", false);
    };
    let lower = sub.to_ascii_lowercase();
    if let Ok(idx) = KIT_ROLE_ICONS.binary_search_by_key(&lower.as_str(), |&(k, _)| k) {
        (KIT_ROLE_ICONS[idx].1, true)
    } else {
        ("kit_rifle", false)
    }
}

/// Returns `true` for BF2 climbing/parachute helper containers that should not render as vehicles.
#[must_use]
pub fn is_climbing_vehicle(template: &str) -> bool {
    matches!(
        template.to_ascii_lowercase().as_str(),
        "grapplinghookropecontainer" | "laddercontainer" | "parachute"
    )
}

/// Returns `true` for aircraft / spectator cameras that display altitude labels (`Y / 1000` km).
#[must_use]
pub fn is_flying_vehicle(template: &str) -> bool {
    let lower = template.to_ascii_lowercase();
    lower.contains("_the_")
        || lower.contains("_ahe_")
        || lower.contains("_jet_")
        || lower.starts_with("spectator")
}

/// Returns `true` for UAV templates (rendered non-rotating on the tactical map).
#[must_use]
pub fn is_uav_vehicle(template: &str) -> bool {
    let lower = template.to_ascii_lowercase();
    lower.contains("uav_") || lower.starts_with("static_uav")
}

/// Returns `true` for deployable emplacements tracked via `AssetCreated` in `realitytracker.py`.
#[must_use]
pub fn is_deployable_vehicle(template: &str) -> bool {
    template.to_ascii_lowercase().starts_with("deployable_")
}

/// Exact PR:BF2 minimap unlabelled west/north margin in normalized UV (`50 / 2048`).
pub const PR_GRID_OFFSET_UV: f32 = 50.0 / 2048.0;
/// Exact PR:BF2 minimap major grid square size in normalized UV (`150 / 2048`).
pub const PR_GRID_STEP_UV: f32 = 150.0 / 2048.0;

const PR_GRID_COLS: [char; 13] = [
    'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M',
];
const PR_KEYPAD_TABLE: [[u8; 3]; 3] = [[7, 8, 9], [4, 5, 6], [1, 2, 3]];

/// Converts BF2/PR world coordinates `(x, z)` in meters to normalized North-up map UV `(u, v) ∈ [0, 1]`.
///
/// `+X` is East (`u` increases right), `+Z` is North (`v` decreases upward).
#[must_use]
pub fn world_to_uv(x: f32, z: f32, map_size_km: f32) -> (f32, f32) {
    let extent = map_size_km * 1024.0;
    if extent <= 0.0 {
        return (0.5, 0.5);
    }
    (0.5 + x / extent, 0.5 - z / extent)
}

/// Inverse of [`world_to_uv`]: normalized map UV `(u, v)` to world `(x, z)` meters.
#[must_use]
pub fn uv_to_world(u: f32, v: f32, map_size_km: f32) -> (f32, f32) {
    let extent = map_size_km * 1024.0;
    ((u - 0.5) * extent, (0.5 - v) * extent)
}

/// Scales a world radius in meters into normalized UV distance.
#[must_use]
pub fn meters_to_uv(meters: f32, map_size_km: f32) -> f32 {
    let extent = map_size_km * 1024.0;
    if extent <= 0.0 {
        return 0.0;
    }
    meters / extent
}

/// Formats BF2/PR world `(x, z)` meters into an exact PR grid + phone-pad keypad reference
/// (e.g. `"K11-kp5"`), matching PR:BF2's verified `50/2048` offset and `150/2048` major square grid.
///
/// Returns `None` if `(x, z)` lies outside the labelled `A1..M13` grid margin.
#[must_use]
pub fn world_to_pr_grid(x: f32, z: f32, map_size_km: f32) -> Option<String> {
    if !(x.is_finite() && z.is_finite() && map_size_km.is_finite() && map_size_km > 0.0) {
        return None;
    }
    let (u, v) = world_to_uv(x, z, map_size_km);
    let gx = (u - PR_GRID_OFFSET_UV) / PR_GRID_STEP_UV;
    let gy = (v - PR_GRID_OFFSET_UV) / PR_GRID_STEP_UV;
    if !(0.0..=13.0).contains(&gx) || !(0.0..=13.0).contains(&gy) {
        return None;
    }
    let col_idx = (gx.floor() as usize).min(12);
    let row_idx = (gy.floor() as usize).min(12);
    let in_x = (gx - col_idx as f32).clamp(0.0, 1.0);
    let in_y = (gy - row_idx as f32).clamp(0.0, 1.0);
    let kx = if in_x < 1.0 / 3.0 {
        0
    } else if in_x < 2.0 / 3.0 {
        1
    } else {
        2
    };
    let ky = if in_y < 1.0 / 3.0 {
        0
    } else if in_y < 2.0 / 3.0 {
        1
    } else {
        2
    };
    let col = PR_GRID_COLS[col_idx];
    let row = row_idx + 1;
    let kp = PR_KEYPAD_TABLE[ky][kx];
    Some(format!("{col}{row}-kp{kp}"))
}

/// Horizontal 2D Euclidean distance in meters between two world `(x, z)` points.
#[must_use]
pub fn world_distance_2d(x1: f32, z1: f32, x2: f32, z2: f32) -> f32 {
    (x2 - x1).hypot(z2 - z1)
}

/// Compass bearing in degrees `[0, 360)` from `(x1, z1)` to `(x2, z2)` (`0°` = North/+Z, `90°` = East/+X).
#[must_use]
pub fn world_bearing_deg(x1: f32, z1: f32, x2: f32, z2: f32) -> f32 {
    let dx = x2 - x1;
    let dz = z2 - z1;
    let deg = dx.atan2(dz).to_degrees();
    (deg + 360.0) % 360.0
}
