//! Embedded HD sprite atlas manifest and PR:BF2 v1.9.0.1 vehicle/kit/flag/map lookup catalog.

use std::collections::BTreeMap;

use prdemo_core::{
    lookup_map_size_km, lookup_vehicle_fallback, resolve_kit_icon, ICON_FALLBACK_MINI_STW_MG,
};
use serde::{Deserialize, Serialize};

use crate::{decode_png, AssetError, RgbaTexture};

const EMBEDDED_MANIFEST_JSON: &str = include_str!("../../../data/assets_manifest.json");
const EMBEDDED_ATLAS_PNG: &[u8] = include_bytes!("../../../data/atlas_hd.png");

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AtlasRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleAssetEntry {
    pub hud_name: String,
    pub minimap_icon: String,
    pub menu_icon: String,
    #[serde(default)]
    pub hud_silhouette: String,
    #[serde(default)]
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapAssetEntry {
    pub size_km: f32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub legacy_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetCatalog {
    pub pr_version: String,
    pub atlas_width: u32,
    pub atlas_height: u32,
    pub atlas: BTreeMap<String, AtlasRect>,
    pub vehicles: BTreeMap<String, VehicleAssetEntry>,
    #[serde(default)]
    pub weapons: BTreeMap<String, String>,
    pub kits: BTreeMap<String, String>,
    pub maps: BTreeMap<String, MapAssetEntry>,
}

/// Resolved display & icon metadata for any vehicle/deployable template (never panics on unknown IDs).
#[derive(Debug, Clone, Copy)]
pub struct ResolvedVehicleMeta<'a> {
    pub display_name: &'a str,
    /// Atlas sprite key (`""` if unknown — renders a crisp `[?]` tactical diamond, NEVER a boat!).
    /// `"empty"` means an intentionally hidden non-combat helper (e.g., deployed rifle bipod).
    pub minimap_icon: &'a str,
    pub menu_icon: Option<&'a str>,
    pub hud_silhouette: Option<&'a str>,
    pub category: &'a str,
    pub is_known: bool,
}

impl AssetCatalog {
    /// Parses the embedded PR:BF2 v1.9.0.1 asset manifest.
    pub fn load_embedded() -> Result<Self, AssetError> {
        serde_json::from_str(EMBEDDED_MANIFEST_JSON)
            .map_err(|e| AssetError::ManifestParse(e.to_string()))
    }

    /// Decodes the embedded HD sprite atlas (`data/atlas_hd.png`) into RGBA8 pixels.
    pub fn decode_embedded_atlas() -> Result<RgbaTexture, AssetError> {
        decode_png(EMBEDDED_ATLAS_PNG)
    }

    /// Returns normalized UV coordinates `([u0, v0], [u1, v1])` and pixel `(w, h)` for a sprite key.
    #[must_use]
    pub fn sprite_uv(&self, key: &str) -> Option<([f32; 2], [f32; 2], u32, u32)> {
        let rect = self.atlas.get(key).or_else(|| {
            if key.eq_ignore_ascii_case("mini_stw_mg") {
                self.atlas.get(ICON_FALLBACK_MINI_STW_MG)
            } else {
                None
            }
        })?;
        let aw = self.atlas_width.max(1) as f32;
        let ah = self.atlas_height.max(1) as f32;
        // Inset by 0.25 texels to keep sharp pixel edges under linear filtering.
        let u0 = (rect.x as f32 + 0.25) / aw;
        let v0 = (rect.y as f32 + 0.25) / ah;
        let u1 = ((rect.x + rect.w) as f32 - 0.25) / aw;
        let v1 = ((rect.y + rect.h) as f32 - 0.25) / ah;
        Some(([u0, v0], [u1, v1], rect.w, rect.h))
    }

    /// Resolves any vehicle or deployable template name with graceful fallback for unknown future IDs.
    ///
    /// Permanently eliminates the legacy `"mini_shp_light"` (boat) fallback: unknown templates
    /// return `is_known = false` and `minimap_icon = ""` so the UI renders a crisp `[?]` diamond
    /// and logs the raw template ID in Diagnostics.
    #[must_use]
    pub fn vehicle_meta<'a>(&'a self, template: &'a str) -> ResolvedVehicleMeta<'a> {
        let lower = template.to_ascii_lowercase();
        if let Some(entry) = self.vehicles.get(&lower) {
            let display_name = if entry.hud_name.is_empty() {
                template
            } else {
                entry.hud_name.as_str()
            };
            let minimap_icon = entry.minimap_icon.as_str();
            let is_known = !minimap_icon.is_empty();
            let category = if entry.category.is_empty() {
                "Vehicle"
            } else {
                entry.category.as_str()
            };
            return ResolvedVehicleMeta {
                display_name,
                minimap_icon,
                menu_icon: (!entry.menu_icon.is_empty()).then_some(entry.menu_icon.as_str()),
                hud_silhouette: (!entry.hud_silhouette.is_empty())
                    .then_some(entry.hud_silhouette.as_str()),
                category,
                is_known,
            };
        }

        if let Some(fb) = lookup_vehicle_fallback(&lower) {
            let category = match fb.category {
                prdemo_core::VehicleCategory::DeployableAtgm => "ATGM",
                prdemo_core::VehicleCategory::DeployableHmg
                | prdemo_core::VehicleCategory::DeployableGmg => "Static Weapon",
                prdemo_core::VehicleCategory::DeployableAa => "AA / SAM",
                prdemo_core::VehicleCategory::DeployableMortar => "Mortar / Artillery",
                prdemo_core::VehicleCategory::Uav => "Command / Recon",
                prdemo_core::VehicleCategory::Bipod => "Bipod",
            };
            return ResolvedVehicleMeta {
                display_name: fb.hud_name,
                minimap_icon: fb.minimap_icon,
                menu_icon: (!fb.menu_icon.is_empty()).then_some(fb.menu_icon),
                hud_silhouette: None,
                category,
                is_known: true,
            };
        }

        ResolvedVehicleMeta {
            display_name: template,
            minimap_icon: "",
            menu_icon: None,
            hud_silhouette: None,
            category: "Unknown",
            is_known: false,
        }
    }

    /// Resolves any raw PR:BF2 weapon/turret/vehicle/projectile template to a clean human-readable name.
    ///
    /// Order:
    /// 1. Exact PR:BF2 v1.9.0.1 `GenericFireArm` / `projectileTemplate` / localization name in `assets_manifest.json`.
    /// 2. Stripped `_projectile` / `_timed_projectile` / `_sec_projectile` stem in `assets_manifest.json`.
    /// 3. Matching vehicle display name (for vehicle roadkills / hull kills).
    /// 4. Deterministic fallback formatter stripping faction/class prefixes (`usrif_`, `insrg_`, `usmin_`, etc.).
    #[must_use]
    pub fn weapon_display_name(&self, raw_template: &str) -> String {
        let trimmed = raw_template.trim();
        if trimmed.is_empty() || trimmed == "?" {
            return String::new();
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(name) = self.weapons.get(&lower) {
            if !name.is_empty() {
                return name.clone();
            }
        }
        for suffix in ["_timed_projectile", "_sec_projectile", "_projectile"] {
            if let Some(stem) = lower.strip_suffix(suffix) {
                if let Some(name) = self.weapons.get(stem) {
                    if !name.is_empty() {
                        return name.clone();
                    }
                }
            }
        }
        if let Some(v) = self.vehicles.get(&lower) {
            if !v.hud_name.is_empty() && !v.hud_name.eq_ignore_ascii_case(&lower) {
                return v.hud_name.clone();
            }
        }
        format_fallback_weapon_name(&lower)
    }

    /// Resolves a `PROJ_ADD` projectile template to its specific PR:BF2 display name before
    /// falling back to Protocol v3's coarse `ProjectileType` label.
    #[must_use]
    pub fn projectile_display_name(&self, raw_template: &str, fallback_label: &str) -> String {
        let resolved = self.weapon_display_name(raw_template);
        if resolved.is_empty() {
            fallback_label.to_owned()
        } else {
            resolved
        }
    }

    /// Resolves a kit template (`"us_medic_alt"`) to an atlas key (fallback `"kit_rifle"`).
    #[must_use]
    pub fn kit_icon(&self, kit_template: &str) -> (&str, bool) {
        if let Some(sub) = kit_template.split('_').nth(1) {
            let lower = sub.to_ascii_lowercase();
            if let Some(icon) = self.kits.get(&lower) {
                return (icon.as_str(), true);
            }
        }
        resolve_kit_icon(kit_template)
    }

    /// Resolves a faction code (e.g. `"US"`, `"MEC"`) to its 33x33 CP flag sprite key.
    #[must_use]
    pub fn cp_flag_key(&self, faction: &str) -> String {
        let candidate = format!("{}_cp", faction.trim().to_ascii_lowercase());
        if self.atlas.contains_key(&candidate) {
            candidate
        } else {
            "neutral_cp".to_owned()
        }
    }

    /// Resolves a faction code to its crisp HD HUD banner key (`flag_<faction>`).
    #[must_use]
    pub fn hud_flag_key(&self, faction: &str) -> Option<String> {
        let candidate = format!("flag_{}", faction.trim().to_ascii_lowercase());
        self.atlas.contains_key(&candidate).then_some(candidate)
    }

    /// Resolves map world extent in km from manifest or `prdemo-core` catalog.
    #[must_use]
    pub fn map_size_km(&self, map_name: &str) -> Option<f32> {
        let lower = map_name.trim().to_ascii_lowercase();
        self.maps
            .get(&lower)
            .map(|m| m.size_km)
            .or_else(|| lookup_map_size_km(&lower))
    }
}

/// Cleans unrecognized weapon/turret/projectile template IDs
/// (e.g. `us_apc_aavp7a1_primarygun` -> `AAVP7A1 Primary Gun`, `insrg_big_ied_projectile` -> `Big IED`).
fn format_fallback_weapon_name(lower: &str) -> String {
    let mut s = lower;
    for suffix in ["_timed_projectile", "_sec_projectile", "_projectile"] {
        if let Some(rest) = s.strip_suffix(suffix) {
            if !rest.is_empty() {
                s = rest;
                break;
            }
        }
    }
    for prefix in [
        "deployable_",
        "stationary_",
        "usmin_",
        "rumin_",
        "germin_",
        "gbmin_",
        "ukmin_",
        "ushgr_",
        "vnhgr_",
        "uslmg_",
        "usrif_",
        "ussht_",
        "ussni_",
        "uspst_",
        "usat_",
        "usgr_",
        "rulmg_",
        "rurif_",
        "rusht_",
        "rusni_",
        "rupst_",
        "ruat_",
        "meclmg_",
        "mecrif_",
        "mecsni_",
        "mecsht_",
        "gblmg_",
        "gbrif_",
        "gbsni_",
        "chlmg_",
        "chrif_",
        "insrg_",
        "insgr_",
        "us_apc_",
        "us_ifv_",
        "ru_apc_",
        "ru_ifv_",
        "gb_apc_",
        "gb_ifv_",
        "apc_",
        "ifv_",
        "us_",
        "ru_",
        "gb_",
        "mec_",
        "ch_",
        "cf_",
        "ger_",
        "fr_",
        "idf_",
        "nl_",
        "pl_",
        "saf_",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if !rest.is_empty() {
                s = rest;
                break;
            }
        }
    }
    let words: Vec<String> = s
        .split('_')
        .filter(|tok| !tok.is_empty())
        .map(|tok| match tok {
            "primarygun" => "Primary Gun".to_owned(),
            "secondarygun" => "Secondary Gun".to_owned(),
            "coax" | "coaxial" => "Coax".to_owned(),
            "ied" => "IED".to_owned(),
            "atmine" => "AT Mine".to_owned(),
            "apmine" => "AP Mine".to_owned(),
            "c4" => "C4".to_owned(),
            "tnt" => "TNT".to_owned(),
            "atgm" => "ATGM".to_owned(),
            "tow" => "TOW".to_owned(),
            "rpg" => "RPG".to_owned(),
            "ugl" => "UGL".to_owned(),
            "he" => "HE".to_owned(),
            "hei" | "heit" => "HEI".to_owned(),
            "ap" => "AP".to_owned(),
            "crows" => "CROWS".to_owned(),
            "launcher" => "Launcher".to_owned(),
            "deployed" => "Deployed".to_owned(),
            other => {
                if other.chars().any(|c| c.is_ascii_digit()) && other.len() <= 8 {
                    other.to_ascii_uppercase()
                } else {
                    let mut chars = other.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                }
            }
        })
        .collect();
    if words.is_empty() {
        lower.to_owned()
    } else {
        words.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_manifest_and_hd_atlas_load_cleanly() {
        let catalog = AssetCatalog::load_embedded().expect("manifest parses");
        assert_eq!(catalog.atlas_width, 1024);
        assert!(
            catalog.atlas_height <= 1280 && catalog.atlas_height.is_multiple_of(64),
            "atlas height ({}) should be tightened to <= 1280px (multiple of 64) for low mobile VRAM",
            catalog.atlas_height
        );
        assert!(catalog.atlas.len() >= 600);
        assert!(catalog.vehicles.len() >= 2000);
        assert!(
            !catalog.atlas.contains_key("sil_fitter"),
            "unused baked-text sil_fitter sprite must be pruned"
        );

        let tex = AssetCatalog::decode_embedded_atlas().expect("atlas decodes");
        assert_eq!(tex.width, catalog.atlas_width);
        assert_eq!(tex.height, catalog.atlas_height);
        assert_eq!(tex.rgba.len(), (tex.width * tex.height * 4) as usize);

        // Fixed unclipped 64x64 naval icon + restored mini_stw_mg + HD flags
        let (_, _, w, h) = catalog.sprite_uv("mini_shp_ssac").expect("mini_shp_ssac");
        assert_eq!((w, h), (64, 64));
        assert!(catalog.sprite_uv("mini_stw_mg").is_some());
        assert!(catalog.hud_flag_key("us").is_some());
        assert!(catalog.hud_flag_key("mec").is_some());
        assert!(catalog.hud_flag_key("ru").is_some());

        // All newly mapped v1.9.0.1 deployables & AA/SAM emplacements resolve cleanly (NEVER boats!)
        for tpl in [
            "deployable_tow",
            "deployable_milan",
            "deployable_kornet",
            "deployable_djigit",
            "deployable_mistral",
            "deployable_stinger",
            "deployable_zu232",
            "deployable_mortar_m252",
            "deployable_mortar_2b141_podnos",
            "deployable_spg9",
            "deployable_50cal_tripod_m2",
            "deployable_50cal_tripod_kord",
            "deployable_agl_tripod_us",
            "gb_aav_stormer",
            "ru_aav_gopher",
            "ru_aav_tunguska",
            "ru_acv_btr60pu",
            "gb_carrier_illustrious",
            "sam_sa3",
            "static_uav_1_4km",
            "uav_pred",
        ] {
            let meta = catalog.vehicle_meta(tpl);
            assert!(meta.is_known, "expected {tpl} to be known");
            assert_ne!(
                meta.minimap_icon, "mini_shp_light",
                "non-boat emplacement '{tpl}' must NEVER fall back to boat icon"
            );
            assert!(
                catalog.sprite_uv(meta.minimap_icon).is_some(),
                "expected sprite {} for {tpl}",
                meta.minimap_icon
            );
        }

        // Every vehicle minimap_icon and every kit icon in the manifest must resolve in the HD atlas
        for (tpl, v) in &catalog.vehicles {
            if !v.minimap_icon.is_empty() && v.minimap_icon != "empty" {
                assert!(
                    catalog.sprite_uv(&v.minimap_icon).is_some(),
                    "vehicle '{tpl}' references missing atlas sprite '{}'",
                    v.minimap_icon
                );
            }
        }
        for (role, icon) in &catalog.kits {
            assert!(
                catalog.sprite_uv(icon).is_some(),
                "kit role '{role}' references missing atlas sprite '{icon}'"
            );
        }

        // Future unknown templates NEVER fall back to a boat (`mini_shp_light`)
        let unknown = catalog.vehicle_meta("future_v2_hovertank");
        assert!(!unknown.is_known);
        assert_eq!(unknown.display_name, "future_v2_hovertank");
        assert!(unknown.minimap_icon.is_empty());
        assert_eq!(unknown.category, "Unknown");

        // APC/IFV categorization & fortification names
        let stryker = catalog.vehicle_meta("us_apc_stryker_mk19");
        assert_eq!(stryker.category, "APC / IFV");
        let hideout = catalog.vehicle_meta("deployable_insurgent_hideout");
        assert_eq!(hideout.display_name, "Insurgent Hideout");

        // Humanized PR v1.9.0.1 weapon display names
        assert!(catalog.weapons.len() >= 2000);
        assert_eq!(
            catalog.weapon_display_name("uslmg_m249elcandeployed"),
            "M249 Elcan Deployed"
        );
        assert_eq!(
            catalog.weapon_display_name("insrg_watercontainer_ied"),
            "Water Container IED"
        );
        assert_eq!(
            catalog.weapon_display_name("apc_stryker_mk19_crows"),
            "Mk 19"
        );
        assert_eq!(catalog.weapon_display_name("ziptie"), "Ziptie");
        assert_eq!(
            catalog.weapon_display_name("us_apc_aavp7a1_primarygun"),
            "AAVP7A1 Primary Gun"
        );

        // PR v1.9.0.1 projectileTemplate linkages (never overridden by coarse AP Mine fallback)
        assert_eq!(
            catalog.projectile_display_name("insrg_watercontainer_ied_projectile", "AP Mine"),
            "Water Container IED"
        );
        assert_eq!(
            catalog.projectile_display_name("insrg_big_ied_projectile", "AP Mine"),
            "Big IED"
        );
        assert_eq!(
            catalog.projectile_display_name("insgr_hgr_trap_projectile", "AP Mine"),
            "Grenade Trap"
        );
        assert_eq!(
            catalog.projectile_display_name("usmin_claymore_projectile", "AP Mine"),
            "Claymore"
        );
        assert_eq!(
            catalog.projectile_display_name("tm62m_mine_projectile", "AT Mine"),
            "TM-62m Mine"
        );
        assert_eq!(
            catalog.projectile_display_name("at_mine_projectile", "AT Mine"),
            "M15 AT Mine"
        );
        assert_eq!(
            catalog.projectile_display_name("c4_explosives_projectile", "C4"),
            "C4 Explosives"
        );
        assert_eq!(catalog.projectile_display_name("", "ATGM"), "ATGM");
    }
}
