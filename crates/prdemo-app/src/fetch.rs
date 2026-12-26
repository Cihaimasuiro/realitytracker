//! Non-blocking `.PRdemo` and minimap loader (Native thread + CORS-free HTTP via `ureq`,
//! and WASM async `fetch` + browser `<input type="file">`).

use std::sync::mpsc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

use prdemo_assets::RgbaTexture;
use prdemo_core::Replay;

/// Bundled example replays shipped in the repository (all 5 verified in Phase 1).
#[derive(Debug, Clone, Copy)]
pub struct ExampleDemo {
    pub label: &'static str,
    pub short_label: &'static str,
    pub rel_path: &'static str,
}

pub const EXAMPLES: &[ExampleDemo] = &[
    ExampleDemo {
        label: "Kashan Desert · AAS 128 (2021, v1.6.6.1)",
        short_label: "KASHAN DESERT · AAS 128",
        rel_path: "examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo",
    },
    ExampleDemo {
        label: "Korengal · Insurgency 64 (109 min)",
        short_label: "KORENGAL · INS 64",
        rel_path: "examples/tracker_2018_04_06_00_24_26_korengal_gpm_insurgency_64.PRdemo",
    },
    ExampleDemo {
        label: "Black Gold · AAS 64 (52 min)",
        short_label: "BLACK GOLD · AAS 64",
        rel_path: "examples/tracker_2018_04_05_20_49_09_black_gold_gpm_cq_64.PRdemo",
    },
    ExampleDemo {
        label: "Burning Sands · AAS 64 (106 min)",
        short_label: "BURNING SANDS · AAS 64",
        rel_path: "examples/nov20.PRdemo",
    },
    ExampleDemo {
        label: "Xiangshan · AAS 64 (59 min)",
        short_label: "XIANGSHAN · AAS 64",
        rel_path: "examples/august18.PRdemo",
    },
];

pub enum LoadEvent {
    ReplayLoaded {
        source: String,
        replay: Box<Replay>,
    },
    ReplayFailed {
        source: String,
        error: String,
    },
    MapLoaded {
        map_name: String,
        texture: RgbaTexture,
        source: String,
    },
    MapUnavailable {
        map_name: String,
        reason: String,
    },
}

pub struct AsyncLoader {
    tx: mpsc::Sender<LoadEvent>,
    rx: mpsc::Receiver<LoadEvent>,
    #[cfg(not(target_arch = "wasm32"))]
    map_loader: Arc<dyn prdemo_assets::MapLoader>,
}

impl AsyncLoader {
    #[must_use]
    pub fn new(#[allow(unused_variables)] maps_dir: Option<std::path::PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            #[cfg(not(target_arch = "wasm32"))]
            map_loader: Arc::new(prdemo_assets::LayeredMapLoader::discover(maps_dir)),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn with_map_loader(map_loader: Arc<dyn prdemo_assets::MapLoader>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx, map_loader }
    }

    pub fn poll(&self) -> Vec<LoadEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            events.push(ev);
        }
        events
    }

    #[must_use]
    pub fn sender(&self) -> mpsc::Sender<LoadEvent> {
        self.tx.clone()
    }

    /// Parses raw `.PRdemo` bytes already in memory (e.g., drag-and-drop or file picker).
    pub fn load_demo_bytes(
        &self,
        source: String,
        bytes: Vec<u8>,
        ctx: Option<eframe::egui::Context>,
    ) {
        let tx = self.tx.clone();
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let ev = match Replay::parse(&bytes) {
                Ok(r) => LoadEvent::ReplayLoaded {
                    source,
                    replay: Box::new(r),
                },
                Err(e) => LoadEvent::ReplayFailed {
                    source,
                    error: e.to_string(),
                },
            };
            let _ = tx.send(ev);
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });

        #[cfg(target_arch = "wasm32")]
        {
            let ev = match Replay::parse(&bytes) {
                Ok(r) => LoadEvent::ReplayLoaded {
                    source,
                    replay: Box::new(r),
                },
                Err(e) => LoadEvent::ReplayFailed {
                    source,
                    error: e.to_string(),
                },
            };
            let _ = tx.send(ev);
            if let Some(c) = ctx {
                c.request_repaint();
            }
        }
    }

    /// Loads a `.PRdemo` from a local filesystem path or HTTP(S) URL.
    ///
    /// On Native Desktop/Android, HTTP(S) URLs are fetched directly via `ureq` (zero CORS restrictions!).
    /// On Web/WASM, URLs (including relative `./examples/...`) use browser `fetch`.
    pub fn load_demo_source(&self, source: String, ctx: Option<eframe::egui::Context>) {
        let tx = self.tx.clone();
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let res = if source.starts_with("http://") || source.starts_with("https://") {
                fetch_url_native(&source)
            } else {
                let p = resolve_native_path(&source);
                std::fs::read(&p).map_err(|e| format!("read {}: {e}", p.display()))
            };
            let ev = match res {
                Ok(bytes) => match Replay::parse(&bytes) {
                    Ok(r) => LoadEvent::ReplayLoaded {
                        source,
                        replay: Box::new(r),
                    },
                    Err(e) => LoadEvent::ReplayFailed {
                        source,
                        error: e.to_string(),
                    },
                },
                Err(error) => LoadEvent::ReplayFailed { source, error },
            };
            let _ = tx.send(ev);
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });

        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let ev = match prdemo_assets::maps::fetch_bytes(&source).await {
                Ok(bytes) => match Replay::parse(&bytes) {
                    Ok(r) => LoadEvent::ReplayLoaded {
                        source,
                        replay: Box::new(r),
                    },
                    Err(e) => LoadEvent::ReplayFailed {
                        source,
                        error: e.to_string(),
                    },
                },
                Err(e) => {
                    let is_remote = source.starts_with("http://") || source.starts_with("https://");
                    let error = if is_remote {
                        "Blocked by server CORS in browser — download the .PRdemo and tap OPEN FILE, or use the Native app.".to_owned()
                    } else {
                        format!("Failed to fetch {source}: {e}")
                    };
                    LoadEvent::ReplayFailed { source, error }
                }
            };
            let _ = tx.send(ev);
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    /// Lazily loads ONLY the single active replay's minimap image on demand.
    pub fn load_map_async(&self, map_name: String, ctx: Option<eframe::egui::Context>) {
        let tx = self.tx.clone();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let loader = Arc::clone(&self.map_loader);
            std::thread::spawn(move || {
                let ev = match loader.load_map(&map_name) {
                    Ok((texture, source)) => LoadEvent::MapLoaded {
                        map_name,
                        texture,
                        source,
                    },
                    Err(err) => LoadEvent::MapUnavailable {
                        map_name,
                        reason: err.to_string(),
                    },
                };
                let _ = tx.send(ev);
                if let Some(c) = ctx {
                    c.request_repaint();
                }
            });
        }

        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let ev = match prdemo_assets::fetch_map_image(&map_name).await {
                Ok(texture) => LoadEvent::MapLoaded {
                    map_name: map_name.clone(),
                    texture,
                    source: format!("packed_maps/{map_name}.webp"),
                },
                Err(err) => LoadEvent::MapUnavailable {
                    map_name,
                    reason: err.to_string(),
                },
            };
            let _ = tx.send(ev);
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    /// Synchronous map load helper for headless tests and screenshot capture.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_map_sync(&self, map_name: &str) -> Option<(RgbaTexture, String)> {
        self.map_loader.load_map(map_name).ok()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_url_native(url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let resp = ureq::get(url)
        .call()
        .map_err(|e| format!("HTTP request failed for {url}: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("HTTP read failed: {e}"))?;
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_native_path(source: &str) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(source);
    if p.is_file() {
        return p;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(source);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    p
}
