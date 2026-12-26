//! Full-bleed interactive tactical map canvas:
//! - Hardware-tinted rotated atlas quads with dark contrast halos & zero boat fallbacks (`[?]` diamond)
//! - Exact PR:BF2 13×13 grid (`50/2048` margin, `150/2048` square) + sticky `A–M`/`1–13` headers & live cursor `K11-kp5`
//! - Projectile launch-origin trails + post-impact linger + generous hit-testing
//! - Configurable kill-line persistence + locked Shooter→Victim forensic sightline
//! - Fading player/vehicle movement breadcrumb trails + pinned ("Find Me") gold ring
//! - Live opaque `#080B0E` hover tooltips (vehicle crew, player stats, missile owner & launch grid)
//! - Tactical Ruler tool (`M` / right-click drag) + smooth desktop zoom-to-cursor & mobile 2-finger pinch

use eframe::egui::{
    epaint::{Mesh, Vertex},
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, PointerButton, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, TextureId, Ui, Vec2,
};
use prdemo_assets::AssetCatalog;
use prdemo_core::{
    format_armed_duration, world_bearing_deg, world_distance_2d, world_to_pr_grid,
    InterpolatedWorld, OrdnanceClass, ProjectileTrack, Replay, SlOrderType, Team, Vec3i16,
    VehicleSeatSlot, WorldState, HEALTH_ERROR, HEALTH_WRECK, PR_GRID_OFFSET_UV, PR_GRID_STEP_UV,
};
use serde::{Deserialize, Serialize};

use crate::camera::{Camera, FollowTarget};
use crate::theme;

/// Minimum pointer movement (points) before a touch/mouse press becomes a pan drag instead of a tap.
const TAP_DRAG_THRESHOLD_PT: f32 = 8.0;
const REVIVE_PULSE_TICKS: usize = 20;
/// Seconds a projectile stays visible & clickable after impact/removal.
pub const PROJECTILE_LINGER_SECS: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum KillLineMode {
    Seconds5,
    #[default]
    Seconds15,
    Seconds60,
    SelectedPlayer,
    AllMatch,
}

impl KillLineMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Seconds5 => "5s",
            Self::Seconds15 => "15s",
            Self::Seconds60 => "60s",
            Self::SelectedPlayer => "SEL",
            Self::AllMatch => "ALL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TrailMode {
    Off,
    #[default]
    Seconds30,
    Seconds120,
    CurrentLife,
}

impl TrailMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Seconds30 => "30s",
            Self::Seconds120 => "120s",
            Self::CurrentLife => "LIFE",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerSettings {
    pub draw_dod: bool,
    pub draw_empty_vehicles: bool,
    pub draw_flag_radius: bool,
    pub draw_kill_lines: bool,
    pub kill_line_mode: KillLineMode,
    pub trail_mode: TrailMode,
    pub draw_kit_icons: bool,
    pub draw_fov_cones: bool,
    pub draw_player_names: bool,
    pub draw_dead_players: bool,
    pub draw_health_bars: bool,
    pub draw_air_height: bool,
    pub draw_sl_orders: bool,
    pub draw_projectiles: bool,
    pub draw_mines_ieds: bool,
    pub draw_projectile_trails: bool,
    pub draw_pr_grid: bool,
    pub clamp_to_map: bool,
    pub ui_scale: f32,
}

impl Default for LayerSettings {
    fn default() -> Self {
        Self {
            draw_dod: true,
            draw_empty_vehicles: true,
            draw_flag_radius: true,
            draw_kill_lines: true,
            kill_line_mode: KillLineMode::Seconds15,
            trail_mode: TrailMode::Seconds30,
            draw_kit_icons: true,
            draw_fov_cones: true,
            draw_player_names: false,
            draw_dead_players: true,
            draw_health_bars: true,
            draw_air_height: true,
            draw_sl_orders: false,
            draw_projectiles: true,
            draw_mines_ieds: true,
            draw_projectile_trails: true,
            draw_pr_grid: false,
            clamp_to_map: true,
            ui_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    None,
    Player(u8),
    Vehicle(i16),
    /// Index into `replay.events.projectile_tracks`.
    Projectile(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoveredEntity {
    Player(u8),
    Vehicle(i16),
    Projectile(usize),
    Fob(i32),
    Rally(u8),
    Cache(u8),
    Flag(i16),
}

#[derive(Debug, Clone, Copy)]
pub struct IncidentHighlight {
    pub world_x: f32,
    pub world_z: f32,
    pub remaining_s: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct RulerMeasurement {
    pub start_world: (f32, f32),
    pub end_world: (f32, f32),
}

#[derive(Debug, Default)]
pub struct CanvasInteractionState {
    press_origin: Option<Pos2>,
    dragged_beyond_tap: bool,
    last_click_time: f64,
    last_click_pos: Option<Pos2>,
    pub ruler: Option<RulerMeasurement>,
    ruler_dragging: bool,
    pub last_cursor_world: Option<(f32, f32)>,
}

pub struct CanvasDrawContext<'a> {
    pub replay: &'a Replay,
    pub current_tick: usize,
    pub state: &'a WorldState,
    pub interp: &'a InterpolatedWorld,
    pub catalog: &'a AssetCatalog,
    pub atlas_tex: Option<TextureId>,
    pub map_tex: Option<TextureId>,
    pub layers: &'a LayerSettings,
    pub selection: &'a mut Selection,
    pub selected_squad: &'a mut Option<(Team, u8)>,
    pub pinned_player: Option<u8>,
    pub locked_kill: Option<usize>,
    pub trail_points: &'a [(usize, Vec3i16)],
    pub ruler_mode: &'a mut bool,
    pub camera: &'a mut Camera,
    pub highlight: Option<IncidentHighlight>,
    pub overlay_blocks_input: bool,
    pub is_mobile: bool,
    pub interaction: &'a mut CanvasInteractionState,
}

pub struct CanvasResult {
    pub canvas_rect: Rect,
    pub stop_follow_clicked: bool,
    pub clear_locked_kill_clicked: bool,
    pub fit_camera_clicked: bool,
}

/// Draws the interactive tactical map inside `ui`'s remaining rect and handles pan/zoom/tap/ruler/hover.
pub fn draw_map_canvas(ui: &mut Ui, ctx: &mut CanvasDrawContext<'_>) -> CanvasResult {
    let available = ui.available_rect_before_wrap();
    let sense = if ctx.overlay_blocks_input {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let response = ui.allocate_rect(available, sense);
    let canvas_rect = response.rect;
    let map_size_km = ctx.replay.details.map_size_km;
    let linger_ticks = ctx.replay.seconds_to_ticks(PROJECTILE_LINGER_SECS);
    let visible_projs: Vec<&ProjectileTrack> =
        if ctx.layers.draw_projectiles || ctx.layers.draw_mines_ieds {
            ctx.replay
                .events
                .visible_projectiles(ctx.current_tick, linger_ticks)
                .into_iter()
                .filter(|tr| {
                    if tr.is_placed_ordnance() {
                        ctx.layers.draw_mines_ieds
                    } else {
                        ctx.layers.draw_projectiles
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

    // --- 1. Input handling (strictly gated when overlay/dropdown/sheet/scoreboard is open) ---
    if !ctx.overlay_blocks_input {
        handle_camera_and_selection(ui, &response, canvas_rect, map_size_km, &visible_projs, ctx);
    } else {
        ctx.interaction.press_origin = None;
        ctx.interaction.dragged_beyond_tap = false;
        ctx.interaction.ruler_dragging = false;
    }

    // Track cursor world coordinate only when pointer is inside the actual minimap bounds
    // (avoids reporting "MARGIN" while cursor rests in the black side letterbox).
    let pre_map_rect = ctx.camera.map_screen_rect(canvas_rect, map_size_km);
    if response.hovered() {
        if let Some(hp) = ui.ctx().input(|i| i.pointer.hover_pos()) {
            if pre_map_rect.contains(hp) {
                ctx.interaction.last_cursor_world =
                    Some(ctx.camera.screen_to_world(canvas_rect, map_size_km, hp));
            }
        }
    }

    // --- 2. Update camera follow lock ---
    if let Some(target) = ctx.camera.follow {
        match target {
            FollowTarget::Player(pid) => {
                if let Some(ip) = ctx.interp.players.iter().find(|p| p.id == pid) {
                    ctx.camera.center_x = ip.pos.x;
                    ctx.camera.center_z = ip.pos.z;
                }
            }
            FollowTarget::Vehicle(vid) => {
                if let Some(iv) = ctx.interp.vehicles.iter().find(|v| v.id == vid) {
                    ctx.camera.center_x = iv.pos.x;
                    ctx.camera.center_z = iv.pos.z;
                }
            }
        }
    }

    // --- 3. Tactical map rendering ---
    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(canvas_rect, CornerRadius::ZERO, theme::BG_CANVAS);

    let map_rect = ctx.camera.map_screen_rect(canvas_rect, map_size_km);
    if let Some(map_tex) = ctx.map_tex {
        painter.image(
            map_tex,
            map_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        painter.rect_filled(
            map_rect,
            CornerRadius::ZERO,
            Color32::from_rgb(0x0D, 0x12, 0x18),
        );
        draw_pr_grid(&painter, canvas_rect, map_rect, true);
    }
    painter.rect_stroke(
        map_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, theme::HAIRLINE),
        StrokeKind::Outside,
    );

    if ctx.layers.draw_dod {
        draw_dod_polygons(
            &painter,
            canvas_rect,
            map_size_km,
            ctx.camera,
            &ctx.replay.dods,
        );
    }
    if ctx.layers.draw_pr_grid && ctx.map_tex.is_some() {
        draw_pr_grid(&painter, canvas_rect, map_rect, false);
    }

    let viewport_scale = (canvas_rect.width().min(canvas_rect.height()) / 760.0).clamp(0.70, 1.0);
    let scale = ctx.layers.ui_scale.clamp(0.5, 2.5) * viewport_scale;

    // Flags, FOBs, Rallies, Caches
    draw_flags(&painter, canvas_rect, map_size_km, scale, ctx);
    draw_fobs(&painter, canvas_rect, map_size_km, scale, ctx);
    draw_rallies(&painter, canvas_rect, map_size_km, scale, ctx);
    draw_caches(&painter, canvas_rect, map_size_km, scale, ctx);

    // Movement breadcrumb trail for selected/followed entity
    if ctx.layers.trail_mode != TrailMode::Off && ctx.trail_points.len() >= 2 {
        draw_movement_trail(&painter, canvas_rect, map_size_km, scale, ctx);
    }

    // Active Kill Lines + Death/Revive Markers + Locked Forensic Sightline
    if ctx.layers.draw_kill_lines || ctx.locked_kill.is_some() {
        draw_kill_and_revive_effects(&painter, canvas_rect, map_size_km, scale, ctx);
    }

    // Players (on foot) + FOV cones
    draw_players(&painter, canvas_rect, map_size_km, scale, ctx);

    // Vehicles & Emplacements
    draw_vehicles(&painter, canvas_rect, map_size_km, scale, ctx);

    // Pinned ("Find Me") gold ring (even if player is inside a vehicle!)
    if let Some(pin_id) = ctx.pinned_player {
        draw_pinned_player_ring(&painter, canvas_rect, map_size_km, scale, pin_id, ctx);
    }

    // Projectiles + Placed Ordnance (Mines / IEDs / C4 / Traps)
    if !visible_projs.is_empty() {
        draw_projectiles(
            &painter,
            canvas_rect,
            map_size_km,
            scale,
            &visible_projs,
            ctx,
        );
    }

    // SL Orders
    draw_sl_orders(&painter, canvas_rect, map_size_km, scale, ctx);

    // Incident highlight reticle pulse
    if let Some(hl) = ctx.highlight {
        draw_incident_reticle(&painter, canvas_rect, map_size_km, ctx.camera, hl);
    }

    // Tactical Ruler overlay
    if let Some(ruler) = ctx.interaction.ruler {
        draw_ruler(&painter, canvas_rect, map_size_km, ctx.camera, ruler);
    }

    // --- 4. Sticky PR Grid edge headers (`A–M` top, `1–13` left) ---
    if ctx.layers.draw_pr_grid || ctx.map_tex.is_none() {
        draw_pr_grid_edge_headers(&painter, canvas_rect, map_rect);
    }

    // --- 5. Top-left FOLLOWING / SIGHTLINE pill overlays ---
    let mut stop_follow_clicked = false;
    let mut clear_locked_kill_clicked = false;
    let mut pill_x = canvas_rect.left() + if ctx.layers.draw_pr_grid { 26.0 } else { 10.0 };
    let pill_y = canvas_rect.top() + if ctx.layers.draw_pr_grid { 24.0 } else { 10.0 };

    if let Some(target) = ctx.camera.follow {
        let label = match target {
            FollowTarget::Player(pid) => ctx
                .state
                .players
                .get(&pid)
                .map(|p| format!("FOLLOWING {} [ESC]", p.name))
                .unwrap_or_else(|| format!("FOLLOWING P#{pid} [ESC]")),
            FollowTarget::Vehicle(vid) => ctx
                .state
                .vehicles
                .get(&vid)
                .map(|v| {
                    let meta = ctx.catalog.vehicle_meta(&v.template);
                    format!("FOLLOWING {} [ESC]", meta.display_name)
                })
                .unwrap_or_else(|| format!("FOLLOWING V#{vid} [ESC]")),
        };
        let galley = painter.layout_no_wrap(
            label,
            FontId::new(11.0, theme::semibold_family()),
            theme::INVERTED_FG,
        );
        let pill_rect = Rect::from_min_size(pos2(pill_x, pill_y), galley.size() + vec2(16.0, 8.0));
        painter.rect_filled(pill_rect, CornerRadius::ZERO, theme::INVERTED_BG);
        painter.galley(pill_rect.min + vec2(8.0, 4.0), galley, theme::INVERTED_FG);
        let pill_resp = ui.interact(pill_rect, ui.scope_id().with("follow_pill"), Sense::click());
        if pill_resp.clicked() {
            stop_follow_clicked = true;
        }
        pill_x = pill_rect.right() + 6.0;
    }

    if let Some(kill_idx) = ctx.locked_kill {
        if let Some(k) = ctx.replay.events.kills.get(kill_idx) {
            let label = format!("SIGHTLINE: {} -> {}  [X]", k.attacker_name, k.victim_name);
            let galley = painter.layout_no_wrap(
                label,
                FontId::new(10.5, theme::semibold_family()),
                theme::INVERTED_FG,
            );
            let pill_rect =
                Rect::from_min_size(pos2(pill_x, pill_y), galley.size() + vec2(14.0, 8.0));
            painter.rect_filled(pill_rect, CornerRadius::ZERO, theme::SELECTED_ACCENT);
            painter.galley(pill_rect.min + vec2(7.0, 4.0), galley, theme::INVERTED_FG);
            let resp = ui.interact(
                pill_rect,
                ui.scope_id().with("sightline_pill"),
                Sense::click(),
            );
            if resp.clicked() {
                clear_locked_kill_clicked = true;
            }
        }
    }

    // --- 6. Bottom-right compact Canvas HUD strip: live PR grid/keypad + zoom + FIT + RULER ---
    let fit_camera_clicked = draw_canvas_corner_hud(ui, &painter, canvas_rect, map_size_km, ctx);

    // --- 7. Live Desktop Hover Tooltip (100% opaque `#080B0E`) ---
    if !ctx.is_mobile && !ctx.overlay_blocks_input && !ctx.interaction.ruler_dragging {
        if let Some(hover_pos) = ui.ctx().input(|i| i.pointer.hover_pos()) {
            if canvas_rect.contains(hover_pos) {
                if let Some(ent) =
                    pick_hover_entity(hover_pos, canvas_rect, map_size_km, &visible_projs, ctx)
                {
                    draw_hover_tooltip(
                        &painter,
                        canvas_rect,
                        hover_pos,
                        map_size_km,
                        ent,
                        &visible_projs,
                        ctx,
                    );
                }
            }
        }
    }

    CanvasResult {
        canvas_rect,
        stop_follow_clicked,
        clear_locked_kill_clicked,
        fit_camera_clicked,
    }
}

fn handle_camera_and_selection(
    ui: &Ui,
    response: &eframe::egui::Response,
    canvas_rect: Rect,
    map_size_km: f32,
    visible_projs: &[&ProjectileTrack],
    ctx: &mut CanvasDrawContext<'_>,
) {
    // 1. Mobile 2-finger pinch-to-zoom & pan
    let multi_touch = ui.ctx().input(|i| i.multi_touch());
    if let Some(mt) = multi_touch {
        if canvas_rect.contains(mt.center_pos) {
            if (mt.zoom_delta - 1.0).abs() > 1e-4 {
                ctx.camera
                    .zoom_around(canvas_rect, map_size_km, mt.center_pos, mt.zoom_delta);
            }
            if mt.translation_delta.length_sq() > 0.01 {
                ctx.camera
                    .pan_by_screen_delta(canvas_rect, map_size_km, mt.translation_delta);
            }
            ctx.interaction.dragged_beyond_tap = true;
            return;
        }
    }

    // 2. Desktop mouse wheel zoom-to-cursor
    if response.hovered() {
        let (scroll_y, pointer_pos) = ui
            .ctx()
            .input(|i| (i.smooth_scroll_delta.y, i.pointer.hover_pos()));
        if scroll_y.abs() > 0.5 {
            let anchor = pointer_pos.unwrap_or_else(|| canvas_rect.center());
            let factor = (1.0 + scroll_y * 0.0025).clamp(0.75, 1.35);
            ctx.camera
                .zoom_around(canvas_rect, map_size_km, anchor, factor);
        }
    }

    // 3. Tactical Ruler via Right-Click drag (desktop) OR Primary drag when `ruler_mode` is active
    let (primary_down, secondary_down, pointer_pos) = ui.ctx().input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.button_down(PointerButton::Secondary),
            i.pointer.interact_pos(),
        )
    });

    if response.drag_started_by(PointerButton::Secondary)
        || (*ctx.ruler_mode && response.drag_started_by(PointerButton::Primary))
    {
        if let Some(pos) = pointer_pos {
            let w = ctx.camera.screen_to_world(canvas_rect, map_size_km, pos);
            ctx.interaction.ruler = Some(RulerMeasurement {
                start_world: w,
                end_world: w,
            });
            ctx.interaction.ruler_dragging = true;
            return;
        }
    }
    if ctx.interaction.ruler_dragging {
        if secondary_down || (*ctx.ruler_mode && primary_down) {
            if let Some(pos) = pointer_pos {
                if let Some(r) = &mut ctx.interaction.ruler {
                    r.end_world = ctx.camera.screen_to_world(canvas_rect, map_size_km, pos);
                }
            }
            return;
        } else {
            ctx.interaction.ruler_dragging = false;
            return;
        }
    }
    if response.clicked_by(PointerButton::Secondary) {
        ctx.interaction.ruler = None;
        return;
    }

    // 4. Single-finger / mouse pan with strict tap-vs-drag threshold
    if response.is_pointer_button_down_on() && !*ctx.ruler_mode {
        if let Some(pos) = pointer_pos {
            match ctx.interaction.press_origin {
                None => {
                    ctx.interaction.press_origin = Some(pos);
                    ctx.interaction.dragged_beyond_tap = false;
                }
                Some(origin) => {
                    if origin.distance(pos) > TAP_DRAG_THRESHOLD_PT {
                        ctx.interaction.dragged_beyond_tap = true;
                    }
                }
            }
        }
    }

    if response.dragged_by(PointerButton::Primary)
        && ctx.interaction.dragged_beyond_tap
        && !*ctx.ruler_mode
    {
        let delta = response.drag_delta();
        if delta.length_sq() > 0.0 {
            ctx.camera
                .pan_by_screen_delta(canvas_rect, map_size_km, delta);
        }
    }

    if response.clicked_by(PointerButton::Primary) && !ctx.interaction.dragged_beyond_tap {
        if let Some(click_pos) = response.interact_pointer_pos() {
            if *ctx.ruler_mode {
                let w = ctx
                    .camera
                    .screen_to_world(canvas_rect, map_size_km, click_pos);
                match ctx.interaction.ruler {
                    None => {
                        ctx.interaction.ruler = Some(RulerMeasurement {
                            start_world: w,
                            end_world: w,
                        });
                    }
                    Some(r) if r.start_world == r.end_world => {
                        ctx.interaction.ruler = Some(RulerMeasurement {
                            start_world: r.start_world,
                            end_world: w,
                        });
                    }
                    Some(_) => {
                        ctx.interaction.ruler = None;
                    }
                }
                return;
            }

            let now = ui.ctx().input(|i| i.time);
            let is_double = !ctx.is_mobile
                && (now - ctx.interaction.last_click_time) < 0.28
                && ctx
                    .interaction
                    .last_click_pos
                    .is_some_and(|p| p.distance(click_pos) < 16.0);
            ctx.interaction.last_click_time = now;
            ctx.interaction.last_click_pos = Some(click_pos);

            let hit = pick_entity(click_pos, canvas_rect, map_size_km, visible_projs, ctx);
            if is_double {
                if let Selection::Player(pid) = hit {
                    if let Some(p) = ctx.state.players.get(&pid) {
                        if p.team != Team::Neutral && p.squad > 0 {
                            *ctx.selected_squad = Some((p.team, p.squad));
                        }
                    }
                }
            } else {
                *ctx.selection = hit;
                if matches!(hit, Selection::None) {
                    ctx.camera.follow = None;
                }
            }
        }
    }

    if !primary_down {
        ctx.interaction.press_origin = None;
        ctx.interaction.dragged_beyond_tap = false;
    }
}

fn dist_sq_point_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-4 {
        return p.distance_sq(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    let proj = a + ab * t;
    p.distance_sq(proj)
}

fn projectile_screen_tip(
    tr: &ProjectileTrack,
    canvas: Rect,
    map_size_km: f32,
    ctx: &CanvasDrawContext<'_>,
) -> Pos2 {
    if let Some(ip) = ctx.interp.projectiles.iter().find(|p| p.id == tr.wire_id) {
        if !tr.is_lingering(ctx.current_tick) {
            return ctx
                .camera
                .world_to_screen(canvas, map_size_km, ip.pos.x, ip.pos.z);
        }
    }
    let pos = tr.position_at_tick(ctx.current_tick);
    ctx.camera
        .world_to_screen(canvas, map_size_km, f32::from(pos.x), f32::from(pos.z))
}

fn pick_entity(
    click_pos: Pos2,
    canvas_rect: Rect,
    map_size_km: f32,
    visible_projs: &[&ProjectileTrack],
    ctx: &CanvasDrawContext<'_>,
) -> Selection {
    let hit_radius = if ctx.is_mobile { 24.0 } else { 18.0 };
    let mut best_dist_sq = hit_radius * hit_radius;
    let mut best = Selection::None;

    // 1. Check active/lingering projectiles & placed ordnance (mines/IEDs)
    if !visible_projs.is_empty() {
        for &tr in visible_projs {
            let tip = projectile_screen_tip(tr, canvas_rect, map_size_km, ctx);
            let mut d2 = tip.distance_sq(click_pos);
            let has_trail = if tr.is_placed_ordnance() {
                tr.moved_beyond_m(ctx.current_tick, 5.0)
            } else {
                tr.proj_type.is_flight_ordnance() && ctx.layers.draw_projectile_trails
            };
            if has_trail {
                let spawn_s = ctx.camera.world_to_screen(
                    canvas_rect,
                    map_size_km,
                    f32::from(tr.spawn_pos.x),
                    f32::from(tr.spawn_pos.z),
                );
                d2 = d2.min(dist_sq_point_to_segment(click_pos, spawn_s, tip));
            }
            if d2 < best_dist_sq {
                best_dist_sq = d2;
                best = Selection::Projectile(tr.track_id);
            }
        }
    }

    // 2. Check players (on foot or inside vehicle -> selects vehicle when crewed)
    for ip in &ctx.interp.players {
        let Some(p) = ctx.state.players.get(&ip.id) else {
            continue;
        };
        if p.is_joining || (!p.is_alive && !ctx.layers.draw_dead_players) {
            continue;
        }
        let sp = ctx
            .camera
            .world_to_screen(canvas_rect, map_size_km, ip.pos.x, ip.pos.z);
        let d2 = sp.distance_sq(click_pos);
        if d2 < best_dist_sq {
            best_dist_sq = d2;
            if p.vehicle_id >= 0 && !ctx.state.is_vehicle_container(p.vehicle_id) {
                best = Selection::Vehicle(p.vehicle_id);
            } else {
                best = Selection::Player(ip.id);
            }
        }
    }

    // 3. Check vehicles
    for iv in &ctx.interp.vehicles {
        let Some(v) = ctx.state.vehicles.get(&iv.id) else {
            continue;
        };
        if v.is_climbing || (!ctx.layers.draw_empty_vehicles && v.passengers.is_empty()) {
            continue;
        }
        let meta = ctx.catalog.vehicle_meta(&v.template);
        if meta.minimap_icon == "empty" && meta.is_known {
            continue;
        }
        let sp = ctx
            .camera
            .world_to_screen(canvas_rect, map_size_km, iv.pos.x, iv.pos.z);
        let d2 = sp.distance_sq(click_pos);
        if d2 < best_dist_sq {
            best_dist_sq = d2;
            best = Selection::Vehicle(iv.id);
        }
    }

    best
}

fn pick_hover_entity(
    hover_pos: Pos2,
    canvas_rect: Rect,
    map_size_km: f32,
    visible_projs: &[&ProjectileTrack],
    ctx: &CanvasDrawContext<'_>,
) -> Option<HoveredEntity> {
    match pick_entity(hover_pos, canvas_rect, map_size_km, visible_projs, ctx) {
        Selection::Player(id) => return Some(HoveredEntity::Player(id)),
        Selection::Vehicle(id) => return Some(HoveredEntity::Vehicle(id)),
        Selection::Projectile(id) => return Some(HoveredEntity::Projectile(id)),
        Selection::None => {}
    }

    // Secondary static markers: FOBs, Rallies, Caches, Flags
    let mut best_d2 = 16.0 * 16.0;
    let mut best = None;
    for fob in ctx.state.fobs.values() {
        let sp = ctx.camera.world_to_screen(
            canvas_rect,
            map_size_km,
            f32::from(fob.pos.x),
            f32::from(fob.pos.z),
        );
        let d2 = sp.distance_sq(hover_pos);
        if d2 < best_d2 {
            best_d2 = d2;
            best = Some(HoveredEntity::Fob(fob.id));
        }
    }
    for (&k, rally) in &ctx.state.rallies {
        let sp = ctx.camera.world_to_screen(
            canvas_rect,
            map_size_km,
            f32::from(rally.pos.x),
            f32::from(rally.pos.z),
        );
        let d2 = sp.distance_sq(hover_pos);
        if d2 < best_d2 {
            best_d2 = d2;
            best = Some(HoveredEntity::Rally(k));
        }
    }
    for cache in ctx.state.caches.values() {
        let sp = ctx.camera.world_to_screen(
            canvas_rect,
            map_size_km,
            f32::from(cache.pos.x),
            f32::from(cache.pos.z),
        );
        let d2 = sp.distance_sq(hover_pos);
        if d2 < best_d2 {
            best_d2 = d2;
            best = Some(HoveredEntity::Cache(cache.id));
        }
    }
    for flag in ctx.state.flags.values() {
        let sp = ctx.camera.world_to_screen(
            canvas_rect,
            map_size_km,
            f32::from(flag.pos.x),
            f32::from(flag.pos.z),
        );
        let d2 = sp.distance_sq(hover_pos);
        if d2 < best_d2 {
            best_d2 = d2;
            best = Some(HoveredEntity::Flag(flag.id));
        }
    }
    best
}

fn draw_hover_tooltip(
    painter: &Painter,
    canvas: Rect,
    hover_pos: Pos2,
    map_size_km: f32,
    ent: HoveredEntity,
    visible_projs: &[&ProjectileTrack],
    ctx: &CanvasDrawContext<'_>,
) {
    let mut lines: Vec<(String, Color32, bool)> = Vec::new();
    match ent {
        HoveredEntity::Vehicle(vid) => {
            let Some(v) = ctx.state.vehicles.get(&vid) else {
                return;
            };
            let meta = ctx.catalog.vehicle_meta(&v.template);
            lines.push((
                format!("{}  [{}]", meta.display_name, meta.category),
                theme::team_color(v.team),
                true,
            ));
            let grid = world_to_pr_grid(f32::from(v.pos.x), f32::from(v.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            let hp_str = if v.health == HEALTH_WRECK {
                "WRECK".to_owned()
            } else if v.health == HEALTH_ERROR {
                "HP --".to_owned()
            } else {
                format!("HP {}/{}", v.health, v.max_health)
            };
            lines.push((
                format!(
                    "{} · {} · {} · Crew {}",
                    v.team.label(),
                    hp_str,
                    grid,
                    v.passengers.len()
                ),
                theme::MUTED,
                false,
            ));
            if v.passengers.is_empty() {
                lines.push(("Empty vehicle".to_owned(), theme::MUTED, false));
            } else {
                for &pid in v.passengers.iter().take(8) {
                    if let Some(p) = ctx.state.players.get(&pid) {
                        let sq = if p.squad == 0 {
                            "CMD".to_owned()
                        } else {
                            format!("SQ{}", p.squad)
                        };
                        let kit_short = short_kit(&p.kit);
                        lines.push((
                            format!("  [{sq}] {} ({kit_short} · {:?})", p.name, p.vehicle_slot),
                            theme::TEXT,
                            false,
                        ));
                    }
                }
                if v.passengers.len() > 8 {
                    lines.push((
                        format!("  +{} more passengers", v.passengers.len() - 8),
                        theme::MUTED,
                        false,
                    ));
                }
            }
            if !meta.is_known {
                lines.push((format!("Raw ID: {}", v.template), theme::WARN_AMBER, false));
            }
        }
        HoveredEntity::Player(pid) => {
            let Some(p) = ctx.state.players.get(&pid) else {
                return;
            };
            let sl = if p.is_squad_leader { "SL " } else { "" };
            lines.push((format!("{sl}{}", p.name), theme::team_color(p.team), true));
            let sq = if p.squad == 0 {
                "CMD".to_owned()
            } else {
                format!("SQ {}", p.squad)
            };
            let status = if p.is_alive {
                format!("HP {}", p.health)
            } else {
                "INCAP/DEAD".to_owned()
            };
            let live_prof = ctx
                .replay
                .events
                .player_combat_profile(pid, Some(ctx.current_tick));
            let grid = world_to_pr_grid(f32::from(p.pos.x), f32::from(p.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            lines.push((
                format!(
                    "{} · {sq} · {} · K/D {}/{} · REV {} · {status} · {grid}",
                    p.team.label(),
                    short_kit(&p.kit),
                    p.kills,
                    p.deaths,
                    live_prof.revives_given
                ),
                theme::TEXT,
                false,
            ));
            if p.vehicle_id >= 0 {
                if let Some(v) = ctx.state.vehicles.get(&p.vehicle_id) {
                    let meta = ctx.catalog.vehicle_meta(&v.template);
                    lines.push((
                        format!("Inside: {} ({:?})", meta.display_name, p.vehicle_slot),
                        theme::MUTED,
                        false,
                    ));
                }
            }
        }
        HoveredEntity::Projectile(track_id) => {
            let Some(tr) = visible_projs
                .iter()
                .copied()
                .find(|t| t.track_id == track_id)
                .or_else(|| ctx.replay.events.projectile_tracks.get(track_id))
            else {
                return;
            };
            let display_name = ctx
                .catalog
                .projectile_display_name(&tr.template, tr.proj_type.display_label());
            let origin_grid = world_to_pr_grid(
                f32::from(tr.spawn_pos.x),
                f32::from(tr.spawn_pos.z),
                map_size_km,
            )
            .unwrap_or_else(|| "---".to_owned());

            if tr.is_placed_ordnance() {
                let status_tag = if tr.detonated_tick.is_some_and(|t| ctx.current_tick >= t) {
                    " [DETONATED]"
                } else if tr.is_lingering(ctx.current_tick) {
                    " [CLEARED]"
                } else {
                    ""
                };
                lines.push((
                    format!(
                        "{display_name}  [{}]{status_tag}",
                        tr.ordnance_class.category_tag()
                    ),
                    theme::team_color(tr.team),
                    true,
                ));
                let planter_line = if tr.owner_name.is_empty() {
                    "Placed by: Unknown".to_owned()
                } else if tr.owner_from_wire {
                    format!("Placed by: {}", tr.owner_name)
                } else {
                    format!("Likely placed by: {}", tr.owner_name)
                };
                lines.push((planter_line, theme::SELECTED_ACCENT, false));
                let placed_clock = ctx.replay.elapsed_clock_at_tick(tr.placed_tick());
                let armed_str = format_armed_duration(
                    tr.armed_duration_secs(ctx.current_tick, ctx.replay.details.demo_time_per_tick),
                );
                let moved_str = if tr.moved_beyond_m(ctx.current_tick, 5.0) {
                    let dist = tr.distance_flown_m(ctx.current_tick).round() as u32;
                    format!(" · Moved: {dist}m")
                } else {
                    String::new()
                };
                lines.push((
                    format!(
                        "Placed: {origin_grid} @ {placed_clock} · Armed: {armed_str}{moved_str}"
                    ),
                    theme::TEXT,
                    false,
                ));
                lines.push((tr.template.clone(), theme::MUTED, false));
            } else {
                let linger_tag = if tr.is_lingering(ctx.current_tick) {
                    " [IMPACTED]"
                } else {
                    ""
                };
                lines.push((
                    format!("{display_name}{linger_tag}"),
                    theme::team_color(tr.team),
                    true,
                ));
                let owner_line = if tr.owner_name.is_empty() {
                    "Fired by: Unknown".to_owned()
                } else if tr.owner_from_wire {
                    format!("Fired by: {}", tr.owner_name)
                } else {
                    format!("Likely fired by: {}", tr.owner_name)
                };
                lines.push((owner_line, theme::SELECTED_ACCENT, false));
                let dist = tr.distance_flown_m(ctx.current_tick).round() as u32;
                lines.push((
                    format!("Flight: {dist}m · Launch: {origin_grid} · {}", tr.template),
                    theme::MUTED,
                    false,
                ));
            }
        }
        HoveredEntity::Fob(id) => {
            let Some(f) = ctx.state.fobs.get(&id) else {
                return;
            };
            let grid = world_to_pr_grid(f32::from(f.pos.x), f32::from(f.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            lines.push((
                format!("FOB #{id} ({})", f.team.label()),
                theme::team_color(f.team),
                true,
            ));
            lines.push((format!("Grid {grid}"), theme::MUTED, false));
        }
        HoveredEntity::Rally(key) => {
            let Some(r) = ctx.state.rallies.get(&key) else {
                return;
            };
            let grid = world_to_pr_grid(f32::from(r.pos.x), f32::from(r.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            lines.push((
                format!("RALLY POINT · {} SQ {}", r.team.label(), r.squad),
                theme::team_color(r.team),
                true,
            ));
            lines.push((format!("Grid {grid}"), theme::MUTED, false));
        }
        HoveredEntity::Cache(id) => {
            let Some(c) = ctx.state.caches.get(&id) else {
                return;
            };
            let grid = world_to_pr_grid(f32::from(c.pos.x), f32::from(c.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            lines.push((
                format!(
                    "WEAPONS CACHE #{id} ({})",
                    if c.revealed { "REVEALED" } else { "HIDDEN" }
                ),
                if c.revealed {
                    theme::OPFOR_RED
                } else {
                    theme::WARN_AMBER
                },
                true,
            ));
            lines.push((format!("Grid {grid}"), theme::MUTED, false));
        }
        HoveredEntity::Flag(id) => {
            let Some(f) = ctx.state.flags.get(&id) else {
                return;
            };
            let grid = world_to_pr_grid(f32::from(f.pos.x), f32::from(f.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            lines.push((
                format!("CONTROL POINT #{id} · {}", f.team.label()),
                theme::team_color(f.team),
                true,
            ));
            lines.push((
                format!("Cap Radius: {}m · Grid {grid}", f.radius),
                theme::MUTED,
                false,
            ));
        }
    }

    if lines.is_empty() {
        return;
    }

    let mut galleys = Vec::with_capacity(lines.len());
    let mut max_w = 0.0f32;
    let mut total_h = 0.0f32;
    for (text, col, bold) in lines {
        let font = if bold {
            FontId::new(11.5, theme::semibold_family())
        } else {
            FontId::monospace(10.5)
        };
        let g = painter.layout_no_wrap(text, font, col);
        max_w = max_w.max(g.size().x);
        total_h += g.size().y + 2.0;
        galleys.push((g, col));
    }

    let box_sz = vec2(max_w + 16.0, total_h + 10.0);
    let mut tip_min = pos2(hover_pos.x + 14.0, hover_pos.y + 14.0);
    if tip_min.x + box_sz.x > canvas.right() - 8.0 {
        tip_min.x = (hover_pos.x - box_sz.x - 12.0).max(canvas.left() + 8.0);
    }
    if tip_min.y + box_sz.y > canvas.bottom() - 36.0 {
        tip_min.y = (hover_pos.y - box_sz.y - 12.0).max(canvas.top() + 8.0);
    }
    let tip_rect = Rect::from_min_size(tip_min, box_sz);
    painter.rect(
        tip_rect,
        CornerRadius::ZERO,
        theme::POPUP_BG,
        Stroke::new(1.0, theme::POPUP_BORDER),
        StrokeKind::Inside,
    );
    let mut y = tip_rect.top() + 6.0;
    for (g, col) in galleys {
        let h = g.size().y;
        painter.galley(pos2(tip_rect.left() + 8.0, y), g, col);
        y += h + 2.0;
    }
}

fn draw_canvas_corner_hud(
    ui: &mut Ui,
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    ctx: &mut CanvasDrawContext<'_>,
) -> bool {
    let mut fit_clicked = false;
    let h = if ctx.is_mobile { 32.0 } else { 22.0 };
    let y = canvas.bottom() - h - 10.0;
    let mut right_x = canvas.right() - 8.0;

    // 1. FIT reset button
    let fit_w = if ctx.is_mobile { 44.0 } else { 36.0 };
    let fit_rect = Rect::from_min_size(pos2(right_x - fit_w, y), vec2(fit_w, h));
    let fit_resp = ui.interact(
        fit_rect,
        ui.scope_id().with("canvas_fit_btn"),
        Sense::click(),
    );
    painter.rect(
        fit_rect,
        CornerRadius::ZERO,
        if fit_resp.hovered() {
            theme::INVERTED_BG
        } else {
            theme::POPUP_BG
        },
        Stroke::new(1.0, theme::POPUP_BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        fit_rect.center(),
        Align2::CENTER_CENTER,
        "FIT",
        FontId::new(10.5, theme::semibold_family()),
        if fit_resp.hovered() {
            theme::INVERTED_FG
        } else {
            theme::TEXT
        },
    );
    if fit_resp.clicked() {
        fit_clicked = true;
    }
    right_x = fit_rect.left() - 4.0;

    // 2. RULER [M] toggle button
    let ruler_w = if ctx.is_mobile { 56.0 } else { 64.0 };
    let ruler_rect = Rect::from_min_size(pos2(right_x - ruler_w, y), vec2(ruler_w, h));
    let ruler_resp = ui.interact(
        ruler_rect,
        ui.scope_id().with("canvas_ruler_btn"),
        Sense::click(),
    );
    let r_active = *ctx.ruler_mode || ctx.interaction.ruler.is_some();
    painter.rect(
        ruler_rect,
        CornerRadius::ZERO,
        if r_active || ruler_resp.hovered() {
            theme::INVERTED_BG
        } else {
            theme::POPUP_BG
        },
        Stroke::new(1.0, theme::POPUP_BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        ruler_rect.center(),
        Align2::CENTER_CENTER,
        if ctx.is_mobile { "RULER" } else { "RULER [M]" },
        FontId::new(10.0, theme::semibold_family()),
        if r_active || ruler_resp.hovered() {
            theme::INVERTED_FG
        } else {
            theme::TEXT
        },
    );
    if ruler_resp.clicked() {
        *ctx.ruler_mode = !*ctx.ruler_mode;
        if !*ctx.ruler_mode {
            ctx.interaction.ruler = None;
        }
    }
    right_x = ruler_rect.left() - 4.0;

    // 3. Live cursor PR grid+keypad & zoom pill (Desktop)
    if !ctx.is_mobile {
        let (wx, wz) = ctx
            .interaction
            .last_cursor_world
            .unwrap_or((ctx.camera.center_x, ctx.camera.center_z));
        let grid = world_to_pr_grid(wx, wz, map_size_km).unwrap_or_else(|| "MARGIN".to_owned());
        let txt = format!("{grid}  ·  {:.1}x", ctx.camera.zoom);
        let galley = painter.layout_no_wrap(txt, FontId::monospace(10.5), theme::TEXT);
        let pill_w = galley.size().x + 14.0;
        let pill_rect = Rect::from_min_size(pos2(right_x - pill_w, y), vec2(pill_w, h));
        painter.rect(
            pill_rect,
            CornerRadius::ZERO,
            theme::POPUP_BG,
            Stroke::new(1.0, theme::POPUP_BORDER),
            StrokeKind::Inside,
        );
        painter.galley(
            pos2(
                pill_rect.left() + 7.0,
                pill_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            theme::TEXT,
        );
    }

    fit_clicked
}

fn draw_pr_grid(painter: &Painter, _canvas: Rect, map_rect: Rect, prominent: bool) {
    let line_alpha = if prominent { 46 } else { 32 };
    let stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(0xF5, 0xF7, 0xFA, line_alpha),
    );
    let offset = map_rect.width() * PR_GRID_OFFSET_UV;
    let step = map_rect.width() * PR_GRID_STEP_UV;
    if step < 8.0 {
        return;
    }

    let grid_min_x = map_rect.left() + offset;
    let grid_min_y = map_rect.top() + offset;
    let grid_max_x = grid_min_x + step * 13.0;
    let grid_max_y = grid_min_y + step * 13.0;

    for idx in 0..=13usize {
        let x = grid_min_x + step * idx as f32;
        let y = grid_min_y + step * idx as f32;
        painter.vline(x, grid_min_y..=grid_max_y, stroke);
        painter.hline(grid_min_x..=grid_max_x, y, stroke);
    }
}

fn draw_pr_grid_edge_headers(painter: &Painter, canvas: Rect, map_rect: Rect) {
    let offset = map_rect.width() * PR_GRID_OFFSET_UV;
    let step = map_rect.width() * PR_GRID_STEP_UV;
    if step < 14.0 {
        return;
    }

    let grid_min_x = map_rect.left() + offset;
    let grid_min_y = map_rect.top() + offset;
    let hdr_bg = Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, 224);
    let font = FontId::monospace(10.5);

    // Top sticky column headers A..M
    let top_h = 18.0;
    for idx in 0..13usize {
        let cx = grid_min_x + (idx as f32 + 0.5) * step;
        if cx < canvas.left() + 20.0 || cx > canvas.right() - 6.0 {
            continue;
        }
        let r = Rect::from_center_size(pos2(cx, canvas.top() + top_h * 0.5), vec2(18.0, top_h));
        painter.rect(
            r,
            CornerRadius::ZERO,
            hdr_bg,
            Stroke::new(1.0, theme::HAIRLINE),
            StrokeKind::Inside,
        );
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            (b'A' + idx as u8) as char,
            font.clone(),
            theme::TEXT,
        );
    }

    // Left sticky row headers 1..13
    let left_w = 20.0;
    for idx in 0..13usize {
        let cy = grid_min_y + (idx as f32 + 0.5) * step;
        if cy < canvas.top() + 20.0 || cy > canvas.bottom() - 6.0 {
            continue;
        }
        let r = Rect::from_center_size(pos2(canvas.left() + left_w * 0.5, cy), vec2(left_w, 16.0));
        painter.rect(
            r,
            CornerRadius::ZERO,
            hdr_bg,
            Stroke::new(1.0, theme::HAIRLINE),
            StrokeKind::Inside,
        );
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            format!("{}", idx + 1),
            font.clone(),
            theme::TEXT,
        );
    }
}

fn draw_movement_trail(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    let n = ctx.trail_points.len();
    if n < 2 {
        return;
    }
    let base_col = match *ctx.selection {
        Selection::Player(pid) => ctx
            .state
            .players
            .get(&pid)
            .map_or(theme::SQUAD_HIGHLIGHT, |p| theme::team_color(p.team)),
        Selection::Vehicle(vid) => ctx
            .state
            .vehicles
            .get(&vid)
            .map_or(theme::SQUAD_HIGHLIGHT, |v| theme::team_color(v.team)),
        _ => theme::SQUAD_HIGHLIGHT,
    };

    for i in 1..n {
        let (_, p0) = ctx.trail_points[i - 1];
        let (_, p1) = ctx.trail_points[i];
        let s0 = ctx
            .camera
            .world_to_screen(canvas, map_size_km, f32::from(p0.x), f32::from(p0.z));
        let s1 = ctx
            .camera
            .world_to_screen(canvas, map_size_km, f32::from(p1.x), f32::from(p1.z));
        let frac = i as f32 / n as f32;
        let alpha = (35.0 + frac * 195.0) as u8;
        let col = Color32::from_rgba_unmultiplied(base_col.r(), base_col.g(), base_col.b(), alpha);
        painter.line_segment([s0, s1], Stroke::new(2.0 * scale, col));
    }
    let (_, start_p) = ctx.trail_points[0];
    let sp = ctx.camera.world_to_screen(
        canvas,
        map_size_km,
        f32::from(start_p.x),
        f32::from(start_p.z),
    );
    painter.circle_filled(
        sp,
        3.0 * scale,
        Color32::from_rgba_unmultiplied(base_col.r(), base_col.g(), base_col.b(), 150),
    );
}

fn draw_ruler(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    camera: &Camera,
    ruler: RulerMeasurement,
) {
    let p1 = camera.world_to_screen(
        canvas,
        map_size_km,
        ruler.start_world.0,
        ruler.start_world.1,
    );
    let p2 = camera.world_to_screen(canvas, map_size_km, ruler.end_world.0, ruler.end_world.1);
    let col = theme::SELECTED_ACCENT;

    painter.line_segment(
        [p1, p2],
        Stroke::new(3.5, Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, 180)),
    );
    painter.line_segment([p1, p2], Stroke::new(1.8, col));

    for pt in [p1, p2] {
        painter.circle(pt, 4.5, theme::POPUP_BG, Stroke::new(1.5, col));
    }

    let dist = world_distance_2d(
        ruler.start_world.0,
        ruler.start_world.1,
        ruler.end_world.0,
        ruler.end_world.1,
    );
    let bearing = world_bearing_deg(
        ruler.start_world.0,
        ruler.start_world.1,
        ruler.end_world.0,
        ruler.end_world.1,
    );
    let g1 = world_to_pr_grid(ruler.start_world.0, ruler.start_world.1, map_size_km)
        .unwrap_or_else(|| "---".to_owned());
    let g2 = world_to_pr_grid(ruler.end_world.0, ruler.end_world.1, map_size_km)
        .unwrap_or_else(|| "---".to_owned());
    let label = format!("{:.0}m · {:03.0} deg · {g1} -> {g2}", dist, bearing);
    let galley = painter.layout_no_wrap(label, FontId::monospace(11.0), theme::SELECTED_ACCENT);
    let mid = pos2((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5 - 16.0);
    let box_sz = galley.size() + vec2(12.0, 6.0);
    let rect = Rect::from_center_size(mid, box_sz);
    painter.rect(
        rect,
        CornerRadius::ZERO,
        theme::POPUP_BG,
        Stroke::new(1.0, col),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(6.0, 3.0), galley, theme::SELECTED_ACCENT);
}

fn draw_dod_polygons(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    camera: &Camera,
    dods: &[prdemo_core::DodPolygon],
) {
    for dod in dods {
        if dod.inverted || dod.points.len() < 3 {
            continue;
        }
        let pts: Vec<Pos2> = dod
            .points
            .iter()
            .map(|&(x, z)| camera.world_to_screen(canvas, map_size_km, x, z))
            .collect();
        let (fill, stroke) = match dod.team {
            Team::Opfor => (
                Color32::from_rgba_unmultiplied(0x4D, 0xB8, 0xFF, 38),
                Color32::from_rgba_unmultiplied(0x4D, 0xB8, 0xFF, 110),
            ),
            Team::Blufor => (
                Color32::from_rgba_unmultiplied(0xE8, 0x45, 0x45, 38),
                Color32::from_rgba_unmultiplied(0xE8, 0x45, 0x45, 110),
            ),
            Team::Neutral => (
                Color32::from_rgba_unmultiplied(0x8A, 0x96, 0xA3, 45),
                Color32::from_rgba_unmultiplied(0x8A, 0x96, 0xA3, 120),
            ),
        };
        painter.add(Shape::convex_polygon(pts, fill, Stroke::new(1.0, stroke)));
    }
}

fn draw_flags(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    let opfor_key = ctx.catalog.cp_flag_key(&ctx.replay.details.opfor_team);
    let blufor_key = ctx.catalog.cp_flag_key(&ctx.replay.details.blufor_team);

    for flag in ctx.state.flags.values() {
        let p = ctx.camera.world_to_screen(
            canvas,
            map_size_km,
            f32::from(flag.pos.x),
            f32::from(flag.pos.z),
        );
        let col = theme::team_color(flag.team);
        if ctx.layers.draw_flag_radius && flag.radius > 0 {
            let r = ctx
                .camera
                .meters_to_px(canvas, map_size_km, f32::from(flag.radius));
            let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 26);
            let stroke = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 150);
            painter.circle(p, r, fill, Stroke::new(1.0, stroke));
        }

        let key = match flag.team {
            Team::Opfor => opfor_key.as_str(),
            Team::Blufor => blufor_key.as_str(),
            Team::Neutral => "neutral_cp",
        };
        let sz = 24.0 * scale;
        if !paint_atlas_sprite(painter, ctx, key, p, Vec2::splat(sz), 0.0, Color32::WHITE) {
            painter.circle_filled(p, 8.0 * scale, col);
        }
    }
}

fn draw_fobs(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    for fob in ctx.state.fobs.values() {
        let p = ctx.camera.world_to_screen(
            canvas,
            map_size_km,
            f32::from(fob.pos.x),
            f32::from(fob.pos.z),
        );
        let col = theme::team_color(fob.team);
        let r = 8.5 * scale;
        let pts = vec![
            pos2(p.x, p.y - r),
            pos2(p.x - r, p.y + r * 0.85),
            pos2(p.x + r, p.y + r * 0.85),
        ];
        painter.add(Shape::convex_polygon(
            pts,
            col,
            Stroke::new(1.4, Color32::BLACK),
        ));
        painter.circle_filled(pos2(p.x, p.y + r * 0.25), 2.3 * scale, Color32::BLACK);
    }
}

fn draw_rallies(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    let font = FontId::new(9.5 * scale, theme::semibold_family());
    for rally in ctx.state.rallies.values() {
        let p = ctx.camera.world_to_screen(
            canvas,
            map_size_km,
            f32::from(rally.pos.x),
            f32::from(rally.pos.z),
        );
        let col = theme::team_color(rally.team);
        painter.circle(
            p,
            6.8 * scale,
            col,
            Stroke::new(1.6, theme::SQUAD_HIGHLIGHT),
        );
        let txt = if rally.squad == 0 {
            "C".to_owned()
        } else {
            rally.squad.to_string()
        };
        painter.text(p, Align2::CENTER_CENTER, txt, font.clone(), Color32::WHITE);
    }
}

fn draw_caches(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    for cache in ctx.state.caches.values() {
        let p = ctx.camera.world_to_screen(
            canvas,
            map_size_km,
            f32::from(cache.pos.x),
            f32::from(cache.pos.z),
        );
        let key = if cache.revealed {
            "CacheRevealed"
        } else {
            "CacheUnrevealed"
        };
        let sz = 22.0 * scale;
        if !paint_atlas_sprite(painter, ctx, key, p, Vec2::splat(sz), 0.0, Color32::WHITE) {
            let col = if cache.revealed {
                theme::OPFOR_RED
            } else {
                theme::WARN_AMBER
            };
            painter.rect_filled(
                Rect::from_center_size(p, Vec2::splat(12.0 * scale)),
                CornerRadius::ZERO,
                col,
            );
        }
    }
}

fn draw_kill_and_revive_effects(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    if ctx.layers.draw_kill_lines {
        let kills: Vec<&prdemo_core::KillEvent> = match ctx.layers.kill_line_mode {
            KillLineMode::Seconds5 => ctx
                .replay
                .events
                .active_kill_lines(ctx.current_tick, ctx.replay.seconds_to_ticks(5.0))
                .iter()
                .collect(),
            KillLineMode::Seconds15 => ctx
                .replay
                .events
                .active_kill_lines(ctx.current_tick, ctx.replay.seconds_to_ticks(15.0))
                .iter()
                .collect(),
            KillLineMode::Seconds60 => ctx
                .replay
                .events
                .active_kill_lines(ctx.current_tick, ctx.replay.seconds_to_ticks(60.0))
                .iter()
                .collect(),
            KillLineMode::SelectedPlayer => {
                let target_pid = match *ctx.selection {
                    Selection::Player(pid) => Some(pid),
                    _ => ctx.pinned_player,
                };
                if let Some(pid) = target_pid {
                    ctx.replay
                        .events
                        .kills_up_to(ctx.current_tick)
                        .iter()
                        .filter(|k| k.attacker_id == pid || k.victim_id == pid)
                        .collect()
                } else {
                    Vec::new()
                }
            }
            KillLineMode::AllMatch => ctx
                .replay
                .events
                .kills_up_to(ctx.current_tick)
                .iter()
                .collect(),
        };

        let fade_window = match ctx.layers.kill_line_mode {
            KillLineMode::Seconds5 => Some(ctx.replay.seconds_to_ticks(5.0)),
            KillLineMode::Seconds15 => Some(ctx.replay.seconds_to_ticks(15.0)),
            KillLineMode::Seconds60 => Some(ctx.replay.seconds_to_ticks(60.0)),
            KillLineMode::SelectedPlayer | KillLineMode::AllMatch => None,
        };

        for kill in kills {
            if kill.is_suicide() {
                continue;
            }
            let alpha_f = match fade_window {
                Some(w) => {
                    let age = ctx.current_tick.saturating_sub(kill.tick);
                    (1.0 - age as f32 / w.max(1) as f32).clamp(0.15, 1.0)
                }
                None => 0.65,
            };
            let alpha = (alpha_f * 220.0) as u8;
            if let (Some(ap), Some(vp)) = (kill.attacker_pos, kill.victim_pos) {
                let p1 = ctx.camera.world_to_screen(
                    canvas,
                    map_size_km,
                    f32::from(ap.x),
                    f32::from(ap.z),
                );
                let p2 = ctx.camera.world_to_screen(
                    canvas,
                    map_size_km,
                    f32::from(vp.x),
                    f32::from(vp.z),
                );
                let team_c = theme::team_color(kill.attacker_team);
                let sq_c = theme::squad_color(kill.attacker_team, kill.attacker_squad);
                let outer =
                    Color32::from_rgba_unmultiplied(sq_c.r(), sq_c.g(), sq_c.b(), alpha / 2);
                let inner =
                    Color32::from_rgba_unmultiplied(team_c.r(), team_c.g(), team_c.b(), alpha);
                painter.line_segment([p1, p2], Stroke::new(3.2 * scale, outer));
                painter.line_segment([p1, p2], Stroke::new(1.5 * scale, inner));

                let xr = 4.5 * scale;
                let dc = Color32::from_rgba_unmultiplied(0xFF, 0x55, 0x55, alpha);
                painter.line_segment(
                    [pos2(p2.x - xr, p2.y - xr), pos2(p2.x + xr, p2.y + xr)],
                    Stroke::new(1.5, dc),
                );
                painter.line_segment(
                    [pos2(p2.x + xr, p2.y - xr), pos2(p2.x - xr, p2.y + xr)],
                    Stroke::new(1.5, dc),
                );
            }
        }
    }

    // Locked Forensic Kill Sightline ("Where was I shot from?")
    if let Some(kill_idx) = ctx.locked_kill {
        if let Some(kill) = ctx.replay.events.kills.get(kill_idx) {
            if let (Some(ap), Some(vp)) = (kill.attacker_pos, kill.victim_pos) {
                let p1 = ctx.camera.world_to_screen(
                    canvas,
                    map_size_km,
                    f32::from(ap.x),
                    f32::from(ap.z),
                );
                let p2 = ctx.camera.world_to_screen(
                    canvas,
                    map_size_km,
                    f32::from(vp.x),
                    f32::from(vp.z),
                );
                let col = theme::SELECTED_ACCENT;
                painter.line_segment(
                    [p1, p2],
                    Stroke::new(4.5, Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, 210)),
                );
                painter.line_segment([p1, p2], Stroke::new(2.2, col));

                // Shooter square + Victim X
                painter.rect(
                    Rect::from_center_size(p1, Vec2::splat(10.0)),
                    CornerRadius::ZERO,
                    theme::POPUP_BG,
                    Stroke::new(2.0, theme::team_color(kill.attacker_team)),
                    StrokeKind::Outside,
                );
                let xr = 6.0;
                painter.line_segment(
                    [pos2(p2.x - xr, p2.y - xr), pos2(p2.x + xr, p2.y + xr)],
                    Stroke::new(2.2, theme::OPFOR_RED),
                );
                painter.line_segment(
                    [pos2(p2.x + xr, p2.y - xr), pos2(p2.x - xr, p2.y + xr)],
                    Stroke::new(2.2, theme::OPFOR_RED),
                );

                // Midpoint opaque forensic label (humanized weapon name)
                let from_grid = world_to_pr_grid(f32::from(ap.x), f32::from(ap.z), map_size_km)
                    .unwrap_or_else(|| "---".to_owned());
                let weap = if kill.has_weapon() {
                    format!(" [{}]", ctx.catalog.weapon_display_name(&kill.weapon))
                } else {
                    String::new()
                };
                let dist = kill
                    .distance_m
                    .map(|d| format!(" · {d}m"))
                    .unwrap_or_default();
                let label = format!(
                    "{}{weap} -> {}{dist} · From {from_grid}",
                    kill.attacker_name, kill.victim_name
                );
                let galley = painter.layout_no_wrap(label, FontId::monospace(10.5), col);
                let mid = pos2((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5 - 16.0);
                let rect = Rect::from_center_size(mid, galley.size() + vec2(12.0, 6.0));
                painter.rect(
                    rect,
                    CornerRadius::ZERO,
                    theme::POPUP_BG,
                    Stroke::new(1.0, col),
                    StrokeKind::Inside,
                );
                painter.galley(rect.min + vec2(6.0, 3.0), galley, col);
            }
        }
    }

    // Animated revive cross pulse
    let revives = ctx.replay.events.revives_up_to(ctx.current_tick);
    for rev in revives.iter().rev() {
        let age = ctx.current_tick.saturating_sub(rev.tick);
        if age > REVIVE_PULSE_TICKS {
            break;
        }
        if let Some(pos) = rev.pos {
            let p =
                ctx.camera
                    .world_to_screen(canvas, map_size_km, f32::from(pos.x), f32::from(pos.z));
            let t = age as f32 / REVIVE_PULSE_TICKS as f32;
            let alpha = ((1.0 - t) * 230.0) as u8;
            let c = Color32::from_rgba_unmultiplied(0x39, 0xE5, 0x8C, alpha);
            let r = (6.0 + t * 8.0) * scale;
            painter.circle_stroke(p, r, Stroke::new(1.5, c));
            let cr = 4.0 * scale;
            painter.line_segment(
                [pos2(p.x - cr, p.y), pos2(p.x + cr, p.y)],
                Stroke::new(1.8, c),
            );
            painter.line_segment(
                [pos2(p.x, p.y - cr), pos2(p.x, p.y + cr)],
                Stroke::new(1.8, c),
            );
        }
    }
}

fn draw_players(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    let map_rect = ctx.camera.map_screen_rect(canvas, map_size_km);
    let name_font = FontId::proportional(10.0 * scale);
    let sl_font = FontId::new(10.5 * scale, theme::semibold_family());

    for ip in &ctx.interp.players {
        let Some(p) = ctx.state.players.get(&ip.id) else {
            continue;
        };
        if p.is_joining {
            continue;
        }
        let mut sp = ctx
            .camera
            .world_to_screen(canvas, map_size_km, ip.pos.x, ip.pos.z);
        if ctx.layers.clamp_to_map {
            sp.x = sp.x.clamp(map_rect.left(), map_rect.right());
            sp.y = sp.y.clamp(map_rect.top(), map_rect.bottom());
        }

        let is_selected = matches!(*ctx.selection, Selection::Player(id) if id == ip.id);
        let is_squad_sel = ctx
            .selected_squad
            .is_some_and(|(t, s)| t == p.team && s == p.squad);

        // Player inside vehicle -> draw driver/gunner FOV cone only
        if p.vehicle_id >= 0 && !ctx.state.is_vehicle_container(p.vehicle_id) {
            if ctx.layers.draw_fov_cones {
                let veh_sel =
                    matches!(*ctx.selection, Selection::Vehicle(vid) if vid == p.vehicle_id);
                match p.vehicle_slot {
                    VehicleSeatSlot::Driver => {
                        draw_fov_cone(
                            painter,
                            sp,
                            ip.yaw,
                            20.0 * scale,
                            0.45,
                            theme::team_color(p.team),
                            if veh_sel { 65 } else { 32 },
                        );
                    }
                    VehicleSeatSlot::Gunner if ctx.replay.details.gunner_rotation_supported => {
                        draw_fov_cone(
                            painter,
                            sp,
                            ip.yaw,
                            if veh_sel { 180.0 } else { 55.0 } * scale,
                            if veh_sel { 0.08 } else { 0.14 },
                            theme::team_color(p.team),
                            if veh_sel { 75 } else { 38 },
                        );
                    }
                    _ => {}
                }
            }
            continue;
        }

        if !p.is_alive && !ctx.layers.draw_dead_players {
            continue;
        }

        let radius = if ctx.layers.draw_kit_icons || p.is_squad_leader {
            7.5 * scale
        } else {
            5.5 * scale
        };
        let fill_col = if is_squad_sel {
            theme::SQUAD_HIGHLIGHT
        } else {
            theme::team_color(p.team)
        };
        let stroke_col = if is_selected {
            theme::SELECTED_ACCENT
        } else if p.is_squad_leader {
            Color32::WHITE
        } else {
            Color32::BLACK
        };

        if p.is_alive {
            if ctx.layers.draw_fov_cones && (is_selected || is_squad_sel || ctx.camera.zoom >= 1.5)
            {
                let fov_len = if is_selected { 55.0 } else { 26.0 } * scale;
                draw_fov_cone(
                    painter,
                    sp,
                    ip.yaw,
                    fov_len,
                    0.55,
                    theme::squad_color(p.team, p.squad),
                    if is_selected { 58 } else { 26 },
                );
            }

            // Directional heading triangle
            let rad = ip.yaw.to_radians();
            let dir = vec2(rad.sin(), -rad.cos());
            let perp = vec2(dir.y, -dir.x);
            let tip = sp + dir * (radius + 6.5 * scale);
            let base_l = sp + dir * (radius * 0.5) + perp * (4.0 * scale);
            let base_r = sp + dir * (radius * 0.5) - perp * (4.0 * scale);
            painter.add(Shape::convex_polygon(
                vec![tip, base_l, base_r],
                theme::squad_color(p.team, p.squad),
                Stroke::new(0.7, Color32::BLACK),
            ));

            painter.circle(
                sp,
                radius,
                fill_col,
                Stroke::new(
                    if is_selected || p.is_squad_leader {
                        1.8
                    } else {
                        1.1
                    },
                    stroke_col,
                ),
            );

            if ctx.layers.draw_kit_icons && !p.kit.is_empty() {
                let (kit_key, _) = ctx.catalog.kit_icon(&p.kit);
                paint_atlas_sprite(
                    painter,
                    ctx,
                    kit_key,
                    sp,
                    Vec2::splat(13.0 * scale),
                    0.0,
                    Color32::WHITE,
                );
            } else if p.is_squad_leader {
                let txt = if p.squad == 0 {
                    "C".to_owned()
                } else {
                    p.squad.to_string()
                };
                painter.text(
                    sp,
                    Align2::CENTER_CENTER,
                    txt,
                    sl_font.clone(),
                    Color32::BLACK,
                );
            }

            if ctx.layers.draw_health_bars && p.health > 0 && p.health < 100 {
                draw_health_bar(painter, sp, f32::from(p.health) / 100.0, false, scale);
            }
        } else {
            // Dead / incapacitated hollow ring with dark contrast halo
            painter.circle_stroke(
                sp,
                radius + 1.0,
                Stroke::new(1.4, Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, 190)),
            );
            painter.circle_stroke(sp, radius, Stroke::new(1.6, stroke_col));
            painter.circle_stroke(sp, (radius - 1.5).max(2.0), Stroke::new(1.4, fill_col));
        }

        if is_selected {
            let b = Rect::from_center_size(sp, Vec2::splat((radius + 5.0) * 2.0));
            painter.rect_stroke(
                b,
                CornerRadius::ZERO,
                Stroke::new(1.5, theme::SELECTED_ACCENT),
                StrokeKind::Outside,
            );
        }

        // High-contrast dark-backed player name pill (legible over sand/snow/water!)
        if ctx.layers.draw_player_names || is_selected || ctx.pinned_player == Some(ip.id) {
            let col = if is_selected || ctx.pinned_player == Some(ip.id) {
                theme::SELECTED_ACCENT
            } else {
                theme::TEXT
            };
            paint_backed_label(
                painter,
                pos2(sp.x, sp.y + radius + 3.0),
                &p.name,
                name_font.clone(),
                col,
            );
        }
    }
}

fn draw_pinned_player_ring(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    pin_id: u8,
    ctx: &CanvasDrawContext<'_>,
) {
    let Some(ip) = ctx.interp.players.iter().find(|p| p.id == pin_id) else {
        return;
    };
    let sp = ctx
        .camera
        .world_to_screen(canvas, map_size_km, ip.pos.x, ip.pos.z);
    let r = 15.0 * scale;
    painter.circle_stroke(
        sp,
        r + 1.5,
        Stroke::new(2.5, Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, 200)),
    );
    painter.circle_stroke(sp, r, Stroke::new(2.0, theme::SELECTED_ACCENT));
    painter.circle_stroke(
        sp,
        r + 4.5,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xFF, 0xD1, 0x66, 140)),
    );
}

fn draw_vehicles(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    let map_rect = ctx.camera.map_screen_rect(canvas, map_size_km);
    let label_font = FontId::monospace(10.0 * scale);

    for iv in &ctx.interp.vehicles {
        let Some(v) = ctx.state.vehicles.get(&iv.id) else {
            continue;
        };
        if v.is_climbing || (!ctx.layers.draw_empty_vehicles && v.passengers.is_empty()) {
            continue;
        }
        let meta = ctx.catalog.vehicle_meta(&v.template);
        let is_selected = matches!(*ctx.selection, Selection::Vehicle(id) if id == iv.id);
        // Deployed rifle bipods (`"empty"`) stay invisible unless selected
        if meta.minimap_icon == "empty" && meta.is_known && !is_selected {
            continue;
        }

        let mut sp = ctx
            .camera
            .world_to_screen(canvas, map_size_km, iv.pos.x, iv.pos.z);
        if ctx.layers.clamp_to_map {
            sp.x = sp.x.clamp(map_rect.left(), map_rect.right());
            sp.y = sp.y.clamp(map_rect.top(), map_rect.bottom());
        }

        let has_selected_squad = ctx.selected_squad.is_some_and(|(t, s)| {
            v.passengers.iter().any(|pid| {
                ctx.state
                    .players
                    .get(pid)
                    .is_some_and(|p| p.team == t && p.squad == s)
            })
        });

        let tint = if is_selected {
            Color32::WHITE
        } else if has_selected_squad {
            theme::SQUAD_HIGHLIGHT
        } else {
            theme::team_color(v.team)
        };

        let angle = if v.is_uav { 0.0 } else { iv.yaw.to_radians() };
        let sz = 26.0 * scale;

        let drawn =
            if meta.is_known && !meta.minimap_icon.is_empty() && meta.minimap_icon != "empty" {
                // Subtle dark contrast halo so icons pop over bright desert sand & water
                let _ = paint_atlas_sprite(
                    painter,
                    ctx,
                    meta.minimap_icon,
                    sp,
                    Vec2::splat(sz + 3.0),
                    angle,
                    Color32::from_rgba_unmultiplied(0x06, 0x08, 0x0B, 170),
                );
                paint_atlas_sprite(
                    painter,
                    ctx,
                    meta.minimap_icon,
                    sp,
                    Vec2::splat(sz),
                    angle,
                    tint,
                )
            } else {
                false
            };

        if !drawn {
            // Crisp BF5/BF6 `[?]` tactical diamond for genuinely unknown templates — NEVER a boat!
            draw_unknown_diamond(painter, sp, 9.5 * scale, tint);
        }

        // Compact occupancy count when crewed
        if !v.passengers.is_empty() {
            let occ_pos = pos2(sp.x + sz * 0.42, sp.y - sz * 0.42);
            let occ_rect = Rect::from_center_size(occ_pos, vec2(13.0 * scale, 13.0 * scale));
            painter.rect(
                occ_rect,
                CornerRadius::ZERO,
                theme::POPUP_BG,
                Stroke::new(1.0, theme::POPUP_BORDER),
                StrokeKind::Inside,
            );
            painter.text(
                occ_pos,
                Align2::CENTER_CENTER,
                v.passengers.len().to_string(),
                label_font.clone(),
                theme::TEXT,
            );
        }

        if v.is_flying && ctx.layers.draw_air_height {
            paint_backed_label(
                painter,
                pos2(sp.x, sp.y + sz * 0.55),
                &format!("{:.2}k", iv.pos.y / 1000.0),
                label_font.clone(),
                theme::team_color(v.team),
            );
        }

        if ctx.layers.draw_health_bars && v.health != HEALTH_ERROR && v.max_health > 0 {
            if v.health == HEALTH_WRECK {
                draw_health_bar(painter, sp, 1.0, true, scale);
            } else if (v.health as u32) < u32::from(v.max_health) {
                let ratio = (f32::from(v.health) / f32::from(v.max_health)).clamp(0.0, 1.0);
                draw_health_bar(painter, sp, ratio, false, scale);
            }
        }

        if is_selected {
            let b = Rect::from_center_size(sp, Vec2::splat(sz + 6.0));
            painter.rect_stroke(
                b,
                CornerRadius::ZERO,
                Stroke::new(1.6, theme::SELECTED_ACCENT),
                StrokeKind::Outside,
            );
        }
    }
}

fn draw_unknown_diamond(painter: &Painter, center: Pos2, r: f32, stroke_col: Color32) {
    let pts = vec![
        pos2(center.x, center.y - r),
        pos2(center.x + r, center.y),
        pos2(center.x, center.y + r),
        pos2(center.x - r, center.y),
    ];
    painter.add(Shape::convex_polygon(
        pts,
        theme::POPUP_BG,
        Stroke::new(1.8, stroke_col),
    ));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        "?",
        FontId::new(r * 1.15, theme::semibold_family()),
        theme::SELECTED_ACCENT,
    );
}

fn draw_projectiles(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    visible_projs: &[&ProjectileTrack],
    ctx: &CanvasDrawContext<'_>,
) {
    for &tr in visible_projs {
        let is_selected = matches!(*ctx.selection, Selection::Projectile(id) if id == tr.track_id);
        let is_lingering = tr.is_lingering(ctx.current_tick);
        let base_tint = if is_selected {
            theme::SELECTED_ACCENT
        } else {
            theme::team_color(tr.team)
        };
        let alpha = if is_selected {
            255
        } else if is_lingering {
            135
        } else {
            240
        };
        let tint =
            Color32::from_rgba_unmultiplied(base_tint.r(), base_tint.g(), base_tint.b(), alpha);
        let tip = projectile_screen_tip(tr, canvas, map_size_km, ctx);

        // Draw trajectory trail:
        // - Flying projectiles: draw whenever `draw_projectile_trails` or selected.
        // - Placed ordnance (mines/IEDs/C4): suppress stationary trails; draw only if it actually
        //   moved > 5m (e.g., a vehicle-mounted bomb car).
        let should_draw_trail = if tr.is_placed_ordnance() {
            tr.moved_beyond_m(ctx.current_tick, 5.0)
                && (ctx.layers.draw_projectile_trails || is_selected)
        } else {
            tr.proj_type.is_flight_ordnance() && (ctx.layers.draw_projectile_trails || is_selected)
        };
        if should_draw_trail {
            let samples = tr.samples_up_to(ctx.current_tick);
            let mut pts: Vec<Pos2> = samples
                .iter()
                .map(|&(_, pos)| {
                    ctx.camera.world_to_screen(
                        canvas,
                        map_size_km,
                        f32::from(pos.x),
                        f32::from(pos.z),
                    )
                })
                .collect();
            if pts.last().is_none_or(|&last| last.distance_sq(tip) > 1.0) {
                pts.push(tip);
            }
            if pts.len() >= 2 {
                let trail_alpha = if is_selected {
                    235
                } else if is_lingering {
                    95
                } else {
                    155
                };
                let trail_col = Color32::from_rgba_unmultiplied(
                    base_tint.r(),
                    base_tint.g(),
                    base_tint.b(),
                    trail_alpha,
                );
                let width = if is_selected { 2.2 } else { 1.4 } * scale;
                for seg in pts.windows(2) {
                    painter.line_segment(
                        [seg[0], seg[1]],
                        Stroke::new(
                            width + 1.2,
                            Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, trail_alpha / 2),
                        ),
                    );
                    painter.line_segment([seg[0], seg[1]], Stroke::new(width, trail_col));
                }

                // Launch origin diamond/crosshair
                let origin = pts[0];
                if is_selected {
                    let r = 6.5 * scale;
                    painter.rect_stroke(
                        Rect::from_center_size(origin, Vec2::splat(r * 2.0)),
                        CornerRadius::ZERO,
                        Stroke::new(1.8, theme::SELECTED_ACCENT),
                        StrokeKind::Outside,
                    );
                    painter.circle_filled(origin, 2.5 * scale, theme::SELECTED_ACCENT);
                } else {
                    painter.circle_filled(origin, 2.2 * scale, trail_col);
                }
            }
        }

        // Draw projectile / placed ordnance sprite at tip
        let yaw_deg = ctx
            .interp
            .projectiles
            .iter()
            .find(|p| p.id == tr.wire_id && !is_lingering)
            .map_or(f32::from(tr.last_yaw), |p| p.yaw);
        let angle = if tr.ordnance_class.should_rotate(tr.proj_type) {
            yaw_deg.to_radians()
        } else {
            0.0
        };
        let sz = if is_selected { 20.0 } else { 16.0 } * scale;

        // Distinct dark halo + class-coded frame for placed ordnance so IEDs, AT mines,
        // AP mines/traps, and C4 stand out clearly over bright desert/urban terrain.
        if tr.is_placed_ordnance() {
            let halo_alpha = (u16::from(alpha) * 4 / 5) as u8;
            let halo_bg = Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, halo_alpha);
            let accent = match tr.ordnance_class {
                OrdnanceClass::Ied => Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, alpha),
                OrdnanceClass::AtMine => tint,
                OrdnanceClass::ApMineOrTrap => {
                    Color32::from_rgba_unmultiplied(0xE8, 0x6A, 0x45, alpha)
                }
                OrdnanceClass::C4Explosive => {
                    Color32::from_rgba_unmultiplied(0xFF, 0xD1, 0x66, alpha)
                }
                _ => tint,
            };
            let r = sz * 0.52;
            match tr.ordnance_class {
                OrdnanceClass::Ied | OrdnanceClass::C4Explosive => {
                    let poly = vec![
                        pos2(tip.x, tip.y - r),
                        pos2(tip.x + r, tip.y),
                        pos2(tip.x, tip.y + r),
                        pos2(tip.x - r, tip.y),
                    ];
                    painter.add(Shape::convex_polygon(
                        poly,
                        halo_bg,
                        Stroke::new(1.2, accent),
                    ));
                }
                OrdnanceClass::AtMine => {
                    painter.rect(
                        Rect::from_center_size(tip, Vec2::splat(sz * 0.92)),
                        CornerRadius::ZERO,
                        halo_bg,
                        Stroke::new(1.2, accent),
                        StrokeKind::Outside,
                    );
                }
                _ => {
                    painter.circle_filled(tip, r, halo_bg);
                    painter.circle_stroke(tip, r, Stroke::new(1.1, accent));
                }
            }
        }

        let icon_tint =
            if tr.is_placed_ordnance() && tr.ordnance_class == OrdnanceClass::Ied && !is_selected {
                Color32::from_rgba_unmultiplied(0xFF, 0xD1, 0x66, alpha)
            } else {
                tint
            };
        let painted = tr
            .ordnance_class
            .icon_name(tr.proj_type)
            .is_some_and(|icon| {
                paint_atlas_sprite(painter, ctx, icon, tip, Vec2::splat(sz), angle, icon_tint)
            });
        if !painted {
            let r = 4.0 * scale;
            painter.line_segment(
                [pos2(tip.x - r, tip.y - r), pos2(tip.x + r, tip.y + r)],
                Stroke::new(1.8, tint),
            );
            painter.line_segment(
                [pos2(tip.x + r, tip.y - r), pos2(tip.x - r, tip.y + r)],
                Stroke::new(1.8, tint),
            );
        }

        if is_lingering {
            painter.circle_stroke(tip, 6.0 * scale, Stroke::new(1.1, tint));
        }
        if is_selected {
            painter.rect_stroke(
                Rect::from_center_size(tip, Vec2::splat(sz + 6.0)),
                CornerRadius::ZERO,
                Stroke::new(1.6, theme::SELECTED_ACCENT),
                StrokeKind::Outside,
            );
        }
    }
}

fn draw_sl_orders(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    let font = FontId::new(10.0 * scale, theme::semibold_family());
    for order in ctx.state.sl_orders.values() {
        if order.order_type == SlOrderType::None {
            continue;
        }
        let is_selected_sq = ctx
            .selected_squad
            .is_some_and(|(t, s)| t == order.team && s == order.squad);
        if !ctx.layers.draw_sl_orders && !is_selected_sq {
            continue;
        }
        let op = ctx.camera.world_to_screen(
            canvas,
            map_size_km,
            f32::from(order.pos.x),
            f32::from(order.pos.z),
        );
        let col = match order.order_type {
            SlOrderType::Move => Color32::from_rgb(0xCB, 0xC3, 0x37),
            SlOrderType::Target | SlOrderType::Destroy | SlOrderType::Observe => {
                Color32::from_rgb(0xFF, 0x99, 0x00)
            }
            SlOrderType::Defend | SlOrderType::Build => Color32::from_rgb(0xCA, 0x32, 0xF2),
            _ => theme::MUTED,
        };
        if is_selected_sq {
            if let Some(sl) = ctx
                .state
                .players
                .values()
                .find(|p| p.team == order.team && p.squad == order.squad && p.is_squad_leader)
            {
                if sl.has_pos {
                    let sp = ctx.camera.world_to_screen(
                        canvas,
                        map_size_km,
                        f32::from(sl.pos.x),
                        f32::from(sl.pos.z),
                    );
                    painter.line_segment([sp, op], Stroke::new(1.8, col));
                }
            }
        }
        let r = 6.0 * scale;
        painter.rect_stroke(
            Rect::from_center_size(op, Vec2::splat(r * 2.0)),
            CornerRadius::ZERO,
            Stroke::new(1.5, col),
            StrokeKind::Outside,
        );
        paint_backed_label(
            painter,
            pos2(op.x + r + 10.0, op.y - r),
            &format!("S{}", order.squad),
            font.clone(),
            theme::team_color(order.team),
        );
    }
}

fn draw_incident_reticle(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    camera: &Camera,
    hl: IncidentHighlight,
) {
    let p = camera.world_to_screen(canvas, map_size_km, hl.world_x, hl.world_z);
    let t = (1.0 - (hl.remaining_s / 2.5).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let r = 12.0 + t * 28.0;
    let alpha = ((1.0 - t) * 230.0) as u8;
    let col = Color32::from_rgba_unmultiplied(0xFF, 0xD1, 0x66, alpha);
    let box_rect = Rect::from_center_size(p, Vec2::splat(r * 2.0));
    painter.rect_stroke(
        box_rect,
        CornerRadius::ZERO,
        Stroke::new(2.0, col),
        StrokeKind::Outside,
    );
    painter.line_segment(
        [pos2(p.x - r - 6.0, p.y), pos2(p.x - r + 4.0, p.y)],
        Stroke::new(1.5, col),
    );
    painter.line_segment(
        [pos2(p.x + r - 4.0, p.y), pos2(p.x + r + 6.0, p.y)],
        Stroke::new(1.5, col),
    );
    painter.line_segment(
        [pos2(p.x, p.y - r - 6.0), pos2(p.x, p.y - r + 4.0)],
        Stroke::new(1.5, col),
    );
    painter.line_segment(
        [pos2(p.x, p.y + r - 4.0), pos2(p.x, p.y + r + 6.0)],
        Stroke::new(1.5, col),
    );
}

fn paint_backed_label(
    painter: &Painter,
    top_center: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let sz = galley.size();
    let pad = vec2(3.0, 1.0);
    let rect = Rect::from_min_size(
        pos2(top_center.x - sz.x * 0.5 - pad.x, top_center.y - pad.y),
        sz + pad * 2.0,
    );
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0x08, 0x0B, 0x0E, 204),
    );
    painter.galley(pos2(rect.left() + pad.x, rect.top() + pad.y), galley, color);
}

fn draw_fov_cone(
    painter: &Painter,
    origin: Pos2,
    yaw_deg: f32,
    length: f32,
    half_angle_rad: f32,
    color: Color32,
    alpha: u8,
) {
    let center_rad = yaw_deg.to_radians();
    let a1 = center_rad - half_angle_rad;
    let a2 = center_rad + half_angle_rad;
    let p1 = origin + vec2(a1.sin(), -a1.cos()) * length;
    let p2 = origin + vec2(a2.sin(), -a2.cos()) * length;
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
    painter.add(Shape::convex_polygon(
        vec![origin, p1, p2],
        fill,
        Stroke::NONE,
    ));
}

fn draw_health_bar(painter: &Painter, center: Pos2, ratio: f32, is_wreck: bool, scale: f32) {
    let w = 22.0 * scale;
    let h = 3.5 * scale;
    let min = pos2(center.x - w * 0.5, center.y - 14.0 * scale);
    let bg = Rect::from_min_size(min, vec2(w, h));
    painter.rect_filled(bg, CornerRadius::ZERO, Color32::from_rgb(0x18, 0x1C, 0x20));
    let fg_col = if is_wreck {
        theme::HEALTH_WRECK
    } else if ratio > 0.4 {
        theme::HEALTH_GREEN
    } else {
        theme::OPFOR_RED
    };
    let fg = Rect::from_min_size(min, vec2(w * ratio.clamp(0.0, 1.0), h));
    painter.rect_filled(fg, CornerRadius::ZERO, fg_col);
}

/// Paints a hardware-rotated & hardware-tinted quad directly from the single `atlas_hd` texture.
fn paint_atlas_sprite(
    painter: &Painter,
    ctx: &CanvasDrawContext<'_>,
    key: &str,
    center: Pos2,
    size: Vec2,
    angle_rad: f32,
    tint: Color32,
) -> bool {
    let Some(tex_id) = ctx.atlas_tex else {
        return false;
    };
    let Some(([u0, v0], [u1, v1], _, _)) = ctx.catalog.sprite_uv(key) else {
        return false;
    };

    let hw = size.x * 0.5;
    let hh = size.y * 0.5;
    let (s, c) = angle_rad.sin_cos();
    let rot = |dx: f32, dy: f32| pos2(center.x + dx * c - dy * s, center.y + dx * s + dy * c);

    let mut mesh = Mesh::with_texture(tex_id);
    mesh.vertices = vec![
        Vertex {
            pos: rot(-hw, -hh),
            uv: pos2(u0, v0),
            color: tint,
        },
        Vertex {
            pos: rot(hw, -hh),
            uv: pos2(u1, v0),
            color: tint,
        },
        Vertex {
            pos: rot(hw, hh),
            uv: pos2(u1, v1),
            color: tint,
        },
        Vertex {
            pos: rot(-hw, hh),
            uv: pos2(u0, v1),
            color: tint,
        },
    ];
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    painter.add(Shape::mesh(mesh));
    true
}

#[must_use]
pub fn short_kit(kit: &str) -> String {
    if kit.trim().is_empty() {
        return "INFANTRY".to_owned();
    }
    let role = kit
        .split('_')
        .nth(1)
        .unwrap_or(kit)
        .trim()
        .to_ascii_lowercase();
    match role.as_str() {
        "aa" => "AA".to_owned(),
        "aiat" => "AT / AA".to_owned(),
        "arg1" | "marksman" => "MARKSMAN".to_owned(),
        "assault" => "GRENADIER".to_owned(),
        "at" => "AT".to_owned(),
        "camera" => "COMMANDER".to_owned(),
        "civilian" => "CIVILIAN".to_owned(),
        "engineer" => "ENGINEER".to_owned(),
        "insurgent1" | "insurgent2" | "insurgent3" | "insurgent4" => "INSURGENT".to_owned(),
        "medic" => "MEDIC".to_owned(),
        "mg" => "MG".to_owned(),
        "ninja" => "SPEC OPS".to_owned(),
        "officer" => "OFFICER".to_owned(),
        "pilot" => "PILOT".to_owned(),
        "rifleman" => "RIFLEMAN".to_owned(),
        "riflemanap" => "RIFLEMAN AP".to_owned(),
        "riflemanat" => "RIFLEMAN AT".to_owned(),
        "sapper" => "SAPPER".to_owned(),
        "sniper" => "SNIPER".to_owned(),
        "specialist" => "SPECIALIST".to_owned(),
        "spotter" => "SPOTTER".to_owned(),
        "support" => "SUPPORT".to_owned(),
        "tanker" => "CREWMAN".to_owned(),
        "unarmed" => "UNARMED".to_owned(),
        other => other.replace('_', " ").to_ascii_uppercase(),
    }
}
