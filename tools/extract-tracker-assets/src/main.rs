//! Repeatable, strictly read-only PR:BF2 asset extractor for Reality Tracker.
//!
//! Usage:
//!   cargo run --release -p extract-tracker-assets -- --pr-dir <path-to-PR-BF2-root>
//!   (or set `PR_DIR` environment variable; never hardcodes user paths)
//!
//! Generates:
//!   - `data/atlas_hd.png` + `data/assets_manifest.json`
//!   - `packed_maps/<map>.webp` + `packed_maps/manifest.json` (gitignored)

#![forbid(unsafe_code)]

mod decode;

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use decode::{decode_any, decode_dds, decode_png, encode_png, RgbaImage};
use prdemo_core::catalog::{KIT_ROLE_ICONS, LEGACY_MAPS, PR_V19_MAPS, VEHICLE_FALLBACKS};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AtlasRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct VehicleAssetEntry {
    hud_name: String,
    minimap_icon: String,
    menu_icon: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    hud_silhouette: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MapAssetEntry {
    size_km: f32,
    width: u32,
    height: u32,
    #[serde(default)]
    legacy_only: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct AssetsManifest {
    pr_version: String,
    atlas_width: u32,
    atlas_height: u32,
    atlas: BTreeMap<String, AtlasRect>,
    vehicles: BTreeMap<String, VehicleAssetEntry>,
    #[serde(default)]
    weapons: BTreeMap<String, String>,
    kits: BTreeMap<String, String>,
    maps: BTreeMap<String, MapAssetEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MapsPackManifest {
    pr_version: String,
    maps: BTreeMap<String, MapPackEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MapPackEntry {
    file: String,
    size_km: f32,
    width: u32,
    height: u32,
    bytes: u64,
}

struct CliArgs {
    pr_dir: PathBuf,
    out_data: PathBuf,
    out_maps: PathBuf,
    webp_quality: f32,
    skip_maps: bool,
    skip_atlas: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut pr_dir: Option<PathBuf> = env::var_os("PR_DIR").map(PathBuf::from);
    let mut out_data = PathBuf::from("data");
    let mut out_maps = PathBuf::from("packed_maps");
    let mut webp_quality = 80.0f32;
    let mut skip_maps = false;
    let mut skip_atlas = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--pr-dir" => {
                pr_dir = Some(PathBuf::from(
                    args.next().ok_or("--pr-dir requires a path")?,
                ));
            }
            "--out-data" => {
                out_data = PathBuf::from(args.next().ok_or("--out-data requires a path")?);
            }
            "--out-maps" => {
                out_maps = PathBuf::from(args.next().ok_or("--out-maps requires a path")?);
            }
            "--webp-quality" => {
                webp_quality = args
                    .next()
                    .ok_or("--webp-quality requires a float")?
                    .parse()
                    .map_err(|e| format!("invalid --webp-quality: {e}"))?;
            }
            "--skip-maps" => skip_maps = true,
            "--skip-atlas" => skip_atlas = true,
            "-h" | "--help" => {
                return Err(
                    "Usage: extract-tracker-assets --pr-dir <PR_BF2_DIR> [--out-data data] [--out-maps packed_maps] [--webp-quality 80] [--skip-maps] [--skip-atlas]"
                        .to_owned(),
                );
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let pr_dir = pr_dir.ok_or("missing --pr-dir <path> (or set PR_DIR environment variable)")?;
    Ok(CliArgs {
        pr_dir,
        out_data,
        out_maps,
        webp_quality,
        skip_maps,
        skip_atlas,
    })
}

fn resolve_mod_dir(pr_dir: &Path) -> PathBuf {
    let nested = pr_dir.join("mods").join("pr");
    if nested.is_dir() {
        nested
    } else {
        pr_dir.to_path_buf()
    }
}

fn detect_pr_version(mod_dir: &Path) -> String {
    let desc = mod_dir.join("mod.desc");
    if let Ok(text) = fs::read_to_string(desc) {
        if let Some(start) = text.find("<version>") {
            let rest = &text[start + 9..];
            if let Some(end) = rest.find("</version>") {
                return rest[..end].trim().to_owned();
            }
        }
    }
    "unknown".to_owned()
}

fn read_zip_entry(zip: &mut ZipArchive<File>, name: &str) -> Result<Vec<u8>, String> {
    let mut f = zip
        .by_name(name)
        .map_err(|e| format!("zip entry {name}: {e}"))?;
    let mut buf = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut buf)
        .map_err(|e| format!("read {name}: {e}"))?;
    Ok(buf)
}

#[derive(Debug, Default, Clone)]
struct RawPcoInfo {
    hud_name: String,
    minimap_icon: String,
    vehicle_icon: String,
    parent: Option<String>,
    children: Vec<String>,
}

/// Crawls EVERY `PlayerControlObject` `.tweak` & `.con` across all 4 PR:BF2 object archives
/// (`objects_vehicles_server.zip`, `objects_statics_server.zip`, `objects_weapons_server.zip`,
/// `objects_common_server.zip`), resolving child `addTemplate` and parent inheritance chains so
/// static AA/SAM emplacements, deployables, mortars, ship turrets, and sub-seats resolve their
/// true minimap icon and display name instead of falling through.
fn scan_all_pr_pcos(mod_dir: &Path) -> HashMap<String, (String, String, String)> {
    let mut raw: HashMap<String, RawPcoInfo> = HashMap::new();

    for zname in [
        "objects_vehicles_server.zip",
        "objects_statics_server.zip",
        "objects_weapons_server.zip",
        "objects_common_server.zip",
    ] {
        let zp = mod_dir.join("content").join(zname);
        let Ok(file) = File::open(&zp) else { continue };
        let Ok(mut zip) = ZipArchive::new(file) else {
            continue;
        };
        let names: Vec<String> = (0..zip.len())
            .filter_map(|i| {
                zip.by_index(i)
                    .ok()
                    .and_then(|f| f.name().ok().map(|s| s.into_owned()))
            })
            .filter(|n| {
                let nl = n.to_ascii_lowercase();
                nl.ends_with(".tweak") || nl.ends_with(".con")
            })
            .collect();

        for name in names {
            let Ok(bytes) = read_zip_entry(&mut zip, &name) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let mut file_root: Option<String> = None;
            let mut cur_pco: Option<String> = None;

            for line in text.lines() {
                let ls = line.trim();
                if ls.is_empty() || ls.starts_with("rem ") || ls.starts_with("REM ") {
                    continue;
                }
                let low = ls.to_ascii_lowercase();
                if low.starts_with("objecttemplate.create playercontrolobject ")
                    || low.starts_with("objecttemplate.activesafe playercontrolobject ")
                {
                    if let Some(tpl) = ls.split_whitespace().nth(2) {
                        let tpl_l = tpl.to_ascii_lowercase();
                        if file_root.is_none() {
                            file_root = Some(tpl_l.clone());
                        }
                        let entry = raw.entry(tpl_l.clone()).or_default();
                        if entry.parent.is_none() && file_root.as_deref() != Some(tpl_l.as_str()) {
                            entry.parent = file_root.clone();
                        }
                        cur_pco = Some(tpl_l);
                    }
                } else if low.starts_with("objecttemplate.create ")
                    || low.starts_with("objecttemplate.activesafe ")
                {
                    cur_pco = None;
                } else if let Some(ref tpl) = cur_pco {
                    let entry = raw.entry(tpl.clone()).or_default();
                    if low.starts_with("objecttemplate.vehiclehud.hudname ") {
                        if let Some(v) = ls.split_once(' ').map(|x| x.1.trim().trim_matches('"')) {
                            if !v.is_empty()
                                && !v.eq_ignore_ascii_case("killed")
                                && !v.starts_with("KILLMESSAGE_")
                            {
                                entry.hud_name = v.to_owned();
                            }
                        }
                    } else if low.starts_with("objecttemplate.vehiclehud.minimapicon ") {
                        if let Some(v) = ls.split_once(' ').map(|x| x.1.trim().trim_matches('"')) {
                            let stem = stem_lower(v);
                            if !stem.is_empty() && stem != "empty" {
                                entry.minimap_icon = stem;
                            }
                        }
                    } else if low.starts_with("objecttemplate.vehiclehud.vehicleicon ") {
                        if let Some(v) = ls.split_once(' ').map(|x| x.1.trim().trim_matches('"')) {
                            let stem = stem_lower(v);
                            if !stem.is_empty() && stem != "empty" {
                                entry.vehicle_icon = stem;
                            }
                        }
                    } else if low.starts_with("objecttemplate.addtemplate ") {
                        if let Some(child) = ls.split_whitespace().nth(1) {
                            let c_l = child.to_ascii_lowercase();
                            if c_l != *tpl && !entry.children.contains(&c_l) {
                                entry.children.push(c_l);
                            }
                        }
                    }
                }
            }
        }
    }

    // Resolve inherited minimapIcon / hudName / vehicleIcon from child `addTemplate` PCOs
    // (e.g., `deployable_djigit` -> `igla_djigit` -> `mini_stw_aa_light`) or parent PCOs
    // (for sub-seats/gunners/turrets).
    fn resolve_field(
        key: &str,
        raw: &HashMap<String, RawPcoInfo>,
        pick: fn(&RawPcoInfo) -> &str,
        depth: usize,
    ) -> String {
        if depth > 4 {
            return String::new();
        }
        let Some(info) = raw.get(key) else {
            return String::new();
        };
        let direct = pick(info);
        if !direct.is_empty() {
            return direct.to_owned();
        }
        for child in &info.children {
            let v = resolve_field(child, raw, pick, depth + 1);
            if !v.is_empty() {
                return v;
            }
        }
        if let Some(ref parent) = info.parent {
            let v = resolve_field(parent, raw, pick, depth + 1);
            if !v.is_empty() {
                return v;
            }
        }
        String::new()
    }

    let mut out: HashMap<String, (String, String, String)> = HashMap::with_capacity(raw.len());
    for key in raw.keys() {
        // Skip editor dummies & HUD marker objects
        if key.ends_with("_dummy") || key.starts_with("marker_") {
            continue;
        }
        let hud = resolve_field(key, &raw, |i| i.hud_name.as_str(), 0);
        let mini = resolve_field(key, &raw, |i| i.minimap_icon.as_str(), 0);
        let sil = resolve_field(key, &raw, |i| i.vehicle_icon.as_str(), 0);
        if !hud.is_empty() || !mini.is_empty() || !sil.is_empty() || is_known_special_pco(key) {
            out.insert(key.clone(), (hud, mini, sil));
        }
    }
    out
}

fn is_known_special_pco(tpl: &str) -> bool {
    tpl.starts_with("deployable_")
        || tpl == "insurgent_hideout"
        || tpl.contains("_acv_")
        || tpl.contains("_carrier_")
        || tpl.contains("_lpd_atc")
        || tpl.starts_with("obj_staticvehicle_")
        || tpl.starts_with("mobileradar")
        || tpl.starts_with("mortar_team")
        || tpl.starts_with("tripod_hmg")
        || tpl.starts_with("hmg_m1910")
        || tpl.ends_with("_bipod")
        || tpl == "usaa_m45quad"
        || tpl == "mg_vehicle"
}

/// Loads English localization entries (`KEY   Value`) from PR:BF2 UTF-16LE `.utxt` files.
fn load_english_localization(mod_dir: &Path) -> HashMap<String, String> {
    let mut loc = HashMap::new();
    let loc_dir = mod_dir.join("localization").join("english");
    for fname in ["pr.utxt", "prvehicles.utxt", "z_bf2.utxt"] {
        let Ok(bytes) = fs::read(loc_dir.join(fname)) else {
            continue;
        };
        let body = if bytes.starts_with(&[0xFF, 0xFE]) {
            &bytes[2..]
        } else {
            &bytes[..]
        };
        let (pairs, _) = body.as_chunks::<2>();
        let units: Vec<u16> = pairs
            .iter()
            .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
            .collect();
        let text = String::from_utf16_lossy(&units);
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(ws_idx) = trimmed.find(|c: char| c.is_ascii_whitespace()) {
                let key = trimmed[..ws_idx].trim().to_ascii_lowercase();
                let val = trimmed[ws_idx..].trim();
                if !key.is_empty() && !val.is_empty() {
                    loc.entry(key).or_insert_with(|| val.to_owned());
                }
            }
        }
    }
    loc
}

/// Scans EVERY `GenericFireArm` `.tweak` across weapons/vehicles/common archives plus English `.utxt`
/// localization to build a clean lowercase `weapon_or_projectile_template -> readable display name`
/// catalog (including `ObjectTemplate.projectileTemplate` linkages for mines, IEDs, C4, claymores,
/// rockets, missiles, and mortars).
fn scan_all_pr_weapons(mod_dir: &Path, loc: &HashMap<String, String>) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut proj_links: Vec<(String, String)> = Vec::new();
    for zname in [
        "objects_weapons_server.zip",
        "objects_vehicles_server.zip",
        "objects_common_server.zip",
    ] {
        let zp = mod_dir.join("content").join(zname);
        let Ok(file) = File::open(&zp) else { continue };
        let Ok(mut zip) = ZipArchive::new(file) else {
            continue;
        };
        let names: Vec<String> = (0..zip.len())
            .filter_map(|i| {
                zip.by_index(i)
                    .ok()
                    .and_then(|f| f.name().ok().map(|s| s.into_owned()))
            })
            .filter(|n| n.to_ascii_lowercase().ends_with(".tweak"))
            .collect();

        for name in names {
            let Ok(bytes) = read_zip_entry(&mut zip, &name) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let mut cur: Option<String> = None;
            for line in text.lines() {
                let ls = line.trim();
                if ls.is_empty() || ls.starts_with("rem ") || ls.starts_with("REM ") {
                    continue;
                }
                let low = ls.to_ascii_lowercase();
                if low.starts_with("objecttemplate.create genericfirearm ")
                    || low.starts_with("objecttemplate.activesafe genericfirearm ")
                {
                    cur = ls.split_whitespace().nth(2).map(|s| s.to_ascii_lowercase());
                } else if low.starts_with("objecttemplate.create ")
                    || low.starts_with("objecttemplate.activesafe ")
                {
                    cur = None;
                } else if let Some(ref tpl) = cur {
                    if low.starts_with("objecttemplate.weaponhud.hudname ") {
                        if let Some(raw_val) =
                            ls.split_once(' ').map(|x| x.1.trim().trim_matches('"'))
                        {
                            if !raw_val.is_empty() {
                                let resolved = loc
                                    .get(&raw_val.to_ascii_lowercase())
                                    .map(String::as_str)
                                    .unwrap_or(raw_val);
                                let up = resolved.to_ascii_uppercase();
                                if !up.starts_with("KILLMESSAGE_")
                                    && !up.starts_with("HUD_")
                                    && !up.starts_with("WEAPON_")
                                    && !resolved.eq_ignore_ascii_case("empty")
                                {
                                    out.insert(tpl.clone(), resolved.to_owned());
                                }
                            }
                        }
                    } else if low.starts_with("objecttemplate.projectiletemplate ") {
                        if let Some(proj_tpl) = ls.split_whitespace().nth(1) {
                            let pt = proj_tpl.trim().to_ascii_lowercase();
                            if !pt.is_empty() {
                                proj_links.push((pt, tpl.clone()));
                            }
                        }
                    }
                }
            }
        }
    }

    // Supplement with official localization `killmessage_weapon_<tpl>` / `weapon_name_<tpl>` entries
    for (k, v) in loc {
        for prefix in ["killmessage_weapon_", "weapon_name_"] {
            if let Some(tpl) = k.strip_prefix(prefix) {
                if !tpl.is_empty() && !v.is_empty() {
                    out.entry(tpl.to_owned()).or_insert_with(|| v.clone());
                }
            }
        }
    }

    // Link every `projectileTemplate` to its parent weapon's localized display name (preferring
    // shortest canonical weapon template name so e.g. `c4_large` wins over `c4_large_ru_idx6`).
    proj_links.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.len().cmp(&b.1.len()))
            .then(a.1.cmp(&b.1))
    });
    for (proj_tpl, weapon_tpl) in proj_links {
        if out.contains_key(&proj_tpl) {
            continue;
        }
        if let Some(display) = out.get(&weapon_tpl).cloned() {
            out.insert(proj_tpl, display);
        }
    }
    out
}

/// Deterministic semantic icon resolver for PR:BF2 templates whose `.tweak` sets `empty.tga`
/// (e.g., deployable AA/mortars/ATGMs/HMGs, commander ACVs, carriers, static emplacements).
/// NEVER falls back to a boat (`mini_shp_light`).
fn resolve_semantic_minimap_icon(
    tpl: &str,
    menu_icon: &str,
    tweak_mini: &str,
    baseline_mini: &str,
    sprites: &BTreeMap<String, RgbaImage>,
) -> (String, Option<&'static str>) {
    // 1. Bipods remain explicitly hidden (`"empty"`) so deployed rifles do not clutter the map.
    if tpl.ends_with("_bipod") {
        return ("empty".to_owned(), None);
    }

    // 1b. Aircraft carriers & amphibious assault ships use the dedicated 64x64 carrier sprite
    //     rather than inheriting a child AA turret's minimap icon.
    if tpl.contains("_carrier_") || tpl.contains("_lpd_atc") || tpl == "fixed_carrier" {
        return ("mini_shp_ssac".to_owned(), None);
    }

    // 2. Direct `.tweak` resolved icon (including inherited child/parent PCO icon).
    if !tweak_mini.is_empty() && tweak_mini != "empty" && sprites.contains_key(tweak_mini) {
        // Fix legacy bug where non-boat vehicles had mini_shp_light in old data.json,
        // while trusting authentic `.tweak` icons directly.
        return (tweak_mini.to_owned(), None);
    }

    // 3. Explicit PR:BF2 v1.9.0.1 deployable / static / command / carrier rules.
    if tpl.starts_with("deployable_djigit")
        || tpl.starts_with("deployable_mistral")
        || tpl.starts_with("deployable_stinger")
    {
        return ("mini_stw_aa_light".to_owned(), None);
    }
    if tpl.starts_with("deployable_zu232") || tpl == "usaa_m45quad" {
        return ("mini_stw_aa_medium".to_owned(), Some("M45 Quadmount AA"));
    }
    if tpl.starts_with("deployable_mortar_") || tpl.starts_with("mortar_team") {
        return ("mini_stw_mortar".to_owned(), Some("Mortar Emplacement"));
    }
    if tpl.starts_with("deployable_spg9")
        || tpl.starts_with("deployable_tow")
        || tpl.starts_with("deployable_milan")
        || tpl.starts_with("deployable_kornet")
        || tpl.starts_with("deployable_hj8")
        || tpl.starts_with("deployable_spike")
    {
        return ("mini_stw_atgm".to_owned(), None);
    }
    if tpl.starts_with("deployable_50cal_tripod")
        || tpl.starts_with("deployable_m1910")
        || tpl.starts_with("deployable_agl_tripod")
        || tpl.starts_with("hmg_m1910")
        || tpl.starts_with("tripod_hmg")
        || tpl == "mg_vehicle"
    {
        return ("mini_stw_tripodmg".to_owned(), None);
    }
    if tpl.contains("_carrier_") || tpl.contains("_lpd_atc") || tpl == "fixed_carrier" {
        return ("mini_shp_ssac".to_owned(), None);
    }
    if tpl.contains("_acv_") || tpl.starts_with("mobileradar") {
        let key = if sprites.contains_key("icon_radar") {
            "icon_radar"
        } else {
            "icon_uav"
        };
        return (key.to_owned(), Some("Command Post (ACV)"));
    }
    if (tpl.starts_with("deployable_insurgent_hideout") || tpl == "insurgent_hideout")
        && sprites.contains_key("bunker_mini_white")
    {
        return ("bunker_mini_white".to_owned(), Some("Insurgent Hideout"));
    }
    if tpl.starts_with("deployable_firebase") && sprites.contains_key("bunker_mini_white") {
        return ("bunker_mini_white".to_owned(), Some("Firebase"));
    }
    if tpl.starts_with("deployable_commandpost") && sprites.contains_key("bunker_mini_white") {
        return ("bunker_mini_white".to_owned(), Some("Command Post / FOB"));
    }
    if tpl.starts_with("deployable_foxhole") && sprites.contains_key("bunker_mini_white") {
        return ("bunker_mini_white".to_owned(), Some("Foxhole"));
    }
    if tpl.starts_with("deployable_pillbox") && sprites.contains_key("bunker_mini_white") {
        return ("bunker_mini_white".to_owned(), Some("Pillbox"));
    }
    if tpl.starts_with("deployable_bunker") && sprites.contains_key("bunker_mini_white") {
        return ("bunker_mini_white".to_owned(), Some("Bunker"));
    }
    if tpl == "obj_staticvehicle_type95" {
        return ("mini_aav_medium".to_owned(), Some("Type 95 AA (Static)"));
    }
    if tpl == "obj_staticvehicle_wz551" {
        return ("mini_apc_medium".to_owned(), Some("WZ-551 (Static)"));
    }

    // 4. Derive from `menu_icon` (`menuicon_foo` -> `mini_foo`) when valid in atlas.
    if let Some(stem) = menu_icon.strip_prefix("menuicon_") {
        let candidate = format!("mini_{stem}");
        if sprites.contains_key(&candidate) {
            return (candidate, None);
        }
    }

    // 5. Existing non-empty baseline icon — EXCEPT strip false `mini_shp_light` boat fallbacks
    //    on non-naval templates!
    let looks_naval = tpl.contains("boat")
        || tpl.contains("rib")
        || tpl.contains("_shp_")
        || tpl.starts_with("shp_")
        || tpl.contains("sampan")
        || tpl.contains("lcvp")
        || tpl.contains("zodiac");
    if !baseline_mini.is_empty()
        && baseline_mini != "empty"
        && (baseline_mini != "mini_shp_light" || looks_naval)
        && sprites.contains_key(baseline_mini)
    {
        return (baseline_mini.to_owned(), None);
    }

    (String::new(), None)
}

fn infer_vehicle_category(tpl: &str, mini: &str) -> &'static str {
    if mini.starts_with("mini_stw_aa")
        || mini.starts_with("mini_aav_")
        || mini == "mini_jep_aa"
        || mini == "mini_trk_aa"
    {
        return "AA / SAM";
    }
    if mini.starts_with("mini_stw_atgm")
        || mini == "mini_jep_atgm"
        || mini == "mini_rec_atgm"
        || mini.starts_with("mini_atm_")
    {
        return "ATGM";
    }
    if mini.starts_with("mini_stw_mortar")
        || mini.starts_with("mini_stw_artillery")
        || mini == "mini_trk_bm13"
    {
        return "Mortar / Artillery";
    }
    if mini.starts_with("mini_stw_") {
        return "Static Weapon";
    }
    if mini.starts_with("mini_jet_") || mini == "mini_c47" {
        return "Fixed-Wing Aircraft";
    }
    if mini.starts_with("mini_ahe_") {
        return "Attack Helicopter";
    }
    if mini.starts_with("mini_the_") {
        return "Transport Helicopter";
    }
    if mini.starts_with("mini_tnk_") || mini.starts_with("mini_tank_") {
        return "Armor / MBT";
    }
    if mini.starts_with("mini_ifv_")
        || mini.starts_with("mini_apc_")
        || tpl.contains("_ifv_")
        || tpl.contains("_apc_")
        || (mini.starts_with("mini_box_") && mini != "mini_box_logi")
    {
        return "APC / IFV";
    }
    if mini.starts_with("mini_rec_") {
        return "Recon";
    }
    if mini.starts_with("mini_trk_") || mini.contains("logi") || mini.starts_with("mini_log_") {
        return "Logistics / Truck";
    }
    if mini.starts_with("mini_jep_")
        || mini.starts_with("mini_tec_")
        || mini.starts_with("mini_civ_")
    {
        return "Light Vehicle";
    }
    if mini.starts_with("mini_shp_") || mini == "mini_rib" {
        return "Naval / Boat";
    }
    if mini == "icon_uav" || mini == "icon_radar" || tpl.contains("_acv_") || tpl.contains("uav") {
        return "Command / Recon";
    }
    if mini.contains("bunker") || mini.contains("firebase") {
        return "Fortification";
    }
    "Vehicle"
}

fn stem_lower(path_str: &str) -> String {
    let norm = path_str.replace('\\', "/");
    let fname = norm.rsplit('/').next().unwrap_or(&norm);
    let stem = fname.split('.').next().unwrap_or(fname);
    stem.to_ascii_lowercase()
}

/// Converts colored/camo vehicle HUD silhouettes to clean lifted luminance grayscale while
/// preserving alpha so red/blue faction tinting renders crisply without muddy green casts.
fn desaturate_preserve_alpha(img: &mut RgbaImage) {
    let (pixels, _) = img.data.as_chunks_mut::<4>();
    for px in pixels {
        if px[3] == 0 {
            continue;
        }
        let lum = (0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]))
            .round()
            .clamp(0.0, 255.0) as u8;
        // Gently lift dark camo silhouettes so team-color multiplication stays bright on dark HUDs.
        let lifted = (f32::from(lum) * 0.72 + 72.0).round().clamp(0.0, 255.0) as u8;
        px[0] = lifted;
        px[1] = lifted;
        px[2] = lifted;
    }
}

/// Shelf-packs RGBA sprites into a compact 2D power-of-two width (<= 1024 px) texture atlas
/// with 1px transparent padding between sprites to eliminate bilinear bleed.
fn pack_atlas(mut sprites: Vec<(String, RgbaImage)>) -> (RgbaImage, BTreeMap<String, AtlasRect>) {
    // Sort tallest first for tight shelf packing.
    sprites.sort_by(|a, b| {
        b.1.height
            .cmp(&a.1.height)
            .then_with(|| b.1.width.cmp(&a.1.width))
            .then_with(|| a.0.cmp(&b.0))
    });

    const MAX_W: u32 = 1024;
    const PAD: u32 = 1;
    let mut placements: Vec<(String, RgbaImage, u32, u32)> = Vec::with_capacity(sprites.len());
    let mut cur_x = PAD;
    let mut cur_y = PAD;
    let mut shelf_h = 0u32;

    for (name, img) in sprites {
        if img.width == 0 || img.height == 0 {
            continue;
        }
        if cur_x + img.width + PAD > MAX_W {
            cur_x = PAD;
            cur_y += shelf_h + PAD;
            shelf_h = 0;
        }
        placements.push((name, img.clone(), cur_x, cur_y));
        cur_x += img.width + PAD;
        shelf_h = shelf_h.max(img.height);
    }

    let used_h = cur_y + shelf_h + PAD;
    // Tighten atlas height to a clean multiple of 64px (instead of next_power_of_two)
    // to eliminate ~40% wasted black GPU VRAM padding on mobile/iOS Safari.
    let atlas_h = used_h.div_ceil(64).max(1) * 64;
    let mut canvas = RgbaImage::empty(MAX_W, atlas_h);
    let mut rects = BTreeMap::new();

    for (name, img, x, y) in placements {
        canvas.blit(&img, x, y);
        rects.insert(
            name,
            AtlasRect {
                x,
                y,
                w: img.width,
                h: img.height,
            },
        );
    }
    (canvas, rects)
}

fn build_atlas_and_manifest(
    mod_dir: &Path,
    out_data: &Path,
    pr_version: &str,
    map_dims: &BTreeMap<String, (f32, u32, u32)>,
) -> Result<(), String> {
    fs::create_dir_all(out_data).map_err(|e| format!("mkdir {}: {e}", out_data.display()))?;

    // 1. Load existing `data/assets_manifest.json` + `data/atlas_hd.png` as baseline (if present)
    //    so kit icons, projectile sprites, caches, and historical vehicle templates are preserved
    //    when refreshing against newer PR:BF2 releases.
    let mut sprites: BTreeMap<String, RgbaImage> = BTreeMap::new();
    let mut baseline_vehicles: BTreeMap<String, VehicleAssetEntry> = BTreeMap::new();
    let existing_manifest_path = out_data.join("assets_manifest.json");
    let existing_atlas_path = out_data.join("atlas_hd.png");
    if existing_manifest_path.is_file() && existing_atlas_path.is_file() {
        let prev_manifest: AssetsManifest = serde_json::from_str(
            &fs::read_to_string(&existing_manifest_path)
                .map_err(|e| format!("read {}: {e}", existing_manifest_path.display()))?,
        )
        .map_err(|e| format!("parse {}: {e}", existing_manifest_path.display()))?;
        let prev_atlas_img = decode_png(
            &fs::read(&existing_atlas_path)
                .map_err(|e| format!("read {}: {e}", existing_atlas_path.display()))?,
        )?;
        for (name, r) in &prev_manifest.atlas {
            sprites.insert(name.clone(), prev_atlas_img.crop(r.x, r.y, r.w, r.h));
        }
        baseline_vehicles = prev_manifest.vehicles;
    }

    // 2. Overlay crisp native HD icons directly from menu_client.zip!
    let menu_zip_path = mod_dir.join("content").join("menu_client.zip");
    let menu_file =
        File::open(&menu_zip_path).map_err(|e| format!("open {}: {e}", menu_zip_path.display()))?;
    let mut menu_zip =
        ZipArchive::new(menu_file).map_err(|e| format!("zip menu_client.zip: {e}"))?;

    let menu_entries: Vec<String> = (0..menu_zip.len())
        .filter_map(|i| {
            menu_zip
                .by_index(i)
                .ok()
                .and_then(|f| f.name().ok().map(|s| s.into_owned()))
        })
        .collect();

    let mut hd_replaced = 0usize;
    let mut flags_added = 0usize;
    let mut silhouettes_added = 0usize;
    let mut markers_added = 0usize;

    for entry in &menu_entries {
        let low = entry.to_ascii_lowercase().replace('\\', "/");
        if !(low.ends_with(".dds") || low.ends_with(".tga") || low.ends_with(".png")) {
            continue;
        }

        // a) Unclipped native vehicle minimap icons (32x32 / 64x64, including fixed mini_shp_ssac & mini_stw_mg!)
        if low.contains("hud/texture/ingame/vehicles/icons/minimap/") {
            let key = stem_lower(&low);
            if let Ok(bytes) = read_zip_entry(&mut menu_zip, entry) {
                if let Ok(img) = decode_any(&low, &bytes) {
                    // Multi-frame vertical strips (e.g. 32x128) -> take top frame (32x32)
                    let img =
                        if img.height > img.width && img.height % img.width == 0 && img.width >= 16
                        {
                            img.crop(0, 0, img.width, img.width)
                        } else {
                            img
                        };
                    if img.width <= 64 && img.height <= 64 {
                        sprites.insert(key, img);
                        hd_replaced += 1;
                    }
                }
            }
            continue;
        }

        // b) 80x35 vehicle HUD silhouettes (keyed as `sil_<stem>`), desaturated to crisp
        //    neutral luminance so faction tinting in the Selected-Vehicle Card stays clean.
        if low.contains("hud/texture/ingame/vehicles/icons/hud/vehicleicons/") {
            let stem = stem_lower(&low);
            if let Ok(bytes) = read_zip_entry(&mut menu_zip, entry) {
                if let Ok(mut img) = decode_any(&low, &bytes) {
                    if img.width >= 60 && img.width <= 96 && img.height <= 48 {
                        desaturate_preserve_alpha(&mut img);
                        sprites.insert(format!("sil_{stem}"), img);
                        silhouettes_added += 1;
                    }
                }
            }
            continue;
        }

        // c) 228x128 faction banners (DDS payload despite `.png` extension in PR!) -> crisp 57x32 HUD flags
        if low.starts_with("external/flashmenu/images/joingame/flaglarge_") && low.ends_with(".png")
        {
            if let Some(stem) = low.rsplit('/').next().and_then(|s| s.strip_suffix(".png")) {
                if let Some(faction) = stem.strip_prefix("flaglarge_") {
                    if let Ok(bytes) = read_zip_entry(&mut menu_zip, entry) {
                        if let Ok(img) = decode_any(&low, &bytes) {
                            let scaled = img.resize_area(57, 32);
                            sprites.insert(format!("flag_{faction}"), scaled);
                            flags_added += 1;
                        }
                    }
                }
            }
            continue;
        }

        // d) Native 33x33 CP minimap flags
        if low.contains("hud/texture/ingame/flags/icons/minimap/")
            && low.ends_with("/minimap_cp.tga")
        {
            let parts: Vec<&str> = low.split('/').collect();
            if parts.len() >= 2 {
                let faction = parts[parts.len() - 2];
                if let Ok(bytes) = read_zip_entry(&mut menu_zip, entry) {
                    if let Ok(img) = decode_any(&low, &bytes) {
                        sprites.insert(format!("{faction}_cp"), img);
                        hd_replaced += 1;
                    }
                }
            }
            continue;
        }

        // e) Crisp FOB / Rally / Radar / Artillery / Mortar / UAV icons
        if low.ends_with("hud/texture/ingame/minimap/objectives/icon_buildfob.tga")
            || low.ends_with("hud/texture/ingame/minimap/icons/icon_radar.tga")
            || low.ends_with("hud/texture/ingame/minimap/icons/icon_mortar.tga")
            || low.ends_with("hud/texture/ingame/minimap/icons/icon_artillery.tga")
            || low.ends_with("hud/texture/ingame/minimap/icons/icon_uav.tga")
        {
            let key = stem_lower(&low);
            if let Ok(bytes) = read_zip_entry(&mut menu_zip, entry) {
                if let Ok(img) = decode_any(&low, &bytes) {
                    if img.width <= 64 && img.height <= 64 {
                        sprites.insert(key, img);
                        markers_added += 1;
                    }
                }
            }
        }
    }

    // Ensure `mini_stw_mg` alias exists if not already unpacked directly
    if !sprites.contains_key("mini_stw_mg") {
        if let Some(tripod) = sprites.get("mini_stw_tripodmg").cloned() {
            sprites.insert("mini_stw_mg".to_owned(), tripod);
        }
    }

    // 3. Build unified vehicles + weapons catalogs from full PR `.tweak`/`.con` + `.utxt` localization
    let loc = load_english_localization(mod_dir);
    let weapons = scan_all_pr_weapons(mod_dir, &loc);
    let pr_tweak_info = scan_all_pr_pcos(mod_dir);
    let mut vehicles: BTreeMap<String, VehicleAssetEntry> = BTreeMap::new();
    for (tpl, v) in baseline_vehicles {
        let key = tpl.to_ascii_lowercase();
        let menu_lower = v.menu_icon.to_ascii_lowercase();
        let (tweak_hud, tweak_mini, tweak_sil) = pr_tweak_info
            .get(&key)
            .map(|(h, m, s)| (h.as_str(), m.as_str(), s.as_str()))
            .unwrap_or(("", "", ""));

        let (mini, fallback_hud) = resolve_semantic_minimap_icon(
            &key,
            &menu_lower,
            tweak_mini,
            &v.minimap_icon.to_ascii_lowercase(),
            &sprites,
        );
        // Drop bogus empty/unresolved baseline rows rather than assigning a boat!
        if mini.is_empty() {
            continue;
        }
        let mut sil = v.hud_silhouette;
        if !tweak_sil.is_empty() {
            let sil_key = format!("sil_{tweak_sil}");
            if sprites.contains_key(&sil_key) {
                sil = sil_key;
            }
        }
        let hud_name = if !tweak_hud.is_empty() {
            tweak_hud.to_owned()
        } else if !v.hud_name.is_empty()
            && !v.hud_name.eq_ignore_ascii_case("killed")
            && !v.hud_name.starts_with("KILLMESSAGE_")
        {
            v.hud_name
        } else if let Some(fb) = fallback_hud {
            fb.to_owned()
        } else {
            key.clone()
        };
        let category = infer_vehicle_category(&key, &mini).to_owned();
        vehicles.insert(
            key,
            VehicleAssetEntry {
                hud_name,
                minimap_icon: mini,
                menu_icon: menu_lower,
                hud_silhouette: sil,
                category,
            },
        );
    }
    // Add EVERY newly discovered PR `.tweak`/`.con` PCO (vehicles, static AA/SAM, mortars, ship turrets, sub-seats)
    for (tpl, (hud, tweak_mini, s)) in &pr_tweak_info {
        if vehicles.contains_key(tpl) {
            continue;
        }
        let (mini, fallback_hud) = resolve_semantic_minimap_icon(tpl, "", tweak_mini, "", &sprites);
        if mini.is_empty() {
            continue;
        }
        let sil_key = format!("sil_{s}");
        let hud_name = if !hud.is_empty() {
            hud.clone()
        } else if let Some(fb) = fallback_hud {
            fb.to_owned()
        } else {
            tpl.clone()
        };
        let category = infer_vehicle_category(tpl, &mini).to_owned();
        vehicles.insert(
            tpl.clone(),
            VehicleAssetEntry {
                hud_name,
                minimap_icon: mini,
                menu_icon: String::new(),
                hud_silhouette: if sprites.contains_key(&sil_key) {
                    sil_key
                } else {
                    String::new()
                },
                category,
            },
        );
    }

    // Merge curated PR v1.9.0.1 combat deployables & restored legacy aliases (`static_uav_*`, etc.)
    for fb in VEHICLE_FALLBACKS {
        let mini = fb.minimap_icon.to_owned();
        let category = infer_vehicle_category(fb.template, &mini).to_owned();
        vehicles.insert(
            fb.template.to_owned(),
            VehicleAssetEntry {
                hud_name: fb.hud_name.to_owned(),
                minimap_icon: mini,
                menu_icon: fb.menu_icon.to_owned(),
                hud_silhouette: String::new(),
                category,
            },
        );
    }

    // 4. Kits map (all 28 verified roles)
    let mut kits = BTreeMap::new();
    for &(role, icon) in KIT_ROLE_ICONS {
        kits.insert(role.to_owned(), icon.to_owned());
    }

    // 5. Maps metadata (all 85 PR v1.9.0.1 maps + 16 legacy maps)
    let mut maps: BTreeMap<String, MapAssetEntry> = BTreeMap::new();
    for &(name, size_km) in PR_V19_MAPS {
        let (sz, w, h) = map_dims.get(name).copied().unwrap_or((size_km, 2048, 2048));
        maps.insert(
            name.to_owned(),
            MapAssetEntry {
                size_km: sz,
                width: w,
                height: h,
                legacy_only: false,
            },
        );
    }
    for &(name, size_km) in LEGACY_MAPS {
        maps.entry(name.to_owned()).or_insert(MapAssetEntry {
            size_km,
            width: 2048,
            height: 2048,
            legacy_only: true,
        });
    }

    // 6. Prune unreferenced `sil_*` silhouettes (including legacy baked-text `sil_fitter`)
    //    so every packed silhouette is actively referenced and GPU VRAM stays compact.
    let referenced_sils: std::collections::HashSet<&str> = vehicles
        .values()
        .filter(|v| !v.hud_silhouette.is_empty())
        .map(|v| v.hud_silhouette.as_str())
        .collect();
    let pruned_sils: Vec<String> = sprites
        .keys()
        .filter(|k| k.starts_with("sil_") && !referenced_sils.contains(k.as_str()))
        .cloned()
        .collect();
    for key in &pruned_sils {
        sprites.remove(key);
    }

    // 7. Pack 2D atlas and write files
    let sprite_count = sprites.len();
    let (atlas_img, atlas_rects) = pack_atlas(sprites.into_iter().collect());
    let atlas_png_bytes = encode_png(&atlas_img)?;
    let atlas_path = out_data.join("atlas_hd.png");
    fs::write(&atlas_path, &atlas_png_bytes)
        .map_err(|e| format!("write {}: {e}", atlas_path.display()))?;

    let manifest = AssetsManifest {
        pr_version: pr_version.to_owned(),
        atlas_width: atlas_img.width,
        atlas_height: atlas_img.height,
        atlas: atlas_rects,
        vehicles,
        weapons,
        kits,
        maps,
    };
    let manifest_bytes =
        serde_json::to_vec(&manifest).map_err(|e| format!("serialize manifest: {e}"))?;
    let manifest_path = out_data.join("assets_manifest.json");
    fs::write(&manifest_path, &manifest_bytes)
        .map_err(|e| format!("write {}: {e}", manifest_path.display()))?;

    println!(
        "Atlas generated: {} ({}x{}, {:.1} KB, {} sprites: {} HD minimap/CP, {} faction flags, {} 80x35 silhouettes [{} unused pruned], {} markers)",
        atlas_path.display(),
        atlas_img.width,
        atlas_img.height,
        atlas_png_bytes.len() as f64 / 1024.0,
        sprite_count,
        hd_replaced,
        flags_added,
        silhouettes_added,
        pruned_sils.len(),
        markers_added,
    );
    println!(
        "Manifest generated: {} ({:.1} KB, {} vehicles, {} weapons, {} kits, {} maps)",
        manifest_path.display(),
        manifest_bytes.len() as f64 / 1024.0,
        manifest.vehicles.len(),
        manifest.weapons.len(),
        manifest.kits.len(),
        manifest.maps.len(),
    );
    Ok(())
}

fn extract_webp_maps(
    mod_dir: &Path,
    out_maps: &Path,
    pr_version: &str,
    quality: f32,
) -> Result<BTreeMap<String, (f32, u32, u32)>, String> {
    fs::create_dir_all(out_maps).map_err(|e| format!("mkdir {}: {e}", out_maps.display()))?;
    let levels_dir = mod_dir.join("levels");
    let mut dims = BTreeMap::new();
    let mut pack_entries = BTreeMap::new();
    let mut total_bytes: u64 = 0;

    for &(map_name, size_km) in PR_V19_MAPS {
        let client_zip = levels_dir.join(map_name).join("client.zip");
        if !client_zip.is_file() {
            eprintln!("WARN: missing client.zip for {map_name}");
            continue;
        }
        let f =
            File::open(&client_zip).map_err(|e| format!("open {}: {e}", client_zip.display()))?;
        let mut zip =
            ZipArchive::new(f).map_err(|e| format!("zip {}: {e}", client_zip.display()))?;
        let mm_name = (0..zip.len())
            .filter_map(|i| {
                zip.by_index(i)
                    .ok()
                    .and_then(|e| e.name().ok().map(|s| s.into_owned()))
            })
            .find(|n| n.eq_ignore_ascii_case("hud/minimap/ingamemap.dds"))
            .ok_or_else(|| format!("missing Hud/Minimap/ingameMap.dds in {map_name}"))?;

        let dds_bytes = read_zip_entry(&mut zip, &mm_name)?;
        let img = decode_dds(&dds_bytes)
            .map_err(|e| format!("decode ingameMap.dds for {map_name}: {e}"))?;
        let rgb = img.to_rgb_bytes();
        let encoder = webp::Encoder::from_rgb(&rgb, img.width, img.height);
        let webp_mem = encoder.encode(quality);
        let file_name = format!("{map_name}.webp");
        let dst = out_maps.join(&file_name);
        fs::write(&dst, &*webp_mem).map_err(|e| format!("write {}: {e}", dst.display()))?;
        let len = webp_mem.len() as u64;
        total_bytes += len;

        dims.insert(map_name.to_owned(), (size_km, img.width, img.height));
        pack_entries.insert(
            map_name.to_owned(),
            MapPackEntry {
                file: file_name,
                size_km,
                width: img.width,
                height: img.height,
                bytes: len,
            },
        );
    }

    let pack_manifest = MapsPackManifest {
        pr_version: pr_version.to_owned(),
        maps: pack_entries,
    };
    let manifest_json = serde_json::to_string_pretty(&pack_manifest)
        .map_err(|e| format!("serialize packed_maps manifest: {e}"))?;
    fs::write(out_maps.join("manifest.json"), manifest_json)
        .map_err(|e| format!("write packed_maps/manifest.json: {e}"))?;

    println!(
        "WebP map pack generated: {} maps in {} -> {:.2} MB total (quality={quality})",
        dims.len(),
        out_maps.display(),
        total_bytes as f64 / (1024.0 * 1024.0),
    );
    Ok(dims)
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };
    let mod_dir = resolve_mod_dir(&args.pr_dir);
    let pr_version = detect_pr_version(&mod_dir);
    println!("Detected PR:BF2 version: {pr_version}");

    let map_dims = if args.skip_maps {
        BTreeMap::new()
    } else {
        match extract_webp_maps(&mod_dir, &args.out_maps, &pr_version, args.webp_quality) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("Map extraction failed: {e}");
                std::process::exit(1);
            }
        }
    };

    if !args.skip_atlas {
        if let Err(e) = build_atlas_and_manifest(&mod_dir, &args.out_data, &pr_version, &map_dims) {
            eprintln!("Atlas generation failed: {e}");
            std::process::exit(1);
        }
    }
}
