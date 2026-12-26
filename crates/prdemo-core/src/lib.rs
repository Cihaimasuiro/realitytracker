//! Pure-Rust `.PRdemo` binary replay engine for Project Reality: BF2.
//!
//! Zero UI, zero filesystem I/O, zero panics on untrusted or truncated inputs.
//! Compiles identically to native desktop, `wasm32-unknown-unknown`, and `aarch64-linux-android`.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod catalog;
pub mod diagnostics;
pub mod events;
pub mod protocol;
pub mod state;
pub mod timeline;
pub mod wire;

pub use catalog::{
    is_climbing_vehicle, is_deployable_vehicle, is_flying_vehicle, is_uav_vehicle,
    lookup_map_size_km, lookup_vehicle_fallback, meters_to_uv, resolve_kit_icon, uv_to_world,
    world_bearing_deg, world_distance_2d, world_to_pr_grid, world_to_uv, VehicleCategory,
    VehicleFallbackMeta, ICON_FALLBACK_MINI_STW_MG, PR_GRID_OFFSET_UV, PR_GRID_STEP_UV,
};
pub use diagnostics::{Diagnostic, ParseReport};
pub use events::{
    format_armed_duration, Bookmark, ChatEvent, EventIndex, FlagCaptureEvent, FobEvent, KillEvent,
    KitAllocationEvent, OrdnanceClass, PlayerCombatProfile, ProjectileTrack, ReviveEvent,
    ScoreboardRow, VehicleDestroyedEvent,
};
pub use protocol::{
    ChatChannel, DodPolygon, Opcode, PlayerUpdateFlags, PrVersion, ProjectileType, ServerDetails,
    SlOrderType, Team, VehicleSeatSlot, VehicleUpdateFlags, PROTOCOL_VERSION,
};
pub use state::{
    lerp_angle_deg, lerp_f32, lerp_pos, CacheState, FlagState, FobState, InterpolatedPlayer,
    InterpolatedProjectile, InterpolatedVehicle, InterpolatedWorld, MarkerState, PlayerState,
    ProjectileState, RallyState, SlOrderState, Vec3f32, Vec3i16, VehicleState, WorldState,
    HEALTH_ERROR, HEALTH_WRECK,
};
pub use timeline::{
    format_hms, format_hms_padded, parse_hms_seconds, Replay, ReplayPlayer,
    DEFAULT_KEYFRAME_INTERVAL, TICK_TIME_QUANTUM,
};
pub use wire::{CompressionKind, ParseError};
