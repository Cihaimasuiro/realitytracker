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

/// High-level battlefield ordnance classification splitting **Placed Ordnance**
/// (mines, IEDs, C4, claymores, grenade traps) from **Flying Projectiles**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrdnanceClass {
    Ied,
    AtMine,
    ApMineOrTrap,
    C4Explosive,
    Missile,
    Rocket,
    Mortar,
    Shell,
    Bomb,
    Grenade,
    Smoke,
    Other,
}

impl OrdnanceClass {
    /// Classifies a `PROJ_ADD (0x91)` entity using its `.tweak` template name first so coarse
    /// Protocol v3 `ProjectileType` buckets (e.g. `MineVictimAp` for an IED) never override
    /// specific PR:BF2 ordnance identities.
    #[must_use]
    pub fn classify(template: &str, proj_type: ProjectileType) -> Self {
        let lower = template.trim().to_ascii_lowercase();
        if !lower.is_empty() {
            // 1. IEDs & car bombs first (catches `insrg_watercontainer_ied_projectile`,
            //    `insrg_mine_ied_projectile`, `insrg_mortar_ied_projectile`, `c4_carbomber_projectile`).
            if lower.contains("_ied")
                || lower.starts_with("ied_")
                || lower.contains("carbomber")
                || lower.contains("carbomb")
            {
                return Self::Ied;
            }
            // 2. Anti-tank mines
            if lower.contains("at_mine")
                || lower.contains("atmine")
                || lower.contains("tm62")
                || lower.contains("tm35")
                || lower.contains("m15_mine")
                || lower.contains("tellermine")
                || lower.contains("_slam")
            {
                return Self::AtMine;
            }
            // 3. Anti-personnel mines, claymores & tripwire traps
            if lower.contains("claymore")
                || lower.contains("ap_mine")
                || lower.contains("apmine")
                || lower.contains("smine")
                || lower.contains("s_mine")
                || lower.contains("betty")
                || lower.contains("mon50")
                || lower.contains("pomz")
                || lower.contains("_trap")
            {
                return Self::ApMineOrTrap;
            }
            // 4. Placed C4 / satchel / TNT charges
            if lower.contains("c4")
                || lower.contains("satchel")
                || lower.contains("tnt")
                || lower.contains("smallexplosives")
                || lower.contains("explosives")
                || lower.contains("demolition")
            {
                return Self::C4Explosive;
            }
            // 5. Flying munitions (explicit template checks)
            if lower.contains("mortar") {
                return Self::Mortar;
            }
            if lower.contains("bomb")
                || lower.contains("jdam")
                || lower.contains("gbu")
                || lower.contains("mk82")
                || lower.contains("fab_")
            {
                return Self::Bomb;
            }
            if lower.contains("atgm")
                || lower.contains("tow")
                || lower.contains("milan")
                || lower.contains("kornet")
                || lower.contains("javelin")
                || lower.contains("hellfire")
                || lower.contains("stinger")
                || lower.contains("igla")
                || lower.contains("strela")
                || lower.contains("aim9")
                || lower.contains("maverick")
                || lower.contains("sam_")
            {
                return Self::Missile;
            }
            if lower.contains("rpg")
                || lower.contains("at4")
                || lower.contains("smaw")
                || lower.contains("carl")
                || lower.contains("hydra")
                || lower.contains("rocket")
                || lower.contains("m72")
            {
                return Self::Rocket;
            }
            if lower.contains("smoke") || lower.contains("signal") {
                return Self::Smoke;
            }
            if lower.contains("hgr_")
                || lower.contains("grenade")
                || lower.contains("frag")
                || lower.contains("m67")
                || lower.contains("rgd")
                || lower.contains("m203")
                || lower.contains("gp25")
            {
                return Self::Grenade;
            }
            if lower.contains("shell")
                || lower.contains("apfsds")
                || lower.contains("sabot")
                || lower.contains("120mm")
                || lower.contains("125mm")
            {
                return Self::Shell;
            }
        }

        // Fallback to Protocol v3 `ProjectileType` wire bucket
        match proj_type {
            ProjectileType::MineVictimAt | ProjectileType::MineRemoteAt => Self::AtMine,
            ProjectileType::MineVictimAp | ProjectileType::MineRemoteAp => Self::ApMineOrTrap,
            ProjectileType::C4Small | ProjectileType::C4Large => Self::C4Explosive,
            ProjectileType::Atgm | ProjectileType::Aa => Self::Missile,
            ProjectileType::AtLight | ProjectileType::AtHeavy => Self::Rocket,
            ProjectileType::Mortar => Self::Mortar,
            ProjectileType::TankShell => Self::Shell,
            ProjectileType::Grenadier | ProjectileType::GrenadeFrag => Self::Grenade,
            ProjectileType::Smoke | ProjectileType::SmokeIr => Self::Smoke,
            ProjectileType::Unknown | ProjectileType::Other(_) => Self::Other,
        }
    }

    /// `true` for placed explosives/traps (IEDs, AT mines, AP mines/claymores/traps, C4).
    #[must_use]
    pub const fn is_placed_ordnance(self) -> bool {
        matches!(
            self,
            Self::Ied | Self::AtMine | Self::ApMineOrTrap | Self::C4Explosive
        )
    }

    /// Short uppercase tactical badge label.
    #[must_use]
    pub const fn category_tag(self) -> &'static str {
        match self {
            Self::Ied => "IED",
            Self::AtMine => "AT MINE",
            Self::ApMineOrTrap => "AP MINE",
            Self::C4Explosive => "C4",
            Self::Missile => "MISSILE",
            Self::Rocket => "ROCKET",
            Self::Mortar => "MORTAR",
            Self::Shell => "SHELL",
            Self::Bomb => "BOMB",
            Self::Grenade => "GRENADE",
            Self::Smoke => "SMOKE",
            Self::Other => "ORDNANCE",
        }
    }

    /// Preferred HD atlas sprite key for distinct map rendering.
    #[must_use]
    pub const fn icon_name(self, proj_type: ProjectileType) -> Option<&'static str> {
        match self {
            Self::Ied => Some("proj_mineapremote"),
            Self::AtMine => Some(match proj_type {
                ProjectileType::MineRemoteAt => "proj_mineatremote",
                _ => "proj_mineat",
            }),
            Self::ApMineOrTrap => Some("proj_mineap"),
            Self::C4Explosive => Some(match proj_type {
                ProjectileType::C4Large => "proj_c4satchel",
                _ => "proj_c4",
            }),
            _ => proj_type.icon_name(),
        }
    }

    /// Whether the map icon should rotate to face projectile yaw (false for placed explosives).
    #[must_use]
    pub const fn should_rotate(self, proj_type: ProjectileType) -> bool {
        if self.is_placed_ordnance() {
            false
        } else {
            proj_type.should_rotate()
        }
    }
}

/// Formats an armed duration cleanly as `"22m 33s"`, `"45s"`, or `"1h 04m 12s"`.
#[must_use]
pub fn format_armed_duration(secs: f32) -> String {
    let total = secs.max(0.0).floor() as u32;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}h {m:02}m {s:02}s")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

/// Tracked projectile or placed-ordnance lifecycle from spawn/placement to impact/detonation/removal,
/// supporting hover inspection, launch-origin forensic trails, exact wire `player_id` attribution,
/// and placed-ordnance armed/detonation forensics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectileTrack {
    /// Stable unique index within `EventIndex::projectile_tracks`.
    pub track_id: usize,
    /// Wire projectile ID from `PROJ_ADD (0x91)` (may be reused after `PROJ_REMOVE`).
    pub wire_id: u16,
    pub spawn_tick: usize,
    pub end_tick: usize,
    /// Tick when `PROJ_REMOVE` removed this entity (`None` if still active at end of match).
    pub removed_tick: Option<usize>,
    /// Tick when placed ordnance removal correlated with a kill or vehicle destruction within ~2s.
    pub detonated_tick: Option<usize>,
    pub owner_player_id: u8,
    pub owner_name: String,
    /// `true` when `owner_player_id` matched a live player directly from wire `PROJ_ADD (0x91)`;
    /// `false` when inferred from proximity at `spawn_tick`.
    pub owner_from_wire: bool,
    pub team: Team,
    pub proj_type: ProjectileType,
    pub ordnance_class: OrdnanceClass,
    pub template: String,
    pub spawn_pos: Vec3i16,
    pub last_yaw: i16,
    /// Chronological `(tick, pos)` path samples (spawn/placement point is always `samples[0]`).
    pub samples: Vec<(usize, Vec3i16)>,
}

impl ProjectileTrack {
    /// Semantic alias for `spawn_tick` on placed ordnance (mines, IEDs, C4, traps).
    #[must_use]
    pub const fn placed_tick(&self) -> usize {
        self.spawn_tick
    }

    /// `true` for placed explosives/traps (IED, AT Mine, AP Mine / Trap, C4).
    #[must_use]
    pub const fn is_placed_ordnance(&self) -> bool {
        self.ordnance_class.is_placed_ordnance()
    }

    /// Returns the last recorded position in the track.
    #[must_use]
    pub fn last_pos(&self) -> Vec3i16 {
        self.samples.last().map_or(self.spawn_pos, |&(_, p)| p)
    }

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

    /// Horizontal + vertical 3D distance flown/moved from origin up to `tick` (meters).
    #[must_use]
    pub fn distance_flown_m(&self, tick: usize) -> f32 {
        let p = self.position_at_tick(tick);
        let dx = f32::from(p.x) - f32::from(self.spawn_pos.x);
        let dy = f32::from(p.y) - f32::from(self.spawn_pos.y);
        let dz = f32::from(p.z) - f32::from(self.spawn_pos.z);
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    /// `true` if the entity actually displaced more than `threshold_m` meters by `tick`
    /// (suppresses trails for stationary mines/IEDs while keeping paths for moving bomb cars).
    #[must_use]
    pub fn moved_beyond_m(&self, tick: usize, threshold_m: f32) -> bool {
        self.distance_flown_m(tick) > threshold_m
    }

    /// Seconds the placed ordnance has been armed up to `current_tick` (capped at `removed_tick`).
    #[must_use]
    pub fn armed_duration_secs(&self, current_tick: usize, sec_per_tick: f32) -> f32 {
        let clamped_end = self
            .removed_tick
            .map_or(current_tick, |rem| current_tick.min(rem));
        let dt = clamped_end.saturating_sub(self.spawn_tick);
        dt as f32 * sec_per_tick.max(0.0)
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

    /// Returns all placed explosives/traps (mines, IEDs, C4, claymores) currently armed at `tick`.
    #[must_use]
    pub fn active_placed_ordnance(&self, tick: usize) -> Vec<&ProjectileTrack> {
        let end = self
            .projectile_tracks
            .partition_point(|tr| tr.spawn_tick <= tick);
        self.projectile_tracks[..end]
            .iter()
            .filter(|tr| tr.is_placed_ordnance() && tr.removed_tick.is_none_or(|rem| tick < rem))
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
