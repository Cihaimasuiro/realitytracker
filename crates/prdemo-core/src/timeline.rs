//! Single-pass `.PRdemo` replay indexing, periodic keyframe snapshots, O(1) seeking, and playback cursor.

use std::collections::BTreeMap;

use crate::catalog::{is_climbing_vehicle, is_flying_vehicle, is_uav_vehicle, resolve_kit_icon};
use crate::diagnostics::{Diagnostic, ParseReport};
use crate::events::{
    ChatEvent, EventIndex, FlagCaptureEvent, FobEvent, KillEvent, KitAllocationEvent,
    OrdnanceClass, ProjectileTrack, ReviveEvent, ScoreboardRow, VehicleDestroyedEvent,
};
use crate::protocol::{
    decode_team_squad, slice_frames, ChatChannel, DodPolygon, FrameRef, Opcode, PlayerUpdateFlags,
    ProjectileType, ServerDetails, SlOrderType, Team, VehicleSeatSlot, VehicleUpdateFlags,
};
use crate::state::{
    CacheState, FlagState, FobState, InterpolatedWorld, MarkerState, PlayerState, ProjectileState,
    RallyState, SlOrderState, Vec3i16, VehicleState, WorldState,
};
use crate::wire::{decompress_if_needed, ByteReader, ParseError};

/// Duration of one server `TICK (0xF1)` delta step in seconds (`0.04s` = 25 Hz server tick quantum).
pub const TICK_TIME_QUANTUM: f32 = 0.04;

/// Default ticks between saved keyframe snapshots (`64` ticks ≈ 19.2 s at 0.3 s/tick, 32 s at 0.5 s/tick).
pub const DEFAULT_KEYFRAME_INTERVAL: usize = 64;

/// Saved match world snapshot for O(1) random timeline seeking.
#[derive(Debug, Clone)]
pub struct Keyframe {
    pub tick: usize,
    pub state: WorldState,
}

/// Fully indexed `.PRdemo` replay held in memory.
#[derive(Debug)]
pub struct Replay {
    pub details: ServerDetails,
    pub dods: Vec<DodPolygon>,
    pub events: EventIndex,
    pub diagnostics: ParseReport,
    buffer: Vec<u8>,
    frames: Vec<FrameRef>,
    /// `tick_frame_start[k]` = index into `frames` where tick `k` (`0..tick_count`) begins.
    /// Has length `tick_count + 1` where the last entry is the exclusive end of the final tick.
    tick_frame_start: Vec<usize>,
    /// Cumulative elapsed match seconds at tick `k` (`0..=tick_count`). `tick_to_time[0] == 0.0`.
    tick_to_time: Vec<f32>,
    keyframe_interval: usize,
    keyframes: Vec<Keyframe>,
}

impl Replay {
    /// Parses and indexes a `.PRdemo` file (zlib, gzip, or uncompressed raw stream).
    pub fn parse(raw_bytes: &[u8]) -> Result<Self, ParseError> {
        Self::parse_with_keyframe_interval(raw_bytes, DEFAULT_KEYFRAME_INTERVAL)
    }

    /// Parses a `.PRdemo` file with a custom keyframe spacing (clamped to `>= 1`).
    pub fn parse_with_keyframe_interval(
        raw_bytes: &[u8],
        keyframe_interval: usize,
    ) -> Result<Self, ParseError> {
        let keyframe_interval = keyframe_interval.max(1);
        let decompressed = decompress_if_needed(raw_bytes)?;
        let buffer = decompressed.bytes.into_owned();
        let mut report = ParseReport::new(decompressed.kind, raw_bytes.len(), buffer.len());
        if decompressed.truncated {
            report.warnings.push(Diagnostic::TruncatedCompressedStream);
        }

        let frames = slice_frames(&buffer, &mut report);

        // Locate SERVERDETAILS (0x00) first so map_size & tick interval are ready during indexing.
        let details = frames
            .iter()
            .find(|f| f.opcode == Opcode::ServerDetails.as_u8())
            .ok_or(ParseError::MissingServerDetails)
            .and_then(|f| {
                ServerDetails::parse(f.payload(&buffer), &mut report)
                    .map_err(|e| ParseError::MalformedServerDetails(e.to_string()))
            })?;

        let mut dods = Vec::new();
        let mut events = EventIndex::default();
        let mut state = WorldState {
            tickets_opfor: details.initial_tickets_opfor as i16,
            tickets_blufor: details.initial_tickets_blufor as i16,
            ..Default::default()
        };

        let mut tick_frame_start: Vec<usize> = Vec::with_capacity(frames.len() / 3 + 2);
        tick_frame_start.push(0);
        let mut tick_to_time: Vec<f32> = Vec::with_capacity(frames.len() / 3 + 2);
        tick_to_time.push(0.0);

        let mut keyframes: Vec<Keyframe> = Vec::new();
        let mut active_proj_tracks: BTreeMap<u16, usize> = BTreeMap::new();
        let mut current_tick: usize = 0;
        let mut total_delta_steps: u64 = 0;

        for (frame_idx, &frame) in frames.iter().enumerate() {
            let payload = frame.payload(&buffer);
            match Opcode::from_u8(frame.opcode) {
                Some(Opcode::Tick) => {
                    // Server packs delta with `<B` (unsigned u8). Fixing legacy JS signed i8 bug.
                    // Accumulate integer 40 ms steps to eliminate f32 rounding drift over long matches.
                    if let Some(&delta_steps) = payload.first() {
                        total_delta_steps += u64::from(delta_steps);
                    }
                    let elapsed_s =
                        (total_delta_steps as f64 * f64::from(TICK_TIME_QUANTUM)) as f32;
                    current_tick += 1;
                    tick_to_time.push(elapsed_s);
                    tick_frame_start.push(frame_idx + 1);

                    // Save keyframe at tick 1 and every `keyframe_interval` ticks thereafter.
                    if current_tick == 1 || current_tick.is_multiple_of(keyframe_interval) {
                        keyframes.push(Keyframe {
                            tick: current_tick,
                            state: state.clone(),
                        });
                    }
                }
                Some(Opcode::RoundEnd) => {
                    break;
                }
                Some(Opcode::DodList) => {
                    if let Err(err) = parse_dod_list(payload, &mut dods) {
                        report.warnings.push(Diagnostic::MalformedFrame {
                            frame_index: frame_idx,
                            opcode: frame.opcode,
                            reason: err.to_string(),
                        });
                    }
                }
                Some(Opcode::ServerDetails) => {
                    // Already parsed into `details`; keep tickets initialized from header.
                    state.tickets_opfor = details.initial_tickets_opfor as i16;
                    state.tickets_blufor = details.initial_tickets_blufor as i16;
                }
                Some(opcode) => {
                    if let Err(err) = apply_state_frame(
                        opcode,
                        payload,
                        &mut state,
                        current_tick,
                        details.demo_time_per_tick,
                        Some(&mut events),
                        Some(&mut active_proj_tracks),
                        Some(&mut report),
                    ) {
                        report.warnings.push(Diagnostic::MalformedFrame {
                            frame_index: frame_idx,
                            opcode: frame.opcode,
                            reason: err.to_string(),
                        });
                    }
                }
                None => {
                    report.record_unknown_opcode(frame.opcode);
                }
            }
        }

        // Close out any projectiles still active at end of recording (leaving `removed_tick = None`).
        for track_idx in active_proj_tracks.into_values() {
            if let Some(tr) = events.projectile_tracks.get_mut(track_idx) {
                tr.end_tick = current_tick;
            }
        }

        // Correlate removed placed ordnance (mines, IEDs, C4, traps) with kills or vehicle
        // destructions within ~2 seconds to detect true detonations vs. clears/despawns.
        correlate_placed_ordnance_detonations(&mut events, details.demo_time_per_tick);

        report.total_ticks = current_tick;
        report.keyframe_count = keyframes.len();
        report.finalize_unknown_opcode_warnings();

        Ok(Self {
            details,
            dods,
            events,
            diagnostics: report,
            buffer,
            frames,
            tick_frame_start,
            tick_to_time,
            keyframe_interval,
            keyframes,
        })
    }

    /// Total number of complete `TICK (0xF1)` intervals in the replay.
    #[must_use]
    pub fn tick_count(&self) -> usize {
        self.tick_to_time.len().saturating_sub(1)
    }

    /// Total match elapsed duration in seconds.
    #[must_use]
    pub fn duration_seconds(&self) -> f32 {
        self.tick_to_time.last().copied().unwrap_or(0.0)
    }

    /// Elapsed match time (seconds from start of recording) at `tick`.
    #[must_use]
    pub fn elapsed_at_tick(&self, tick: usize) -> f32 {
        if self.tick_to_time.is_empty() {
            return 0.0;
        }
        self.tick_to_time[tick.min(self.tick_to_time.len() - 1)]
    }

    /// Formatted `HH:MM:SS` elapsed match clock from match start (`00:00:00`).
    #[must_use]
    pub fn elapsed_clock_at_tick(&self, tick: usize) -> String {
        format_hms_padded(self.elapsed_at_tick(tick))
    }

    /// Remaining match countdown seconds at `tick` (`round_length + briefing_time - elapsed`).
    #[must_use]
    pub fn countdown_seconds_at_tick(&self, tick: usize) -> f32 {
        let total = f32::from(self.details.round_length) + f32::from(self.details.briefing_time);
        (total - self.elapsed_at_tick(tick)).max(0.0)
    }

    /// Formatted `H:MM:SS` countdown clock matching legacy `getTimeStringOfTick`.
    #[must_use]
    pub fn countdown_clock_at_tick(&self, tick: usize) -> String {
        format_hms(self.countdown_seconds_at_tick(tick))
    }

    /// Approximate ticks corresponding to `seconds` of match time (for `-5s` replay jumps, trails, linger).
    #[must_use]
    pub fn seconds_to_ticks(&self, seconds: f32) -> usize {
        let tpt = self.details.demo_time_per_tick.max(0.05);
        (seconds / tpt).round().max(1.0) as usize
    }

    /// Samples a chronological movement breadcrumb trail for a player up to `end_tick`.
    /// Uses O(1) keyframe seek + bounded stepping so it requires zero precomputed trail RAM.
    #[must_use]
    pub fn sample_player_trail(
        &self,
        player_id: u8,
        end_tick: usize,
        window_ticks: usize,
        current_life_only: bool,
    ) -> Vec<(usize, Vec3i16)> {
        let max_tick = self.tick_count();
        if max_tick == 0 || end_tick == 0 {
            return Vec::new();
        }
        let end = end_tick.min(max_tick);
        let start = if window_ticks == 0 {
            1
        } else {
            end.saturating_sub(window_ticks).max(1)
        };
        let span = end.saturating_sub(start).max(1);
        let stride = (span / 200).max(1);

        let (mut tick, mut state) = self.nearest_keyframe(start);
        while tick < start {
            self.apply_tick_frames(tick, &mut state);
            tick += 1;
        }

        let mut pts: Vec<(usize, Vec3i16)> = Vec::with_capacity(span.min(220));
        let mut was_alive = state.players.get(&player_id).is_some_and(|p| p.is_alive);

        loop {
            if let Some(p) = state.players.get(&player_id) {
                if current_life_only && p.is_alive && !was_alive {
                    pts.clear();
                }
                was_alive = p.is_alive;
                if p.has_pos && (tick == end || (tick - start).is_multiple_of(stride)) {
                    let should_push = pts.last().is_none_or(|&(_, prev)| {
                        (i32::from(prev.x) - i32::from(p.pos.x)).abs()
                            + (i32::from(prev.z) - i32::from(p.pos.z)).abs()
                            >= 2
                    });
                    if should_push || tick == end {
                        pts.push((tick, p.pos));
                    }
                }
            }
            if tick >= end {
                break;
            }
            self.apply_tick_frames(tick, &mut state);
            tick += 1;
        }
        pts
    }

    /// Samples a chronological movement breadcrumb trail for a vehicle up to `end_tick`.
    #[must_use]
    pub fn sample_vehicle_trail(
        &self,
        vehicle_id: i16,
        end_tick: usize,
        window_ticks: usize,
    ) -> Vec<(usize, Vec3i16)> {
        let max_tick = self.tick_count();
        if max_tick == 0 || end_tick == 0 {
            return Vec::new();
        }
        let end = end_tick.min(max_tick);
        let start = if window_ticks == 0 {
            1
        } else {
            end.saturating_sub(window_ticks).max(1)
        };
        let span = end.saturating_sub(start).max(1);
        let stride = (span / 200).max(1);

        let (mut tick, mut state) = self.nearest_keyframe(start);
        while tick < start {
            self.apply_tick_frames(tick, &mut state);
            tick += 1;
        }

        let mut pts: Vec<(usize, Vec3i16)> = Vec::with_capacity(span.min(220));
        loop {
            if let Some(v) = state.vehicles.get(&vehicle_id) {
                if v.has_pos && (tick == end || (tick - start).is_multiple_of(stride)) {
                    let should_push = pts.last().is_none_or(|&(_, prev)| {
                        (i32::from(prev.x) - i32::from(v.pos.x)).abs()
                            + (i32::from(prev.z) - i32::from(v.pos.z)).abs()
                            >= 3
                    });
                    if should_push || tick == end {
                        pts.push((tick, v.pos));
                    }
                }
            }
            if tick >= end {
                break;
            }
            self.apply_tick_frames(tick, &mut state);
            tick += 1;
        }
        pts
    }

    /// Builds a complete match scoreboard snapshot at `tick` (with per-player revives & TKs).
    #[must_use]
    pub fn scoreboard_at_tick(&self, tick: usize, state: &WorldState) -> Vec<ScoreboardRow> {
        let mut rev_counts: BTreeMap<u8, u32> = BTreeMap::new();
        for r in self.events.revives_up_to(tick) {
            *rev_counts.entry(r.medic_id).or_insert(0) += 1;
        }
        let mut tk_counts: BTreeMap<u8, u32> = BTreeMap::new();
        for k in self.events.kills_up_to(tick) {
            if k.is_teamkill && !k.is_suicide() {
                *tk_counts.entry(k.attacker_id).or_insert(0) += 1;
            }
        }
        let mut rows: Vec<ScoreboardRow> = state
            .players
            .values()
            .filter(|p| p.team != Team::Neutral)
            .map(|p| ScoreboardRow {
                player_id: p.id,
                name: p.name.clone(),
                team: p.team,
                squad: p.squad,
                is_squad_leader: p.is_squad_leader,
                is_alive: p.is_alive,
                kit: p.kit.clone(),
                kills: p.kills,
                deaths: p.deaths,
                revives: rev_counts.get(&p.id).copied().unwrap_or(0),
                teamkills: tk_counts.get(&p.id).copied().unwrap_or(0),
                score: p.score,
                ping: p.ping,
            })
            .collect();
        rows.sort_by(|a, b| {
            b.kills
                .cmp(&a.kills)
                .then(b.revives.cmp(&a.revives))
                .then(a.deaths.cmp(&b.deaths))
                .then(a.name.cmp(&b.name))
        });
        rows
    }

    /// Resolves a legacy `&t=H:MM:SS` countdown timestamp to the corresponding tick index.
    #[must_use]
    pub fn tick_for_countdown_clock(&self, hms: &str) -> Option<usize> {
        let target_remaining = parse_hms_seconds(hms)?;
        let total = f32::from(self.details.round_length) + f32::from(self.details.briefing_time);
        let target_elapsed = total - target_remaining as f32;
        self.tick_to_time.iter().position(|&t| t > target_elapsed)
    }

    #[must_use]
    pub fn keyframe_count(&self) -> usize {
        self.keyframes.len()
    }

    #[must_use]
    pub const fn keyframe_interval(&self) -> usize {
        self.keyframe_interval
    }

    /// Creates a [`ReplayPlayer`] positioned at tick `1` (or `0` if empty).
    #[must_use]
    pub fn player(&self) -> ReplayPlayer<'_> {
        let mut p = ReplayPlayer {
            replay: self,
            current_tick: 0,
            prev_state: WorldState::default(),
            curr_state: WorldState::default(),
        };
        if self.tick_count() >= 1 {
            p.seek_to_tick(1);
        }
        p
    }

    /// Computes exact [`WorldState`] at `target_tick` using O(1) keyframe lookup + bounded delta replay.
    #[must_use]
    pub fn state_at_tick(&self, target_tick: usize) -> WorldState {
        let max_tick = self.tick_count();
        if max_tick == 0 || target_tick == 0 {
            return WorldState::default();
        }
        let target = target_tick.min(max_tick);
        let (mut tick, mut state) = self.nearest_keyframe(target);
        while tick < target {
            self.apply_tick_frames(tick, &mut state);
            tick += 1;
        }
        state
    }

    /// Advances an externally held `WorldState` by one tick (`current_tick -> current_tick + 1`).
    ///
    /// Returns `false` if `current_tick` is already at or past `self.tick_count()`.
    pub fn advance_one_tick(&self, current_tick: usize, state: &mut WorldState) -> bool {
        if current_tick >= self.tick_count() {
            return false;
        }
        self.apply_tick_frames(current_tick, state);
        true
    }

    /// Approximate total heap footprint of this indexed [`Replay`] in bytes.
    #[must_use]
    pub fn estimated_memory_bytes(&self) -> usize {
        let mut total = std::mem::size_of::<Self>()
            + self.buffer.capacity()
            + self.frames.capacity() * std::mem::size_of::<FrameRef>()
            + self.tick_frame_start.capacity() * std::mem::size_of::<usize>()
            + self.tick_to_time.capacity() * std::mem::size_of::<f32>()
            + self.events.estimated_bytes();
        for kf in &self.keyframes {
            total += kf.state.estimated_bytes();
        }
        for dod in &self.dods {
            total += std::mem::size_of::<DodPolygon>()
                + dod.points.capacity() * std::mem::size_of::<(f32, f32)>();
        }
        total
    }

    fn nearest_keyframe(&self, target_tick: usize) -> (usize, WorldState) {
        let idx = self.keyframes.partition_point(|kf| kf.tick <= target_tick);
        if idx > 0 {
            let kf = &self.keyframes[idx - 1];
            (kf.tick, kf.state.clone())
        } else {
            let s = WorldState {
                tickets_opfor: self.details.initial_tickets_opfor as i16,
                tickets_blufor: self.details.initial_tickets_blufor as i16,
                ..Default::default()
            };
            (0, s)
        }
    }

    /// Applies all non-tick frames belonging to tick index `tick_idx` (`0..tick_count`).
    /// Advancing from `tick_idx` to `tick_idx + 1`.
    fn apply_tick_frames(&self, tick_idx: usize, state: &mut WorldState) {
        if tick_idx + 1 >= self.tick_frame_start.len() {
            return;
        }
        let start = self.tick_frame_start[tick_idx];
        let end = self.tick_frame_start[tick_idx + 1];
        for &frame in &self.frames[start..end] {
            if let Some(opcode) = Opcode::from_u8(frame.opcode) {
                match opcode {
                    Opcode::Tick | Opcode::RoundEnd | Opcode::DodList => {}
                    Opcode::ServerDetails => {
                        state.tickets_opfor = self.details.initial_tickets_opfor as i16;
                        state.tickets_blufor = self.details.initial_tickets_blufor as i16;
                    }
                    other => {
                        let _ = apply_state_frame(
                            other,
                            frame.payload(&self.buffer),
                            state,
                            tick_idx,
                            self.details.demo_time_per_tick,
                            None,
                            None,
                            None,
                        );
                    }
                }
            }
        }
    }
}

/// Stateful playback cursor supporting O(1) random seeks, forward stepping, and 60 FPS interpolation.
#[derive(Debug, Clone)]
pub struct ReplayPlayer<'a> {
    replay: &'a Replay,
    current_tick: usize,
    prev_state: WorldState,
    curr_state: WorldState,
}

impl<'a> ReplayPlayer<'a> {
    #[must_use]
    pub const fn current_tick(&self) -> usize {
        self.current_tick
    }

    #[must_use]
    pub const fn state(&self) -> &WorldState {
        &self.curr_state
    }

    #[must_use]
    pub const fn prev_state(&self) -> &WorldState {
        &self.prev_state
    }

    /// Jumps directly to `target_tick` in O(1) via the nearest keyframe snapshot.
    ///
    /// Resets interpolation history (`prev_state == curr_state`) so entities never streak across the map.
    pub fn seek_to_tick(&mut self, target_tick: usize) {
        let max_tick = self.replay.tick_count();
        if max_tick == 0 {
            self.current_tick = 0;
            self.curr_state = WorldState::default();
            self.prev_state = WorldState::default();
            return;
        }
        let target = target_tick.clamp(1, max_tick);
        if target == self.current_tick {
            return;
        }

        // Fast path: small forward step stays incremental without cloning a keyframe.
        if target > self.current_tick && target - self.current_tick < self.replay.keyframe_interval
        {
            while self.current_tick + 1 < target {
                self.replay
                    .apply_tick_frames(self.current_tick, &mut self.curr_state);
                self.current_tick += 1;
            }
            self.prev_state = self.curr_state.clone();
            self.replay
                .apply_tick_frames(self.current_tick, &mut self.curr_state);
            self.current_tick += 1;
            return;
        }

        let (mut tick, mut state) = self.replay.nearest_keyframe(target);
        while tick < target {
            self.replay.apply_tick_frames(tick, &mut state);
            tick += 1;
        }
        self.current_tick = target;
        self.curr_state = state.clone();
        self.prev_state = state;
    }

    /// Advances playback by exactly one tick (`prev_state` captures the pre-step positions for interpolation).
    /// Returns `false` if already at the final tick.
    pub fn step_forward(&mut self) -> bool {
        if self.current_tick >= self.replay.tick_count() {
            return false;
        }
        self.prev_state = self.curr_state.clone();
        self.replay
            .apply_tick_frames(self.current_tick, &mut self.curr_state);
        self.current_tick += 1;
        true
    }

    /// Samples smooth 60 FPS interpolated entity transforms between `prev_state` and `curr_state`.
    #[must_use]
    pub fn sample_interpolated(&self, alpha: f32) -> InterpolatedWorld {
        InterpolatedWorld::sample(&self.prev_state, &self.curr_state, alpha)
    }
}

/// Formats seconds as `H:MM:SS` matching legacy `main.js:getTimeString`.
#[must_use]
pub fn format_hms(seconds: f32) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let sec = total % 60;
    let min = (total / 60) % 60;
    let hour = total / 3600;
    format!("{hour}:{min:02}:{sec:02}")
}

/// Formats seconds as zero-padded `HH:MM:SS` for unified BF5/BF6 elapsed match clocks.
#[must_use]
pub fn format_hms_padded(seconds: f32) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let sec = total % 60;
    let min = (total / 60) % 60;
    let hour = total / 3600;
    format!("{hour:02}:{min:02}:{sec:02}")
}

/// Parses `"H:MM:SS"` / `"HH:MM:SS"` into total seconds (matches legacy `getTimeInSecondsFromString`).
#[must_use]
pub fn parse_hms_seconds(s: &str) -> Option<u32> {
    let mut parts = s.trim().split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let sec: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(h * 3600 + m * 60 + sec)
}

fn parse_dod_list(payload: &[u8], out: &mut Vec<DodPolygon>) -> Result<(), ParseError> {
    out.clear();
    let mut r = ByteReader::new(payload);
    while !r.is_empty() {
        let team = Team::from_wire(r.read_u8()?);
        let inverted = r.read_u8()? != 0;
        let area_type = r.read_u8()?;
        let num_points = usize::from(r.read_u8()?);
        let mut points = Vec::with_capacity(num_points);
        for _ in 0..num_points {
            let x = r.read_f32()?;
            let z = r.read_f32()?;
            points.push((x, z));
        }
        out.push(DodPolygon {
            team,
            inverted,
            area_type,
            points,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_state_frame(
    opcode: Opcode,
    payload: &[u8],
    state: &mut WorldState,
    current_tick: usize,
    demo_time_per_tick: f32,
    mut events: Option<&mut EventIndex>,
    mut active_proj_tracks: Option<&mut BTreeMap<u16, usize>>,
    mut report: Option<&mut ParseReport>,
) -> Result<(), ParseError> {
    let mut r = ByteReader::new(payload);
    match opcode {
        Opcode::PlayerAdd => {
            while !r.is_empty() {
                let id = r.read_u8()?;
                let name = r.read_cstr()?;
                let hash = r.read_cstr()?;
                let ip = r.read_cstr()?;
                state
                    .players
                    .insert(id, PlayerState::new(id, name, hash, ip));
            }
        }
        Opcode::PlayerRemove => {
            while !r.is_empty() {
                let id = r.read_u8()?;
                if let Some(p) = state.players.remove(&id) {
                    if p.vehicle_id >= 0 {
                        if let Some(v) = state.vehicles.get_mut(&p.vehicle_id) {
                            v.remove_passenger(id);
                        }
                    }
                }
            }
        }
        Opcode::PlayerUpdate => {
            while !r.is_empty() {
                let flags = PlayerUpdateFlags(r.read_u16()?);
                let id = r.read_u8()?;

                // Read all wire fields before mutating so even updates for an unknown player ID
                // maintain exact byte alignment across the remaining records in the packet.
                let new_team = if flags.contains(PlayerUpdateFlags::TEAM) {
                    Some(Team::from_wire(r.read_u8()?))
                } else {
                    None
                };
                let new_squad = if flags.contains(PlayerUpdateFlags::SQUAD) {
                    let sqd = r.read_u8()?;
                    Some((sqd >= 128, sqd % 128))
                } else {
                    None
                };
                let new_vehicle = if flags.contains(PlayerUpdateFlags::VEHICLE) {
                    let vid = r.read_i16()?;
                    if vid >= 0 {
                        let seat_name = r.read_cstr()?;
                        let slot = VehicleSeatSlot::from_wire(r.read_u8()?);
                        Some((vid, Some((seat_name, slot))))
                    } else {
                        Some((vid, None))
                    }
                } else {
                    None
                };
                let new_health = if flags.contains(PlayerUpdateFlags::HEALTH) {
                    Some(r.read_i8()?)
                } else {
                    None
                };
                let new_score = if flags.contains(PlayerUpdateFlags::SCORE) {
                    Some(r.read_i16()?)
                } else {
                    None
                };
                let new_score_tw = if flags.contains(PlayerUpdateFlags::TEAMWORK_SCORE) {
                    Some(r.read_i16()?)
                } else {
                    None
                };
                let new_kills = if flags.contains(PlayerUpdateFlags::KILLS) {
                    Some(r.read_i16()?)
                } else {
                    None
                };
                // Bit 7 (0x0080) is intentionally UNUSED (0 wire bytes even when flags == 0xFFFF).
                let new_deaths = if flags.contains(PlayerUpdateFlags::DEATHS) {
                    Some(r.read_i16()?)
                } else {
                    None
                };
                let new_ping = if flags.contains(PlayerUpdateFlags::PING) {
                    Some(r.read_i16()?)
                } else {
                    None
                };
                // Bit 10 (0x0400) is intentionally UNUSED (0 wire bytes even when flags == 0xFFFF).
                let new_is_alive = if flags.contains(PlayerUpdateFlags::IS_ALIVE) {
                    Some(r.read_i8()? == 1)
                } else {
                    None
                };
                if flags.contains(PlayerUpdateFlags::IS_JOINING) {
                    // Consumed on wire; `is_joining` clears when `is_alive` becomes true (matching JS).
                    let _ = r.read_u8()?;
                }
                let new_pos = if flags.contains(PlayerUpdateFlags::POSITION) {
                    Some(Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?))
                } else {
                    None
                };
                let new_yaw = if flags.contains(PlayerUpdateFlags::ROTATION) {
                    Some(r.read_i16()?)
                } else {
                    None
                };
                let new_kit = if flags.contains(PlayerUpdateFlags::KIT) {
                    Some(r.read_cstr()?)
                } else {
                    None
                };

                // Handle vehicle occupancy transition before updating player fields.
                if let Some((new_vid, _)) = &new_vehicle {
                    if let Some(old_vid) = state.players.get(&id).map(|p| p.vehicle_id) {
                        if old_vid >= 0 {
                            if let Some(v) = state.vehicles.get_mut(&old_vid) {
                                v.remove_passenger(id);
                            }
                        }
                    }
                    if *new_vid >= 0 {
                        if let Some(v) = state.vehicles.get_mut(new_vid) {
                            v.add_passenger(id);
                        }
                    }
                }

                if let Some(p) = state.players.get_mut(&id) {
                    if let Some(t) = new_team {
                        p.team = t;
                    }
                    if let Some((is_sl, squad)) = new_squad {
                        p.is_squad_leader = is_sl;
                        p.squad = squad;
                    }
                    if let Some((vid, seat)) = new_vehicle {
                        p.vehicle_id = vid;
                        if let Some((seat_name, slot)) = seat {
                            p.vehicle_seat_name = seat_name;
                            p.vehicle_slot = slot;
                        }
                    }
                    if let Some(h) = new_health {
                        p.health = h;
                    }
                    if let Some(s) = new_score {
                        p.score = s;
                    }
                    if let Some(tw) = new_score_tw {
                        p.score_tw = tw;
                    }
                    if let Some(k) = new_kills {
                        p.kills = k;
                    }
                    if let Some(d) = new_deaths {
                        p.deaths = d;
                    }
                    if let Some(ping) = new_ping {
                        p.ping = ping;
                    }
                    if let Some(alive) = new_is_alive {
                        p.is_alive = alive;
                        if alive {
                            p.is_joining = false;
                        }
                    }
                    if let Some(pos) = new_pos {
                        p.pos = pos;
                        p.has_pos = true;
                    }
                    if let Some(yaw) = new_yaw {
                        p.yaw = yaw;
                    }
                    if let Some(kit) = new_kit {
                        if !kit.is_empty() {
                            if let Some(rep) = report.as_deref_mut() {
                                let (_, known) = resolve_kit_icon(&kit);
                                if !known {
                                    rep.unknown_kits.insert(kit.clone());
                                }
                            }
                        }
                        p.kit = kit;
                    }
                }
            }
        }
        Opcode::VehicleAdd => {
            // Loop to end of frame to support multi-vehicle `sendAll` frames (fixes legacy JS bug).
            while !r.is_empty() {
                let id = r.read_i16()?;
                let template = r.read_cstr()?;
                let max_health = r.read_u16()?;
                let is_flying = is_flying_vehicle(&template);
                let is_uav = is_uav_vehicle(&template);
                let is_climbing = is_climbing_vehicle(&template);

                let mut passengers = Vec::new();
                for (&pid, p) in &state.players {
                    if p.vehicle_id == id {
                        passengers.push(pid);
                    }
                }

                let entry = state.vehicles.entry(id).or_insert_with(|| VehicleState {
                    id,
                    template: String::new(),
                    team: Team::Neutral,
                    pos: Vec3i16::default(),
                    has_pos: false,
                    yaw: 0,
                    health: 0,
                    max_health,
                    is_flying,
                    is_uav,
                    is_climbing,
                    passengers: Vec::new(),
                });
                entry.template = template;
                entry.max_health = max_health;
                entry.is_flying = is_flying;
                entry.is_uav = is_uav;
                entry.is_climbing = is_climbing;
                if entry.passengers.is_empty() {
                    entry.passengers = passengers;
                }
            }
        }
        Opcode::VehicleUpdate => {
            while !r.is_empty() {
                let flags = VehicleUpdateFlags(r.read_u8()?);
                let id = r.read_i16()?;
                let team = if flags.contains(VehicleUpdateFlags::TEAM) {
                    Some(Team::from_wire(r.read_u8()?))
                } else {
                    None
                };
                let pos = if flags.contains(VehicleUpdateFlags::POSITION) {
                    Some(Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?))
                } else {
                    None
                };
                let yaw = if flags.contains(VehicleUpdateFlags::ROTATION) {
                    Some(r.read_i16()?)
                } else {
                    None
                };
                let health = if flags.contains(VehicleUpdateFlags::HEALTH) {
                    Some(r.read_i16()?)
                } else {
                    None
                };

                if let Some(v) = state.vehicles.get_mut(&id) {
                    if let Some(t) = team {
                        v.team = t;
                    }
                    if let Some(p) = pos {
                        v.pos = p;
                        v.has_pos = true;
                    }
                    if let Some(y) = yaw {
                        v.yaw = y;
                    }
                    if let Some(h) = health {
                        v.health = h;
                    }
                }
            }
        }
        Opcode::VehicleDestroyed => {
            let vehicle_id = r.read_i16()?;
            let destroyer_known = r.read_u8()? != 0;
            let destroyer_id = r.read_u8()?;
            let removed = state.vehicles.remove(&vehicle_id);

            if let Some(ev) = events {
                let destroyer = if destroyer_known {
                    state.players.get(&destroyer_id)
                } else {
                    None
                };
                ev.vehicles_destroyed.push(VehicleDestroyedEvent {
                    tick: current_tick,
                    vehicle_id,
                    vehicle_template: removed
                        .as_ref()
                        .map(|v| v.template.clone())
                        .unwrap_or_default(),
                    vehicle_team: removed.as_ref().map_or(Team::Neutral, |v| v.team),
                    vehicle_pos: removed.as_ref().filter(|v| v.has_pos).map(|v| v.pos),
                    destroyer_known,
                    destroyer_id,
                    destroyer_name: destroyer.map(|p| p.name.clone()).unwrap_or_default(),
                    destroyer_team: destroyer.map_or(Team::Neutral, |p| p.team),
                    destroyer_pos: destroyer.filter(|p| p.has_pos).map(|p| p.pos),
                });
            }
        }
        Opcode::FobAdd => {
            while !r.is_empty() {
                let id = r.read_i32()?;
                let team = Team::from_wire(r.read_u8()?);
                let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
                state.fobs.insert(id, FobState { id, team, pos });
                if let Some(ev) = events.as_deref_mut() {
                    ev.fob_events.push(FobEvent {
                        tick: current_tick,
                        fob_id: id,
                        team,
                        pos,
                        added: true,
                    });
                }
            }
        }
        Opcode::FobRemove => {
            while !r.is_empty() {
                let id = r.read_i32()?;
                if let Some(old) = state.fobs.remove(&id) {
                    if let Some(ev) = events.as_deref_mut() {
                        ev.fob_events.push(FobEvent {
                            tick: current_tick,
                            fob_id: id,
                            team: old.team,
                            pos: old.pos,
                            added: false,
                        });
                    }
                }
            }
        }
        Opcode::FlagList => {
            while !r.is_empty() {
                let id = r.read_i16()?;
                let team = Team::from_wire(r.read_u8()?);
                let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
                let radius = r.read_u16()?;
                state.flags.insert(
                    id,
                    FlagState {
                        id,
                        team,
                        pos,
                        radius,
                    },
                );
            }
        }
        Opcode::FlagUpdate => {
            let id = r.read_i16()?;
            let new_team = Team::from_wire(r.read_u8()?);
            if let Some(flag) = state.flags.get_mut(&id) {
                let old_team = flag.team;
                let pos = flag.pos;
                flag.team = new_team;
                if let Some(ev) = events {
                    ev.flag_captures.push(FlagCaptureEvent {
                        tick: current_tick,
                        flag_id: id,
                        old_team,
                        new_team,
                        pos: Some(pos),
                    });
                }
            }
        }
        Opcode::TicketsTeam1 => {
            state.tickets_opfor = r.read_i16()?;
        }
        Opcode::TicketsTeam2 => {
            state.tickets_blufor = r.read_i16()?;
        }
        Opcode::RallyAdd => {
            while !r.is_empty() {
                let ts = r.read_u8()?;
                let (team, squad) = decode_team_squad(ts);
                let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
                state.rallies.insert(ts, RallyState { team, squad, pos });
            }
        }
        Opcode::RallyRemove => {
            let ts = r.read_u8()?;
            state.rallies.remove(&ts);
        }
        Opcode::CacheAdd => {
            while !r.is_empty() {
                let id = r.read_u8()?;
                let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
                state.caches.insert(
                    id,
                    CacheState {
                        id,
                        pos,
                        revealed: false,
                    },
                );
            }
        }
        Opcode::CacheReveal => {
            while !r.is_empty() {
                let id = r.read_u8()?;
                if let Some(c) = state.caches.get_mut(&id) {
                    c.revealed = true;
                }
            }
        }
        Opcode::CacheRemove => {
            while !r.is_empty() {
                let id = r.read_u8()?;
                state.caches.remove(&id);
            }
        }
        Opcode::IntelChange => {
            state.intel = r.read_i8()?;
        }
        Opcode::MarkerAdd => {
            while !r.is_empty() {
                let id = r.read_u16()?;
                let team = Team::from_wire(r.read_u8()?);
                let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
                let marker_type = r.read_cstr()?;
                state.markers.insert(
                    id,
                    MarkerState {
                        id,
                        team,
                        pos,
                        marker_type,
                    },
                );
            }
        }
        Opcode::MarkerRemove => {
            while !r.is_empty() {
                let id = r.read_u16()?;
                state.markers.remove(&id);
            }
        }
        Opcode::ProjAdd => {
            let id = r.read_u16()?;
            let player_id = r.read_u8()?;
            let proj_type = ProjectileType::from_wire(r.read_u8()?);
            let template = r.read_cstr()?;
            let yaw = r.read_i16()?;
            let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
            let (team, owner_name, owner_from_wire) = if let Some(p) = state.players.get(&player_id)
            {
                (p.team, p.name.clone(), true)
            } else {
                // Fallback: infer nearest live player or crewed vehicle within 40m of launch origin
                let mut best_d2: i64 = 40 * 40;
                let mut inferred_name = String::new();
                let mut inferred_team = Team::Opfor;
                for p in state.players.values() {
                    if !p.has_pos || !p.is_alive {
                        continue;
                    }
                    let dx = i64::from(p.pos.x) - i64::from(pos.x);
                    let dz = i64::from(p.pos.z) - i64::from(pos.z);
                    let d2 = dx * dx + dz * dz;
                    if d2 <= best_d2 {
                        best_d2 = d2;
                        inferred_name = p.name.clone();
                        inferred_team = p.team;
                    }
                }
                (inferred_team, inferred_name, false)
            };

            if let (Some(ev), Some(active)) = (events, active_proj_tracks) {
                if let Some(prev_idx) = active.remove(&id) {
                    if let Some(tr) = ev.projectile_tracks.get_mut(prev_idx) {
                        tr.end_tick = current_tick;
                        tr.removed_tick = Some(current_tick);
                    }
                }
                let track_id = ev.projectile_tracks.len();
                let ordnance_class = OrdnanceClass::classify(&template, proj_type);
                ev.projectile_tracks.push(ProjectileTrack {
                    track_id,
                    wire_id: id,
                    spawn_tick: current_tick,
                    end_tick: current_tick,
                    removed_tick: None,
                    detonated_tick: None,
                    owner_player_id: player_id,
                    owner_name,
                    owner_from_wire,
                    team,
                    proj_type,
                    ordnance_class,
                    template: template.clone(),
                    spawn_pos: pos,
                    last_yaw: yaw,
                    samples: vec![(current_tick, pos)],
                });
                active.insert(id, track_id);
            }

            state.projectiles.insert(
                id,
                ProjectileState {
                    id,
                    player_id,
                    team,
                    proj_type,
                    template,
                    pos,
                    yaw,
                    is_fast: false,
                    is_stalled: false,
                },
            );
        }
        Opcode::ProjUpdate => {
            // Threshold matching legacy JS: (dx^2 + dz^2) > 1600 * demo_time_per_tick (40 m/s).
            let fast_threshold_sq = 1600.0 * demo_time_per_tick.max(0.01);
            while !r.is_empty() {
                let id = r.read_u16()?;
                let yaw = r.read_i16()?;
                let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
                if let Some(proj) = state.projectiles.get_mut(&id) {
                    let dx = f32::from(pos.x) - f32::from(proj.pos.x);
                    let dy = f32::from(pos.y) - f32::from(proj.pos.y);
                    let dz = f32::from(pos.z) - f32::from(proj.pos.z);
                    if dx * dx + dz * dz > fast_threshold_sq {
                        proj.is_fast = true;
                    }
                    proj.is_stalled =
                        proj.is_fast && dx.abs() < 10.0 && dy.abs() < 10.0 && dz.abs() < 10.0;
                    // Fixes legacy JS bug that wrote `proj.yaw` instead of `proj.rotation`!
                    proj.yaw = yaw;
                    proj.pos = pos;
                }
                if let (Some(ev), Some(active)) =
                    (events.as_deref_mut(), active_proj_tracks.as_deref_mut())
                {
                    if let Some(&track_idx) = active.get(&id) {
                        if let Some(tr) = ev.projectile_tracks.get_mut(track_idx) {
                            tr.end_tick = current_tick;
                            tr.last_yaw = yaw;
                            let moved = tr.samples.last().is_none_or(|&(_, prev)| prev != pos);
                            if moved {
                                tr.samples.push((current_tick, pos));
                            }
                        }
                    }
                }
            }
        }
        Opcode::ProjRemove => {
            let id = r.read_u16()?;
            state.projectiles.remove(&id);
            if let (Some(ev), Some(active)) = (events, active_proj_tracks) {
                if let Some(track_idx) = active.remove(&id) {
                    if let Some(tr) = ev.projectile_tracks.get_mut(track_idx) {
                        tr.end_tick = current_tick;
                        tr.removed_tick = Some(current_tick);
                    }
                }
            }
        }
        Opcode::SquadName => {
            while !r.is_empty() {
                let ts = r.read_u8()?;
                let (team, squad) = decode_team_squad(ts);
                let name = r.read_cstr()?;
                state.squad_names.insert((team.as_wire(), squad), name);
            }
        }
        Opcode::SlOrders => {
            while !r.is_empty() {
                let ts = r.read_u8()?;
                let (team, squad) = decode_team_squad(ts);
                let order_type = SlOrderType::from_wire(r.read_i8()?);
                let pos = Vec3i16::new(r.read_i16()?, r.read_i16()?, r.read_i16()?);
                state.sl_orders.insert(
                    ts,
                    SlOrderState {
                        team,
                        squad,
                        order_type,
                        pos,
                    },
                );
            }
        }
        Opcode::Kill => {
            if let Some(ev) = events {
                let attacker_id = r.read_u8()?;
                let victim_id = r.read_u8()?;
                let weapon = r.read_cstr()?;
                let atk = state.players.get(&attacker_id);
                let vic = state.players.get(&victim_id);

                let (distance_m, is_teamkill) = match (atk, vic) {
                    (Some(a), Some(v)) => {
                        let dist = if a.has_pos && v.has_pos {
                            let dx = f64::from(v.pos.x) - f64::from(a.pos.x);
                            let dy = f64::from(v.pos.y) - f64::from(a.pos.y);
                            let dz = f64::from(v.pos.z) - f64::from(a.pos.z);
                            Some((dx * dx + dy * dy + dz * dz).sqrt().round() as u32)
                        } else {
                            None
                        };
                        (dist, a.team == v.team)
                    }
                    _ => (None, false),
                };

                ev.kills.push(KillEvent {
                    tick: current_tick,
                    attacker_id,
                    attacker_name: atk.map_or_else(|| "???".to_owned(), |p| p.name.clone()),
                    attacker_team: atk.map_or(Team::Neutral, |p| p.team),
                    attacker_squad: atk.map_or(0, |p| p.squad),
                    attacker_pos: atk.filter(|p| p.has_pos).map(|p| p.pos),
                    victim_id,
                    victim_name: vic.map_or_else(|| "???".to_owned(), |p| p.name.clone()),
                    victim_team: vic.map_or(Team::Neutral, |p| p.team),
                    victim_pos: vic.filter(|p| p.has_pos).map(|p| p.pos),
                    weapon,
                    distance_m,
                    is_teamkill,
                });
            }
        }
        Opcode::Revive => {
            if let Some(ev) = events {
                let medic_id = r.read_u8()?;
                let revived_id = r.read_u8()?;
                let medic = state.players.get(&medic_id);
                let revived = state.players.get(&revived_id);
                ev.revives.push(ReviveEvent {
                    tick: current_tick,
                    medic_id,
                    medic_name: medic.map_or_else(|| "???".to_owned(), |p| p.name.clone()),
                    revived_id,
                    revived_name: revived.map_or_else(|| "???".to_owned(), |p| p.name.clone()),
                    team: medic.map_or(Team::Neutral, |p| p.team),
                    pos: medic.filter(|p| p.has_pos).map(|p| p.pos),
                });
            }
        }
        Opcode::Chat => {
            if let Some(ev) = events {
                let channel = ChatChannel::from_wire(r.read_u8()?);
                let player_id = r.read_u8()?;
                let text = r.read_cstr()?;
                let (speaker, team) = if channel.is_player_channel() {
                    match state.players.get(&player_id) {
                        Some(p) => (p.name.clone(), p.team),
                        None => ("Unknown Player".to_owned(), Team::Neutral),
                    }
                } else {
                    (String::new(), Team::Neutral)
                };
                ev.chats.push(ChatEvent {
                    tick: current_tick,
                    channel,
                    player_id,
                    speaker,
                    team,
                    text,
                });
            }
        }
        Opcode::KitAllocated => {
            if let Some(ev) = events {
                let player_id = r.read_u8()?;
                let kit_name = r.read_cstr()?;
                let (player_name, team) = match state.players.get(&player_id) {
                    Some(p) => (p.name.clone(), p.team),
                    None => ("Unknown Player!".to_owned(), Team::Neutral),
                };
                ev.kit_allocations.push(KitAllocationEvent {
                    tick: current_tick,
                    player_id,
                    player_name,
                    team,
                    kit_name,
                });
            }
        }
        Opcode::AdminError
        | Opcode::AdminMessage
        | Opcode::ServerDetails
        | Opcode::DodList
        | Opcode::Tick
        | Opcode::RoundEnd => {}
    }
    Ok(())
}

/// Correlates removed placed ordnance (mines, IEDs, C4, traps) with kill or vehicle destruction
/// events within ±2 seconds so the UI can distinguish detonations from clears/despawns.
fn correlate_placed_ordnance_detonations(events: &mut EventIndex, demo_time_per_tick: f32) {
    let window = (2.0 / demo_time_per_tick.max(0.05)).round().max(4.0) as usize;
    const BLAST_RADIUS_SQ: i64 = 45 * 45;

    let near_pos = |a: Vec3i16, b: Vec3i16| -> bool {
        let dx = i64::from(a.x) - i64::from(b.x);
        let dz = i64::from(a.z) - i64::from(b.z);
        dx * dx + dz * dz <= BLAST_RADIUS_SQ
    };

    for tr in &mut events.projectile_tracks {
        if !tr.is_placed_ordnance() {
            continue;
        }
        let Some(rem_t) = tr.removed_tick else {
            continue;
        };
        let lo = rem_t.saturating_sub(window);
        let hi = rem_t.saturating_add(window);
        let last_p = tr.last_pos();
        let tpl_low = tr.template.to_ascii_lowercase();
        let tpl_stem = tpl_low
            .strip_suffix("_timed_projectile")
            .or_else(|| tpl_low.strip_suffix("_sec_projectile"))
            .or_else(|| tpl_low.strip_suffix("_projectile"))
            .unwrap_or(&tpl_low);

        // 1. Check kills in [lo..=hi]
        let k_start = events.kills.partition_point(|k| k.tick < lo);
        let mut matched = false;
        for k in &events.kills[k_start..] {
            if k.tick > hi {
                break;
            }
            let same_owner = tr.owner_from_wire && k.attacker_id == tr.owner_player_id;
            let weap_low = k.weapon.to_ascii_lowercase();
            let same_weap = !tpl_stem.is_empty()
                && !weap_low.is_empty()
                && (weap_low == tpl_stem
                    || weap_low.starts_with(tpl_stem)
                    || tpl_stem.starts_with(&weap_low));
            let near_victim = k.victim_pos.is_some_and(|vp| near_pos(vp, last_p));
            if same_weap || (same_owner && near_victim) {
                matched = true;
                break;
            }
        }

        // 2. Check vehicle destructions in [lo..=hi]
        if !matched {
            let v_start = events.vehicles_destroyed.partition_point(|v| v.tick < lo);
            for vd in &events.vehicles_destroyed[v_start..] {
                if vd.tick > hi {
                    break;
                }
                let same_owner = tr.owner_from_wire
                    && vd.destroyer_known
                    && vd.destroyer_id == tr.owner_player_id;
                let near_veh = vd.vehicle_pos.is_some_and(|vp| near_pos(vp, last_p));
                if same_owner || near_veh {
                    matched = true;
                    break;
                }
            }
        }

        if matched {
            tr.detonated_tick = Some(rem_t);
        }
    }
}
