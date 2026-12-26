//! On-demand lazy minimap image loaders for Native (layered filesystem), Android (`MapLoader`),
//! and WASM (async fetch).
//!
//! Only the single active replay's minimap is ever loaded into memory; callers drop the
//! previous texture immediately when switching replays.

use crate::{decode_map_image, AssetError, RgbaTexture};

#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

/// Abstraction for on-demand single-map loading (Desktop filesystem or Android AssetManager + overrides).
#[cfg(not(target_arch = "wasm32"))]
pub trait MapLoader: Send + Sync {
    /// Loads and decodes ONLY the single requested map image on demand, returning `(texture, source_desc)`.
    fn load_map(&self, map_name: &str) -> Result<(RgbaTexture, String), AssetError>;
}

/// Layered on-demand minimap loader for Native Desktop (Windows, macOS, Linux).
///
/// Lookup priority (per-map; user overrides always beat bundled maps):
/// 1. Explicit CLI `--maps-dir` / `PR_MAPS_DIR` env var (`<map>.webp`, `<map>.png`)
/// 2. User OS app-data override dir (`%APPDATA%\realitytracker\packed_maps`,
///    `~/Library/Application Support/realitytracker/packed_maps`, or
///    `$XDG_DATA_HOME/realitytracker/packed_maps` / `~/.local/share/realitytracker/packed_maps`)
/// 3. Bundled / installed map directories:
///    - `<cwd>/packed_maps`
///    - `<exe_dir>/packed_maps` (Windows installer / portable)
///    - `<exe_dir>/../Resources/packed_maps` (macOS `RealityTracker.app`)
///    - `$APPDIR/usr/share/realitytracker/packed_maps` (Linux AppImage)
///    - `/usr/share/realitytracker/packed_maps` (Linux `.deb`/`.rpm`/`.pkg.tar.zst`)
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct LayeredMapLoader {
    /// Ordered list of map directories searched from highest priority (user override) to lowest (system bundle).
    pub search_dirs: Vec<PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
impl LayeredMapLoader {
    #[must_use]
    pub fn discover(override_dir: Option<PathBuf>) -> Self {
        let mut dirs: Vec<PathBuf> = Vec::with_capacity(8);
        let mut push_unique = |p: PathBuf| {
            if !p.as_os_str().is_empty() && !dirs.contains(&p) {
                dirs.push(p);
            }
        };

        // 1. Explicit CLI `--maps-dir` or `PR_MAPS_DIR` environment variable
        if let Some(dir) =
            override_dir.or_else(|| std::env::var_os("PR_MAPS_DIR").map(PathBuf::from))
        {
            push_unique(dir);
        }

        // 2. Per-user OS app-data override directory (always beats bundled maps)
        if let Some(user_dir) = user_override_maps_dir() {
            push_unique(user_dir);
        }

        // 3. Working directory (local dev / portable launch)
        if let Ok(cwd) = std::env::current_dir() {
            push_unique(cwd.join("packed_maps"));
        }

        // 4. Executable-relative locations (Windows portable/installer, macOS .app bundle)
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                push_unique(exe_dir.join("packed_maps"));
                // macOS `RealityTracker.app/Contents/MacOS/realitytracker` -> `../Resources/packed_maps`
                if let Some(contents_dir) = exe_dir.parent() {
                    push_unique(contents_dir.join("Resources").join("packed_maps"));
                }
            }
        }

        // 5. Linux AppImage `$APPDIR` and FHS `/usr/share/realitytracker/packed_maps`
        if let Some(appdir) = std::env::var_os("APPDIR") {
            push_unique(
                PathBuf::from(appdir)
                    .join("usr")
                    .join("share")
                    .join("realitytracker")
                    .join("packed_maps"),
            );
        }
        #[cfg(target_os = "linux")]
        push_unique(PathBuf::from("/usr/share/realitytracker/packed_maps"));

        Self { search_dirs: dirs }
    }

    /// Loads and decodes ONLY the single requested map image on demand.
    pub fn load_map_path(&self, map_name: &str) -> Result<(RgbaTexture, PathBuf), AssetError> {
        let lower = map_name.trim().to_ascii_lowercase();
        if !is_safe_map_name(&lower) {
            return Err(AssetError::MapNotFound { map_name: lower });
        }

        for dir in &self.search_dirs {
            for ext in ["webp", "png"] {
                let candidate = dir.join(format!("{lower}.{ext}"));
                if candidate.is_file() {
                    let bytes = fs::read(&candidate)?;
                    let tex = decode_map_image(&bytes)?;
                    return Ok((tex, candidate));
                }
            }
        }

        Err(AssetError::MapNotFound { map_name: lower })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl MapLoader for LayeredMapLoader {
    fn load_map(&self, map_name: &str) -> Result<(RgbaTexture, String), AssetError> {
        let (tex, path) = self.load_map_path(map_name)?;
        Ok((tex, path.display().to_string()))
    }
}

/// Rejects path-traversal characters before probing filesystem/APK map paths.
#[must_use]
pub fn is_safe_map_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

#[cfg(not(target_arch = "wasm32"))]
fn user_override_maps_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|p| PathBuf::from(p).join("realitytracker").join("packed_maps"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Application Support")
                .join("realitytracker")
                .join("packed_maps")
        })
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()) {
            return Some(
                PathBuf::from(xdg)
                    .join("realitytracker")
                    .join("packed_maps"),
            );
        }
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join(".local")
                .join("share")
                .join("realitytracker")
                .join("packed_maps")
        })
    }
}

/// Async browser fetch loader for WASM PWA: fetches ONLY the active replay's WebP minimap.
#[cfg(target_arch = "wasm32")]
pub async fn fetch_map_image(map_name: &str) -> Result<RgbaTexture, AssetError> {
    let lower = map_name.trim().to_ascii_lowercase();
    if !is_safe_map_name(&lower) {
        return Err(AssetError::MapNotFound { map_name: lower });
    }
    let webp_url = format!("./packed_maps/{lower}.webp");
    let bytes = fetch_bytes(&webp_url).await?;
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn safe_map_name_rejects_traversal() {
        assert!(is_safe_map_name("kashan_desert"));
        assert!(is_safe_map_name("muttrah_city_2"));
        assert!(!is_safe_map_name("../secret"));
        assert!(!is_safe_map_name("foo/bar"));
        assert!(!is_safe_map_name(""));
    }

    #[test]
    fn override_dir_takes_priority_over_bundled() {
        let custom = PathBuf::from("custom_override_maps");
        let loader = LayeredMapLoader::discover(Some(custom.clone()));
        assert_eq!(loader.search_dirs.first(), Some(&custom));
    }
}
