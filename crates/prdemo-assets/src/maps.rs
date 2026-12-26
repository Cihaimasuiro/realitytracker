//! On-demand lazy minimap image loaders for Native (layered filesystem) and WASM (async fetch).
//!
//! Only the single active replay's minimap is ever loaded into memory; callers drop the
//! previous texture immediately when switching replays.

use crate::{decode_map_image, AssetError, RgbaTexture};

#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

/// Layered on-demand minimap loader for Native Desktop and Android filesystem cache.
///
/// Lookup priority:
/// 1. User override directory (`--maps-dir` / `PR_MAPS_DIR`): `<map>.webp`, then `<map>.png`
/// 2. Bundled/extracted `packed_maps/<map>.webp`
/// 3. Legacy repository `Maps/<map>.png` (seamless local development fallback)
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct LayeredMapLoader {
    pub override_dir: Option<PathBuf>,
    pub packed_dir: PathBuf,
    pub legacy_maps_dir: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl LayeredMapLoader {
    #[must_use]
    pub fn discover(override_dir: Option<PathBuf>) -> Self {
        let env_override =
            override_dir.or_else(|| std::env::var_os("PR_MAPS_DIR").map(PathBuf::from));
        let base = detect_base_dir();
        Self {
            override_dir: env_override,
            packed_dir: base.join("packed_maps"),
            legacy_maps_dir: base.join("Maps"),
        }
    }

    /// Loads and decodes ONLY the single requested map image on demand.
    pub fn load_map(&self, map_name: &str) -> Result<(RgbaTexture, PathBuf), AssetError> {
        let lower = map_name.trim().to_ascii_lowercase();
        let mut candidates = Vec::with_capacity(4);
        if let Some(dir) = &self.override_dir {
            candidates.push(dir.join(format!("{lower}.webp")));
            candidates.push(dir.join(format!("{lower}.png")));
        }
        candidates.push(self.packed_dir.join(format!("{lower}.webp")));
        candidates.push(self.legacy_maps_dir.join(format!("{lower}.png")));

        for path in candidates {
            if path.is_file() {
                let bytes = fs::read(&path)?;
                let tex = decode_map_image(&bytes)?;
                return Ok((tex, path));
            }
        }

        Err(AssetError::MapNotFound { map_name: lower })
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn detect_base_dir() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("packed_maps").is_dir() || cwd.join("Maps").is_dir() {
            return cwd;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("packed_maps").is_dir() || dir.join("Maps").is_dir() {
                return dir.to_path_buf();
            }
        }
    }
    Path::new(".").to_path_buf()
}

/// Async browser fetch loader for WASM PWA: fetches ONLY the active replay's WebP minimap
/// (falling back to `./Maps/{map}.png` if WebP is unavailable).
#[cfg(target_arch = "wasm32")]
pub async fn fetch_map_image(map_name: &str) -> Result<RgbaTexture, AssetError> {
    let lower = map_name.trim().to_ascii_lowercase();
    let webp_url = format!("./packed_maps/{lower}.webp");
    if let Ok(bytes) = fetch_bytes(&webp_url).await {
        return decode_map_image(&bytes);
    }
    let png_url = format!("./Maps/{lower}.png");
    let bytes = fetch_bytes(&png_url).await?;
    decode_map_image(&bytes)
}

#[cfg(target_arch = "wasm32")]
pub async fn fetch_bytes(url: &str) -> Result<Vec<u8>, AssetError> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window =
        web_sys::window().ok_or_else(|| AssetError::Fetch("no browser window".to_owned()))?;
    let opts = web_sys::RequestInit::new();
    opts.set_method("GET");
    opts.set_mode(web_sys::RequestMode::Cors);

    let resp_val = JsFuture::from(window.fetch_with_str_and_init(url, &opts))
        .await
        .map_err(|e| AssetError::Fetch(format!("fetch {url}: {e:?}")))?;
    let resp: web_sys::Response = resp_val
        .dyn_into()
        .map_err(|_| AssetError::Fetch("invalid Response object".to_owned()))?;
    if !resp.ok() {
        return Err(AssetError::Fetch(format!(
            "HTTP {} for {url}",
            resp.status()
        )));
    }
    let ab = JsFuture::from(
        resp.array_buffer()
            .map_err(|e| AssetError::Fetch(format!("arrayBuffer(): {e:?}")))?,
    )
    .await
    .map_err(|e| AssetError::Fetch(format!("await arrayBuffer: {e:?}")))?;
    let u8_array = js_sys::Uint8Array::new(&ab);
    Ok(u8_array.to_vec())
}
