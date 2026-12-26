//! Web / iOS WASM PWA bridge (`wasm32-unknown-unknown`):
//! parses `?demo=<url>&t=&cx=&cy=&czoom=` query parameters, reads CSS safe-area insets,
//! provides browser `<input type="file">` picker, and starts `eframe::WebRunner`.

use std::sync::mpsc;

use eframe::wasm_bindgen::closure::Closure;
use eframe::wasm_bindgen::JsCast;
use prdemo_core::Replay;

use crate::app::TrackerApp;
use crate::cli::LaunchArgs;
use crate::fetch::LoadEvent;
use crate::safe_insets::SafeInsets;

fn read_safe_insets() -> SafeInsets {
    let Some(window) = web_sys::window() else {
        return SafeInsets::default();
    };
    let Some(document) = window.document() else {
        return SafeInsets::default();
    };
    let Some(root) = document.document_element() else {
        return SafeInsets::default();
    };
    let Ok(Some(style)) = window.get_computed_style(&root) else {
        return SafeInsets::default();
    };
    let px = |prop: &str| -> f32 {
        style
            .get_property_value(prop)
            .ok()
            .and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0)
    };
    SafeInsets {
        top: px("--sat"),
        right: px("--sar"),
        bottom: px("--sab"),
        left: px("--sal"),
    }
}

fn parse_url_args(window: &web_sys::Window) -> LaunchArgs {
    let mut args = LaunchArgs::default();
    let search = window.location().search().unwrap_or_default();
    let trimmed = search.trim_start_matches('?');
    for pair in trimmed.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let val = percent_decode(v);
        match k {
            "demo" if !val.is_empty() => args.demo = Some(val),
            "t" if !val.is_empty() => args.initial_time_hms = Some(val),
            "cx" => args.initial_cx = val.parse().ok(),
            "cy" => args.initial_cy = val.parse().ok(),
            "czoom" => args.initial_czoom = val.parse().ok(),
            _ => {}
        }
    }
    // Optional legacy `#<tick>` fragment fallback (e.g. PRT forum links `...PRdemo#185`).
    if args.initial_time_hms.is_none() {
        let hash = window.location().hash().unwrap_or_default();
        if let Ok(tick) = hash.trim_start_matches('#').parse::<usize>() {
            args.initial_tick = Some(tick);
        }
    }
    args
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Triggers a hidden `<input type="file" accept=".PRdemo,.prdemo">` picker in the browser.
pub fn open_file_picker(tx: mpsc::Sender<LoadEvent>, ctx: eframe::egui::Context) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Ok(el) = document.create_element("input") else {
        return;
    };
    let Ok(input) = el.dyn_into::<web_sys::HtmlInputElement>() else {
        return;
    };
    input.set_type("file");
    input.set_accept(".PRdemo,.prdemo");

    let input_clone = input.clone();
    let onchange = Closure::once(move |_ev: web_sys::Event| {
        let Some(files) = input_clone.files() else {
            return;
        };
        let Some(file) = files.get(0) else { return };
        let name = file.name();
        wasm_bindgen_futures::spawn_local(async move {
            let promise = file.array_buffer();
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(ab) => {
                    let bytes = eframe::wasm_bindgen::JsCast::unchecked_into::<
                        web_sys::js_sys::ArrayBuffer,
                    >(ab);
                    let u8s = web_sys::js_sys::Uint8Array::new(&bytes).to_vec();
                    let ev = match Replay::parse(&u8s) {
                        Ok(r) => LoadEvent::ReplayLoaded {
                            source: name,
                            replay: Box::new(r),
                        },
                        Err(e) => LoadEvent::ReplayFailed {
                            source: name,
                            error: e.to_string(),
                        },
                    };
                    let _ = tx.send(ev);
                    ctx.request_repaint();
                }
                Err(e) => {
                    let _ = tx.send(LoadEvent::ReplayFailed {
                        source: name,
                        error: format!("file read failed: {e:?}"),
                    });
                    ctx.request_repaint();
                }
            }
        });
    });
    input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
    onchange.forget();
    input.click();
}

pub async fn start(canvas_id: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Some(canvas) = document
        .get_element_by_id(canvas_id)
        .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };

    let mut args = parse_url_args(&window);
    args.safe_insets = Some(read_safe_insets());

    let runner = eframe::WebRunner::new();
    let started = runner
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(move |cc| Ok(Box::new(TrackerApp::new(cc, args)?))),
        )
        .await;

    if let Some(el) = document.get_element_by_id("loading") {
        match started {
            Ok(()) => el.remove(),
            Err(err) => el.set_text_content(Some(&format!("WebGL2 init failed: {err:?}"))),
        }
    }
}
