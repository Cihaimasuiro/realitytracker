//! Indexed match events (kills, revives, chats, kit allocations, vehicle destructions, flag caps, FOBs, bookmarks).

use crate::protocol::{ChatChannel, ProjectileType, Team};
use crate::state::Vec3i16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KillEvent {
    pub tick: usize,
    pub attacker_id: u8,
    pub attacker_name: String,
    pub attacker_team: Team,
    pub attacker_squad: u8,
    pub attacker_pos: Option<Vec3i16>,
    pub victim_id: u8,
    pub victim_name: String,
    pub victim_team: Team,
    pub victim_pos: Option<Vec3i16>,
    pub weapon: String,
    pub distance_m: Option<u32>,
    pub is_teamkill: bool,
}

impl KillEvent {
    /// `true` when the player killed themselves (self-kill / suicide / fall / own blast).
    #[must_use]
    pub const fn is_suicide(&self) -> bool {
        self.attacker_id == self.victim_id
    }

    /// `true` when meaningful weapon metadata is present (non-empty and not placeholder `"?"`).
    #[must_use]
    pub fn has_weapon(&self) -> bool {
        let w = self.weapon.trim();
        !w.is_empty() && w != "?"
    }
}

/// Tracked projectile flight path from spawn to impact/removal, supporting hover inspection,
/// launch-origin forensic trails, exact wire `player_id` attribution, and post-impact linger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectileTrack {
    /// Stable unique index within `EventIndex::projectile_tracks`.
    pub track_id: usize,
    /// Wire projectile ID from `PROJ_ADD (0x91)` (may be reused after `PROJ_REMOVE`).
    pub wire_id: u16,
    pub spawn_tick: usize,
    pub end_tick: usize,
    pub owner_player_id: u8,
    pub owner_name: String,
    /// `true` when `owner_player_id` matched a live player directly from wire `PROJ_ADD (0x91)`;
    /// `false` when inferred from proximity at `spawn_tick`.
    pub owner_from_wire: bool,
    pub team: Team,
    pub proj_type: ProjectileType,
    pub template: String,
    pub spawn_pos: Vec3i16,
    pub last_yaw: i16,
    /// Chronological `(tick, pos)` flight path samples (spawn point is always `samples[0]`).
    pub samples: Vec<(usize, Vec3i16)>,
}

impl ProjectileTrack {
    /// Returns the projectile's last known position on or before `tick`.
    #[must_use]
    pub fn position_at_tick(&self, tick: usize) -> Vec3i16 {
        let idx = self.samples.partition_point(|&(t, _)| t <= tick);
        if idx == 0 {
            self.spawn_pos
        } else {
            self.samples[idx - 1].1
        }
    }

    /// Returns the slice of trajectory samples recorded on or before `tick`.
    #[must_use]
    pub fn samples_up_to(&self, tick: usize) -> &[(usize, Vec3i16)] {
        let end = self.samples.partition_point(|&(t, _)| t <= tick);
        &self.samples[..end]
    }

    /// Horizontal + vertical 3D distance flown from launch origin up to `tick` (meters).
    #[must_use]
    pub fn distance_flown_m(&self, tick: usize) -> f32 {
        let p = self.position_at_tick(tick);
        let dx = f32::from(p.x) - f32::from(self.spawn_pos.x);
        let dy = f32::from(p.y) - f32::from(self.spawn_pos.y);
        let dz = f32::from(p.z) - f32::from(self.spawn_pos.z);
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    /// `true` if the projectile has already impacted/disappeared but is in its post-impact linger window.
    #[must_use]
    pub const fn is_lingering(&self, tick: usize) -> bool {
        tick > self.end_tick
    }
}

/// Aggregated combat forensics profile for a single player (used by the Selected Player card).
#[derive(Debug, Clone, Default)]
pub struct PlayerCombatProfile {
    pub kills: u32,
    pub deaths: u32,
    pub revives_given: u32,
    pub revives_received: u32,
    pub teamkills: u32,
    pub suicides: u32,
    /// Indices into `EventIndex::kills` involving this player (attacker or victim), chronologically sorted.
    pub kill_event_indices: Vec<usize>,
}

/// Snapshot row for the BF5/BF6 `Tab` Match Scoreboard modal.
#[derive(Debug, Clone)]
pub struct ScoreboardRow {
    pub player_id: u8,
    pub name: String,
    pub team: Team,
    pub squad: u8,
    pub is_squad_leader: bool,
    pub is_alive: bool,
    pub kit: String,
    pub kills: i16,
    pub deaths: i16,
    pub revives: u32,
    pub teamkills: u32,
    pub score: i16,
    pub ping: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviveEvent {
    pub tick: usize,
    pub medic_id: u8,
    pub medic_name: String,
    pub revived_id: u8,
    pub revived_name: String,
    pub team: Team,
    pub pos: Option<Vec3i16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEvent {
    pub tick: usize,
    pub channel: ChatChannel,
    pub player_id: u8,
    pub speaker: String,
    pub team: Team,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitAllocationEvent {
    pub tick: usize,
    pub player_id: u8,
    pub player_name: String,
    pub team: Team,
    pub kit_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehicleDestroyedEvent {
    pub tick: usize,
    pub vehicle_id: i16,
    pub vehicle_template: String,
    pub vehicle_team: Team,
    pub vehicle_pos: Option<Vec3i16>,
    pub destroyer_known: bool,
    pub destroyer_id: u8,
    pub destroyer_name: String,
    pub destroyer_team: Team,
    pub destroyer_pos: Option<Vec3i16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagCaptureEvent {
    pub tick: usize,
    pub flag_id: i16,
    pub old_team: Team,
    pub new_team: Team,
    pub pos: Option<Vec3i16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FobEvent {
    pub tick: usize,
    pub fob_id: i32,
    pub team: Team,
    pub pos: Vec3i16,
    /// `true` when constructed, `false` when removed/destroyed.
    pub added: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub tick: usize,
    pub comment: String,
}

/// Pre-indexed chronological event tables built once during initial parse.
#[derive(Debug, Clone, Default)]
pub struct EventIndex {
    pub kills: Vec<KillEvent>,
    pub revives: Vec<ReviveEvent>,
    pub chats: Vec<ChatEvent>,
    pub kit_allocations: Vec<KitAllocationEvent>,
    pub vehicles_destroyed: Vec<VehicleDestroyedEvent>,
    pub flag_captures: Vec<FlagCaptureEvent>,
    pub fob_events: Vec<FobEvent>,
    pub bookmarks: Vec<Bookmark>,
    pub projectile_tracks: Vec<ProjectileTrack>,
}

impl EventIndex {
    /// Returns the slice of kills that occurred on or before `tick`.
    #[must_use]
    pub fn kills_up_to(&self, tick: usize) -> &[KillEvent] {
        let end = self.kills.partition_point(|e| e.tick <= tick);
        &self.kills[..end]
    }

    /// Returns kills currently visible as fading kill lines at `tick` (within `fade_ticks`).
    #[must_use]
    pub fn active_kill_lines(&self, tick: usize, fade_ticks: usize) -> &[KillEvent] {
        let min_tick = tick.saturating_sub(fade_ticks);
        let start = self.kills.partition_point(|e| e.tick < min_tick);
        let end = self.kills.partition_point(|e| e.tick <= tick);
        &self.kills[start..end]
    }

    /// Returns the slice of chat messages sent on or before `tick`.
    #[must_use]
    pub fn chats_up_to(&self, tick: usize) -> &[ChatEvent] {
        let end = self.chats.partition_point(|e| e.tick <= tick);
        &self.chats[..end]
    }

    /// Returns the slice of revives on or before `tick`.
    #[must_use]
    pub fn revives_up_to(&self, tick: usize) -> &[ReviveEvent] {
        let end = self.revives.partition_point(|e| e.tick <= tick);
        &self.revives[..end]
    }

    /// Returns the slice of vehicle destructions on or before `tick`.
    #[must_use]
    pub fn vehicles_destroyed_up_to(&self, tick: usize) -> &[VehicleDestroyedEvent] {
        let end = self.vehicles_destroyed.partition_point(|e| e.tick <= tick);
        &self.vehicles_destroyed[..end]
    }

    /// Returns the slice of flag capture/neutralization events on or before `tick`.
    #[must_use]
    pub fn flag_captures_up_to(&self, tick: usize) -> &[FlagCaptureEvent] {
        let end = self.flag_captures.partition_point(|e| e.tick <= tick);
        &self.flag_captures[..end]
    }

    /// Case-insensitive substring search across kill attacker, victim, and weapon.
    #[must_use]
    pub fn search_kills(&self, query: &str) -> Vec<&KillEvent> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.kills.iter().collect();
        }
        self.kills
            .iter()
            .filter(|k| {
                k.attacker_name.to_ascii_lowercase().contains(&q)
                    || k.victim_name.to_ascii_lowercase().contains(&q)
                    || k.weapon.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    /// Case-insensitive substring search across chat speaker and text.
    #[must_use]
    pub fn search_chats(&self, query: &str) -> Vec<&ChatEvent> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.chats.iter().collect();
        }
        self.chats
            .iter()
            .filter(|c| {
                c.speaker.to_ascii_lowercase().contains(&q)
                    || c.text.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    /// Inserts a bookmark maintaining chronological tick order.
    pub fn add_bookmark(&mut self, tick: usize, comment: String) {
        let pos = self.bookmarks.partition_point(|b| b.tick <= tick);
        self.bookmarks.insert(pos, Bookmark { tick, comment });
    }

    pub fn remove_bookmark(&mut self, index: usize) -> Option<Bookmark> {
        if index < self.bookmarks.len() {
            Some(self.bookmarks.remove(index))
        } else {
            None
        }
    }

    /// Returns all projectile tracks active at `tick` OR within `linger_ticks` after impact/removal.
    #[must_use]
    pub fn visible_projectiles(&self, tick: usize, linger_ticks: usize) -> Vec<&ProjectileTrack> {
        let end = self
            .projectile_tracks
            .partition_point(|tr| tr.spawn_tick <= tick);
        self.projectile_tracks[..end]
            .iter()
            .filter(|tr| tick <= tr.end_tick.saturating_add(linger_ticks))
            .collect()
    }

    /// Computes a player's combat profile (kills, deaths, revives, TKs, suicides, and kill/death indices).
    #[must_use]
    pub fn player_combat_profile(
        &self,
        player_id: u8,
        up_to_tick: Option<usize>,
    ) -> PlayerCombatProfile {
        let mut prof = PlayerCombatProfile::default();
        let max_tick = up_to_tick.unwrap_or(usize::MAX);
        for (idx, k) in self.kills.iter().enumerate() {
            if k.tick > max_tick {
                break;
            }
            let is_atk = k.attacker_id == player_id;
            let is_vic = k.victim_id == player_id;
            if !is_atk && !is_vic {
                continue;
            }
            prof.kill_event_indices.push(idx);
            if k.is_suicide() {
                prof.suicides += 1;
                prof.deaths += 1;
            } else if is_atk {
                if k.is_teamkill {
                    prof.teamkills += 1;
                } else {
                    prof.kills += 1;
                }
            } else if is_vic {
                prof.deaths += 1;
            }
        }
        for r in &self.revives {
            if r.tick > max_tick {
                break;
            }
            if r.medic_id == player_id {
                prof.revives_given += 1;
            }
            if r.revived_id == player_id {
                prof.revives_received += 1;
            }
        }
        prof
    }

    /// Rough heap footprint estimate for benchmark reporting.
    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        let mut total = std::mem::size_of::<Self>();
        for k in &self.kills {
            total += std::mem::size_of::<KillEvent>()
                + k.attacker_name.capacity()
                + k.victim_name.capacity()
                + k.weapon.capacity();
        }
        for r in &self.revives {
            total += std::mem::size_of::<ReviveEvent>()
                + r.medic_name.capacity()
                + r.revived_name.capacity();
        }
        for c in &self.chats {
            total += std::mem::size_of::<ChatEvent>() + c.speaker.capacity() + c.text.capacity();
        }
        for k in &self.kit_allocations {
            total += std::mem::size_of::<KitAllocationEvent>()
                + k.player_name.capacity()
                + k.kit_name.capacity();
        }
        for v in &self.vehicles_destroyed {
            total += std::mem::size_of::<VehicleDestroyedEvent>()
                + v.vehicle_template.capacity()
                + v.destroyer_name.capacity();
        }
        total += self.flag_captures.capacity() * std::mem::size_of::<FlagCaptureEvent>();
        total += self.fob_events.capacity() * std::mem::size_of::<FobEvent>();
        for b in &self.bookmarks {
            total += std::mem::size_of::<Bookmark>() + b.comment.capacity();
        }
        for pr in &self.projectile_tracks {
            total += std::mem::size_of::<ProjectileTrack>()
                + pr.owner_name.capacity()
                + pr.template.capacity()
                + pr.samples.capacity() * std::mem::size_of::<(usize, Vec3i16)>();
        }
        total
    }
}
