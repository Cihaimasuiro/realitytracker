//! Full-bleed interactive tactical map canvas (hardware-tinted rotated atlas quads,
//! DOD polygons, PR grid, FOV cones, live kill flash lines, death/revive markers,
//! follow lock, desktop zoom-to-cursor, and mobile 2-finger pinch + tap-vs-drag guard).

use eframe::egui::{
    epaint::{Mesh, Vertex},
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, TextureId, Ui, Vec2,
};
use prdemo_assets::AssetCatalog;
use prdemo_core::{
    InterpolatedWorld, Replay, SlOrderType, Team, VehicleSeatSlot, WorldState, HEALTH_ERROR,
    HEALTH_WRECK,
};
use serde::{Deserialize, Serialize};

use crate::camera::{Camera, FollowTarget};
use crate::theme;

/// Minimum pointer movement (points) before a touch/mouse press becomes a pan drag instead of a tap.
const TAP_DRAG_THRESHOLD_PT: f32 = 8.0;
const KILL_LINE_FADE_TICKS: usize = 40;
const REVIVE_PULSE_TICKS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerSettings {
    pub draw_dod: bool,
    pub draw_empty_vehicles: bool,
    pub draw_flag_radius: bool,
    pub draw_kill_lines: bool,
    pub draw_kit_icons: bool,
    pub draw_fov_cones: bool,
    pub draw_player_names: bool,
    pub draw_dead_players: bool,
    pub draw_health_bars: bool,
    pub draw_air_height: bool,
    pub draw_sl_orders: bool,
    pub draw_projectiles: bool,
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
            draw_kit_icons: true,
            draw_fov_cones: true,
            draw_player_names: false,
            draw_dead_players: true,
            draw_health_bars: true,
            draw_air_height: true,
            draw_sl_orders: false,
            draw_projectiles: true,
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
}

#[derive(Debug, Clone, Copy)]
pub struct IncidentHighlight {
    pub world_x: f32,
    pub world_z: f32,
    pub remaining_s: f32,
}

#[derive(Debug, Default)]
pub struct CanvasInteractionState {
    press_origin: Option<Pos2>,
    dragged_beyond_tap: bool,
    last_click_time: f64,
    last_click_pos: Option<Pos2>,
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
    pub camera: &'a mut Camera,
    pub highlight: Option<IncidentHighlight>,
    pub overlay_blocks_input: bool,
    pub is_mobile: bool,
    pub interaction: &'a mut CanvasInteractionState,
}

pub struct CanvasResult {
    pub canvas_rect: Rect,
    pub stop_follow_clicked: bool,
}

/// Draws the interactive tactical map inside `ui`'s remaining rect and handles pan/zoom/tap.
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

    // --- 1. Input handling (strictly gated when overlay/dropdown/sheet is open) ---
    if !ctx.overlay_blocks_input {
        handle_camera_and_selection(ui, &response, canvas_rect, map_size_km, ctx);
    } else {
        ctx.interaction.press_origin = None;
        ctx.interaction.dragged_beyond_tap = false;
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
        // Procedural dark tactical grid fallback when map texture is loading or offline.
        painter.rect_filled(
            map_rect,
            CornerRadius::ZERO,
            Color32::from_rgb(0x0D, 0x12, 0x18),
        );
        draw_pr_grid(&painter, map_rect, true);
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
        draw_pr_grid(&painter, map_rect, false);
    }

    // Scale icons gently on narrow mobile screens so clustered firefights stay crisp at zoom 1.0.
    let viewport_scale = (canvas_rect.width().min(canvas_rect.height()) / 760.0).clamp(0.70, 1.0);
    let scale = ctx.layers.ui_scale.clamp(0.5, 2.5) * viewport_scale;

    // Flags
    draw_flags(&painter, canvas_rect, map_size_km, scale, ctx);

    // FOBs, Rallies, Insurgency Caches
    draw_fobs(&painter, canvas_rect, map_size_km, scale, ctx);
    draw_rallies(&painter, canvas_rect, map_size_km, scale, ctx);
    draw_caches(&painter, canvas_rect, map_size_km, scale, ctx);

    // Active Kill Flash Lines + Death/Revive Markers
    if ctx.layers.draw_kill_lines {
        draw_kill_and_revive_effects(&painter, canvas_rect, map_size_km, scale, ctx);
    }

    // Players (on foot) + FOV cones for crewed vehicles
    draw_players(&painter, canvas_rect, map_size_km, scale, ctx);

    // Vehicles & Deployables
    draw_vehicles(&painter, canvas_rect, map_size_km, scale, ctx);

    // Projectiles
    if ctx.layers.draw_projectiles {
        draw_projectiles(&painter, canvas_rect, map_size_km, scale, ctx);
    }

    // SL Orders
    draw_sl_orders(&painter, canvas_rect, map_size_km, scale, ctx);

    // Incident highlight reticle pulse (from clicking an item in FEED)
    if let Some(hl) = ctx.highlight {
        let p = ctx
            .camera
            .world_to_screen(canvas_rect, map_size_km, hl.world_x, hl.world_z);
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

    // --- 4. Top-left FOLLOWING pill overlay ---
    let mut stop_follow_clicked = false;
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
        let pill_pos = pos2(canvas_rect.left() + 10.0, canvas_rect.top() + 10.0);
        let galley = painter.layout_no_wrap(
            label,
            FontId::new(11.0, theme::semibold_family()),
            theme::INVERTED_FG,
        );
        let pill_rect = Rect::from_min_size(pill_pos, galley.size() + vec2(16.0, 8.0));
        painter.rect_filled(pill_rect, CornerRadius::ZERO, theme::INVERTED_BG);
        painter.galley(pill_rect.min + vec2(8.0, 4.0), galley, theme::INVERTED_FG);
        let pill_resp = ui.interact(pill_rect, ui.scope_id().with("follow_pill"), Sense::click());
        if pill_resp.clicked() {
            stop_follow_clicked = true;
        }
    }

    CanvasResult {
        canvas_rect,
        stop_follow_clicked,
    }
}

fn handle_camera_and_selection(
    ui: &Ui,
    response: &eframe::egui::Response,
    canvas_rect: Rect,
    map_size_km: f32,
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

    // 3. Single-finger / mouse pan with strict tap-vs-drag threshold
    let (primary_down, pointer_pos) = ui
        .ctx()
        .input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));

    if response.is_pointer_button_down_on() {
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

    if response.dragged() && ctx.interaction.dragged_beyond_tap {
        let delta = response.drag_delta();
        if delta.length_sq() > 0.0 {
            ctx.camera
                .pan_by_screen_delta(canvas_rect, map_size_km, delta);
        }
    }

    if response.clicked() && !ctx.interaction.dragged_beyond_tap {
        if let Some(click_pos) = response.interact_pointer_pos() {
            let now = ui.ctx().input(|i| i.time);
            let is_double = !ctx.is_mobile
                && (now - ctx.interaction.last_click_time) < 0.28
                && ctx
                    .interaction
                    .last_click_pos
                    .is_some_and(|p| p.distance(click_pos) < 16.0);
            ctx.interaction.last_click_time = now;
            ctx.interaction.last_click_pos = Some(click_pos);

            let hit = pick_entity(click_pos, canvas_rect, map_size_km, ctx);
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

fn pick_entity(
    click_pos: Pos2,
    canvas_rect: Rect,
    map_size_km: f32,
    ctx: &CanvasDrawContext<'_>,
) -> Selection {
    let hit_radius = if ctx.is_mobile { 24.0 } else { 18.0 };
    let mut best_dist_sq = hit_radius * hit_radius;
    let mut best = Selection::None;

    // Check players first (higher priority than empty vehicles)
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

    // Check vehicles
    for iv in &ctx.interp.vehicles {
        let Some(v) = ctx.state.vehicles.get(&iv.id) else {
            continue;
        };
        if v.is_climbing || (!ctx.layers.draw_empty_vehicles && v.passengers.is_empty()) {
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

fn draw_pr_grid(painter: &Painter, map_rect: Rect, prominent: bool) {
    let line_alpha = if prominent { 42 } else { 26 };
    let stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(0xF5, 0xF7, 0xFA, line_alpha),
    );
    let step = map_rect.width() * (150.0 / 2048.0);
    if step < 10.0 {
        return;
    }
    let font = FontId::monospace(10.0);
    let label_col =
        Color32::from_rgba_unmultiplied(0xF5, 0xF7, 0xFA, if prominent { 120 } else { 90 });

    for idx in 0..13usize {
        let offset = step * idx as f32;
        let x = map_rect.left() + offset;
        let y = map_rect.top() + offset;
        if x <= map_rect.right() {
            painter.vline(x, map_rect.top()..=map_rect.bottom(), stroke);
            let col_ch = (b'A' + idx as u8) as char;
            painter.text(
                pos2(x + step * 0.5, map_rect.top() + 8.0),
                Align2::CENTER_CENTER,
                col_ch,
                font.clone(),
                label_col,
            );
        }
        if y <= map_rect.bottom() {
            painter.hline(map_rect.left()..=map_rect.right(), y, stroke);
            painter.text(
                pos2(map_rect.left() + 8.0, y + step * 0.5),
                Align2::CENTER_CENTER,
                format!("{}", idx + 1),
                font.clone(),
                label_col,
            );
        }
    }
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
        let r = 8.0 * scale;
        let pts = vec![
            pos2(p.x, p.y - r),
            pos2(p.x - r, p.y + r * 0.85),
            pos2(p.x + r, p.y + r * 0.85),
        ];
        painter.add(Shape::convex_polygon(
            pts,
            col,
            Stroke::new(1.2, Color32::BLACK),
        ));
        painter.circle_filled(pos2(p.x, p.y + r * 0.25), 2.2 * scale, Color32::BLACK);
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
            6.5 * scale,
            col,
            Stroke::new(1.5, theme::SQUAD_HIGHLIGHT),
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
    // Fading kill lines + death X marker
    for kill in ctx
        .replay
        .events
        .active_kill_lines(ctx.current_tick, KILL_LINE_FADE_TICKS)
    {
        let age = ctx.current_tick.saturating_sub(kill.tick);
        let alpha_f = (1.0 - age as f32 / KILL_LINE_FADE_TICKS as f32).clamp(0.0, 1.0);
        let alpha = (alpha_f * 220.0) as u8;
        if let (Some(ap), Some(vp)) = (kill.attacker_pos, kill.victim_pos) {
            let p1 =
                ctx.camera
                    .world_to_screen(canvas, map_size_km, f32::from(ap.x), f32::from(ap.z));
            let p2 =
                ctx.camera
                    .world_to_screen(canvas, map_size_km, f32::from(vp.x), f32::from(vp.z));
            let team_c = theme::team_color(kill.attacker_team);
            let sq_c = theme::squad_color(kill.attacker_team, kill.attacker_squad);
            let outer = Color32::from_rgba_unmultiplied(sq_c.r(), sq_c.g(), sq_c.b(), alpha / 2);
            let inner = Color32::from_rgba_unmultiplied(team_c.r(), team_c.g(), team_c.b(), alpha);
            painter.line_segment([p1, p2], Stroke::new(3.5 * scale, outer));
            painter.line_segment([p1, p2], Stroke::new(1.5 * scale, inner));

            // Crisp death cross at victim
            let xr = 5.0 * scale;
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
            // Subtle infantry FOV cone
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
                Stroke::NONE,
            ));

            painter.circle(
                sp,
                radius,
                fill_col,
                Stroke::new(
                    if is_selected || p.is_squad_leader {
                        1.8
                    } else {
                        1.0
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
            // Dead / incapacitated hollow ring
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

        if ctx.layers.draw_player_names || is_selected {
            painter.text(
                pos2(sp.x, sp.y + radius + 3.0),
                Align2::CENTER_TOP,
                &p.name,
                name_font.clone(),
                if is_selected {
                    theme::SELECTED_ACCENT
                } else {
                    theme::TEXT
                },
            );
        }
    }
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
        let mut sp = ctx
            .camera
            .world_to_screen(canvas, map_size_km, iv.pos.x, iv.pos.z);
        if ctx.layers.clamp_to_map {
            sp.x = sp.x.clamp(map_rect.left(), map_rect.right());
            sp.y = sp.y.clamp(map_rect.top(), map_rect.bottom());
        }

        let is_selected = matches!(*ctx.selection, Selection::Vehicle(id) if id == iv.id);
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

        let meta = ctx.catalog.vehicle_meta(&v.template);
        let angle = if v.is_uav { 0.0 } else { iv.yaw.to_radians() };
        let sz = 26.0 * scale;
        if !paint_atlas_sprite(
            painter,
            ctx,
            meta.minimap_icon,
            sp,
            Vec2::splat(sz),
            angle,
            tint,
        ) {
            painter.rect_filled(
                Rect::from_center_size(sp, Vec2::splat(14.0 * scale)),
                CornerRadius::ZERO,
                tint,
            );
        }

        // Compact occupancy count when crewed
        if !v.passengers.is_empty() {
            let occ_pos = pos2(sp.x + sz * 0.42, sp.y - sz * 0.42);
            painter.rect_filled(
                Rect::from_center_size(occ_pos, vec2(12.0 * scale, 12.0 * scale)),
                CornerRadius::ZERO,
                theme::POPUP_BG,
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
            painter.text(
                pos2(sp.x, sp.y + sz * 0.55),
                Align2::CENTER_TOP,
                format!("{:.2}k", iv.pos.y / 1000.0),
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
                Stroke::new(1.5, theme::SELECTED_ACCENT),
                StrokeKind::Outside,
            );
        }
    }
}

fn draw_projectiles(
    painter: &Painter,
    canvas: Rect,
    map_size_km: f32,
    scale: f32,
    ctx: &CanvasDrawContext<'_>,
) {
    for ip in &ctx.interp.projectiles {
        let Some(pr) = ctx.state.projectiles.get(&ip.id) else {
            continue;
        };
        let sp = ctx
            .camera
            .world_to_screen(canvas, map_size_km, ip.pos.x, ip.pos.z);
        let tint = theme::team_color(pr.team);
        let angle = if pr.proj_type.should_rotate() {
            ip.yaw.to_radians()
        } else {
            0.0
        };
        let painted = pr.proj_type.icon_name().is_some_and(|icon| {
            paint_atlas_sprite(
                painter,
                ctx,
                icon,
                sp,
                Vec2::splat(16.0 * scale),
                angle,
                tint,
            )
        });
        if !painted {
            let r = 3.5 * scale;
            painter.line_segment(
                [pos2(sp.x - r, sp.y - r), pos2(sp.x + r, sp.y + r)],
                Stroke::new(1.5, tint),
            );
            painter.line_segment(
                [pos2(sp.x + r, sp.y - r), pos2(sp.x - r, sp.y + r)],
                Stroke::new(1.5, tint),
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
        // Draw dashed/solid vector from SL to order if squad is selected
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
        painter.text(
            pos2(op.x + r + 3.0, op.y - r),
            Align2::LEFT_TOP,
            format!("S{}", order.squad),
            font.clone(),
            theme::team_color(order.team),
        );
    }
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
