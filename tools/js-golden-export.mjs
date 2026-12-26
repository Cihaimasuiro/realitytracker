#!/usr/bin/env node
/**
 * Runs the unmodified legacy `js/protocol.js` + `js/parser.js` inside Node's `vm`
 * on every bundled `.PRdemo` fixture and exports reference JSON snapshots for
 * `crates/prdemo-core/tests/js_parity.rs`.
 *
 * Usage:
 *   node tools/js-golden-export.mjs [output.json]
 *   (prints JSON to stdout if no output path is given)
 */

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..");

const PROTOCOL_JS = fs.readFileSync(path.join(REPO_ROOT, "js", "protocol.js"), "utf8");
const PARSER_JS = fs.readFileSync(path.join(REPO_ROOT, "js", "parser.js"), "utf8");
const DATA_JSON = JSON.parse(fs.readFileSync(path.join(REPO_ROOT, "data.json"), "utf8"));

const DEMO_FILES = [
  "examples/august18.PRdemo",
  "examples/nov20.PRdemo",
  "examples/tracker_2018_04_05_20_49_09_black_gold_gpm_cq_64.PRdemo",
  "examples/tracker_2018_04_06_00_24_26_korengal_gpm_insurgency_64.PRdemo",
  "tracker_2021_06_24_14_37_43_kashan_desert_gpm_cq_128.PRdemo",
];

function inflateDemoBuffer(rawBuf) {
  let outBuf = rawBuf;
  if (rawBuf.length >= 2 && rawBuf[0] === 0x78 && rawBuf[1] === 0x9c) {
    outBuf = zlib.inflateSync(rawBuf);
  }
  const ab = new ArrayBuffer(outBuf.byteLength);
  new Uint8Array(ab).set(outBuf);
  return ab;
}

function runLegacyParser(relPath) {
  const fullPath = path.join(REPO_ROOT, relPath);
  const rawBuf = fs.readFileSync(fullPath);
  const arrayBuffer = inflateDemoBuffer(rawBuf);

  const readyCallbacks = [];
  const noopDialog = { newEvent() {}, enableOne() {}, reenable() {} };

  // Build minimal icon / dictionary stubs required by js/parser.js
  const iconsStub = {};
  for (const key of Object.keys(DATA_JSON.atlas)) {
    iconsStub[key] = key;
  }
  const coloredIconsStub = {};
  for (const key of Object.keys(DATA_JSON.atlas)) {
    coloredIconsStub[key] = [key, key, key, key];
  }

  class HealthRendererStub {
    onDamage() {}
  }

  const sandbox = {
    console: { log() {}, error() {}, warn() {} },
    $: (fn) => {
      if (typeof fn === "function") readyCallbacks.push(fn);
    },
    DataView,
    ArrayBuffer,
    Uint8Array,
    Set,
    Math,
    JSON,
    Object,
    String,
    parseInt,
    isNaN,
    NaN,
    clamp: (min, x, max) => Math.min(Math.max(x, min), max),
    HealthRenderer: HealthRendererStub,
    icons: iconsStub,
    coloredIcons: coloredIconsStub,
    KitNameToImageDictionary: DATA_JSON.kits,
    vehicleData: DATA_JSON.vehicles,
    ProjectileTypeToImageName: {
      0: null, 1: "proj_mineat", 2: "proj_mineap", 3: "proj_mineatremote",
      4: "proj_mineap", 5: "proj_c4", 6: "proj_c4satchel", 32: "proj_lat",
      33: "proj_hat", 34: "proj_tow", 35: "proj_aa", 36: "proj_grenadier",
      37: "proj_mortar", 38: "proj_frag", 39: "proj_smoke", 40: null, 41: "proj_smoke",
    },
    ProjectileTypeShouldRotate: {
      0: false, 1: false, 2: false, 3: false, 4: false, 5: false, 6: false,
      32: true, 33: true, 34: true, 35: true, 36: true, 37: true,
      38: false, 39: false, 40: true, 41: false,
    },
    SelectedPlayer: -99999,
    SelectedVehicle: -99999,
    SelectedSquadTeam: -99999,
    SelectedSquadNumber: -99999,
    SquadVehicles: {},
    MapSize: 0,
    killLines: [],
    playerRows: {},
    vehicleTables: {},
    eventDialogs: {
      kills: noopDialog,
      revives: noopDialog,
      chat: noopDialog,
      kitAllocations: noopDialog,
      vehicleDestroyers: noopDialog,
    },
    Stop() {},
    requestUpdate() {},
    playerRow_Create() {},
    onVehicleDataChange() {},
    onPlayerVehicleChange() {},
    onPlayerStatusChanged() {},
    onPlayerTeamOrSquadChange() {},
    onPlayerSelectionInfoChange() {},
    onPlayerLeave() {},
    onNewVehicle() {},
    onVehicleDestroyed() {},
    onSquadNameChanged() {},
    onLoadState() {},
    onReset() {},
    onUpdate() {},
    killLine_Add() {},
  };

  const ctx = vm.createContext(sandbox);
  vm.runInContext(PROTOCOL_JS, ctx, { filename: "js/protocol.js" });
  vm.runInContext(PARSER_JS, ctx, { filename: "js/parser.js" });

  for (const cb of readyCallbacks) cb();

  sandbox.DataBuffer = arrayBuffer;
  sandbox.messageArrayObject.updateNewMessages();
  sandbox.ReadServerDetails();

  // Initial full parse pass (matching ParseDemo_Start / ParseDemo_Part in loading.js)
  sandbox.isFastForwarding = true;
  sandbox.messagePos = 0;
  sandbox.Tick_Count = 0;
  while (sandbox.Update()) {}
  sandbox.isFastForwarding = false;
  sandbox.InitialParse = false;

  const tickCount = sandbox.Tick_Count;
  const totalDuration = sandbox.tickToTime[tickCount] ?? 0;

  // Check if any TICK message had signed i8 < 0 (raw byte >= 128)
  let signedTickDeltaGlitches = 0;
  for (const m of sandbox.messageArrayObject.messages) {
    if (m.getUint8(0) === 0xf1 && m.getUint8(1) >= 128) {
      signedTickDeltaGlitches++;
    }
  }

  // Reset and sample world state sequentially from Reset() using Update()
  // (avoids legacy js/parser.js's saveState() off-by-one bug where goTo(t >= 100) lands at tick t+1).
  sandbox.Reset();
  const sampleTicks = Array.from(
    new Set([
      1,
      Math.max(1, Math.floor(tickCount * 0.25)),
      Math.max(1, Math.floor(tickCount * 0.5)),
      Math.max(1, Math.floor(tickCount * 0.75)),
      Math.max(1, tickCount - 1),
    ])
  ).sort((a, b) => a - b);

  const snapshots = [];
  for (const t of sampleTicks) {
    while (sandbox.Tick_Current < t) {
      sandbox.Update();
    }
    const players = Object.values(sandbox.AllPlayers)
      .map((p) => ({
        id: p.id,
        name: p.name,
        team: p.team,
        squad: p.squad,
        is_squad_leader: Boolean(p.isSquadLeader),
        vehicle_id: p.vehicleid,
        vehicle_seat_name: p.vehicleSeatName,
        vehicle_slot: p.vehicleSlot,
        health: p.health,
        score: p.score,
        score_tw: p.scoreTW,
        kills: p.kills,
        deaths: p.deaths,
        ping: p.ping,
        is_alive: Boolean(p.isAlive),
        is_joining: Boolean(p.isJoining),
        has_pos: !Number.isNaN(p.X),
        x: Number.isNaN(p.X) ? 0 : p.X,
        y: Number.isNaN(p.Y) ? 0 : p.Y,
        z: Number.isNaN(p.Z) ? 0 : p.Z,
        rotation: p.rotation,
        kit: p.kit,
      }))
      .sort((a, b) => a.id - b.id);

    const vehicles = Object.values(sandbox.AllVehicles)
      .map((v) => ({
        id: v.id,
        name: v.name,
        team: v.team,
        has_pos: !Number.isNaN(v.X),
        x: Number.isNaN(v.X) ? 0 : v.X,
        y: Number.isNaN(v.Y) ? 0 : v.Y,
        z: Number.isNaN(v.Z) ? 0 : v.Z,
        rotation: v.rotation,
        health: v.health,
        max_health: v.maxHealth,
        passengers: Array.from(v.Passengers).map(Number).sort((a, b) => a - b),
      }))
      .sort((a, b) => a.id - b.id);

    const flags = Object.values(sandbox.AllFlags)
      .map((f) => ({
        id: f.id,
        team: f.team,
        x: f.X,
        y: f.Y,
        z: f.Z,
        radius: f.Radius,
      }))
      .sort((a, b) => a.id - b.id);

    const fobs = Object.values(sandbox.AllFobs)
      .map((f) => ({ id: f.id, team: f.team, x: f.X, y: f.Y, z: f.Z }))
      .sort((a, b) => a.id - b.id);

    const rallies = Object.entries(sandbox.AllRallies)
      .map(([k, r]) => ({ key: Number(k), team: r.team, squad: r.squad, x: r.X, y: r.Y, z: r.Z }))
      .sort((a, b) => a.key - b.key);

    const caches = Object.values(sandbox.AllCaches)
      .map((c) => ({ id: c.id, x: c.X, y: c.Y, z: c.Z, revealed: Boolean(c.revealed) }))
      .sort((a, b) => a.id - b.id);

    const slOrders = Object.entries(sandbox.AllSLOrders)
      .map(([k, o]) => ({
        key: Number(k),
        team: o.team,
        squad: o.squad,
        order_type: o.type,
        x: o.X,
        y: o.Y,
        z: o.Z,
      }))
      .sort((a, b) => a.key - b.key);

    snapshots.push({
      tick: sandbox.Tick_Current,
      elapsed_s: sandbox.tickToTime[sandbox.Tick_Current] ?? 0,
      tickets1: sandbox.tickets1,
      tickets2: sandbox.tickets2,
      intel: sandbox.intel,
      players,
      vehicles,
      flags,
      fobs,
      rallies,
      caches,
      sl_orders: slOrders,
      proj_count: Object.keys(sandbox.AllProj).length,
    });
  }

  const eventArrays = vm.runInContext("eventArrays", ctx);
  const kills = eventArrays.kills.events.map((k) => ({
    tick: k.tick,
    attacker_id: k.AttackerID,
    attacker_name: k.AttackerName,
    victim_id: k.VictimID,
    victim_name: k.VictimName,
    weapon: k.Weapon,
    distance: typeof k.Distance === "number" ? k.Distance : null,
    is_teamkill: Boolean(k.isTeamkill),
  }));

  const revives = eventArrays.revives.events.map((r) => ({
    tick: r.tick,
    medic_id: r.MedicID,
    medic_name: r.MedicName,
    revived_id: r.RevivedID,
    revived_name: r.RevivedName,
    team: r.team,
  }));

  const chats = eventArrays.chat.events.map((c) => ({
    tick: c.tick,
    channel: c.channel,
    player_id: c.playerID,
    speaker: c.speaker,
    team: c.team,
    text: c.text,
  }));

  const kitAllocations = eventArrays.kitAllocations.events.map((k) => ({
    tick: k.tick,
    player_id: k.playerID,
    player_name: k.playerName,
    team: k.team,
    kit_name: k.kitName,
  }));

  const vehicleDestroyers = eventArrays.vehicleDestroyers.events.map((v) => ({
    tick: v.tick,
    vehicle_id: v.vehicleID,
    vehicle_template: v.vehicleTemplate,
    vehicle_team: v.vehicleTeam,
    destroyer_id: v.destroyerID,
    destroyer_name: v.destroyerName,
    destroyer_team: v.destroyerTeam,
  }));

  return {
    file: relPath,
    header: {
      version: sandbox.Version,
      demo_time_per_tick: sandbox.DemoTimePerTick,
      ip_port: sandbox.IPPort,
      server_name: sandbox.ServerName,
      max_players: sandbox.MaxPlayers,
      round_length: sandbox.roundLength,
      briefing_time: sandbox.briefingtime,
      map_name: sandbox.MapName,
      gamemode: sandbox.GameMode,
      layer: sandbox.Layer,
      opfor_team: sandbox.OpForTeam,
      blufor_team: sandbox.BluForTeam,
      start_time: sandbox.StartTime,
      map_size_header: sandbox.MapSize,
    },
    tick_count: tickCount,
    total_duration: totalDuration,
    signed_tick_delta_glitches: signedTickDeltaGlitches,
    dod_count: sandbox.currentDODList.length,
    snapshots,
    kills,
    revives,
    chats,
    kit_allocations: kitAllocations,
    vehicles_destroyed: vehicleDestroyers,
  };
}

const results = DEMO_FILES.map(runLegacyParser);
const json = JSON.stringify(results, null, 2);

const outPath = process.argv[2];
if (outPath) {
  fs.writeFileSync(outPath, json, "utf8");
  console.error(`Wrote golden parity snapshots for ${results.length} demos to ${outPath}`);
} else {
  process.stdout.write(json);
}
