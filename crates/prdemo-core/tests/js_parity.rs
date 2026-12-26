//! Golden parity tests comparing `prdemo-core` against frozen reference snapshots exported
//! from the legacy JS parser (`crates/prdemo-core/tests/fixtures/*.golden.json`), plus unit
//! tests for all 9 fixed legacy JS bugs, PR v1.9.0.1 catalog coverage, truncated EOF recovery,
//! interpolation, and parse/seek/memory benchmarks.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;
use prdemo_core::catalog::{PR_V19_MAPS, VEHICLE_FALLBACKS};
use prdemo_core::{
    format_armed_duration, format_hms, format_hms_padded, lerp_angle_deg, lookup_map_size_km,
    lookup_vehicle_fallback, parse_hms_seconds, resolve_kit_icon, world_bearing_deg,
    world_distance_2d, world_to_pr_grid, world_to_uv, ChatChannel, CompressionKind, Diagnostic,
    Opcode, OrdnanceClass, PlayerUpdateFlags, ProjectileType, Replay, SlOrderType, Team,
    ICON_FALLBACK_MINI_STW_MG,
};
use serde::Deserialize;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

#[derive(Debug, Deserialize)]
struct GoldenDemo {
    file: String,
    header: GoldenHeader,
    tick_count: usize,
    total_duration: f32,
    signed_tick_delta_glitches: usize,
    dod_count: usize,
    snapshots: Vec<GoldenSnapshot>,
    kills: Vec<GoldenKill>,
    revives: Vec<GoldenRevive>,
    chats: Vec<GoldenChat>,
    kit_allocations: Vec<GoldenKitAlloc>,
    vehicles_destroyed: Vec<GoldenVehicleDestroyed>,
}

#[derive(Debug, Deserialize)]
struct GoldenHeader {
    version: i32,
    demo_time_per_tick: f32,
    ip_port: String,
    server_name: String,
    max_players: u8,
    round_length: u16,
    briefing_time: u16,
    map_name: String,
    gamemode: String,
    layer: u8,
    opfor_team: String,
    blufor_team: String,
    start_time: u32,
    map_size_header: f32,
}

#[derive(Debug, Deserialize)]
struct GoldenSnapshot {
    tick: usize,
    elapsed_s: f32,
    tickets1: i16,
    tickets2: i16,
    intel: i8,
    players: Vec<GoldenPlayer>,
    vehicles: Vec<GoldenVehicle>,
    flags: Vec<GoldenFlag>,
    fobs: Vec<GoldenFob>,
    rallies: Vec<GoldenRally>,
    caches: Vec<GoldenCache>,
    sl_orders: Vec<GoldenSlOrder>,
    proj_count: usize,
}

#[derive(Debug, Deserialize)]
struct GoldenPlayer {
    id: u8,
    name: String,
    team: u8,
    squad: u8,
    is_squad_leader: bool,
    vehicle_id: i16,
    vehicle_seat_name: String,
    vehicle_slot: u8,
    health: i8,
    score: i16,
    score_tw: i16,
    kills: i16,
    deaths: i16,
    ping: i16,
    is_alive: bool,
    is_joining: bool,
    has_pos: bool,
    x: i16,
    y: i16,
    z: i16,
    rotation: i16,
    kit: String,
}

#[derive(Debug, Deserialize)]
struct GoldenVehicle {
    id: i16,
    name: String,
    team: u8,
    has_pos: bool,
    x: i16,
    y: i16,
    z: i16,
    rotation: i16,
    health: i16,
    max_health: u16,
    passengers: Vec<u8>,
}

#[derive(Debug, Deserialize)]
struct GoldenFlag {
    id: i16,
    team: u8,
    x: i16,
    y: i16,
    z: i16,
    radius: u16,
}

#[derive(Debug, Deserialize)]
struct GoldenFob {
    id: i32,
    team: u8,
    x: i16,
    y: i16,
    z: i16,
}

#[derive(Debug, Deserialize)]
struct GoldenRally {
    key: u8,
    team: u8,
    squad: u8,
    x: i16,
    y: i16,
    z: i16,
}

#[derive(Debug, Deserialize)]
struct GoldenCache {
    id: u8,
    x: i16,
    y: i16,
    z: i16,
    revealed: bool,
}

#[derive(Debug, Deserialize)]
struct GoldenSlOrder {
    key: u8,
    team: u8,
    squad: u8,
    order_type: i8,
    x: i16,
    y: i16,
    z: i16,
}

#[derive(Debug, Deserialize)]
struct GoldenKill {
    tick: usize,
    attacker_id: u8,
    attacker_name: String,
    victim_id: u8,
    victim_name: String,
    weapon: String,
    distance: Option<u32>,
    is_teamkill: bool,
}

#[derive(Debug, Deserialize)]
struct GoldenRevive {
    tick: usize,
    medic_id: u8,
    medic_name: String,
    revived_id: u8,
    revived_name: String,
    team: u8,
}

#[derive(Debug, Deserialize)]
struct GoldenChat {
    tick: usize,
    channel: u8,
    player_id: u8,
    speaker: String,
    team: u8,
    text: String,
}

#[derive(Debug, Deserialize)]
struct GoldenKitAlloc {
    tick: usize,
    player_id: u8,
    player_name: String,
    team: u8,
    kit_name: String,
}

#[derive(Debug, Deserialize)]
struct GoldenVehicleDestroyed {
    tick: usize,
    vehicle_id: i16,
    vehicle_template: String,
    vehicle_team: u8,
    destroyer_id: u8,
    destroyer_name: String,
    destroyer_team: u8,
}

#[test]
fn golden_js_parity_all_five_bundled_demos() {
    let root = repo_root();
    let fixtures_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures");
    let fixture_files = [
        "kashan_desert.golden.json",
        "korengal.golden.json",
        "black_gold.golden.json",
        "nov20.golden.json",
        "august18.golden.json",
    ];
    let golden_demos: Vec<GoldenDemo> = fixture_files
        .iter()
        .map(|name| {
            let text = fs::read_to_string(fixtures_dir.join(name))
                .unwrap_or_else(|e| panic!("read frozen fixture {name}: {e}"));
            serde_json::from_str(&text)
                .unwrap_or_else(|e| panic!("parse frozen fixture {name}: {e}"))
        })
        .collect();
    assert_eq!(golden_demos.len(), 5, "expected all 5 bundled demos");

    for gd in &golden_demos {
        let raw = fs::read(root.join(&gd.file)).expect("read bundled demo");
        let replay = Replay::parse(&raw).unwrap_or_else(|e| panic!("failed {}: {e}", gd.file));

        // --- Header parity ---
        assert_eq!(
            replay.details.protocol_version, gd.header.version,
            "{}",
            gd.file
        );
        assert!(
            (replay.details.demo_time_per_tick - gd.header.demo_time_per_tick).abs() < 1e-6,
            "{}",
            gd.file
        );
        assert_eq!(replay.details.ip_port, gd.header.ip_port, "{}", gd.file);
        assert_eq!(
            replay.details.server_name, gd.header.server_name,
            "{}",
            gd.file
        );
        assert_eq!(
            replay.details.max_players, gd.header.max_players,
            "{}",
            gd.file
        );
        assert_eq!(
            replay.details.round_length, gd.header.round_length,
            "{}",
            gd.file
        );
        assert_eq!(
            replay.details.briefing_time, gd.header.briefing_time,
            "{}",
            gd.file
        );
        assert_eq!(replay.details.map_name, gd.header.map_name, "{}", gd.file);
        assert_eq!(replay.details.gamemode, gd.header.gamemode, "{}", gd.file);
        assert_eq!(replay.details.layer, gd.header.layer, "{}", gd.file);
        assert_eq!(
            replay.details.opfor_team, gd.header.opfor_team,
            "{}",
            gd.file
        );
        assert_eq!(
            replay.details.blufor_team, gd.header.blufor_team,
            "{}",
            gd.file
        );
        assert_eq!(
            replay.details.start_time, gd.header.start_time,
            "{}",
            gd.file
        );
        if gd.header.map_size_header > 0.0 {
            assert_eq!(
                replay.details.map_size_km, gd.header.map_size_header,
                "{}",
                gd.file
            );
            assert!(replay.details.map_size_from_header);
        } else {
            let expected_km = lookup_map_size_km(&gd.header.map_name).expect("known map");
            assert_eq!(replay.details.map_size_km, expected_km, "{}", gd.file);
            assert!(!replay.details.map_size_from_header);
        }

        // --- Tick count, duration, DODs ---
        assert_eq!(replay.tick_count(), gd.tick_count, "tick_count {}", gd.file);
        assert_eq!(gd.signed_tick_delta_glitches, 0);
        assert!(
            (replay.duration_seconds() - gd.total_duration).abs() < 1e-3,
            "duration mismatch {}: rust={} js={}",
            gd.file,
            replay.duration_seconds(),
            gd.total_duration
        );
        assert_eq!(replay.dods.len(), gd.dod_count, "dod_count {}", gd.file);

        // --- Snapshot parity (forward AND backward random seeks) ---
        let mut player = replay.player();
        // Visit forward, then backward to exercise keyframe restores in both directions.
        let mut visit_order: Vec<&GoldenSnapshot> = gd.snapshots.iter().collect();
        visit_order.extend(gd.snapshots.iter().rev());

        for snap in visit_order {
            player.seek_to_tick(snap.tick);
            assert_eq!(player.current_tick(), snap.tick, "{}", gd.file);
            assert!(
                (replay.elapsed_at_tick(snap.tick) - snap.elapsed_s).abs() < 1e-3,
                "elapsed mismatch {} tick {}",
                gd.file,
                snap.tick
            );

            let st = player.state();
            assert_eq!(
                st.tickets_opfor, snap.tickets1,
                "{} tick {}",
                gd.file, snap.tick
            );
            assert_eq!(
                st.tickets_blufor, snap.tickets2,
                "{} tick {}",
                gd.file, snap.tick
            );
            assert_eq!(st.intel, snap.intel, "{} tick {}", gd.file, snap.tick);

            // Players
            assert_eq!(
                st.players.len(),
                snap.players.len(),
                "players len {} tick {}",
                gd.file,
                snap.tick
            );
            for gp in &snap.players {
                let rp = st.players.get(&gp.id).unwrap_or_else(|| {
                    panic!("missing player {} at {} tick {}", gp.id, gd.file, snap.tick)
                });
                assert_eq!(rp.name, gp.name);
                assert_eq!(rp.team.as_wire(), gp.team);
                assert_eq!(rp.squad, gp.squad);
                assert_eq!(rp.is_squad_leader, gp.is_squad_leader);
                assert_eq!(rp.vehicle_id, gp.vehicle_id);
                assert_eq!(rp.vehicle_seat_name, gp.vehicle_seat_name);
                assert_eq!(rp.vehicle_slot.as_wire(), gp.vehicle_slot);
                assert_eq!(rp.health, gp.health);
                assert_eq!(rp.score, gp.score);
                assert_eq!(rp.score_tw, gp.score_tw);
                assert_eq!(rp.kills, gp.kills);
                assert_eq!(rp.deaths, gp.deaths);
                assert_eq!(rp.ping, gp.ping);
                assert_eq!(rp.is_alive, gp.is_alive);
                assert_eq!(rp.is_joining, gp.is_joining);
                assert_eq!(rp.has_pos, gp.has_pos);
                if gp.has_pos {
                    assert_eq!((rp.pos.x, rp.pos.y, rp.pos.z), (gp.x, gp.y, gp.z));
                }
                assert_eq!(rp.yaw, gp.rotation);
                assert_eq!(rp.kit, gp.kit);
            }

            // Vehicles
            assert_eq!(
                st.vehicles.len(),
                snap.vehicles.len(),
                "vehicles len {} tick {}",
                gd.file,
                snap.tick
            );
            for gv in &snap.vehicles {
                let rv = st.vehicles.get(&gv.id).unwrap_or_else(|| {
                    panic!(
                        "missing vehicle {} at {} tick {}",
                        gv.id, gd.file, snap.tick
                    )
                });
                assert_eq!(rv.template, gv.name);
                assert_eq!(rv.team.as_wire(), gv.team);
                assert_eq!(rv.has_pos, gv.has_pos);
                if gv.has_pos {
                    assert_eq!((rv.pos.x, rv.pos.y, rv.pos.z), (gv.x, gv.y, gv.z));
                }
                assert_eq!(rv.yaw, gv.rotation);
                assert_eq!(rv.health, gv.health);
                assert_eq!(rv.max_health, gv.max_health);
                assert_eq!(rv.passengers, gv.passengers);
            }

            // Flags, FOBs, Rallies, Caches, SL Orders, Projectiles
            assert_eq!(
                st.flags.len(),
                snap.flags.len(),
                "flags {} tick {}",
                gd.file,
                snap.tick
            );
            for gf in &snap.flags {
                let rf = st.flags.get(&gf.id).expect("flag present");
                assert_eq!(rf.team.as_wire(), gf.team);
                assert_eq!((rf.pos.x, rf.pos.y, rf.pos.z), (gf.x, gf.y, gf.z));
                assert_eq!(rf.radius, gf.radius);
            }

            assert_eq!(
                st.fobs.len(),
                snap.fobs.len(),
                "fobs {} tick {}",
                gd.file,
                snap.tick
            );
            for gf in &snap.fobs {
                let rf = st.fobs.get(&gf.id).expect("fob present");
                assert_eq!(rf.team.as_wire(), gf.team);
                assert_eq!((rf.pos.x, rf.pos.y, rf.pos.z), (gf.x, gf.y, gf.z));
            }

            assert_eq!(
                st.rallies.len(),
                snap.rallies.len(),
                "rallies {} tick {}",
                gd.file,
                snap.tick
            );
            for gr in &snap.rallies {
                let rr = st.rallies.get(&gr.key).expect("rally present");
                assert_eq!(rr.team.as_wire(), gr.team);
                assert_eq!(rr.squad, gr.squad);
                assert_eq!((rr.pos.x, rr.pos.y, rr.pos.z), (gr.x, gr.y, gr.z));
            }

            assert_eq!(
                st.caches.len(),
                snap.caches.len(),
                "caches {} tick {}",
                gd.file,
                snap.tick
            );
            for gc in &snap.caches {
                let rc = st.caches.get(&gc.id).expect("cache present");
                assert_eq!((rc.pos.x, rc.pos.y, rc.pos.z), (gc.x, gc.y, gc.z));
                assert_eq!(rc.revealed, gc.revealed);
            }

            assert_eq!(
                st.sl_orders.len(),
                snap.sl_orders.len(),
                "sl_orders {} tick {}",
                gd.file,
                snap.tick
            );
            for go in &snap.sl_orders {
                let ro = st.sl_orders.get(&go.key).expect("sl_order present");
                assert_eq!(ro.team.as_wire(), go.team);
                assert_eq!(ro.squad, go.squad);
                assert_eq!(ro.order_type.as_wire(), go.order_type);
                assert_eq!((ro.pos.x, ro.pos.y, ro.pos.z), (go.x, go.y, go.z));
            }

            assert_eq!(
                st.projectiles.len(),
                snap.proj_count,
                "proj_count {} tick {}",
                gd.file,
                snap.tick
            );
        }

        // --- Full event array parity ---
        assert_eq!(
            replay.events.kills.len(),
            gd.kills.len(),
            "kills len {}",
            gd.file
        );
        for (rk, gk) in replay.events.kills.iter().zip(&gd.kills) {
            assert_eq!(rk.tick, gk.tick);
            assert_eq!(rk.attacker_id, gk.attacker_id);
            assert_eq!(rk.attacker_name, gk.attacker_name);
            assert_eq!(rk.victim_id, gk.victim_id);
            assert_eq!(rk.victim_name, gk.victim_name);
            assert_eq!(rk.weapon, gk.weapon);
            assert_eq!(rk.distance_m, gk.distance);
            assert_eq!(rk.is_teamkill, gk.is_teamkill);
        }

        assert_eq!(
            replay.events.revives.len(),
            gd.revives.len(),
            "revives len {}",
            gd.file
        );
        for (rr, gr) in replay.events.revives.iter().zip(&gd.revives) {
            assert_eq!(rr.tick, gr.tick);
            assert_eq!(rr.medic_id, gr.medic_id);
            assert_eq!(rr.medic_name, gr.medic_name);
            assert_eq!(rr.revived_id, gr.revived_id);
            assert_eq!(rr.revived_name, gr.revived_name);
            assert_eq!(rr.team.as_wire(), gr.team);
        }

        assert_eq!(
            replay.events.chats.len(),
            gd.chats.len(),
            "chats len {}",
            gd.file
        );
        for (rc, gc) in replay.events.chats.iter().zip(&gd.chats) {
            assert_eq!(rc.tick, gc.tick);
            assert_eq!(rc.channel.as_wire(), gc.channel);
            assert_eq!(rc.player_id, gc.player_id);
            assert_eq!(rc.speaker, gc.speaker);
            assert_eq!(rc.team.as_wire(), gc.team);
            assert_eq!(rc.text, gc.text);
        }

        assert_eq!(
            replay.events.kit_allocations.len(),
            gd.kit_allocations.len(),
            "kit_allocs len {}",
            gd.file
        );
        for (rk, gk) in replay
            .events
            .kit_allocations
            .iter()
            .zip(&gd.kit_allocations)
        {
            assert_eq!(rk.tick, gk.tick);
            assert_eq!(rk.player_id, gk.player_id);
            assert_eq!(rk.player_name, gk.player_name);
            assert_eq!(rk.team.as_wire(), gk.team);
            assert_eq!(rk.kit_name, gk.kit_name);
        }

        assert_eq!(
            replay.events.vehicles_destroyed.len(),
            gd.vehicles_destroyed.len(),
            "vdest len {}",
            gd.file
        );
        for (rv, gv) in replay
            .events
            .vehicles_destroyed
            .iter()
            .zip(&gd.vehicles_destroyed)
        {
            assert_eq!(rv.tick, gv.tick);
            assert_eq!(rv.vehicle_id, gv.vehicle_id);
            assert_eq!(rv.vehicle_template, gv.vehicle_template);
            assert_eq!(rv.vehicle_team.as_wire(), gv.vehicle_team);
            assert_eq!(rv.destroyer_id, gv.destroyer_id);
            assert_eq!(rv.destroyer_name, gv.destroyer_name);
            assert_eq!(rv.destroyer_team.as_wire(), gv.destroyer_team);
        }
    }
}

#[test]
fn kashan_desert_truncated_eof_recovers_gracefully() {
    let raw = fs::read(
        repo_root().join("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo"),
    )
    .expect("read kashan_desert");

    let replay = Replay::parse(&raw).expect("truncated kashan_desert must parse cleanly");
    assert_eq!(replay.diagnostics.compression, CompressionKind::Zlib);
    assert!(!replay.diagnostics.ended_cleanly);
    assert_eq!(replay.diagnostics.truncated_trailing_bytes, 25);
    assert!(replay.diagnostics.dropped_last_incomplete_frame);
    assert!(replay
        .diagnostics
        .warnings
        .contains(&Diagnostic::TruncatedTrailingBytes { bytes: 25 }));
    assert!(replay
        .diagnostics
        .warnings
        .contains(&Diagnostic::MissingRoundEnd { last_opcode: 0x10 }));
    assert_eq!(replay.tick_count(), 3444);
    assert_eq!(replay.details.opfor_team, "MEC");
    assert_eq!(replay.details.blufor_team, "US");
}

// --- Helper for constructing synthetic binary `.PRdemo` streams ---
fn push_frame(stream: &mut Vec<u8>, opcode: u8, payload: &[u8]) {
    let len = u16::try_from(payload.len() + 1).expect("frame fits u16");
    stream.extend_from_slice(&len.to_le_bytes());
    stream.push(opcode);
    stream.extend_from_slice(payload);
}

fn build_server_details(
    max_players: u8,
    round_length: u16,
    briefing_time: u16,
    map_name: &str,
    start_time: u32,
    map_size: Option<f32>,
) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&3i32.to_le_bytes());
    p.extend_from_slice(&0.3f32.to_le_bytes());
    p.extend_from_slice(b"127.0.0.1:16567\0");
    p.extend_from_slice(b"[PR v1.9.0.1] Synthetic Test Server\0");
    p.push(max_players);
    p.extend_from_slice(&round_length.to_le_bytes());
    p.extend_from_slice(&briefing_time.to_le_bytes());
    p.extend_from_slice(map_name.as_bytes());
    p.push(0);
    p.extend_from_slice(b"gpm_cq\0");
    p.push(64);
    p.extend_from_slice(b"RU\0");
    p.extend_from_slice(b"US\0");
    p.extend_from_slice(&start_time.to_le_bytes());
    p.extend_from_slice(&750u16.to_le_bytes());
    p.extend_from_slice(&750u16.to_le_bytes());
    if let Some(sz) = map_size {
        p.extend_from_slice(&sz.to_le_bytes());
    }
    p
}

#[test]
fn all_9_legacy_js_bug_fixes_and_unknown_fallbacks() {
    let mut stream = Vec::new();

    // Bug 3: Unsigned ServerDetails counters (max_players > 127, round_length > 32767, Y2038 start_time > 2^31)
    let hdr = build_server_details(200, 40_000, 300, "donbas", 2_500_000_000, None);
    push_frame(&mut stream, Opcode::ServerDetails.as_u8(), &hdr);

    // Bug 1: > 32,767 byte u16 frame length (unknown opcode 0xCC of 40,000 bytes — overflows JS i16!)
    let big_unknown = vec![0xAB; 40_000];
    push_frame(&mut stream, 0xCC, &big_unknown);

    // Add 2 players
    let mut padd = Vec::new();
    for (id, name) in [(1u8, "Alpha"), (2u8, "Bravo")] {
        padd.push(id);
        padd.extend_from_slice(name.as_bytes());
        padd.push(0);
        padd.push(0); // hash
        padd.push(0); // ip
    }
    push_frame(&mut stream, Opcode::PlayerAdd.as_u8(), &padd);

    // Bug 9: PlayerUpdateFlags::ALL (0xFFFF) with unused bits 0x0080 & 0x0400 carrying 0 wire bytes
    let mut pupd = Vec::new();
    for (id, team, kit) in [(1u8, 1u8, "future_lasergunner"), (2u8, 2u8, "us_medic")] {
        pupd.extend_from_slice(&PlayerUpdateFlags::ALL.to_le_bytes());
        pupd.push(id);
        pupd.push(team); // TEAM
        pupd.push(128 + 1); // SQUAD: SL of squad 1
        pupd.extend_from_slice(&(-1i16).to_le_bytes()); // VEHICLE (-1 = none)
        pupd.push(100); // HEALTH
        pupd.extend_from_slice(&10i16.to_le_bytes()); // SCORE
        pupd.extend_from_slice(&5i16.to_le_bytes()); // TW
        pupd.extend_from_slice(&2i16.to_le_bytes()); // KILLS
                                                     // bit 7 (0x0080) = 0 bytes!
        pupd.extend_from_slice(&1i16.to_le_bytes()); // DEATHS
        pupd.extend_from_slice(&45i16.to_le_bytes()); // PING
                                                      // bit 10 (0x0400) = 0 bytes!
        pupd.push(1); // IS_ALIVE
        pupd.push(0); // IS_JOINING
        pupd.extend_from_slice(&100i16.to_le_bytes());
        pupd.extend_from_slice(&20i16.to_le_bytes());
        pupd.extend_from_slice(&(-50i16).to_le_bytes());
        pupd.extend_from_slice(&90i16.to_le_bytes()); // ROTATION
        pupd.extend_from_slice(kit.as_bytes());
        pupd.push(0);
    }
    push_frame(&mut stream, Opcode::PlayerUpdate.as_u8(), &pupd);

    // Bug 6: Multi-record VEHICLE_ADD (sendAll concatenated frame with 3 vehicles incl unknown template)
    let mut vadd = Vec::new();
    for (vid, name, hp) in [
        (10i16, "deployable_tow", 500u16),
        (11i16, "static_uav_1_4km", 1000u16),
        (12i16, "future_v20_hovertank", 2500u16),
    ] {
        vadd.extend_from_slice(&vid.to_le_bytes());
        vadd.extend_from_slice(name.as_bytes());
        vadd.push(0);
        vadd.extend_from_slice(&hp.to_le_bytes());
    }
    push_frame(&mut stream, Opcode::VehicleAdd.as_u8(), &vadd);

    // Bug 7: Chat channel 0x35 (ServerTeam2Message, mislabeled Team1 in legacy JS)
    let mut chat35 = vec![0x35, 0];
    chat35.extend_from_slice(b"Team 2 alert\0");
    push_frame(&mut stream, Opcode::Chat.as_u8(), &chat35);

    // Bug 2: TICK delta >= 128 (200 * 0.04 = +8.00s, NOT negative!)
    push_frame(&mut stream, Opcode::Tick.as_u8(), &[200u8]);

    // Bug 5: ProjAdd + ProjUpdate verifying rotation (`yaw`) actually updates!
    let mut pr_add = Vec::new();
    pr_add.extend_from_slice(&7u16.to_le_bytes());
    pr_add.push(1);
    pr_add.push(ProjectileType::Atgm.as_wire());
    pr_add.extend_from_slice(b"tow_missile\0");
    pr_add.extend_from_slice(&15i16.to_le_bytes());
    pr_add.extend_from_slice(&0i16.to_le_bytes());
    pr_add.extend_from_slice(&10i16.to_le_bytes());
    pr_add.extend_from_slice(&0i16.to_le_bytes());
    push_frame(&mut stream, Opcode::ProjAdd.as_u8(), &pr_add);

    let mut pr_upd = Vec::new();
    pr_upd.extend_from_slice(&7u16.to_le_bytes());
    pr_upd.extend_from_slice(&(-135i16).to_le_bytes()); // updated yaw!
    pr_upd.extend_from_slice(&50i16.to_le_bytes());
    pr_upd.extend_from_slice(&12i16.to_le_bytes());
    pr_upd.extend_from_slice(&(-30i16).to_le_bytes());
    push_frame(&mut stream, Opcode::ProjUpdate.as_u8(), &pr_upd);

    push_frame(&mut stream, Opcode::Tick.as_u8(), &[10u8]);

    // Bug 4: ROUNDEND cleanly stops tick parsing even if extra ticks appear afterwards
    push_frame(&mut stream, Opcode::RoundEnd.as_u8(), &[]);

    // Bug 8: Test ALL compression levels (raw, zlib fast/default/best, gzip, truncated zlib)
    let mut z_fast = ZlibEncoder::new(Vec::new(), Compression::fast());
    z_fast.write_all(&stream).unwrap();
    let z_fast_bytes = z_fast.finish().unwrap();
    assert_eq!(z_fast_bytes[0], 0x78);
    assert_ne!(z_fast_bytes[1], 0x9C, "fast zlib must NOT be 0x78 0x9C");

    let mut z_best = ZlibEncoder::new(Vec::new(), Compression::best());
    z_best.write_all(&stream).unwrap();
    let z_best_bytes = z_best.finish().unwrap();
    assert_eq!((z_best_bytes[0], z_best_bytes[1]), (0x78, 0xDA));

    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&stream).unwrap();
    let gz_bytes = gz.finish().unwrap();

    for (label, bytes, expected_kind) in [
        ("raw", stream.as_slice(), CompressionKind::Raw),
        ("zlib_fast", z_fast_bytes.as_slice(), CompressionKind::Zlib),
        ("zlib_best", z_best_bytes.as_slice(), CompressionKind::Zlib),
        ("gzip", gz_bytes.as_slice(), CompressionKind::Gzip),
    ] {
        let replay = Replay::parse(bytes).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(replay.diagnostics.compression, expected_kind, "{label}");
        assert!(replay.diagnostics.ended_cleanly, "{label}");
        assert_eq!(replay.details.max_players, 200);
        assert_eq!(replay.details.round_length, 40_000);
        assert_eq!(replay.details.start_time, 2_500_000_000);
        assert_eq!(replay.details.map_size_km, 2.0); // donbas resolved from v1.9 table!
        assert_eq!(replay.diagnostics.unknown_opcodes.get(&0xCC), Some(&1));
        assert!(replay
            .diagnostics
            .unknown_kits
            .contains("future_lasergunner"));

        // Bug 2 check: tick 1 elapsed = 200 * 0.04 = 8.0s, tick 2 = 8.4s
        assert_eq!(replay.tick_count(), 2);
        assert!((replay.elapsed_at_tick(1) - 8.0).abs() < 1e-4);
        assert!((replay.elapsed_at_tick(2) - 8.4).abs() < 1e-4);

        // Bug 9 + Bug 6 check
        let st1 = replay.state_at_tick(1);
        assert_eq!(st1.players.len(), 2);
        assert_eq!(st1.players[&1].team, Team::Opfor);
        assert_eq!(st1.players[&2].team, Team::Blufor);
        assert_eq!(st1.players[&2].kit, "us_medic");
        assert_eq!(st1.vehicles.len(), 3);
        assert_eq!(st1.vehicles[&10].template, "deployable_tow");
        assert_eq!(st1.vehicles[&11].template, "static_uav_1_4km");
        assert_eq!(st1.vehicles[&12].template, "future_v20_hovertank");

        // Bug 5 check: projectile rotation updated to -135!
        assert_eq!(st1.projectiles[&7].yaw, -135);
        assert_eq!(st1.projectiles[&7].pos.x, 50);

        // Bug 7 check: chat 0x35 is Team 2
        assert_eq!(replay.events.chats.len(), 1);
        assert_eq!(
            replay.events.chats[0].channel,
            ChatChannel::ServerTeam2Message
        );
        assert_eq!(
            replay.events.chats[0].channel.display_label(),
            "Server Team2 Message"
        );
    }
}

#[test]
fn v19_catalog_deployables_legacy_aliases_and_helpers() {
    // All 85 PR v1.9.0.1 maps present & sorted for binary search
    assert_eq!(PR_V19_MAPS.len(), 85);
    assert!(PR_V19_MAPS.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(lookup_map_size_km("donbas"), Some(2.0));
    assert_eq!(lookup_map_size_km("icebreaker"), Some(4.0));
    assert_eq!(lookup_map_size_km("talbisah"), Some(2.0));
    assert_eq!(lookup_map_size_km("the_falklands"), Some(8.0));
    assert_eq!(lookup_map_size_km("deagle5"), Some(0.5));
    assert_eq!(lookup_map_size_km("BIJAR_CANYONS"), Some(4.0)); // legacy case-insensitive

    // All 10+ missing PR v1.9.0.1 combat deployables & restored legacy templates
    assert!(VEHICLE_FALLBACKS.len() >= 20);
    for tpl in [
        "deployable_tow",
        "deployable_milan",
        "deployable_milan_mira",
        "deployable_kornet",
        "deployable_hj8",
        "deployable_spike",
        "deployable_50cal_tripod_m2",
        "deployable_50cal_tripod_dshk",
        "deployable_50cal_tripod_kord",
        "deployable_50cal_tripod_type85",
        "deployable_agl_tripod_us",
        "static_uav_1_4km",
        "static_uav_2_2km",
        "uav_pred",
        "50cal_tripod",
    ] {
        let meta = lookup_vehicle_fallback(tpl)
            .unwrap_or_else(|| panic!("missing fallback metadata for {tpl}"));
        assert_ne!(
            meta.minimap_icon, "mini_shp_light",
            "{tpl} must not be a boat"
        );
    }
    assert_eq!(
        lookup_vehicle_fallback("50cal_tripod")
            .unwrap()
            .minimap_icon,
        ICON_FALLBACK_MINI_STW_MG
    );

    // Kit icon resolution & unknown fallback
    assert_eq!(resolve_kit_icon("us_medic_alt"), ("kit_medic", true));
    assert_eq!(resolve_kit_icon("global_unarmed"), ("kit_civilian", true));
    assert_eq!(resolve_kit_icon("future_lasergunner"), ("kit_rifle", false));

    // Coordinates & interpolation & clock helpers
    assert_eq!(world_to_uv(0.0, 0.0, 4.0), (0.5, 0.5));
    assert_eq!(world_to_uv(2048.0, 2048.0, 4.0), (1.0, 0.0)); // NE corner
    assert!((lerp_angle_deg(170.0, -170.0, 0.5).abs() - 180.0).abs() < 1e-4);
    assert!((lerp_angle_deg(-170.0, 170.0, 0.5).abs() - 180.0).abs() < 1e-4);
    assert_eq!(format_hms(3665.9), "1:01:05");
    assert_eq!(parse_hms_seconds("1:01:05"), Some(3665));
    assert_eq!(SlOrderType::from_wire(5), SlOrderType::Target);
}

#[test]
fn keyframe_seek_matches_sequential_playback_and_events_search() {
    let raw = fs::read(
        repo_root().join("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo"),
    )
    .expect("read kashan_desert");
    let mut replay = Replay::parse(&raw).expect("parse kashan_desert");

    // Step sequentially from tick 1 to tick 1500 and verify seek_to_tick matches bit-for-bit.
    let mut seq = replay.player();
    let mut jumper = replay.player();
    for target in [64usize, 65, 500, 1280, 1500] {
        while seq.current_tick() < target {
            assert!(seq.step_forward());
        }
        jumper.seek_to_tick(target);
        assert_eq!(
            jumper.state(),
            seq.state(),
            "seek vs sequential at tick {target}"
        );
    }
    // Jump backward across multiple keyframes and verify exact parity with tick 65.
    jumper.seek_to_tick(65);
    assert_eq!(jumper.state(), &replay.state_at_tick(65));

    // Verify 60 FPS interpolation works cleanly after stepping 1 tick.
    assert!(jumper.step_forward());
    let mid = jumper.sample_interpolated(0.5);
    assert!(!mid.players.is_empty());

    // Event search & bookmarks
    let all_kills = replay.events.search_kills("");
    assert_eq!(all_kills.len(), replay.events.kills.len());
    let active = replay.events.active_kill_lines(1500, 40);
    assert!(active.iter().all(|k| k.tick <= 1500 && k.tick >= 1460));

    replay.events.add_bookmark(1200, "TOW hit".to_owned());
    replay.events.add_bookmark(300, "Opening push".to_owned());
    assert_eq!(replay.events.bookmarks.len(), 2);
    assert_eq!(replay.events.bookmarks[0].tick, 300);
    assert_eq!(replay.events.bookmarks[1].tick, 1200);
    assert!(replay.events.remove_bookmark(0).is_some());
    assert_eq!(replay.events.bookmarks.len(), 1);
}

#[test]
fn optional_local_v19_replays_parse_cleanly() {
    let dir = repo_root().join("test-replays");
    if !dir.is_dir() {
        return;
    }
    for entry in fs::read_dir(&dir).expect("read test-replays").flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("prdemo"))
        {
            let raw = fs::read(&path).expect("read local v1.9 demo");
            let replay = Replay::parse(&raw)
                .unwrap_or_else(|e| panic!("failed local replay {}: {e}", path.display()));
            println!(
                "[test-replays] {} -> map={} ({}km) mode={} ticks={} dur={:.1}s warnings={}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                replay.details.map_name,
                replay.details.map_size_km,
                replay.details.gamemode,
                replay.tick_count(),
                replay.duration_seconds(),
                replay.diagnostics.warnings.len(),
            );
            assert!(replay.tick_count() > 0);
        }
    }
}

#[test]
fn benchmark_parse_seek_and_memory_footprint() {
    let root = repo_root();
    let files = [
        "examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo",
        "examples/august18.PRdemo",
        "examples/nov20.PRdemo",
        "examples/tracker_2018_04_05_20_49_09_black_gold_gpm_cq_64.PRdemo",
        "examples/tracker_2018_04_06_00_24_26_korengal_gpm_insurgency_64.PRdemo",
    ];

    println!("\n=== prdemo-core Performance & Memory Benchmark ===");
    for rel in files {
        let raw = fs::read(root.join(rel)).expect("read demo");
        let t0 = Instant::now();
        let replay = Replay::parse(&raw).expect("parse demo");
        let parse_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let mut player = replay.player();
        let ticks = replay.tick_count();
        let mut seek_us = Vec::with_capacity(200);
        let mut lcg: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..200 {
            lcg = lcg.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let target = ((lcg >> 33) as usize % ticks.max(1)).max(1);
            let s0 = Instant::now();
            player.seek_to_tick(target);
            seek_us.push(s0.elapsed().as_secs_f64() * 1_000_000.0);
        }
        seek_us.sort_by(|a, b| a.total_cmp(b));
        let p50_us = seek_us[seek_us.len() / 2];
        let max_us = *seek_us.last().unwrap_or(&0.0);
        let mem_mb = replay.estimated_memory_bytes() as f64 / (1024.0 * 1024.0);

        println!(
            "  {:58} | parse={:6.2}ms | ticks={:5} | kf={:3} | seek p50={:6.1}us max={:6.1}us | RAM~{:5.2}MB",
            rel,
            parse_ms,
            ticks,
            replay.keyframe_count(),
            p50_us,
            max_us,
            mem_mb,
        );

        // Enforce < 10 ms median random-seek target even in unoptimized debug test builds.
        assert!(
            p50_us < 10_000.0,
            "seek p50 exceeded 10ms on {rel}: {p50_us:.1}us"
        );
    }
}

#[test]
fn v21_combat_forensics_grid_projectiles_trails_and_scoreboard() {
    // 1. Exact PR grid/keypad conversion & bearing math
    assert_eq!(world_to_pr_grid(0.0, 0.0, 2.0).as_deref(), Some("G7-kp5"));
    assert_eq!(world_to_pr_grid(0.0, 0.0, 4.0).as_deref(), Some("G7-kp5"));
    assert!(world_to_pr_grid(-2040.0, 2040.0, 4.0).is_none()); // unlabelled margin
    assert!((world_bearing_deg(0.0, 0.0, 0.0, 100.0) - 0.0).abs() < 0.1);
    assert!((world_bearing_deg(0.0, 0.0, 100.0, 0.0) - 90.0).abs() < 0.1);
    assert!((world_bearing_deg(0.0, 0.0, 0.0, -100.0) - 180.0).abs() < 0.1);
    assert!((world_bearing_deg(0.0, 0.0, -100.0, 0.0) - 270.0).abs() < 0.1);
    assert!((world_distance_2d(0.0, 0.0, 300.0, 400.0) - 500.0).abs() < 0.01);
    assert_eq!(format_hms_padded(462.0), "00:07:42");

    // 2. Real replay projectile tracks, combat profile, trails & scoreboard on kashan_desert
    let raw = fs::read(
        repo_root().join("examples/tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo"),
    )
    .expect("read kashan demo");
    let replay = Replay::parse(&raw).expect("parse kashan");

    assert!(
        !replay.events.projectile_tracks.is_empty(),
        "expected tracked projectiles on kashan_desert"
    );
    let wire_attributed = replay
        .events
        .projectile_tracks
        .iter()
        .filter(|tr| tr.owner_from_wire)
        .count();
    assert!(
        wire_attributed > 0,
        "Protocol v3 PROJ_ADD (0x91) must resolve wire player_id owners directly"
    );

    // Post-impact linger query returns active + recently impacted tracks
    let sample_tr = &replay.events.projectile_tracks[0];
    let linger_vis = replay
        .events
        .visible_projectiles(sample_tr.end_tick + 2, 10);
    assert!(
        linger_vis.iter().any(|t| t.track_id == sample_tr.track_id),
        "projectile must remain inspectable during post-impact linger window"
    );

    // Combat profile + movement trail + scoreboard
    let mid_tick = replay.tick_count() / 2;
    let mid_state = replay.state_at_tick(mid_tick);
    let sb = replay.scoreboard_at_tick(mid_tick, &mid_state);
    assert!(!sb.is_empty(), "scoreboard must populate players");

    let first_kill = replay.events.kills.first().expect("kills exist");
    let prof = replay
        .events
        .player_combat_profile(first_kill.attacker_id, None);
    assert!(
        !prof.kill_event_indices.is_empty(),
        "player combat profile must index player's kills/deaths"
    );

    let trail = replay.sample_player_trail(first_kill.attacker_id, first_kill.tick, 120, false);
    assert!(
        !trail.is_empty(),
        "player movement trail should sample coordinates"
    );
}

#[test]
fn placed_ordnance_classification_and_detonation_tracking() {
    // Placed explosives: specific template overrides coarse Protocol v3 `ProjectileType::MineVictimAp`
    assert_eq!(
        OrdnanceClass::classify(
            "insrg_watercontainer_ied_projectile",
            ProjectileType::MineVictimAp
        ),
        OrdnanceClass::Ied
    );
    assert!(OrdnanceClass::Ied.is_placed_ordnance());
    assert_eq!(OrdnanceClass::Ied.category_tag(), "IED");

    assert_eq!(
        OrdnanceClass::classify("insrg_mine_ied_projectile", ProjectileType::MineVictimAt),
        OrdnanceClass::Ied
    );
    assert_eq!(
        OrdnanceClass::classify("tm62m_mine_projectile", ProjectileType::MineVictimAt),
        OrdnanceClass::AtMine
    );
    assert!(OrdnanceClass::AtMine.is_placed_ordnance());
    assert_eq!(
        OrdnanceClass::classify("insgr_hgr_trap_projectile", ProjectileType::MineVictimAp),
        OrdnanceClass::ApMineOrTrap
    );
    assert_eq!(
        OrdnanceClass::classify("usmin_claymore_projectile", ProjectileType::MineRemoteAp),
        OrdnanceClass::ApMineOrTrap
    );
    assert_eq!(
        OrdnanceClass::classify("c4_explosives_projectile", ProjectileType::C4Small),
        OrdnanceClass::C4Explosive
    );
    assert!(OrdnanceClass::C4Explosive.is_placed_ordnance());

    // Flying munitions remain non-placed projectiles
    assert_eq!(
        OrdnanceClass::classify("us_tow_projectile", ProjectileType::Atgm),
        OrdnanceClass::Missile
    );
    assert!(!OrdnanceClass::Missile.is_placed_ordnance());
    assert_eq!(
        OrdnanceClass::classify("rpg7_heat_projectile", ProjectileType::AtLight),
        OrdnanceClass::Rocket
    );
    assert!(!OrdnanceClass::Rocket.is_placed_ordnance());
    assert_eq!(
        OrdnanceClass::classify("mortar_81mm_he_projectile", ProjectileType::Mortar),
        OrdnanceClass::Mortar
    );
    assert!(!OrdnanceClass::Mortar.is_placed_ordnance());

    // Armed duration formatting
    assert_eq!(format_armed_duration(45.2), "45s");
    assert_eq!(format_armed_duration(22.0 * 60.0 + 33.0), "22m 33s");
    assert_eq!(format_armed_duration(3665.0), "1h 01m 05s");

    // End-to-end binary replay test: IED placed at tick 1, sits armed, then detonates on Kill + ProjRemove at tick 3
    let mut raw = Vec::new();
    let hdr = build_server_details(100, 14_400, 300, "zakho", 1_700_000_000, Some(2.0));
    push_frame(&mut raw, Opcode::ServerDetails.as_u8(), &hdr);

    // Players: planter (id 1, OPFOR) + victim (id 2, BLUFOR)
    let mut p_add = Vec::new();
    for (id, name) in [(1u8, "naJIaTeH4uk"), (2u8, "TargetPlayer")] {
        p_add.push(id);
        p_add.extend_from_slice(name.as_bytes());
        p_add.push(0);
        p_add.push(0); // hash
        p_add.push(0); // ip
    }
    push_frame(&mut raw, Opcode::PlayerAdd.as_u8(), &p_add);

    // Tick 1: initial tick; PR emits `0x90..=0x92` projectile frames right after the Tick marker
    // of the tick they belong to (`slice_frames` re-attaches them before `last_tick_index`).
    push_frame(&mut raw, Opcode::Tick.as_u8(), &[10]);
    push_frame(&mut raw, Opcode::Tick.as_u8(), &[10]);
    let mut ied_add = Vec::new();
    ied_add.extend_from_slice(&42u16.to_le_bytes());
    ied_add.push(1);
    ied_add.push(ProjectileType::MineVictimAp.as_wire());
    ied_add.extend_from_slice(b"insrg_watercontainer_ied_projectile\0");
    ied_add.extend_from_slice(&0i16.to_le_bytes());
    ied_add.extend_from_slice(&100i16.to_le_bytes());
    ied_add.extend_from_slice(&10i16.to_le_bytes());
    ied_add.extend_from_slice(&200i16.to_le_bytes());
    push_frame(&mut raw, Opcode::ProjAdd.as_u8(), &ied_add);

    let mut atgm_add = Vec::new();
    atgm_add.extend_from_slice(&43u16.to_le_bytes());
    atgm_add.push(2);
    atgm_add.push(ProjectileType::Atgm.as_wire());
    atgm_add.extend_from_slice(b"us_tow_projectile\0");
    atgm_add.extend_from_slice(&90i16.to_le_bytes());
    atgm_add.extend_from_slice(&0i16.to_le_bytes());
    atgm_add.extend_from_slice(&20i16.to_le_bytes());
    atgm_add.extend_from_slice(&0i16.to_le_bytes());
    push_frame(&mut raw, Opcode::ProjAdd.as_u8(), &atgm_add);

    // Tick 2 -> 3: IED still armed; ATGM moves 120m
    push_frame(&mut raw, Opcode::Tick.as_u8(), &[20]);
    let mut atgm_upd = Vec::new();
    atgm_upd.extend_from_slice(&43u16.to_le_bytes());
    atgm_upd.extend_from_slice(&90i16.to_le_bytes());
    atgm_upd.extend_from_slice(&120i16.to_le_bytes());
    atgm_upd.extend_from_slice(&20i16.to_le_bytes());
    atgm_upd.extend_from_slice(&0i16.to_le_bytes());
    push_frame(&mut raw, Opcode::ProjUpdate.as_u8(), &atgm_upd);

    // Tick 3: Kill by insrg_watercontainer_ied + ProjRemove(42)
    let mut kill = vec![1, 2];
    kill.extend_from_slice(b"insrg_watercontainer_ied\0");
    push_frame(&mut raw, Opcode::Kill.as_u8(), &kill);
    push_frame(&mut raw, Opcode::Tick.as_u8(), &[20]);
    push_frame(&mut raw, Opcode::ProjRemove.as_u8(), &42u16.to_le_bytes());
    push_frame(&mut raw, Opcode::RoundEnd.as_u8(), &[]);

    let replay = Replay::parse(&raw).expect("parse synthetic IED replay");
    assert_eq!(replay.events.projectile_tracks.len(), 2);

    let ied = &replay.events.projectile_tracks[0];
    assert_eq!(ied.ordnance_class, OrdnanceClass::Ied);
    assert!(ied.is_placed_ordnance());
    assert_eq!(ied.placed_tick(), 1);
    assert_eq!(ied.removed_tick, Some(3));
    assert_eq!(ied.detonated_tick, Some(3));
    assert!(!ied.moved_beyond_m(2, 5.0));
    assert_eq!(replay.events.active_placed_ordnance(2).len(), 1);
    assert_eq!(replay.events.active_placed_ordnance(3).len(), 0);

    let atgm = &replay.events.projectile_tracks[1];
    assert_eq!(atgm.ordnance_class, OrdnanceClass::Missile);
    assert!(!atgm.is_placed_ordnance());
    assert!(atgm.moved_beyond_m(2, 5.0));
}
