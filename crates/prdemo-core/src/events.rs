//! Indexed match events (kills, revives, chats, kit allocations, vehicle destructions, flag caps, FOBs, bookmarks).

use crate::protocol::{ChatChannel, Team};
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
        total
    }
}
