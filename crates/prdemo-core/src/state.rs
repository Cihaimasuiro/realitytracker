//! Compact match world state and 60 FPS interpolation structures.

use std::collections::BTreeMap;

use crate::protocol::{ProjectileType, SlOrderType, Team, VehicleSeatSlot};

/// Vehicle/player sentinel health indicating a burning wreck (`-1`).
pub const HEALTH_WRECK: i16 = -1;
/// Vehicle/player sentinel health indicating unavailable/error (`-128`).
pub const HEALTH_ERROR: i16 = -128;

/// Integer world position in meters (`i16` per axis, matching `.PRdemo` wire precision).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vec3i16 {
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

impl Vec3i16 {
    #[must_use]
    pub const fn new(x: i16, y: i16, z: i16) -> Self {
        Self { x, y, z }
    }

    #[must_use]
    pub const fn as_f32(self) -> Vec3f32 {
        Vec3f32 {
            x: self.x as f32,
            y: self.y as f32,
            z: self.z as f32,
        }
    }
}

/// Interpolated floating-point world position in meters (`+X` East, `+Y` Up, `+Z` North).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3f32 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Linear interpolation `a * (1 - t) + b * t`.
#[must_use]
pub fn lerp_f32(a: f32, b: f32, alpha: f32) -> f32 {
    a + (b - a) * alpha
}

/// Linearly interpolates two integer world positions for 60 FPS playback.
#[must_use]
pub fn lerp_pos(prev: Vec3i16, curr: Vec3i16, alpha: f32) -> Vec3f32 {
    let a = prev.as_f32();
    let b = curr.as_f32();
    Vec3f32 {
        x: lerp_f32(a.x, b.x, alpha),
        y: lerp_f32(a.y, b.y, alpha),
        z: lerp_f32(a.z, b.z, alpha),
    }
}

/// Shortest-arc degree interpolation across the ±180° seam (matches `canvas.js:interpolateAngle`).
#[must_use]
pub fn lerp_angle_deg(prev_deg: f32, curr_deg: f32, alpha: f32) -> f32 {
    let mut start = prev_deg;
    let mut end = curr_deg;
    if end - start > 180.0 {
        end -= 360.0;
    } else if start - end > 180.0 {
        start -= 360.0;
    }
    lerp_f32(start, end, alpha)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerState {
    pub id: u8,
    pub name: String,
    pub hash: String,
    pub ip: String,
    pub team: Team,
    pub squad: u8,
    pub is_squad_leader: bool,
    pub vehicle_id: i16,
    pub vehicle_seat_name: String,
    pub vehicle_slot: VehicleSeatSlot,
    pub health: i8,
    pub score: i16,
    pub score_tw: i16,
    pub kills: i16,
    pub deaths: i16,
    pub ping: i16,
    pub is_alive: bool,
    pub is_joining: bool,
    pub pos: Vec3i16,
    pub has_pos: bool,
    pub yaw: i16,
    pub kit: String,
}

impl PlayerState {
    #[must_use]
    pub fn new(id: u8, name: String, hash: String, ip: String) -> Self {
        Self {
            id,
            name,
            hash,
            ip,
            team: Team::Neutral,
            squad: 0,
            is_squad_leader: false,
            vehicle_id: -1,
            vehicle_seat_name: String::new(),
            vehicle_slot: VehicleSeatSlot::Driver,
            health: 0,
            score: 0,
            score_tw: 0,
            kills: 0,
            deaths: 0,
            ping: 0,
            is_alive: false,
            is_joining: true,
            pos: Vec3i16::default(),
            has_pos: false,
            yaw: 0,
            kit: String::new(),
        }
    }

    #[must_use]
    pub const fn is_commander(&self) -> bool {
        self.squad == 0 && self.is_squad_leader
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehicleState {
    pub id: i16,
    pub template: String,
    pub team: Team,
    pub pos: Vec3i16,
    pub has_pos: bool,
    pub yaw: i16,
    pub health: i16,
    pub max_health: u16,
    pub is_flying: bool,
    pub is_uav: bool,
    pub is_climbing: bool,
    /// Sorted list of occupying `player_id`s.
    pub passengers: Vec<u8>,
}

impl VehicleState {
    pub fn add_passenger(&mut self, player_id: u8) {
        if let Err(idx) = self.passengers.binary_search(&player_id) {
            self.passengers.insert(idx, player_id);
        }
    }

    pub fn remove_passenger(&mut self, player_id: u8) {
        if let Ok(idx) = self.passengers.binary_search(&player_id) {
            self.passengers.remove(idx);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagState {
    pub id: i16,
    pub team: Team,
    pub pos: Vec3i16,
    pub radius: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FobState {
    pub id: i32,
    pub team: Team,
    pub pos: Vec3i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RallyState {
    pub team: Team,
    pub squad: u8,
    pub pos: Vec3i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheState {
    pub id: u8,
    pub pos: Vec3i16,
    pub revealed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlOrderState {
    pub team: Team,
    pub squad: u8,
    pub order_type: SlOrderType,
    pub pos: Vec3i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerState {
    pub id: u16,
    pub team: Team,
    pub pos: Vec3i16,
    pub marker_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectileState {
    pub id: u16,
    pub player_id: u8,
    pub team: Team,
    pub proj_type: ProjectileType,
    pub template: String,
    pub pos: Vec3i16,
    pub yaw: i16,
    /// `true` once velocity exceeded 40 m/s; used to hide stalled post-impact projectiles.
    pub is_fast: bool,
    pub is_stalled: bool,
}

/// Complete mutable match state at a discrete tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldState {
    pub players: BTreeMap<u8, PlayerState>,
    pub vehicles: BTreeMap<i16, VehicleState>,
    pub flags: BTreeMap<i16, FlagState>,
    pub fobs: BTreeMap<i32, FobState>,
    /// Keyed by wire `teamsquad = (team - 1) * 128 + squad`.
    pub rallies: BTreeMap<u8, RallyState>,
    pub caches: BTreeMap<u8, CacheState>,
    /// Keyed by wire `teamsquad = (team - 1) * 128 + squad`.
    pub sl_orders: BTreeMap<u8, SlOrderState>,
    pub markers: BTreeMap<u16, MarkerState>,
    pub projectiles: BTreeMap<u16, ProjectileState>,
    /// Keyed by `(team.as_wire(), squad)`.
    pub squad_names: BTreeMap<(u8, u8), String>,
    pub tickets_opfor: i16,
    pub tickets_blufor: i16,
    pub intel: i8,
}

impl WorldState {
    #[must_use]
    pub fn squad_name(&self, team: Team, squad: u8) -> &str {
        self.squad_names
            .get(&(team.as_wire(), squad))
            .map_or("", String::as_str)
    }

    #[must_use]
    pub fn is_vehicle_container(&self, vehicle_id: i16) -> bool {
        self.vehicles.get(&vehicle_id).is_none_or(|v| v.is_climbing)
    }

    /// Rough heap footprint estimate for memory budgeting and benchmark reporting.
    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        let mut total = std::mem::size_of::<Self>();
        for p in self.players.values() {
            total += std::mem::size_of::<PlayerState>()
                + p.name.capacity()
                + p.hash.capacity()
                + p.ip.capacity()
                + p.vehicle_seat_name.capacity()
                + p.kit.capacity()
                + 16;
        }
        for v in self.vehicles.values() {
            total += std::mem::size_of::<VehicleState>()
                + v.template.capacity()
                + v.passengers.capacity()
                + 16;
        }
        total += self.flags.len() * (std::mem::size_of::<FlagState>() + 16);
        total += self.fobs.len() * (std::mem::size_of::<FobState>() + 16);
        total += self.rallies.len() * (std::mem::size_of::<RallyState>() + 16);
        total += self.caches.len() * (std::mem::size_of::<CacheState>() + 16);
        total += self.sl_orders.len() * (std::mem::size_of::<SlOrderState>() + 16);
        for m in self.markers.values() {
            total += std::mem::size_of::<MarkerState>() + m.marker_type.capacity() + 16;
        }
        for pr in self.projectiles.values() {
            total += std::mem::size_of::<ProjectileState>() + pr.template.capacity() + 16;
        }
        for name in self.squad_names.values() {
            total += name.capacity() + 24;
        }
        total
    }
}

/// 60 FPS interpolated render snapshot of a player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterpolatedPlayer {
    pub id: u8,
    pub pos: Vec3f32,
    pub yaw: f32,
}

/// 60 FPS interpolated render snapshot of a vehicle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterpolatedVehicle {
    pub id: i16,
    pub pos: Vec3f32,
    pub yaw: f32,
}

/// 60 FPS interpolated render snapshot of a projectile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterpolatedProjectile {
    pub id: u16,
    pub pos: Vec3f32,
    pub yaw: f32,
}

/// Interpolated entity transforms between `prev` and `curr` ticks for 60 FPS rendering.
#[derive(Debug, Clone, Default)]
pub struct InterpolatedWorld {
    pub players: Vec<InterpolatedPlayer>,
    pub vehicles: Vec<InterpolatedVehicle>,
    pub projectiles: Vec<InterpolatedProjectile>,
}

impl InterpolatedWorld {
    /// Computes smooth positions and shortest-arc yaws at `alpha ∈ [0.0, 1.0]`.
    ///
    /// Resets interpolation cleanly whenever an entity spawns, dies/respawns, or first acquires coordinates.
    #[must_use]
    pub fn sample(prev: &WorldState, curr: &WorldState, alpha: f32) -> Self {
        let t = alpha.clamp(0.0, 1.0);
        let mut players = Vec::with_capacity(curr.players.len());
        for (&id, cp) in &curr.players {
            if !cp.has_pos {
                continue;
            }
            let (pos, yaw) = match prev.players.get(&id) {
                Some(pp) if pp.has_pos && pp.is_alive == cp.is_alive => (
                    lerp_pos(pp.pos, cp.pos, t),
                    lerp_angle_deg(f32::from(pp.yaw), f32::from(cp.yaw), t),
                ),
                _ => (cp.pos.as_f32(), f32::from(cp.yaw)),
            };
            players.push(InterpolatedPlayer { id, pos, yaw });
        }

        let mut vehicles = Vec::with_capacity(curr.vehicles.len());
        for (&id, cv) in &curr.vehicles {
            if !cv.has_pos {
                continue;
            }
            let (pos, yaw) = match prev.vehicles.get(&id) {
                Some(pv) if pv.has_pos => (
                    lerp_pos(pv.pos, cv.pos, t),
                    lerp_angle_deg(f32::from(pv.yaw), f32::from(cv.yaw), t),
                ),
                _ => (cv.pos.as_f32(), f32::from(cv.yaw)),
            };
            vehicles.push(InterpolatedVehicle { id, pos, yaw });
        }

        let mut projectiles = Vec::with_capacity(curr.projectiles.len());
        for (&id, cpr) in &curr.projectiles {
            if cpr.is_stalled {
                continue;
            }
            let (pos, yaw) = match prev.projectiles.get(&id) {
                Some(ppr) => (
                    lerp_pos(ppr.pos, cpr.pos, t),
                    lerp_angle_deg(f32::from(ppr.yaw), f32::from(cpr.yaw), t),
                ),
                None => (cpr.pos.as_f32(), f32::from(cpr.yaw)),
            };
            projectiles.push(InterpolatedProjectile { id, pos, yaw });
        }

        Self {
            players,
            vehicles,
            projectiles,
        }
    }
}
