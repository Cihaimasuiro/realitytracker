//! Entry point for Desktop (Windows/Linux/macOS) and Web/WASM PWA.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use eframe::egui::ViewportBuilder;
    use prdemo_app::{cli, TrackerApp};

    let args = match cli::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };

    let viewport = ViewportBuilder::default()
        .with_title("Reality Tracker — PR:BF2 Replay Viewer")
        .with_inner_size(args.window.unwrap_or([1360.0, 860.0]))
        .with_min_inner_size([360.0, 480.0]);

    let options = eframe::NativeOptions {
        viewport,
        persist_window: args.window.is_none() && args.screenshot.is_none(),
        ..Default::default()
    };

    eframe::run_native(
        "realitytracker",
        options,
        Box::new(move |cc| Ok(Box::new(TrackerApp::new(cc, args)?))),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    wasm_bindgen_futures::spawn_local(async {
        prdemo_app::web::start("realitytracker_canvas").await;
    });
}
