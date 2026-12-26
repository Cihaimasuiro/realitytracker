//! Protocol v3 opcodes, bitmask flags, typed enums, header structures, and frame slicing.

use crate::catalog::lookup_map_size_km;
use crate::diagnostics::{Diagnostic, ParseReport};
use crate::wire::{ByteReader, ParseError};

/// Wire protocol version verified against PR:BF2 v1.9.0.1 `realitytracker.pyc`.
pub const PROTOCOL_VERSION: i32 = 3;

/// Wire team identifier matching BF2 / PR:BF2 engine convention.
///
/// **Important:** On the wire, `1` is always OPFOR (Red) and `2` is always BLUFOR (Blue),
/// regardless of inverted Python variable names inside `realitytracker.py`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Team {
    #[default]
    Neutral = 0,
    Opfor = 1,
    Blufor = 2,
}

impl Team {
    #[must_use]
    pub const fn from_wire(v: u8) -> Self {
        match v {
            1 => Self::Opfor,
            2 => Self::Blufor,
            _ => Self::Neutral,
        }
    }

    #[must_use]
    pub const fn as_wire(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Neutral => "NEUTRAL",
            Self::Opfor => "OPFOR",
            Self::Blufor => "BLUFOR",
        }
    }
}

/// Decodes a packed `teamsquad` byte (`(team - 1) * 128 + squad`) used in rallies, squad names, and SL orders.
#[must_use]
pub const fn decode_team_squad(byte: u8) -> (Team, u8) {
    let team = if byte >= 128 {
        Team::Blufor
    } else {
        Team::Opfor
    };
    let squad = byte & 0x7F;
    (team, squad)
}

/// All 33 `.PRdemo` Protocol v3 message opcodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Opcode {
    ServerDetails = 0x00,
    DodList = 0x01,

    PlayerUpdate = 0x10,
    PlayerAdd = 0x11,
    PlayerRemove = 0x12,

    VehicleUpdate = 0x20,
    VehicleAdd = 0x21,
    VehicleDestroyed = 0x22,

    FobAdd = 0x30,
    FobRemove = 0x31,

    FlagUpdate = 0x40,
    FlagList = 0x41,

    Kill = 0x50,
    Chat = 0x51,
    TicketsTeam1 = 0x52,
    TicketsTeam2 = 0x53,

    RallyAdd = 0x60,
    RallyRemove = 0x61,

    CacheAdd = 0x70,
    CacheRemove = 0x71,
    CacheReveal = 0x72,
    IntelChange = 0x73,

    MarkerAdd = 0x80,
    MarkerRemove = 0x81,

    ProjUpdate = 0x90,
    ProjAdd = 0x91,
    ProjRemove = 0x92,

    Revive = 0xA0,
    KitAllocated = 0xA1,
    SquadName = 0xA2,
    SlOrders = 0xA3,

    RoundEnd = 0xF0,
    Tick = 0xF1,

    AdminError = 0xFD,
    AdminMessage = 0xFE,
}

impl Opcode {
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0x00 => Some(Self::ServerDetails),
            0x01 => Some(Self::DodList),
            0x10 => Some(Self::PlayerUpdate),
            0x11 => Some(Self::PlayerAdd),
            0x12 => Some(Self::PlayerRemove),
            0x20 => Some(Self::VehicleUpdate),
            0x21 => Some(Self::VehicleAdd),
            0x22 => Some(Self::VehicleDestroyed),
            0x30 => Some(Self::FobAdd),
            0x31 => Some(Self::FobRemove),
            0x40 => Some(Self::FlagUpdate),
            0x41 => Some(Self::FlagList),
            0x50 => Some(Self::Kill),
            0x51 => Some(Self::Chat),
            0x52 => Some(Self::TicketsTeam1),
            0x53 => Some(Self::TicketsTeam2),
            0x60 => Some(Self::RallyAdd),
            0x61 => Some(Self::RallyRemove),
            0x70 => Some(Self::CacheAdd),
            0x71 => Some(Self::CacheRemove),
            0x72 => Some(Self::CacheReveal),
            0x73 => Some(Self::IntelChange),
            0x80 => Some(Self::MarkerAdd),
            0x81 => Some(Self::MarkerRemove),
            0x90 => Some(Self::ProjUpdate),
            0x91 => Some(Self::ProjAdd),
            0x92 => Some(Self::ProjRemove),
            0xA0 => Some(Self::Revive),
            0xA1 => Some(Self::KitAllocated),
            0xA2 => Some(Self::SquadName),
            0xA3 => Some(Self::SlOrders),
            0xF0 => Some(Self::RoundEnd),
            0xF1 => Some(Self::Tick),
            0xFD => Some(Self::AdminError),
            0xFE => Some(Self::AdminMessage),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Bitmask flags for `PLAYER_UPDATE (0x10)`.
///
/// **Wire invariant:** Bits `0x0080` (bit 7) and `0x0400` (bit 10) are unused and carry **0 bytes**
/// even when `Player.getCurrentState()` sets `ALL = 0xFFFF`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerUpdateFlags(pub u16);

impl PlayerUpdateFlags {
    pub const TEAM: u16 = 1 << 0;
    pub const SQUAD: u16 = 1 << 1;
    pub const VEHICLE: u16 = 1 << 2;
    pub const HEALTH: u16 = 1 << 3;
    pub const SCORE: u16 = 1 << 4;
    pub const TEAMWORK_SCORE: u16 = 1 << 5;
    pub const KILLS: u16 = 1 << 6;
    /// Unused reserved bit (0 bytes on wire even in `0xFFFF` snapshots).
    pub const UNUSED_BIT_7: u16 = 1 << 7;
    pub const DEATHS: u16 = 1 << 8;
    pub const PING: u16 = 1 << 9;
    /// Unused reserved bit (0 bytes on wire even in `0xFFFF` snapshots).
    pub const UNUSED_BIT_10: u16 = 1 << 10;
    pub const IS_ALIVE: u16 = 1 << 11;
    pub const IS_JOINING: u16 = 1 << 12;
    pub const POSITION: u16 = 1 << 13;
    pub const ROTATION: u16 = 1 << 14;
    pub const KIT: u16 = 1 << 15;
    pub const ALL: u16 = 0xFFFF;

    #[must_use]
    pub const fn contains(self, mask: u16) -> bool {
        (self.0 & mask) != 0
    }
}

/// Bitmask flags for `VEHICLE_UPDATE (0x20)`.
/// Upper bits `0xF0` are unused and carry 0 bytes even in `0xFF` snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehicleUpdateFlags(pub u8);

impl VehicleUpdateFlags {
    pub const TEAM: u8 = 0x01;
    pub const POSITION: u8 = 0x02;
    pub const ROTATION: u8 = 0x04;
    pub const HEALTH: u8 = 0x08;
    pub const ALL: u8 = 0xFF;

    #[must_use]
    pub const fn contains(self, mask: u8) -> bool {
        (self.0 & mask) != 0
    }
}

/// Seat role reported in `PLAYER_UPDATE` when `vehicle_id >= 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VehicleSeatSlot {
    #[default]
    Driver,
    Gunner,
    Passenger,
    Other(u8),
}

impl VehicleSeatSlot {
    #[must_use]
    pub const fn from_wire(v: u8) -> Self {
        match v {
            0 => Self::Driver,
            1 => Self::Gunner,
            2 => Self::Passenger,
            other => Self::Other(other),
        }
    }

    #[must_use]
    pub const fn as_wire(self) -> u8 {
        match self {
            Self::Driver => 0,
            Self::Gunner => 1,
            Self::Passenger => 2,
            Self::Other(v) => v,
        }
    }
}

/// Decoded chat channel for `CHAT (0x51)` (fixes legacy JS mislabeling `0x35` as Team 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatChannel {
    All,
    Team(Team),
    Squad { team: Team, squad: u8 },
    Server,
    Response,
    AdminAlert,
    ServerMessage,
    ServerTeam1Message,
    ServerTeam2Message,
    Unknown(u8),
}

impl ChatChannel {
    #[must_use]
    pub const fn from_wire(raw: u8) -> Self {
        match raw {
            0x00 => Self::All,
            0x10 => Self::Team(Team::Opfor),
            0x11..=0x1F => Self::Squad {
                team: Team::Opfor,
                squad: raw & 0x0F,
            },
            0x20 => Self::Team(Team::Blufor),
            0x21..=0x2F => Self::Squad {
                team: Team::Blufor,
                squad: raw & 0x0F,
            },
            0x30 => Self::Server,
            0x31 => Self::Response,
            0x32 => Self::AdminAlert,
            0x33 => Self::ServerMessage,
            0x34 => Self::ServerTeam1Message,
            0x35 => Self::ServerTeam2Message,
            other => Self::Unknown(other),
        }
    }

    #[must_use]
    pub const fn as_wire(self) -> u8 {
        match self {
            Self::All => 0x00,
            Self::Team(Team::Opfor) => 0x10,
            Self::Team(Team::Blufor) => 0x20,
            Self::Team(Team::Neutral) => 0x00,
            Self::Squad { team, squad } => (team.as_wire() << 4) | (squad & 0x0F),
            Self::Server => 0x30,
            Self::Response => 0x31,
            Self::AdminAlert => 0x32,
            Self::ServerMessage => 0x33,
            Self::ServerTeam1Message => 0x34,
            Self::ServerTeam2Message => 0x35,
            Self::Unknown(v) => v,
        }
    }

    #[must_use]
    pub const fn is_player_channel(self) -> bool {
        self.as_wire() < 0x30
    }

    #[must_use]
    pub fn display_label(self) -> String {
        match self {
            Self::All => "All Chat".to_owned(),
            Self::Team(Team::Opfor) => "T1 Team".to_owned(),
            Self::Team(Team::Blufor) => "T2 Team".to_owned(),
            Self::Team(Team::Neutral) => "Team".to_owned(),
            Self::Squad { team, squad } => format!("T{} Squad {}", team.as_wire(), squad),
            Self::Server => "Server".to_owned(),
            Self::Response => "Response".to_owned(),
            Self::AdminAlert => "AdminAlert".to_owned(),
            Self::ServerMessage => "Server Message".to_owned(),
            Self::ServerTeam1Message => "Server Team1 Message".to_owned(),
            Self::ServerTeam2Message => "Server Team2 Message".to_owned(),
            Self::Unknown(v) => format!("Channel 0x{v:02X}"),
        }
    }
}

/// Projectile classification from `realityconstants.pyc` (`PROJ_ADD (0x91)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectileType {
    Unknown,
    MineVictimAt,
    MineVictimAp,
    MineRemoteAt,
    MineRemoteAp,
    C4Small,
    C4Large,
    AtLight,
    AtHeavy,
    Atgm,
    Aa,
    Grenadier,
    Mortar,
    GrenadeFrag,
    Smoke,
    TankShell,
    SmokeIr,
    Other(u8),
}

impl ProjectileType {
    #[must_use]
    pub const fn from_wire(v: u8) -> Self {
        match v {
            0 => Self::Unknown,
            1 => Self::MineVictimAt,
            2 => Self::MineVictimAp,
            3 => Self::MineRemoteAt,
            4 => Self::MineRemoteAp,
            5 => Self::C4Small,
            6 => Self::C4Large,
            32 => Self::AtLight,
            33 => Self::AtHeavy,
            34 => Self::Atgm,
            35 => Self::Aa,
            36 => Self::Grenadier,
            37 => Self::Mortar,
            38 => Self::GrenadeFrag,
            39 => Self::Smoke,
            40 => Self::TankShell,
            41 => Self::SmokeIr,
            other => Self::Other(other),
        }
    }

    #[must_use]
    pub const fn as_wire(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::MineVictimAt => 1,
            Self::MineVictimAp => 2,
            Self::MineRemoteAt => 3,
            Self::MineRemoteAp => 4,
            Self::C4Small => 5,
            Self::C4Large => 6,
            Self::AtLight => 32,
            Self::AtHeavy => 33,
            Self::Atgm => 34,
            Self::Aa => 35,
            Self::Grenadier => 36,
            Self::Mortar => 37,
            Self::GrenadeFrag => 38,
            Self::Smoke => 39,
            Self::TankShell => 40,
            Self::SmokeIr => 41,
            Self::Other(v) => v,
        }
    }

    #[must_use]
    pub const fn icon_name(self) -> Option<&'static str> {
        match self {
            Self::MineVictimAt => Some("proj_mineat"),
            Self::MineVictimAp | Self::MineRemoteAp => Some("proj_mineap"),
            Self::MineRemoteAt => Some("proj_mineatremote"),
            Self::C4Small => Some("proj_c4"),
            Self::C4Large => Some("proj_c4satchel"),
            Self::AtLight => Some("proj_lat"),
            Self::AtHeavy => Some("proj_hat"),
            Self::Atgm => Some("proj_tow"),
            Self::Aa => Some("proj_aa"),
            Self::Grenadier => Some("proj_grenadier"),
            Self::Mortar => Some("proj_mortar"),
            Self::GrenadeFrag => Some("proj_frag"),
            Self::Smoke | Self::SmokeIr => Some("proj_smoke"),
            Self::Unknown | Self::TankShell | Self::Other(_) => None,
        }
    }

    #[must_use]
    pub const fn should_rotate(self) -> bool {
        matches!(
            self,
            Self::AtLight
                | Self::AtHeavy
                | Self::Atgm
                | Self::Aa
                | Self::Grenadier
                | Self::Mortar
                | Self::TankShell
        )
    }

    #[must_use]
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Unknown => "Projectile",
            Self::MineVictimAt => "AT Mine",
            Self::MineVictimAp => "AP Mine",
            Self::MineRemoteAt => "Remote AT Mine",
            Self::MineRemoteAp => "Claymore / AP Mine",
            Self::C4Small => "C4 Charge",
            Self::C4Large => "Satchel / IED",
            Self::AtLight => "Light AT Rocket",
            Self::AtHeavy => "Heavy AT Rocket",
            Self::Atgm => "ATGM Missile",
            Self::Aa => "AA / SAM Missile",
            Self::Grenadier => "40mm Grenade",
            Self::Mortar => "Mortar Shell",
            Self::GrenadeFrag => "Frag Grenade",
            Self::Smoke => "Smoke Grenade",
            Self::TankShell => "Tank / Cannon Shell",
            Self::SmokeIr => "IR Smoke",
            Self::Other(_) => "Projectile",
        }
    }

    /// `true` for flying ordnance (missiles, rockets, shells, mortars, grenades) that draw flight trails.
    #[must_use]
    pub const fn is_flight_ordnance(self) -> bool {
        matches!(
            self,
            Self::AtLight
                | Self::AtHeavy
                | Self::Atgm
                | Self::Aa
                | Self::Grenadier
                | Self::Mortar
                | Self::GrenadeFrag
                | Self::TankShell
                | Self::Unknown
                | Self::Other(_)
        )
    }
}

/// Squad Leader map order type (`SLORDERS (0xA3)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlOrderType {
    None,
    Move,
    Target,
    Defend,
    Build,
    Destroy,
    Observe,
    Unknown(i8),
}

impl SlOrderType {
    #[must_use]
    pub const fn from_wire(v: i8) -> Self {
        match v {
            -1 => Self::None,
            4 => Self::Move,
            5 => Self::Target,
            6 => Self::Defend,
            7 => Self::Build,
            8 => Self::Destroy,
            9 => Self::Observe,
            other => Self::Unknown(other),
        }
    }

    #[must_use]
    pub const fn as_wire(self) -> i8 {
        match self {
            Self::None => -1,
            Self::Move => 4,
            Self::Target => 5,
            Self::Defend => 6,
            Self::Build => 7,
            Self::Destroy => 8,
            Self::Observe => 9,
            Self::Unknown(v) => v,
        }
    }
}

/// Parsed `[PR vX.Y.Z.W]` version tag extracted from `server_name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrVersion {
    pub mod_name: String,
    pub major: u16,
    pub minor: u16,
    pub revision: u16,
    pub hotfix: u16,
}

impl PrVersion {
    #[must_use]
    pub fn parse_from_server_name(server_name: &str) -> Option<Self> {
        let rest = server_name.strip_prefix('[')?;
        let end = rest.find(']')?;
        let inside = &rest[..end];
        let mut parts = inside.split('.');
        let first = parts.next()?;
        let mut mod_major = first.split_whitespace();
        let mod_name = mod_major.next()?.to_owned();
        let major_str = mod_major.next()?.trim_start_matches(['v', 'V']);
        let major = major_str.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let revision = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let hotfix = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        Some(Self {
            mod_name,
            major,
            minor,
            revision,
            hotfix,
        })
    }
}

/// Parsed `SERVERDETAILS (0x00)` match header.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerDetails {
    pub protocol_version: i32,
    pub demo_time_per_tick: f32,
    pub ip_port: String,
    pub server_name: String,
    pub pr_version: Option<PrVersion>,
    pub gunner_rotation_supported: bool,
    pub max_players: u8,
    pub round_length: u16,
    pub briefing_time: u16,
    pub map_name: String,
    pub gamemode: String,
    pub layer: u8,
    /// Team 1 (OPFOR) faction code (e.g. `"MEC"`, `"RU"`, `"TALIBAN"`).
    pub opfor_team: String,
    /// Team 2 (BLUFOR) faction code (e.g. `"US"`, `"USA"`, `"GB"`, `"CH"`).
    pub blufor_team: String,
    /// Round start Unix timestamp (seconds, unsigned `u32` — fixes legacy JS Y2038 bug).
    pub start_time: u32,
    pub initial_tickets_opfor: u16,
    pub initial_tickets_blufor: u16,
    /// Map world extent in km (`0.5`, `1.0`, `2.0`, `4.0`, `8.0`).
    pub map_size_km: f32,
    /// `true` if `map_size_km` came directly from the post-Oct-2018 binary header.
    pub map_size_from_header: bool,
}

impl ServerDetails {
    pub fn parse(payload: &[u8], report: &mut ParseReport) -> Result<Self, ParseError> {
        let mut r = ByteReader::new(payload);
        let protocol_version = r.read_i32()?;
        if protocol_version != PROTOCOL_VERSION {
            report.warnings.push(Diagnostic::UnexpectedProtocolVersion {
                expected: PROTOCOL_VERSION,
                found: protocol_version,
            });
        }
        let demo_time_per_tick = r.read_f32()?;
        let ip_port = r.read_cstr()?;
        let server_name = r.read_cstr()?;
        let pr_version = PrVersion::parse_from_server_name(&server_name);
        let gunner_rotation_supported = match &pr_version {
            Some(v) => v.major > 1 || (v.major == 1 && v.minor >= 4),
            None => true,
        };
        let max_players = r.read_u8()?;
        let round_length = r.read_u16()?;
        let briefing_time = r.read_u16()?;
        let map_name = r.read_cstr()?;
        let gamemode = r.read_cstr()?;
        let layer = r.read_u8()?;
        let opfor_team = r.read_cstr()?;
        let blufor_team = r.read_cstr()?;
        let start_time = r.read_u32()?;
        let initial_tickets_opfor = r.read_u16()?;
        let initial_tickets_blufor = r.read_u16()?;

        let (map_size_km, map_size_from_header) = if r.remaining() >= 4 {
            let mut sz = r.read_f32()?;
            if !sz.is_finite() || sz == 0.0 {
                sz = lookup_map_size_km(&map_name).unwrap_or(2.0);
            }
            (sz.clamp(0.25, 128.0), true)
        } else if let Some(sz) = lookup_map_size_km(&map_name) {
            (sz, false)
        } else {
            report.warnings.push(Diagnostic::UnknownMapSize {
                map_name: map_name.clone(),
                fallback_km: 2.0,
            });
            (2.0, false)
        };

        Ok(Self {
            protocol_version,
            demo_time_per_tick,
            ip_port,
            server_name,
            pr_version,
            gunner_rotation_supported,
            max_players,
            round_length,
            briefing_time,
            map_name,
            gamemode,
            layer,
            opfor_team,
            blufor_team,
            start_time,
            initial_tickets_opfor,
            initial_tickets_blufor,
            map_size_km,
            map_size_from_header,
        })
    }
}

/// Combat area / Death-on-Departure polygon from `DODLIST (0x01)`.
#[derive(Debug, Clone, PartialEq)]
pub struct DodPolygon {
    pub team: Team,
    /// `true` when inverted (allowed combat boundary); `false` for forbidden red-zone DOD polygons.
    pub inverted: bool,
    pub area_type: u8,
    /// World `(x, z)` polygon vertices in meters.
    pub points: Vec<(f32, f32)>,
}

/// Compact zero-copy slice reference into the decompressed `.PRdemo` stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRef {
    /// Byte offset of payload (immediately after `length: u16` and `opcode: u8`).
    pub payload_offset: u32,
    /// Payload length in bytes (`declared_len - 1`).
    pub payload_len: u16,
    pub opcode: u8,
}

impl FrameRef {
    #[must_use]
    pub fn payload<'a>(&self, buf: &'a [u8]) -> &'a [u8] {
        let start = self.payload_offset as usize;
        let end = start + usize::from(self.payload_len);
        &buf[start..end]
    }
}

/// Splits a decompressed `.PRdemo` stream into compact [`FrameRef`] entries.
///
/// - Reads unsigned `u16` LE frame lengths (fixing legacy JS's signed `i16` overflow bug).
/// - Handles truncated trailing bytes gracefully (recording a non-fatal diagnostic).
/// - Drops the final frame if the stream did not terminate with `ROUNDEND (0xF0)`.
/// - Reorders projectile frames (`0x90`, `0x91`, `0x92`) immediately before the preceding
///   `TICK (0xF1)` frame to match legacy 60 FPS interpolation timing.
pub fn slice_frames(buf: &[u8], report: &mut ParseReport) -> Vec<FrameRef> {
    let mut frames: Vec<FrameRef> = Vec::with_capacity(buf.len() / 64);
    let mut pos: usize = 0;
    let mut last_tick_index: usize = 0;

    while pos + 2 <= buf.len() {
        let declared_len = usize::from(u16::from_le_bytes([buf[pos], buf[pos + 1]]));
        if declared_len == 0 {
            let rem = buf.len() - pos;
            report.truncated_trailing_bytes = rem;
            report
                .warnings
                .push(Diagnostic::TruncatedTrailingBytes { bytes: rem });
            break;
        }
        if pos + 2 + declared_len > buf.len() {
            let rem = buf.len() - pos;
            report.truncated_trailing_bytes = rem;
            report
                .warnings
                .push(Diagnostic::TruncatedTrailingBytes { bytes: rem });
            break;
        }

        let opcode = buf[pos + 2];
        let payload_offset = (pos + 3) as u32;
        let payload_len = (declared_len - 1) as u16;
        pos += 2 + declared_len;

        let frame = FrameRef {
            payload_offset,
            payload_len,
            opcode,
        };

        if opcode == Opcode::Tick.as_u8() {
            last_tick_index = frames.len();
        }

        if matches!(opcode, 0x90..=0x92) {
            frames.insert(last_tick_index, frame);
            last_tick_index += 1;
        } else {
            frames.push(frame);
        }
    }

    if pos < buf.len() && report.truncated_trailing_bytes == 0 {
        let rem = buf.len() - pos;
        report.truncated_trailing_bytes = rem;
        report
            .warnings
            .push(Diagnostic::TruncatedTrailingBytes { bytes: rem });
    }

    if let Some(&last) = frames.last() {
        if last.opcode == Opcode::RoundEnd.as_u8() {
            report.ended_cleanly = true;
        } else {
            frames.pop();
            report.ended_cleanly = false;
            report.dropped_last_incomplete_frame = true;
            report.warnings.push(Diagnostic::MissingRoundEnd {
                last_opcode: last.opcode,
            });
        }
    }

    report.total_frames = frames.len();
    frames
}
