//! Reality Tracker BF5/BF6 tactical replay viewer (`egui` / `eframe`).

#![forbid(unsafe_code)]

pub mod app;
pub mod camera;
pub mod canvas;
pub mod cli;
pub mod fetch;
pub mod hud_timeline;
pub mod hud_top;
pub mod inspector;
pub mod safe_insets;
#[cfg(all(feature = "shots", not(target_arch = "wasm32")))]
pub mod screenshot;
pub mod theme;
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use app::TrackerApp;
pub use safe_insets::SafeInsets;
