//! Repeatable, strictly read-only PR:BF2 asset extractor for Reality Tracker.
//!
//! Usage:
//!   cargo run --release -p extract-tracker-assets -- --pr-dir <path-to-PR-BF2-root>
//!   (or set `PR_DIR` environment variable; never hardcodes user paths)
//!
//! Generates:
//!   - `data/atlas_hd.png` + `data/assets_manifest.json`
//!   - `packed_maps/<map>.webp` + `packed_maps/manifest.json` (gitignored)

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

/// Scans `.tweak` files in `objects_vehicles_server.zip` & `objects_weapons_server.zip`
/// to extract `vehicleIcon` wide silhouette names (80x35) and any missing HUD names.
fn scan_pr_vehicle_silhouettes(mod_dir: &Path) -> HashMap<String, (String, String, String)> {
    let mut out: HashMap<String, (String, String, String)> = HashMap::new();
    for zname in [
        "objects_vehicles_server.zip",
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
                nl.ends_with(".tweak")
                    && (zname == "objects_vehicles_server.zip"
                        || nl.contains("deployable")
                        || nl.contains("stationary")
                        || nl.contains("uav"))
            })
            .collect();

        for name in names {
            let Ok(bytes) = read_zip_entry(&mut zip, &name) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let mut root: Option<String> = None;
            let mut in_root = false;
            let mut hud = String::new();
            let mut mini = String::new();
            let mut silhouette = String::new();
            for line in text.lines() {
                let ls = line.trim();
                if ls.is_empty() || ls.starts_with("rem ") {
                    continue;
                }
                let low = ls.to_ascii_lowercase();
                if low.starts_with("objecttemplate.create playercontrolobject ")
                    || low.starts_with("objecttemplate.activesafe playercontrolobject ")
                {
                    if let Some(tpl) = ls.split_whitespace().nth(2) {
                        let tpl_l = tpl.to_ascii_lowercase();
                        if root.is_none() {
                            root = Some(tpl_l);
                            in_root = true;
                        } else {
                            in_root = root.as_deref() == Some(tpl_l.as_str());
                        }
                    }
                } else if low.starts_with("objecttemplate.create ")
                    || low.starts_with("objecttemplate.activesafe ")
                {
                    in_root = false;
                } else if in_root {
                    if low.starts_with("objecttemplate.vehiclehud.hudname ") {
                        if let Some(v) = ls.split_once(' ').map(|x| x.1.trim().trim_matches('"')) {
                            if !v.is_empty() {
                                hud = v.to_owned();
                            }
                        }
                    } else if low.starts_with("objecttemplate.vehiclehud.minimapicon ") {
                        if let Some(v) = ls.split_once(' ').map(|x| x.1.trim().trim_matches('"')) {
                            mini = stem_lower(v);
                        }
                    } else if low.starts_with("objecttemplate.vehiclehud.vehicleicon ") {
                        if let Some(v) = ls.split_once(' ').map(|x| x.1.trim().trim_matches('"')) {
                            silhouette = stem_lower(v);
                        }
                    }
                }
            }
            if let Some(r) = root {
                out.entry(r).or_insert((hud, mini, silhouette));
            }
        }
    }
    out
}

fn stem_lower(path_str: &str) -> String {
    let norm = path_str.replace('\\', "/");
    let fname = norm.rsplit('/').next().unwrap_or(&norm);
    let stem = fname.split('.').next().unwrap_or(fname);
    stem.to_ascii_lowercase()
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
    let atlas_h = used_h.next_power_of_two().max(64);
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

        // b) 80x35 vehicle HUD silhouettes (keyed as `sil_<stem>`)
        if low.contains("hud/texture/ingame/vehicles/icons/hud/vehicleicons/") {
            let stem = stem_lower(&low);
            if let Ok(bytes) = read_zip_entry(&mut menu_zip, entry) {
                if let Ok(img) = decode_any(&low, &bytes) {
                    if img.width >= 60 && img.width <= 96 && img.height <= 48 {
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

        // e) Crisp FOB / Rally icons
        if low.ends_with("hud/texture/ingame/minimap/objectives/icon_buildfob.tga") {
            if let Ok(bytes) = read_zip_entry(&mut menu_zip, entry) {
                if let Ok(img) = decode_any(&low, &bytes) {
                    sprites.insert("icon_buildfob".to_owned(), img);
                    markers_added += 1;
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

    // 3. Build unified vehicles catalog: baseline + PR `.tweak` silhouettes/discoveries + curated v1.9.0.1 deployables
    let pr_tweak_info = scan_pr_vehicle_silhouettes(mod_dir);
    let mut vehicles: BTreeMap<String, VehicleAssetEntry> = BTreeMap::new();
    for (tpl, v) in baseline_vehicles {
        let key = tpl.to_ascii_lowercase();
        let mini = if v.minimap_icon.is_empty() {
            "mini_shp_light".to_owned()
        } else {
            v.minimap_icon.to_ascii_lowercase()
        };
        let mut sil = v.hud_silhouette;
        if let Some((_, _, s)) = pr_tweak_info.get(&key) {
            let sil_key = format!("sil_{s}");
            if sprites.contains_key(&sil_key) {
                sil = sil_key;
            }
        }
        vehicles.insert(
            key,
            VehicleAssetEntry {
                hud_name: v.hud_name,
                minimap_icon: mini,
                menu_icon: v.menu_icon.to_ascii_lowercase(),
                hud_silhouette: sil,
            },
        );
    }
    // Add any newly discovered PR `.tweak` vehicles not already in baseline
    for (tpl, (hud, mini, s)) in &pr_tweak_info {
        if !vehicles.contains_key(tpl) && !mini.is_empty() && sprites.contains_key(mini) {
            let sil_key = format!("sil_{s}");
            vehicles.insert(
                tpl.clone(),
                VehicleAssetEntry {
                    hud_name: if hud.is_empty() {
                        tpl.clone()
                    } else {
                        hud.clone()
                    },
                    minimap_icon: mini.clone(),
                    menu_icon: String::new(),
                    hud_silhouette: if sprites.contains_key(&sil_key) {
                        sil_key
                    } else {
                        String::new()
                    },
                },
            );
        }
    }

    // Merge curated PR v1.9.0.1 missing combat deployables & restored legacy aliases (`static_uav_*`, etc.)
    for fb in VEHICLE_FALLBACKS {
        vehicles.insert(
            fb.template.to_owned(),
            VehicleAssetEntry {
                hud_name: fb.hud_name.to_owned(),
                minimap_icon: fb.minimap_icon.to_owned(),
                menu_icon: fb.menu_icon.to_owned(),
                hud_silhouette: String::new(),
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

    // 6. Pack 2D atlas and write files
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
        kits,
        maps,
    };
    let manifest_bytes =
        serde_json::to_vec(&manifest).map_err(|e| format!("serialize manifest: {e}"))?;
    let manifest_path = out_data.join("assets_manifest.json");
    fs::write(&manifest_path, &manifest_bytes)
        .map_err(|e| format!("write {}: {e}", manifest_path.display()))?;

    println!(
        "Atlas generated: {} ({}x{}, {:.1} KB, {} sprites: {} HD minimap/CP, {} faction flags, {} 80x35 silhouettes, {} markers)",
        atlas_path.display(),
        atlas_img.width,
        atlas_img.height,
        atlas_png_bytes.len() as f64 / 1024.0,
        sprite_count,
        hd_replaced,
        flags_added,
        silhouettes_added,
        markers_added,
    );
    println!(
        "Manifest generated: {} ({:.1} KB, {} vehicles, {} kits, {} maps)",
        manifest_path.display(),
        manifest_bytes.len() as f64 / 1024.0,
        manifest.vehicles.len(),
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
