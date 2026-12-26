//! Docked collapsible Right Inspector (Desktop), 100% opaque `#080B0E` Bottom Sheet (Mobile),
//! Desktop Bottom-Left & Mobile Selected-Entity Tactical Cards (with brightened vehicle silhouettes,
//! unified live-at-tick K/D, clickable crew chips, `-5s` combat log & projectile launch forensics),
//! and fixed-column BF5/BF6 `Tab` Match Scoreboard Modal.

use std::collections::BTreeSet;

use eframe::egui::{
    pos2, scroll_area::ScrollBarVisibility, text::LayoutJob, vec2, Align, Align2, Area, Color32,
    CornerRadius, FontId, Frame, Id, Image, Layout, Margin, Order, Rect, RichText, Sense, Slider,
    Stroke, StrokeKind, TextEdit, TextFormat, TextureId, Ui,
};
use prdemo_assets::AssetCatalog;
use prdemo_core::{format_armed_duration, world_to_pr_grid, KillEvent, Replay, Team, WorldState};

use crate::camera::FollowTarget;
use crate::canvas::{short_kit, KillLineMode, LayerSettings, Selection, TrailMode};
use crate::safe_insets::SafeInsets;
use crate::theme;

/// Subtle muted color for timestamps, dividers, and secondary tags.
const TIMESTAMP_MUTED: Color32 = Color32::from_rgb(0x7A, 0x84, 0x90);
/// Subtle cool-silver color for weapon tags in FEED & Combat Log.
const WEAPON_TAG_COLOR: Color32 = Color32::from_rgb(0xA8, 0xB5, 0xC4);
/// Subtle dark framed card fill behind top-down vehicle silhouettes.
const SILHOUETTE_BG: Color32 = Color32::from_rgb(0x14, 0x1A, 0x22);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Squads,
    Feed,
    Assets,
    Layers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FeedFilter {
    #[default]
    All,
    Kills,
    Chat,
    Revives,
    Flags,
    Vehicles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FeedScope {
    /// Spoiler-free: events `<= current_tick`, newest first (default during playback).
    #[default]
    Live,
    /// Full match chronological feed.
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AssetsSubTab {
    #[default]
    Active,
    Destroyed,
}

#[derive(Debug, Default)]
pub struct InspectorActions {
    pub select_entity: Option<Selection>,
    pub toggle_squad: Option<(Team, u8)>,
    pub follow_target: Option<Option<FollowTarget>>,
    pub pin_player: Option<Option<u8>>,
    pub focus_world: Option<(f32, f32, bool)>,
    pub jump_to_event: Option<(usize, Option<(f32, f32)>)>,
    /// `(kill_index, pre_roll_seconds)` -> jumps before the kill, centers engagement, locks sightline.
    pub jump_to_kill: Option<(usize, f32)>,
    pub add_bookmark: Option<String>,
    pub remove_bookmark: Option<usize>,
    pub toggle_scoreboard: bool,
    pub toggle_trail_for_selection: bool,
    pub close_mobile_sheet: bool,
    pub inspector_panel_rect: Option<Rect>,
    pub squad_action_max_x: Option<f32>,
    pub squad_kit_icons_drawn: usize,
    pub scroll_viewport_rect: Option<Rect>,
    pub scroll_widget_max_x: Option<f32>,
    pub scoreboard_scroll_checks: Vec<(Rect, f32)>,
    pub sheet_rect: Option<Rect>,
    pub detail_card_rect: Option<Rect>,
    pub first_feed_row_rect: Option<Rect>,
}

fn record_max_x(dst: &mut Option<f32>, max_x: f32) {
    *dst = Some(dst.map_or(max_x, |prev| prev.max(max_x)));
}

pub struct InspectorState<'a> {
    pub replay: Option<&'a Replay>,
    pub state: Option<&'a WorldState>,
    pub current_tick: usize,
    pub catalog: &'a AssetCatalog,
    pub atlas_tex: Option<TextureId>,
    pub active_tab: &'a mut InspectorTab,
    pub feed_filter: &'a mut FeedFilter,
    pub feed_scope: &'a mut FeedScope,
    pub destroyed_scope: &'a mut FeedScope,
    pub feed_query: &'a mut String,
    pub squad_query: &'a mut String,
    pub assets_tab: &'a mut AssetsSubTab,
    pub bookmark_draft: &'a mut String,
    pub layers: &'a mut LayerSettings,
    pub selection: Selection,
    pub selected_squad: Option<(Team, u8)>,
    pub pinned_player: Option<u8>,
    pub follow: Option<FollowTarget>,
    pub is_mobile: bool,
}

/// Formats a kill event cleanly with humanized weapon names, clean `SUICIDE` label (no duplicate
/// `(suicide)` suffix), and parenthesized distances (`(384m)`).
#[must_use]
pub fn format_kill_feed_entry(k: &KillEvent, catalog: &AssetCatalog) -> (&'static str, String) {
    let weap_name = if k.has_weapon() {
        catalog.weapon_display_name(&k.weapon)
    } else {
        String::new()
    };
    let weap = if weap_name.is_empty() {
        String::new()
    } else {
        format!(" [{weap_name}]")
    };
    if k.is_suicide() {
        return ("SUICIDE", format!("{}{weap}", k.victim_name));
    }
    let tag = if k.is_teamkill { "TK" } else { "KILL" };
    let dist = k.distance_m.map(|d| format!(" ({d}m)")).unwrap_or_default();
    (
        tag,
        format!("{}{weap} -> {}{dist}", k.attacker_name, k.victim_name),
    )
}

/// Brightened high-contrast faction tint for vehicle silhouettes over dark `#141A22` card backdrops.
#[must_use]
fn brighten_team_tint(team: Team) -> Color32 {
    let base = theme::team_color(team);
    let mix = |c: u8, hi: u8| ((u16::from(c) * 55 + u16::from(hi) * 45) / 100) as u8;
    Color32::from_rgb(
        mix(base.r(), 0xF5),
        mix(base.g(), 0xF7),
        mix(base.b(), 0xFA),
    )
}

/// Renders the docked Desktop right panel (zero floating jQuery popups).
pub fn draw_desktop_inspector(ui: &mut Ui, st: &mut InspectorState<'_>) -> InspectorActions {
    let mut actions = InspectorActions::default();
    let frame_resp = Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            draw_tab_bar(ui, st.active_tab, false);
            ui.add_space(6.0);
            draw_tab_body(ui, st, &mut actions);
        });
    actions.inspector_panel_rect = Some(frame_resp.response.rect);
    actions
}

/// Renders the sleek Desktop Bottom-Left Selected-Entity Tactical Card (100% opaque `#080B0E`).
pub fn draw_desktop_entity_card(
    ui: &mut Ui,
    canvas_rect: Rect,
    st: &InspectorState<'_>,
) -> InspectorActions {
    let mut actions = InspectorActions::default();
    let (Some(replay), Some(world)) = (st.replay, st.state) else {
        return actions;
    };
    if matches!(st.selection, Selection::None) {
        return actions;
    }

    let card_w = (canvas_rect.width() - 24.0).clamp(270.0, 356.0);
    let max_h = (canvas_rect.height() * 0.46).clamp(140.0, 310.0);
    let anchor_pos = pos2(canvas_rect.left() + 10.0, canvas_rect.bottom() - 10.0);

    let resp = Area::new(Id::unique("desktop_entity_card"))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(anchor_pos)
        .constrain_to(canvas_rect.shrink(6.0))
        .show(ui.ctx(), |ui| {
            theme::opaque_popup_frame(Margin::same(10)).show(ui, |ui| {
                ui.set_width(card_w - 20.0);
                ui.set_max_height(max_h);
                draw_entity_card_contents(ui, replay, world, st, &mut actions, false);
            });
        });

    actions.detail_card_rect = Some(resp.response.rect);
    actions
}

/// Renders Mobile's slide-up 100% opaque `#080B0E` bottom sheet strictly above the playback dock
/// and `safe_insets.bottom`, with a full-screen backdrop that closes the sheet without tapping the map.
pub fn draw_mobile_sheet(
    ui: &mut Ui,
    screen_rect: Rect,
    safe_insets: SafeInsets,
    dock_top_y: f32,
    st: &mut InspectorState<'_>,
) -> InspectorActions {
    let mut actions = InspectorActions::default();
    let max_bottom = dock_top_y.min(safe_insets.safe_bottom_limit(screen_rect));
    let safe_top = safe_insets.safe_top_y(screen_rect) + 52.0;
    let safe_left = safe_insets.safe_left_x(screen_rect);
    let safe_right = safe_insets.safe_right_x(screen_rect);
    let avail_h = (max_bottom - safe_top).max(110.0);
    let sheet_h = (avail_h * 0.72).clamp(avail_h.min(180.0), avail_h);
    let sheet_rect = Rect::from_min_max(
        pos2(safe_left, (max_bottom - sheet_h).max(safe_top)),
        pos2(safe_right, max_bottom),
    );

    let backdrop_rect = Rect::from_min_max(
        pos2(screen_rect.left(), safe_top),
        pos2(screen_rect.right(), sheet_rect.top()),
    );
    Area::new(Id::unique("mobile_sheet_backdrop"))
        .order(Order::Middle)
        .fixed_pos(backdrop_rect.min)
        .show(ui.ctx(), |ui| {
            let resp = ui.allocate_rect(backdrop_rect, Sense::click());
            ui.painter().rect_filled(
                backdrop_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, 96),
            );
            if resp.clicked() {
                actions.close_mobile_sheet = true;
            }
        });

    let area = Area::new(Id::unique("mobile_sheet_foreground"))
        .order(Order::Foreground)
        .fixed_pos(sheet_rect.min)
        .constrain_to(sheet_rect)
        .show(ui.ctx(), |ui| {
            theme::opaque_popup_frame(Margin::same(8)).show(ui, |ui| {
                let inner_w = (sheet_rect.width() - 18.0).max(100.0);
                let inner_h = (sheet_rect.height() - 18.0).max(100.0);
                ui.set_width(inner_w);
                ui.set_min_height(inner_h);
                ui.set_max_height(inner_h);

                draw_tab_bar(ui, st.active_tab, true);
                ui.add_space(6.0);
                let body_h = (inner_h - 50.0).max(60.0);
                ui.allocate_ui_with_layout(
                    vec2(inner_w, body_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_max_height(body_h);
                        draw_tab_body(ui, st, &mut actions);
                    },
                );
            });
        });

    actions.sheet_rect = Some(area.response.rect);
    actions.inspector_panel_rect = Some(area.response.rect);
    actions
}

/// Renders the compact Mobile tap-entity detail card strictly above the playback dock & SafeInsets.
pub fn draw_mobile_entity_card(
    ui: &mut Ui,
    screen_rect: Rect,
    safe_insets: SafeInsets,
    dock_top_y: f32,
    st: &InspectorState<'_>,
) -> InspectorActions {
    let mut actions = InspectorActions::default();
    let (Some(replay), Some(world)) = (st.replay, st.state) else {
        return actions;
    };
    if matches!(st.selection, Selection::None) {
        return actions;
    }

    let max_bottom = dock_top_y.min(safe_insets.safe_bottom_limit(screen_rect)) - 6.0;
    let safe_top = safe_insets.safe_top_y(screen_rect) + 52.0;
    let safe_left = safe_insets.safe_left_x(screen_rect) + 8.0;
    let safe_right = safe_insets.safe_right_x(screen_rect) - 8.0;
    let card_w = (safe_right - safe_left).max(200.0);
    let max_h = (max_bottom - safe_top).clamp(80.0, 175.0);

    let resp = Area::new(Id::unique("mobile_entity_card"))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(safe_left, max_bottom))
        .constrain_to(Rect::from_min_max(
            pos2(safe_left, safe_top),
            pos2(safe_right, max_bottom),
        ))
        .show(ui.ctx(), |ui| {
            theme::opaque_popup_frame(Margin::same(8)).show(ui, |ui| {
                ui.set_width(card_w - 18.0);
                ui.set_max_height(max_h);
                draw_entity_card_contents(ui, replay, world, st, &mut actions, true);
            });
        });
    actions.detail_card_rect = Some(resp.response.rect);
    actions
}

fn draw_entity_card_contents(
    ui: &mut Ui,
    replay: &Replay,
    world: &WorldState,
    st: &InspectorState<'_>,
    actions: &mut InspectorActions,
    is_mobile: bool,
) {
    let btn_h = if is_mobile { 36.0 } else { 22.0 };
    let map_size_km = replay.details.map_size_km;

    match st.selection {
        Selection::Vehicle(vid) => {
            let Some(v) = world.vehicles.get(&vid) else {
                ui.label(
                    RichText::new("Vehicle no longer active at this tick.")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                return;
            };
            let meta = st.catalog.vehicle_meta(&v.template);
            ui.horizontal(|ui| {
                if let (Some(tex), Some(sil_key)) = (st.atlas_tex, meta.hud_silhouette) {
                    if let Some(([u0, v0], [u1, v1], w, h)) = st.catalog.sprite_uv(sil_key) {
                        // Subtle framed `#141A22` icon box + brightened faction tint for crisp hull contrast
                        Frame::NONE
                            .fill(SILHOUETTE_BG)
                            .stroke(Stroke::new(1.0, theme::HAIRLINE))
                            .corner_radius(CornerRadius::ZERO)
                            .inner_margin(Margin::symmetric(5, 3))
                            .show(ui, |ui| {
                                let img = Image::new((tex, vec2(w as f32 * 0.78, h as f32 * 0.78)))
                                    .uv(Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)))
                                    .tint(brighten_team_tint(v.team));
                                ui.add(img);
                            });
                    }
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(meta.display_name)
                            .family(theme::semibold_family())
                            .size(13.0)
                            .color(theme::team_color(v.team)),
                    );
                    ui.label(
                        RichText::new(format!("{} · {}", meta.category, v.template))
                            .monospace()
                            .size(10.0)
                            .color(theme::MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    if ui.add(theme::action("X", vec2(26.0, btn_h))).clicked() {
                        actions.select_entity = Some(Selection::None);
                        actions.follow_target = Some(None);
                    }
                });
            });

            let grid = world_to_pr_grid(f32::from(v.pos.x), f32::from(v.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            ui.label(
                RichText::new(format!(
                    "{} · HP {}/{} · CREW {} · {grid}",
                    v.team.label(),
                    v.health,
                    v.max_health,
                    v.passengers.len()
                ))
                .monospace()
                .size(10.5)
                .color(theme::TEXT),
            );

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let is_fol = st.follow == Some(FollowTarget::Vehicle(vid));
                if ui
                    .add(theme::tile(is_fol, "FOLLOW", vec2(62.0, btn_h)))
                    .clicked()
                {
                    actions.follow_target = Some(if is_fol {
                        None
                    } else {
                        Some(FollowTarget::Vehicle(vid))
                    });
                }
                let trail_on = st.layers.trail_mode != TrailMode::Off;
                if ui
                    .add(theme::tile(trail_on, "TRAIL", vec2(52.0, btn_h)))
                    .clicked()
                {
                    actions.toggle_trail_for_selection = true;
                }
                if v.has_pos && ui.add(theme::action("CENTER", vec2(58.0, btn_h))).clicked() {
                    actions.focus_world = Some((f32::from(v.pos.x), f32::from(v.pos.z), true));
                }
            });

            if !v.passengers.is_empty() {
                ui.add_space(4.0);
                theme::section_header(ui, "CREW");
                ui.add_space(2.0);
                theme::show_tactical_scroll(
                    ui,
                    theme::tactical_scroll("card_veh_crew")
                        .auto_shrink([false, true])
                        .max_height(if is_mobile { 64.0 } else { 96.0 }),
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for &pid in &v.passengers {
                                if let Some(p) = world.players.get(&pid) {
                                    let sq = if p.squad == 0 {
                                        "CMD".to_owned()
                                    } else {
                                        format!("SQ{}", p.squad)
                                    };
                                    let chip = format!("[{sq}] {} ({:?})", p.name, p.vehicle_slot);
                                    if ui
                                        .add(theme::action(&chip, vec2(0.0, 22.0)))
                                        .on_hover_text("Click to inspect crew member")
                                        .clicked()
                                    {
                                        actions.select_entity = Some(Selection::Player(pid));
                                    }
                                }
                            }
                        });
                    },
                );
            }
        }
        Selection::Player(pid) => {
            let Some(p) = world.players.get(&pid) else {
                ui.label(
                    RichText::new("Player disconnected at this tick.")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                return;
            };
            // Unified live-at-tick stats (matches Hover Tooltip & Match Scoreboard 100%)
            let live_prof = replay
                .events
                .player_combat_profile(pid, Some(st.current_tick));
            let full_prof = replay.events.player_combat_profile(pid, None);
            let sl = if p.is_squad_leader { "SL " } else { "" };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{sl}{}", p.name))
                        .family(theme::semibold_family())
                        .size(13.0)
                        .color(theme::team_color(p.team)),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(theme::action("X", vec2(26.0, btn_h))).clicked() {
                        actions.select_entity = Some(Selection::None);
                        actions.follow_target = Some(None);
                    }
                });
            });

            let grid = world_to_pr_grid(f32::from(p.pos.x), f32::from(p.pos.z), map_size_km)
                .unwrap_or_else(|| "---".to_owned());
            ui.horizontal(|ui| {
                let (icon_rect, icon_resp) =
                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                paint_kit_icon(
                    ui.painter(),
                    st.catalog,
                    st.atlas_tex,
                    &p.kit,
                    p.is_alive,
                    icon_rect,
                );
                icon_resp.on_hover_text(short_kit(&p.kit));
                ui.label(
                    RichText::new(format!(
                        "{} · SQ {} · {} · HP {} · {grid}",
                        p.team.label(),
                        p.squad,
                        short_kit(&p.kit),
                        p.health
                    ))
                    .monospace()
                    .size(10.5)
                    .color(theme::MUTED),
                );
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "K {} · D {} · REV {} · TK {}",
                        p.kills, p.deaths, live_prof.revives_given, live_prof.teamkills
                    ))
                    .monospace()
                    .size(11.0)
                    .color(theme::TEXT),
                );
                if i32::from(p.kills) != full_prof.kills as i32
                    || i32::from(p.deaths) != full_prof.deaths as i32
                {
                    ui.label(
                        RichText::new(format!("(Match: {}/{})", full_prof.kills, full_prof.deaths))
                            .monospace()
                            .size(10.0)
                            .color(TIMESTAMP_MUTED),
                    );
                }
            });

            if p.vehicle_id >= 0 {
                if let Some(v) = world.vehicles.get(&p.vehicle_id) {
                    let meta = st.catalog.vehicle_meta(&v.template);
                    if ui
                        .add(theme::action(
                            &format!("IN VEHICLE: {} ({:?})", meta.display_name, p.vehicle_slot),
                            vec2(ui.available_width(), 22.0),
                        ))
                        .clicked()
                    {
                        actions.select_entity = Some(Selection::Vehicle(p.vehicle_id));
                    }
                }
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let is_fol = st.follow == Some(FollowTarget::Player(pid));
                if ui
                    .add(theme::tile(is_fol, "FOLLOW", vec2(58.0, btn_h)))
                    .clicked()
                {
                    actions.follow_target = Some(if is_fol {
                        None
                    } else {
                        Some(FollowTarget::Player(pid))
                    });
                }
                let is_pin = st.pinned_player == Some(pid);
                if ui
                    .add(theme::tile(is_pin, "PIN", vec2(44.0, btn_h)))
                    .on_hover_text("Pin with gold ring across entire match")
                    .clicked()
                {
                    actions.pin_player = Some(if is_pin { None } else { Some(pid) });
                }
                let trail_on = st.layers.trail_mode != TrailMode::Off;
                if ui
                    .add(theme::tile(trail_on, "TRAIL", vec2(48.0, btn_h)))
                    .clicked()
                {
                    actions.toggle_trail_for_selection = true;
                }
                if p.has_pos && ui.add(theme::action("CENTER", vec2(54.0, btn_h))).clicked() {
                    actions.focus_world = Some((f32::from(p.pos.x), f32::from(p.pos.z), true));
                }
            });

            // Combat Profile Log: humanized weapons, `(384m)` distance, extra vertical padding,
            // and muted dimming for future events after `current_tick`.
            if !is_mobile && !full_prof.kill_event_indices.is_empty() {
                ui.add_space(6.0);
                theme::section_header(ui, "COMBAT LOG (CLICK DEATH = -5s REPLAY)");
                ui.add_space(3.0);
                theme::show_tactical_scroll(
                    ui,
                    theme::tactical_scroll("card_player_combat_log")
                        .auto_shrink([false, true])
                        .max_height(118.0),
                    |ui| {
                        let log_w = ui.available_width().max(150.0);
                        ui.set_max_width(log_w);
                        for &k_idx in full_prof.kill_event_indices.iter().rev() {
                            let Some(k) = replay.events.kills.get(k_idx) else {
                                continue;
                            };
                            let clock = replay.elapsed_clock_at_tick(k.tick);
                            let is_future = k.tick > st.current_tick;
                            let is_death = k.victim_id == pid;
                            let weap_human = if k.has_weapon() {
                                st.catalog.weapon_display_name(&k.weapon)
                            } else {
                                String::new()
                            };
                            let dist = k.distance_m.map(|d| format!(" ({d}m)")).unwrap_or_default();

                            let (tag, subject, active_col, pre_roll) = if k.is_suicide() {
                                ("SUICIDE", String::new(), theme::WARN_AMBER, 5.0)
                            } else if is_death {
                                (
                                    "SHOT BY",
                                    format!(" {}{dist}", k.attacker_name),
                                    theme::OPFOR_RED,
                                    5.0,
                                )
                            } else {
                                (
                                    "KILLED",
                                    format!(" {}{dist}", k.victim_name),
                                    theme::SQUAD_HIGHLIGHT,
                                    3.0,
                                )
                            };

                            let mut job = LayoutJob::default();
                            let ts_col = if is_future {
                                Color32::from_rgb(0x56, 0x5F, 0x6A)
                            } else {
                                TIMESTAMP_MUTED
                            };
                            let main_col = if is_future {
                                TIMESTAMP_MUTED
                            } else {
                                active_col
                            };
                            let weap_col = if is_future {
                                Color32::from_rgb(0x63, 0x6D, 0x78)
                            } else {
                                WEAPON_TAG_COLOR
                            };
                            job.append(
                                &format!("{clock}  "),
                                0.0,
                                TextFormat::simple(FontId::monospace(10.5), ts_col),
                            );
                            job.append(
                                tag,
                                0.0,
                                TextFormat::simple(
                                    FontId::new(10.0, theme::semibold_family()),
                                    main_col,
                                ),
                            );
                            if !subject.is_empty() {
                                job.append(
                                    &subject,
                                    0.0,
                                    TextFormat::simple(FontId::monospace(10.5), main_col),
                                );
                            }
                            if !weap_human.is_empty() {
                                job.append(
                                    &format!(" [{weap_human}]"),
                                    0.0,
                                    TextFormat::simple(FontId::monospace(10.0), weap_col),
                                );
                            }

                            let mut btn = ui.add(
                                eframe::egui::Button::new(job)
                                    .fill(theme::INSET)
                                    .stroke(Stroke::new(1.0, theme::HAIRLINE))
                                    .corner_radius(CornerRadius::ZERO)
                                    .wrap()
                                    .min_size(vec2(log_w, 24.0)),
                            );
                            if k.has_weapon() {
                                btn = btn.on_hover_text(format!("Raw weapon ID: {}", k.weapon));
                            }
                            if btn.clicked() {
                                actions.jump_to_kill = Some((k_idx, pre_roll));
                            }
                        }
                    },
                );
            }
        }
        Selection::Projectile(track_id) => {
            let Some(tr) = replay.events.projectile_tracks.get(track_id) else {
                return;
            };
            let display_name = st
                .catalog
                .projectile_display_name(&tr.template, tr.proj_type.display_label());
            let origin_grid = world_to_pr_grid(
                f32::from(tr.spawn_pos.x),
                f32::from(tr.spawn_pos.z),
                map_size_km,
            )
            .unwrap_or_else(|| "---".to_owned());

            if tr.is_placed_ordnance() {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{display_name}  [{}]",
                                tr.ordnance_class.category_tag()
                            ))
                            .family(theme::semibold_family())
                            .size(13.0)
                            .color(theme::team_color(tr.team)),
                        );
                        ui.label(
                            RichText::new(&tr.template)
                                .monospace()
                                .size(10.0)
                                .color(theme::MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ui.add(theme::action("X", vec2(26.0, btn_h))).clicked() {
                            actions.select_entity = Some(Selection::None);
                        }
                    });
                });

                let planter_txt = if tr.owner_name.is_empty() {
                    "Placed by: Unknown".to_owned()
                } else if tr.owner_from_wire {
                    format!("Placed by: {} (wire)", tr.owner_name)
                } else {
                    format!("Likely placed by: {} (inferred)", tr.owner_name)
                };
                ui.label(
                    RichText::new(planter_txt)
                        .monospace()
                        .size(11.0)
                        .color(theme::SELECTED_ACCENT),
                );
                let armed_str = format_armed_duration(
                    tr.armed_duration_secs(st.current_tick, replay.details.demo_time_per_tick),
                );
                let moved_str = if tr.moved_beyond_m(st.current_tick, 5.0) {
                    let dist = tr.distance_flown_m(st.current_tick).round() as u32;
                    format!(" · Moved: {dist}m")
                } else {
                    String::new()
                };
                ui.label(
                    RichText::new(format!(
                        "Placed: {origin_grid} @ {} · Armed: {armed_str}{moved_str}",
                        replay.elapsed_clock_at_tick(tr.placed_tick())
                    ))
                    .monospace()
                    .size(10.5)
                    .color(theme::TEXT),
                );

                let (status_txt, status_col) = if let Some(det_t) = tr.detonated_tick {
                    (
                        format!("Detonated @ {}", replay.elapsed_clock_at_tick(det_t)),
                        theme::WARN_AMBER,
                    )
                } else if let Some(rem_t) = tr.removed_tick {
                    (
                        format!(
                            "Cleared / Removed @ {}",
                            replay.elapsed_clock_at_tick(rem_t)
                        ),
                        theme::MUTED,
                    )
                } else {
                    (
                        "Active through end of match".to_owned(),
                        theme::SQUAD_HIGHLIGHT,
                    )
                };
                ui.label(
                    RichText::new(status_txt)
                        .monospace()
                        .size(10.5)
                        .color(status_col),
                );

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(theme::tile(true, "JUMP TO PLACED", vec2(106.0, btn_h)))
                        .clicked()
                    {
                        actions.jump_to_event = Some((
                            tr.placed_tick(),
                            Some((f32::from(tr.spawn_pos.x), f32::from(tr.spawn_pos.z))),
                        ));
                    }
                    if let Some(end_ev_tick) = tr.detonated_tick.or(tr.removed_tick) {
                        let btn_lbl = if tr.detonated_tick.is_some() {
                            "JUMP TO DETONATION"
                        } else {
                            "JUMP TO REMOVAL"
                        };
                        if ui
                            .add(theme::action(btn_lbl, vec2(126.0, btn_h)))
                            .on_hover_text("Jump 3 seconds before detonation / removal")
                            .clicked()
                        {
                            let pre = end_ev_tick
                                .saturating_sub(replay.seconds_to_ticks(3.0))
                                .max(1);
                            let last_p = tr.last_pos();
                            actions.jump_to_event =
                                Some((pre, Some((f32::from(last_p.x), f32::from(last_p.z)))));
                        }
                    }
                    if tr.owner_from_wire
                        && world.players.contains_key(&tr.owner_player_id)
                        && ui
                            .add(theme::action("INSPECT PLANTER", vec2(114.0, btn_h)))
                            .clicked()
                    {
                        actions.select_entity = Some(Selection::Player(tr.owner_player_id));
                        if let Some(p) = world.players.get(&tr.owner_player_id) {
                            if p.has_pos {
                                actions.focus_world =
                                    Some((f32::from(p.pos.x), f32::from(p.pos.z), true));
                            }
                        }
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(display_name)
                                .family(theme::semibold_family())
                                .size(13.0)
                                .color(theme::team_color(tr.team)),
                        );
                        ui.label(
                            RichText::new(&tr.template)
                                .monospace()
                                .size(10.0)
                                .color(theme::MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ui.add(theme::action("X", vec2(26.0, btn_h))).clicked() {
                            actions.select_entity = Some(Selection::None);
                        }
                    });
                });

                let owner_txt = if tr.owner_name.is_empty() {
                    "Fired by: Unknown".to_owned()
                } else if tr.owner_from_wire {
                    format!("Fired by: {} (wire)", tr.owner_name)
                } else {
                    format!("Likely fired by: {} (inferred)", tr.owner_name)
                };
                ui.label(
                    RichText::new(owner_txt)
                        .monospace()
                        .size(11.0)
                        .color(theme::SELECTED_ACCENT),
                );
                let dist = tr.distance_flown_m(st.current_tick).round() as u32;
                ui.label(
                    RichText::new(format!(
                        "Launch: {origin_grid} @ {} · Flight: {dist}m",
                        replay.elapsed_clock_at_tick(tr.spawn_tick)
                    ))
                    .monospace()
                    .size(10.5)
                    .color(theme::TEXT),
                );

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(theme::tile(true, "JUMP TO LAUNCH", vec2(110.0, btn_h)))
                        .clicked()
                    {
                        actions.jump_to_event = Some((
                            tr.spawn_tick,
                            Some((f32::from(tr.spawn_pos.x), f32::from(tr.spawn_pos.z))),
                        ));
                    }
                    if tr.owner_from_wire
                        && world.players.contains_key(&tr.owner_player_id)
                        && ui
                            .add(theme::action("INSPECT SHOOTER", vec2(115.0, btn_h)))
                            .clicked()
                    {
                        actions.select_entity = Some(Selection::Player(tr.owner_player_id));
                        if let Some(p) = world.players.get(&tr.owner_player_id) {
                            if p.has_pos {
                                actions.focus_world =
                                    Some((f32::from(p.pos.x), f32::from(p.pos.z), true));
                            }
                        }
                    }
                });
            }
        }
        Selection::None => {}
    }
}

/// Renders the BF5/BF6 `Tab` Full Match Scoreboard Modal with true pixel-aligned fixed columns.
pub fn draw_scoreboard_modal(
    ui: &mut Ui,
    screen_rect: Rect,
    safe_insets: SafeInsets,
    replay: &Replay,
    world: &WorldState,
    current_tick: usize,
    is_mobile: bool,
) -> (bool, Option<Rect>, InspectorActions) {
    let mut close = false;
    let mut actions = InspectorActions::default();

    Area::new(Id::unique("scoreboard_backdrop"))
        .order(Order::Middle)
        .fixed_pos(screen_rect.min)
        .show(ui.ctx(), |ui| {
            let resp = ui.allocate_rect(screen_rect, Sense::click());
            ui.painter().rect_filled(
                screen_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, 145),
            );
            if resp.clicked() {
                close = true;
            }
        });

    let safe_left = safe_insets.safe_left_x(screen_rect) + 12.0;
    let safe_right = safe_insets.safe_right_x(screen_rect) - 12.0;
    let safe_top = safe_insets.safe_top_y(screen_rect) + 46.0;
    let safe_bottom = safe_insets.safe_bottom_limit(screen_rect) - 12.0;
    let modal_w = (safe_right - safe_left).clamp(260.0, 980.0);
    let modal_h = (safe_bottom - safe_top).clamp(180.0, 640.0);
    let modal_min = pos2(
        safe_left + ((safe_right - safe_left) - modal_w) * 0.5,
        safe_top + ((safe_bottom - safe_top) - modal_h) * 0.5,
    );

    let rows = replay.scoreboard_at_tick(current_tick, world);

    let area_resp = Area::new(Id::unique("scoreboard_foreground"))
        .order(Order::Foreground)
        .fixed_pos(modal_min)
        .show(ui.ctx(), |ui| {
            theme::opaque_popup_frame(Margin::same(12)).show(ui, |ui| {
                ui.set_width(modal_w - 24.0);
                ui.set_max_height(modal_h - 24.0);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "MATCH SCOREBOARD  ·  {}  ·  {}",
                            replay
                                .details
                                .map_name
                                .replace('_', " ")
                                .to_ascii_uppercase(),
                            replay.elapsed_clock_at_tick(current_tick)
                        ))
                        .family(theme::semibold_family())
                        .size(13.0)
                        .color(theme::TEXT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(theme::action("CLOSE [TAB]", vec2(84.0, 24.0)))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.0);

                let opfor_rows: Vec<_> = rows.iter().filter(|r| r.team == Team::Opfor).collect();
                let blufor_rows: Vec<_> = rows.iter().filter(|r| r.team == Team::Blufor).collect();

                let body_h = (modal_h - 102.0).max(100.0);
                if is_mobile || modal_w < 700.0 {
                    let out = theme::show_tactical_scroll(
                        ui,
                        theme::tactical_scroll("sb_mobile_scroll")
                            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
                            .max_height(body_h),
                        |ui| {
                            let table_w = ui.available_width().max(220.0);
                            ui.set_max_width(table_w);
                            let mut max_x: Option<f32> = None;
                            if let Some(x) = draw_sb_team_table(
                                ui,
                                table_w,
                                &replay.details.opfor_team,
                                Team::Opfor,
                                world.tickets_opfor,
                                &opfor_rows,
                                world,
                                &mut actions,
                                &mut close,
                            ) {
                                record_max_x(&mut max_x, x);
                            }
                            ui.add_space(10.0);
                            if let Some(x) = draw_sb_team_table(
                                ui,
                                table_w,
                                &replay.details.blufor_team,
                                Team::Blufor,
                                world.tickets_blufor,
                                &blufor_rows,
                                world,
                                &mut actions,
                                &mut close,
                            ) {
                                record_max_x(&mut max_x, x);
                            }
                            max_x
                        },
                    );
                    if let Some(max_x) = out.inner {
                        actions.scoreboard_scroll_checks.push((out.inner_rect, max_x));
                    }
                } else {
                    let col_w = ((modal_w - 40.0) * 0.5).max(300.0);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(col_w, body_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                let out = theme::show_tactical_scroll(
                                    ui,
                                    theme::tactical_scroll("sb_opfor_scroll")
                                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
                                        .max_height(body_h),
                                    |ui| {
                                        let table_w = ui.available_width().max(240.0);
                                        ui.set_max_width(table_w);
                                        draw_sb_team_table(
                                            ui,
                                            table_w,
                                            &replay.details.opfor_team,
                                            Team::Opfor,
                                            world.tickets_opfor,
                                            &opfor_rows,
                                            world,
                                            &mut actions,
                                            &mut close,
                                        )
                                    },
                                );
                                if let Some(max_x) = out.inner {
                                    actions.scoreboard_scroll_checks.push((out.inner_rect, max_x));
                                }
                            },
                        );
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            vec2(col_w, body_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                let out = theme::show_tactical_scroll(
                                    ui,
                                    theme::tactical_scroll("sb_blufor_scroll")
                                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
                                        .max_height(body_h),
                                    |ui| {
                                        let table_w = ui.available_width().max(240.0);
                                        ui.set_max_width(table_w);
                                        draw_sb_team_table(
                                            ui,
                                            table_w,
                                            &replay.details.blufor_team,
                                            Team::Blufor,
                                            world.tickets_blufor,
                                            &blufor_rows,
                                            world,
                                            &mut actions,
                                            &mut close,
                                        )
                                    },
                                );
                                if let Some(max_x) = out.inner {
                                    actions.scoreboard_scroll_checks.push((out.inner_rect, max_x));
                                }
                            },
                        );
                    });
                }

                // Compact muted legend explaining scoreboard markers
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "* = Squad Leader   ·   Dimmed row = Dead / Incap   ·   Click any row to inspect & locate",
                    )
                    .monospace()
                    .size(10.0)
                    .color(TIMESTAMP_MUTED),
                );
            });
        });

    (close, Some(area_resp.response.rect), actions)
}

#[allow(clippy::too_many_arguments)]
fn draw_sb_team_table(
    ui: &mut Ui,
    table_w: f32,
    faction: &str,
    team: Team,
    tickets: i16,
    rows: &[&prdemo_core::ScoreboardRow],
    world: &WorldState,
    actions: &mut InspectorActions,
    close: &mut bool,
) -> Option<f32> {
    let mut max_right_x: Option<f32> = None;
    ui.label(
        RichText::new(format!(
            "{} · {}  ({})  —  {} TICKETS",
            team.label(),
            faction.to_ascii_uppercase(),
            rows.len(),
            tickets
        ))
        .family(theme::semibold_family())
        .size(11.5)
        .color(theme::team_color(team)),
    );
    ui.add_space(3.0);

    // Fixed pixel-exact column geometry:
    // [SQ: 34] [PLAYER: flex] [KIT: 94] [K: 30] [D: 30] [REV: 34] [TK: 28]
    let w_sq = 34.0f32;
    let w_tk = 28.0f32;
    let w_rev = 34.0f32;
    let w_d = 30.0f32;
    let w_k = 30.0f32;
    let w_kit = if table_w >= 380.0 { 96.0 } else { 76.0 };
    let pad = 6.0f32;

    let x_tk_r = table_w - pad;
    let x_rev_r = x_tk_r - w_tk;
    let x_d_r = x_rev_r - w_rev;
    let x_k_r = x_d_r - w_d;
    let x_kit_l = x_k_r - w_k - w_kit;
    let x_player_l = pad + w_sq;
    let player_w = (x_kit_l - x_player_l - 6.0).max(60.0);

    // Header row with subtle hairline bottom divider
    let hdr_h = 18.0;
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(table_w, hdr_h), Sense::hover());
    record_max_x(&mut max_right_x, hdr_rect.right());
    let hp = ui.painter();
    hp.rect_filled(hdr_rect, CornerRadius::ZERO, theme::SURFACE);
    hp.hline(
        hdr_rect.left()..=hdr_rect.right(),
        hdr_rect.bottom(),
        Stroke::new(1.0, theme::POPUP_BORDER),
    );
    let hfont = FontId::monospace(10.0);
    let hy = hdr_rect.center().y;
    hp.text(
        pos2(hdr_rect.left() + pad, hy),
        Align2::LEFT_CENTER,
        "SQ",
        hfont.clone(),
        TIMESTAMP_MUTED,
    );
    hp.text(
        pos2(hdr_rect.left() + x_player_l, hy),
        Align2::LEFT_CENTER,
        "PLAYER",
        hfont.clone(),
        TIMESTAMP_MUTED,
    );
    hp.text(
        pos2(hdr_rect.left() + x_kit_l, hy),
        Align2::LEFT_CENTER,
        "KIT",
        hfont.clone(),
        TIMESTAMP_MUTED,
    );
    for (rx, title) in [(x_k_r, "K"), (x_d_r, "D"), (x_rev_r, "REV"), (x_tk_r, "TK")] {
        hp.text(
            pos2(hdr_rect.left() + rx, hy),
            Align2::RIGHT_CENTER,
            title,
            hfont.clone(),
            TIMESTAMP_MUTED,
        );
    }

    let row_h = 22.0;
    let font_num = FontId::monospace(10.5);
    let font_name = FontId::proportional(11.5);
    let font_kit = FontId::monospace(10.0);

    for r in rows {
        let (rect, resp) = ui.allocate_exact_size(vec2(table_w, row_h), Sense::click());
        record_max_x(&mut max_right_x, rect.right());
        let p = ui.painter();
        let bg = if resp.hovered() {
            theme::IDLE_TILE
        } else {
            theme::INSET
        };
        p.rect(
            rect,
            CornerRadius::ZERO,
            bg,
            Stroke::new(1.0, theme::HAIRLINE),
            StrokeKind::Inside,
        );

        let fg = if r.is_alive {
            theme::TEXT
        } else {
            theme::MUTED
        };
        let cy = rect.center().y;

        // SQ (+ `*` for Squad Leader)
        let sq = if r.squad == 0 {
            "--".to_owned()
        } else {
            format!("S{}", r.squad)
        };
        let sl = if r.is_squad_leader { "*" } else { "" };
        p.text(
            pos2(rect.left() + pad, cy),
            Align2::LEFT_CENTER,
            format!("{sq}{sl}"),
            font_num.clone(),
            if r.is_squad_leader {
                theme::SELECTED_ACCENT
            } else {
                TIMESTAMP_MUTED
            },
        );

        // PLAYER (truncated cleanly with `...` inside `player_w`)
        let name_galley = layout_ellipsized(p, &r.name, font_name.clone(), fg, player_w);
        p.galley(
            pos2(rect.left() + x_player_l, cy - name_galley.size().y * 0.5),
            name_galley,
            fg,
        );

        // KIT (full uppercase role name, clipped safely inside `w_kit`)
        let kit_str = short_kit(&r.kit);
        let kit_galley =
            layout_ellipsized(p, &kit_str, font_kit.clone(), TIMESTAMP_MUTED, w_kit - 4.0);
        p.galley(
            pos2(rect.left() + x_kit_l, cy - kit_galley.size().y * 0.5),
            kit_galley,
            TIMESTAMP_MUTED,
        );

        // Right-aligned fixed numeric columns: K | D | REV | TK
        p.text(
            pos2(rect.left() + x_k_r, cy),
            Align2::RIGHT_CENTER,
            r.kills.to_string(),
            font_num.clone(),
            fg,
        );
        p.text(
            pos2(rect.left() + x_d_r, cy),
            Align2::RIGHT_CENTER,
            r.deaths.to_string(),
            font_num.clone(),
            fg,
        );
        p.text(
            pos2(rect.left() + x_rev_r, cy),
            Align2::RIGHT_CENTER,
            r.revives.to_string(),
            font_num.clone(),
            if r.revives > 0 && r.is_alive {
                theme::SQUAD_HIGHLIGHT
            } else {
                fg
            },
        );
        p.text(
            pos2(rect.left() + x_tk_r, cy),
            Align2::RIGHT_CENTER,
            r.teamkills.to_string(),
            font_num.clone(),
            if r.teamkills > 0 {
                theme::WARN_AMBER
            } else {
                TIMESTAMP_MUTED
            },
        );

        if resp.clicked() {
            actions.select_entity = Some(Selection::Player(r.player_id));
            if let Some(pl) = world.players.get(&r.player_id) {
                if pl.has_pos {
                    actions.focus_world = Some((f32::from(pl.pos.x), f32::from(pl.pos.z), true));
                }
            }
            *close = true;
        }
    }
    max_right_x
}

/// Layouts a single line of text truncated cleanly with `"..."` when wider than `max_w`.
fn layout_ellipsized(
    painter: &eframe::egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> std::sync::Arc<eframe::egui::Galley> {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.size().x <= max_w || max_w <= 16.0 {
        return full;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "...";
        let g = painter.layout_no_wrap(cand, font.clone(), color);
        if g.size().x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let truncated: String = chars[..lo].iter().collect::<String>() + "...";
    painter.layout_no_wrap(truncated, font, color)
}

fn draw_tab_bar(ui: &mut Ui, active: &mut InspectorTab, is_mobile: bool) {
    let h = if is_mobile { 40.0 } else { 26.0 };
    let tab_w = ((ui.available_width() - 18.0) / 4.0).max(52.0);
    ui.horizontal(|ui| {
        for (tab, label) in [
            (InspectorTab::Squads, "SQUADS"),
            (InspectorTab::Feed, "FEED"),
            (InspectorTab::Assets, "ASSETS"),
            (InspectorTab::Layers, "LAYERS"),
        ] {
            if ui
                .add(theme::tile(*active == tab, label, vec2(tab_w, h)))
                .clicked()
            {
                *active = tab;
            }
        }
    });
}

fn draw_tab_body(ui: &mut Ui, st: &mut InspectorState<'_>, actions: &mut InspectorActions) {
    match *st.active_tab {
        InspectorTab::Squads => draw_squads_tab(ui, st, actions),
        InspectorTab::Feed => draw_feed_tab(ui, st, actions),
        InspectorTab::Assets => draw_assets_tab(ui, st, actions),
        InspectorTab::Layers => draw_layers_tab(ui, st, actions),
    }
}

fn draw_squads_tab(ui: &mut Ui, st: &mut InspectorState<'_>, actions: &mut InspectorActions) {
    let (Some(replay), Some(world)) = (st.replay, st.state) else {
        ui.label(RichText::new("Load a replay to inspect squads.").color(theme::MUTED));
        return;
    };

    // Quick FIND PLAYER search + mobile Scoreboard button
    ui.horizontal(|ui| {
        let sb_w = if st.is_mobile { 68.0 } else { 0.0 };
        ui.add(
            TextEdit::singleline(st.squad_query)
                .hint_text("Find player (name)...")
                .desired_width((ui.available_width() - sb_w - 4.0).max(100.0)),
        );
        if st.is_mobile && ui.add(theme::action("SCORES", vec2(64.0, 32.0))).clicked() {
            actions.toggle_scoreboard = true;
            actions.close_mobile_sheet = true;
        }
    });

    // Pinned ("Find Me") gold forensic jump bar
    if let Some(pin_id) = st.pinned_player {
        let pin_name = world
            .players
            .get(&pin_id)
            .map(|p| p.name.as_str())
            .unwrap_or("Pinned Player");
        let prof = replay.events.player_combat_profile(pin_id, None);
        let my_kills: Vec<usize> = prof
            .kill_event_indices
            .iter()
            .copied()
            .filter(|&i| {
                replay
                    .events
                    .kills
                    .get(i)
                    .is_some_and(|k| k.attacker_id == pin_id && !k.is_suicide())
            })
            .collect();
        let my_deaths: Vec<usize> = prof
            .kill_event_indices
            .iter()
            .copied()
            .filter(|&i| {
                replay
                    .events
                    .kills
                    .get(i)
                    .is_some_and(|k| k.victim_id == pin_id)
            })
            .collect();

        ui.add_space(4.0);
        theme::opaque_popup_frame(Margin::same(6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("PIN: {pin_name}"))
                        .family(theme::semibold_family())
                        .size(11.0)
                        .color(theme::SELECTED_ACCENT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(theme::action("UNPIN", vec2(44.0, 20.0))).clicked() {
                        actions.pin_player = Some(None);
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.add(theme::action("< DEATH", vec2(58.0, 20.0))).clicked() {
                    if let Some(&idx) = my_deaths
                        .iter()
                        .rev()
                        .find(|&&i| replay.events.kills[i].tick < st.current_tick)
                        .or_else(|| my_deaths.last())
                    {
                        actions.jump_to_kill = Some((idx, 5.0));
                    }
                }
                if ui.add(theme::action("DEATH >", vec2(58.0, 20.0))).clicked() {
                    if let Some(&idx) = my_deaths
                        .iter()
                        .find(|&&i| replay.events.kills[i].tick > st.current_tick + 20)
                        .or_else(|| my_deaths.first())
                    {
                        actions.jump_to_kill = Some((idx, 5.0));
                    }
                }
                if ui.add(theme::action("KILL >", vec2(52.0, 20.0))).clicked() {
                    if let Some(&idx) = my_kills
                        .iter()
                        .find(|&&i| replay.events.kills[i].tick > st.current_tick + 12)
                        .or_else(|| my_kills.first())
                    {
                        actions.jump_to_kill = Some((idx, 3.0));
                    }
                }
            });
        });
    }

    ui.add_space(4.0);
    let q = st.squad_query.trim().to_ascii_lowercase();
    let row_h = if st.is_mobile { 40.0 } else { 22.0 };
    let btn_w = if st.is_mobile { 36.0 } else { 22.0 };
    let kd_w = 38.0f32;
    let gap = 4.0f32;

    let out = theme::show_tactical_scroll(
        ui,
        theme::tactical_scroll("squads_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible),
        |ui| {
            // Post-gutter + post-right-padding width from `tactical_scroll` — guaranteed strictly
            // clear of the solid scrollbar track!
            let content_w = ui.available_width().max(140.0);
            ui.set_max_width(content_w);

            for (team, team_code) in [
                (Team::Opfor, replay.details.opfor_team.as_str()),
                (Team::Blufor, replay.details.blufor_team.as_str()),
            ] {
                let team_players: Vec<_> = world
                    .players
                    .values()
                    .filter(|p| {
                        p.team == team && (q.is_empty() || p.name.to_ascii_lowercase().contains(&q))
                    })
                    .collect();
                let header = format!(
                    "{} · {} ({})",
                    team.label(),
                    team_code.to_ascii_uppercase(),
                    team_players.len()
                );
                ui.label(
                    RichText::new(header)
                        .family(theme::semibold_family())
                        .size(11.5)
                        .color(theme::team_color(team)),
                );
                ui.add_space(2.0);

                for squad_num in 0u8..=9u8 {
                    let mut members: Vec<_> = team_players
                        .iter()
                        .copied()
                        .filter(|p| p.squad == squad_num)
                        .collect();
                    if members.is_empty() {
                        continue;
                    }
                    members.sort_by(|a, b| {
                        b.is_squad_leader
                            .cmp(&a.is_squad_leader)
                            .then(a.name.cmp(&b.name))
                    });

                    let sq_name = world.squad_name(team, squad_num);
                    let sq_label = if squad_num == 0 {
                        "UNASSIGNED / CMD".to_owned()
                    } else if sq_name.is_empty() {
                        format!("SQ {squad_num}")
                    } else {
                        format!("SQ {squad_num} · {sq_name}")
                    };

                    let is_sq_sel = st.selected_squad == Some((team, squad_num));
                    if squad_num > 0 {
                        let sq_h = if st.is_mobile { 34.0 } else { 20.0 };
                        let (sq_rect, sq_resp) =
                            ui.allocate_exact_size(vec2(content_w, sq_h), Sense::click());
                        record_max_x(&mut actions.scroll_widget_max_x, sq_rect.right());
                        let (fill, stroke, fg) = if is_sq_sel || sq_resp.hovered() {
                            (theme::INVERTED_BG, theme::INVERTED_BG, theme::INVERTED_FG)
                        } else {
                            (theme::IDLE_TILE, theme::HAIRLINE, theme::TEXT)
                        };
                        let painter = ui.painter();
                        painter.rect(
                            sq_rect,
                            CornerRadius::ZERO,
                            fill,
                            Stroke::new(1.0, stroke),
                            StrokeKind::Inside,
                        );
                        let sq_g = layout_ellipsized(
                            painter,
                            &sq_label,
                            FontId::new(11.5, theme::semibold_family()),
                            fg,
                            (sq_rect.width() - 12.0).max(32.0),
                        );
                        painter.galley(
                            pos2(
                                sq_rect.left() + 6.0,
                                sq_rect.center().y - sq_g.size().y * 0.5,
                            ),
                            sq_g,
                            fg,
                        );
                        if sq_resp.clicked() {
                            actions.toggle_squad = Some((team, squad_num));
                        }
                    } else {
                        ui.label(
                            RichText::new(sq_label)
                                .family(theme::semibold_family())
                                .size(10.5)
                                .color(theme::MUTED),
                        );
                    }

                    for p in members {
                        let is_sel = st.selection == Selection::Player(p.id);
                        let is_fol = st.follow == Some(FollowTarget::Player(p.id));
                        let is_pin = st.pinned_player == Some(p.id);

                        // Allocate exact post-gutter width (`content_w`) and anchor `[F]`, `[P]`,
                        // and `K/D` strictly right-to-left so they never touch the scrollbar!
                        let (row_rect, _) =
                            ui.allocate_exact_size(vec2(content_w, row_h), Sense::hover());

                        let f_rect = Rect::from_min_max(
                            pos2(row_rect.right() - btn_w, row_rect.top() + 1.0),
                            pos2(row_rect.right(), row_rect.bottom() - 1.0),
                        );
                        let p_rect = Rect::from_min_max(
                            pos2(f_rect.left() - gap - btn_w, row_rect.top() + 1.0),
                            pos2(f_rect.left() - gap, row_rect.bottom() - 1.0),
                        );
                        let kd_right_x = p_rect.left() - gap;
                        let name_rect = Rect::from_min_max(
                            row_rect.min,
                            pos2(
                                (kd_right_x - kd_w - gap).max(row_rect.left() + 40.0),
                                row_rect.bottom(),
                            ),
                        );

                        // Record rightmost button x for headless zero-overlap regression tests
                        record_max_x(&mut actions.squad_action_max_x, f_rect.right());
                        record_max_x(&mut actions.scroll_widget_max_x, f_rect.right());

                        // Name hit area
                        let name_resp = ui.interact(
                            name_rect,
                            ui.scope_id().with(("sq_name", p.id)),
                            Sense::click(),
                        );
                        let painter = ui.painter();
                        if is_sel || name_resp.hovered() {
                            painter.rect_filled(
                                row_rect,
                                CornerRadius::ZERO,
                                if is_sel {
                                    theme::IDLE_TILE
                                } else {
                                    Color32::from_rgb(0x16, 0x1D, 0x25)
                                },
                            );
                        }

                        let name_color = if is_sel || is_pin {
                            theme::SELECTED_ACCENT
                        } else if p.is_alive {
                            theme::TEXT
                        } else {
                            theme::MUTED
                        };
                        // Fixed 16×16 kit icon slot keeps every name vertically aligned.
                        let icon_rect = Rect::from_center_size(
                            pos2(name_rect.left() + 10.0, name_rect.center().y),
                            vec2(16.0, 16.0),
                        );
                        paint_kit_icon(
                            painter,
                            st.catalog,
                            st.atlas_tex,
                            &p.kit,
                            p.is_alive,
                            icon_rect,
                        );
                        actions.squad_kit_icons_drawn += 1;
                        ui.interact(
                            icon_rect,
                            ui.scope_id().with(("sq_kit", p.id)),
                            Sense::hover(),
                        )
                        .on_hover_text(short_kit(&p.kit));
                        let mut text_x = icon_rect.right() + 5.0;
                        if p.is_squad_leader {
                            let sl_g = painter.layout_no_wrap(
                                "SL ".to_owned(),
                                FontId::new(11.0, theme::semibold_family()),
                                theme::SELECTED_ACCENT,
                            );
                            let sl_w = sl_g.size().x;
                            painter.galley(
                                pos2(text_x, name_rect.center().y - sl_g.size().y * 0.5),
                                sl_g,
                                theme::SELECTED_ACCENT,
                            );
                            text_x += sl_w;
                        }
                        let avail_name_w = (name_rect.right() - text_x - 2.0).max(20.0);
                        let name_g = layout_ellipsized(
                            painter,
                            &p.name,
                            FontId::proportional(11.8),
                            name_color,
                            avail_name_w,
                        );
                        painter.galley(
                            pos2(text_x, name_rect.center().y - name_g.size().y * 0.5),
                            name_g,
                            name_color,
                        );
                        if name_resp.clicked() {
                            actions.select_entity = Some(Selection::Player(p.id));
                            if p.has_pos {
                                actions.focus_world =
                                    Some((f32::from(p.pos.x), f32::from(p.pos.z), false));
                            }
                        }

                        // Right-aligned tabular K/D
                        painter.text(
                            pos2(kd_right_x, row_rect.center().y),
                            Align2::RIGHT_CENTER,
                            format!("{}/{}", p.kills, p.deaths),
                            FontId::monospace(10.5),
                            TIMESTAMP_MUTED,
                        );

                        // [P] Pin button
                        let p_resp = ui
                            .interact(p_rect, ui.scope_id().with(("sq_pin", p.id)), Sense::click())
                            .on_hover_text("Pin player on map");
                        paint_mini_action_tile(painter, p_rect, "P", is_pin, p_resp.hovered());
                        if p_resp.clicked() {
                            actions.pin_player = Some(if is_pin { None } else { Some(p.id) });
                        }

                        // [F] Follow button
                        let f_resp = ui
                            .interact(f_rect, ui.scope_id().with(("sq_fol", p.id)), Sense::click())
                            .on_hover_text("Follow camera");
                        paint_mini_action_tile(painter, f_rect, "F", is_fol, f_resp.hovered());
                        if f_resp.clicked() {
                            actions.select_entity = Some(Selection::Player(p.id));
                            actions.follow_target = Some(if is_fol {
                                None
                            } else {
                                Some(FollowTarget::Player(p.id))
                            });
                        }
                    }
                }
                ui.add_space(6.0);
            }
        },
    );
    actions.scroll_viewport_rect = Some(out.inner_rect);
}

/// Paints a PR:BF2 kit role sprite from the HD atlas: full contrast when alive, muted gray when
/// dead/incap, and a dim placeholder slot when the player has no kit yet.
fn paint_kit_icon(
    painter: &eframe::egui::Painter,
    catalog: &AssetCatalog,
    atlas_tex: Option<TextureId>,
    kit: &str,
    is_alive: bool,
    rect: Rect,
) {
    let uv = (!kit.trim().is_empty())
        .then(|| catalog.sprite_uv(catalog.kit_icon(kit).0))
        .flatten();
    match (atlas_tex, uv) {
        (Some(tex), Some((uv0, uv1, _, _))) => {
            let tint = if is_alive {
                theme::TEXT
            } else {
                theme::MUTED.gamma_multiply(0.6)
            };
            painter.image(
                tex,
                rect,
                Rect::from_min_max(pos2(uv0[0], uv0[1]), pos2(uv1[0], uv1[1])),
                tint,
            );
        }
        _ => {
            painter.rect_stroke(
                rect.shrink(3.0),
                CornerRadius::ZERO,
                Stroke::new(1.0, theme::HAIRLINE),
                StrokeKind::Inside,
            );
        }
    }
}

fn paint_mini_action_tile(
    painter: &eframe::egui::Painter,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
) {
    let (fill, stroke, fg) = if active || hovered {
        (theme::INVERTED_BG, theme::INVERTED_BG, theme::INVERTED_FG)
    } else {
        (theme::IDLE_TILE, theme::HAIRLINE, theme::TEXT)
    };
    painter.rect(
        rect,
        CornerRadius::ZERO,
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(10.5, theme::semibold_family()),
        fg,
    );
}

fn draw_feed_tab(ui: &mut Ui, st: &mut InspectorState<'_>, actions: &mut InspectorActions) {
    let Some(replay) = st.replay else {
        ui.label(RichText::new("Load a replay to search events.").color(theme::MUTED));
        return;
    };

    let chip_h = if st.is_mobile { 38.0 } else { 22.0 };
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(st.feed_query)
                .hint_text("Search player, weapon, chat...")
                .desired_width((ui.available_width() - 94.0).max(100.0)),
        );
        if ui
            .add(theme::tile(
                *st.feed_scope == FeedScope::Live,
                "LIVE",
                vec2(42.0, chip_h),
            ))
            .on_hover_text("Spoiler-free: events up to current playback time (newest first)")
            .clicked()
        {
            *st.feed_scope = FeedScope::Live;
        }
        if ui
            .add(theme::tile(
                *st.feed_scope == FeedScope::All,
                "ALL",
                vec2(40.0, chip_h),
            ))
            .on_hover_text("Show entire match timeline")
            .clicked()
        {
            *st.feed_scope = FeedScope::All;
        }
    });
    ui.add_space(4.0);

    ui.horizontal_wrapped(|ui| {
        for (f, lbl) in [
            (FeedFilter::All, "ALL"),
            (FeedFilter::Kills, "KILLS"),
            (FeedFilter::Chat, "CHAT"),
            (FeedFilter::Revives, "REV"),
            (FeedFilter::Flags, "CAPS"),
            (FeedFilter::Vehicles, "VEH"),
        ] {
            if ui
                .add(theme::tile(*st.feed_filter == f, lbl, vec2(40.0, chip_h)))
                .clicked()
            {
                *st.feed_filter = f;
            }
        }
    });
    ui.add_space(4.0);

    let q = st.feed_query.trim().to_ascii_lowercase();
    let live_only = *st.feed_scope == FeedScope::Live && q.is_empty();
    let row_h = if st.is_mobile { 40.0 } else { 24.0 };

    struct FeedRow {
        tick: usize,
        tag: &'static str,
        tag_color: Color32,
        text_color: Color32,
        main_text: String,
        weapon_badge: Option<String>,
        raw_weapon_tooltip: Option<String>,
        pos: Option<(f32, f32)>,
        kill_index: Option<usize>,
    }

    let mut rows: Vec<FeedRow> = Vec::new();
    let include = |f: FeedFilter| *st.feed_filter == FeedFilter::All || *st.feed_filter == f;

    if include(FeedFilter::Kills) {
        let slice = if live_only {
            replay.events.kills_up_to(st.current_tick)
        } else {
            &replay.events.kills
        };
        for (idx, k) in slice.iter().enumerate() {
            let (tag, full_line) = format_kill_feed_entry(k, st.catalog);
            let weap_human = if k.has_weapon() {
                Some(st.catalog.weapon_display_name(&k.weapon))
            } else {
                None
            };
            let matches_q = q.is_empty()
                || full_line.to_ascii_lowercase().contains(&q)
                || k.weapon.to_ascii_lowercase().contains(&q);
            if matches_q {
                let dist = k.distance_m.map(|d| format!(" ({d}m)")).unwrap_or_default();
                let main_text = if k.is_suicide() {
                    k.victim_name.clone()
                } else {
                    format!("{} -> {}{dist}", k.attacker_name, k.victim_name)
                };
                let color = if k.is_suicide() || k.is_teamkill {
                    theme::WARN_AMBER
                } else {
                    theme::team_color(k.attacker_team)
                };
                let tag_col = if k.is_suicide() || k.is_teamkill {
                    theme::WARN_AMBER
                } else {
                    TIMESTAMP_MUTED
                };
                rows.push(FeedRow {
                    tick: k.tick,
                    tag,
                    tag_color: tag_col,
                    text_color: color,
                    main_text,
                    weapon_badge: weap_human,
                    raw_weapon_tooltip: k
                        .has_weapon()
                        .then(|| format!("Raw weapon ID: {}", k.weapon)),
                    pos: k.victim_pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                    kill_index: Some(idx),
                });
            }
        }
    }
    if include(FeedFilter::Chat) {
        let slice = if live_only {
            replay.events.chats_up_to(st.current_tick)
        } else {
            &replay.events.chats
        };
        for c in slice {
            let line = if c.speaker.is_empty() {
                format!("[{}] {}", c.channel.display_label(), c.text)
            } else {
                format!("{}: {}", c.speaker, c.text)
            };
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                rows.push(FeedRow {
                    tick: c.tick,
                    tag: "CHAT",
                    tag_color: TIMESTAMP_MUTED,
                    text_color: theme::team_color(c.team),
                    main_text: line,
                    weapon_badge: None,
                    raw_weapon_tooltip: None,
                    pos: None,
                    kill_index: None,
                });
            }
        }
    }
    if include(FeedFilter::Revives) {
        let slice = if live_only {
            replay.events.revives_up_to(st.current_tick)
        } else {
            &replay.events.revives
        };
        for r in slice {
            let line = format!("{} revived {}", r.medic_name, r.revived_name);
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                rows.push(FeedRow {
                    tick: r.tick,
                    tag: "REV",
                    tag_color: theme::SQUAD_HIGHLIGHT,
                    text_color: theme::TEXT,
                    main_text: line,
                    weapon_badge: None,
                    raw_weapon_tooltip: None,
                    pos: r.pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                    kill_index: None,
                });
            }
        }
    }
    if include(FeedFilter::Flags) {
        let slice = if live_only {
            replay.events.flag_captures_up_to(st.current_tick)
        } else {
            &replay.events.flag_captures
        };
        for f in slice {
            let line = format!("Flag #{} -> {}", f.flag_id, f.new_team.label());
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                rows.push(FeedRow {
                    tick: f.tick,
                    tag: "CAP",
                    tag_color: TIMESTAMP_MUTED,
                    text_color: theme::team_color(f.new_team),
                    main_text: line,
                    weapon_badge: None,
                    raw_weapon_tooltip: None,
                    pos: f.pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                    kill_index: None,
                });
            }
        }
    }
    if include(FeedFilter::Vehicles) {
        let slice = if live_only {
            replay.events.vehicles_destroyed_up_to(st.current_tick)
        } else {
            &replay.events.vehicles_destroyed
        };
        for v in slice {
            let meta = st.catalog.vehicle_meta(&v.vehicle_template);
            let line = if v.destroyer_name.is_empty() {
                format!("{} destroyed", meta.display_name)
            } else {
                format!("{} destroyed {}", v.destroyer_name, meta.display_name)
            };
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                rows.push(FeedRow {
                    tick: v.tick,
                    tag: "VEH",
                    tag_color: theme::WARN_AMBER,
                    text_color: theme::team_color(v.vehicle_team),
                    main_text: line,
                    weapon_badge: None,
                    raw_weapon_tooltip: Some(format!("Vehicle template: {}", v.vehicle_template)),
                    pos: v.vehicle_pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                    kill_index: None,
                });
            }
        }
    }

    if live_only {
        rows.sort_by_key(|a| std::cmp::Reverse(a.tick));
    } else {
        rows.sort_by_key(|r| r.tick);
    }

    if rows.is_empty() && live_only {
        ui.label(
            RichText::new(
                "No events yet at current playback time. Switch to ALL to browse full match.",
            )
            .size(11.0)
            .color(theme::MUTED),
        );
        return;
    }

    let out = theme::show_tactical_scroll_rows(
        ui,
        theme::tactical_scroll("feed_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible),
        row_h,
        rows.len(),
        |ui, row_range| {
            let row_w = ui.available_width().max(140.0);
            ui.set_max_width(row_w);
            for row in &rows[row_range] {
                let is_future = row.tick > st.current_tick;
                let clock = replay.elapsed_clock_at_tick(row.tick);

                // Layered visual hierarchy: muted timestamp + compact tag + crisp player text + silver weapon badge
                let mut job = LayoutJob::default();
                let ts_col = if is_future {
                    Color32::from_rgb(0x55, 0x5E, 0x69)
                } else {
                    TIMESTAMP_MUTED
                };
                let tag_col = if is_future { ts_col } else { row.tag_color };
                let body_col = if is_future {
                    TIMESTAMP_MUTED
                } else {
                    row.text_color
                };
                let weap_col = if is_future {
                    Color32::from_rgb(0x63, 0x6D, 0x78)
                } else {
                    WEAPON_TAG_COLOR
                };

                job.append(
                    &format!("{clock} "),
                    0.0,
                    TextFormat::simple(FontId::monospace(10.5), ts_col),
                );
                job.append(
                    &format!("{} ", row.tag),
                    0.0,
                    TextFormat::simple(FontId::new(10.0, theme::semibold_family()), tag_col),
                );
                job.append(
                    &row.main_text,
                    0.0,
                    TextFormat::simple(FontId::monospace(10.8), body_col),
                );
                if let Some(weap) = &row.weapon_badge {
                    job.append(
                        &format!(" [{weap}]"),
                        0.0,
                        TextFormat::simple(FontId::monospace(10.2), weap_col),
                    );
                }

                let mut btn = ui.add(
                    eframe::egui::Button::new(job)
                        .fill(theme::INSET)
                        .stroke(Stroke::new(1.0, theme::HAIRLINE))
                        .corner_radius(CornerRadius::ZERO)
                        .wrap()
                        .min_size(vec2(row_w, row_h - 2.0)),
                );
                if let Some(tip) = &row.raw_weapon_tooltip {
                    btn = btn.on_hover_text(tip);
                }
                record_max_x(&mut actions.scroll_widget_max_x, btn.rect.right());
                if actions.first_feed_row_rect.is_none() {
                    actions.first_feed_row_rect = Some(btn.rect);
                }
                if btn.clicked() {
                    if let Some(k_idx) = row.kill_index {
                        actions.jump_to_kill = Some((k_idx, 3.0));
                    } else {
                        actions.jump_to_event = Some((row.tick, row.pos));
                    }
                    if st.is_mobile {
                        actions.close_mobile_sheet = true;
                    }
                }
            }
        },
    );
    actions.scroll_viewport_rect = Some(out.inner_rect);
}

fn draw_assets_tab(ui: &mut Ui, st: &mut InspectorState<'_>, actions: &mut InspectorActions) {
    let (Some(replay), Some(world)) = (st.replay, st.state) else {
        ui.label(RichText::new("Load a replay to inspect vehicles & FOBs.").color(theme::MUTED));
        return;
    };

    let sub_h = if st.is_mobile { 36.0 } else { 22.0 };
    ui.horizontal(|ui| {
        let half = (ui.available_width() - 6.0) * 0.5;
        if ui
            .add(theme::tile(
                *st.assets_tab == AssetsSubTab::Active,
                "ACTIVE ASSETS",
                vec2(half, sub_h),
            ))
            .clicked()
        {
            *st.assets_tab = AssetsSubTab::Active;
        }
        let destroyed_count = if *st.destroyed_scope == FeedScope::Live {
            replay
                .events
                .vehicles_destroyed_up_to(st.current_tick)
                .len()
        } else {
            replay.events.vehicles_destroyed.len()
        };
        if ui
            .add(theme::tile(
                *st.assets_tab == AssetsSubTab::Destroyed,
                &format!("DESTROYED ({destroyed_count})"),
                vec2(half, sub_h),
            ))
            .clicked()
        {
            *st.assets_tab = AssetsSubTab::Destroyed;
        }
    });
    ui.add_space(4.0);

    let row_h = if st.is_mobile { 40.0 } else { 22.0 };
    let out = theme::show_tactical_scroll(
        ui,
        theme::tactical_scroll("assets_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible),
        |ui| {
            let content_w = ui.available_width().max(140.0);
            ui.set_max_width(content_w);

            if *st.assets_tab == AssetsSubTab::Destroyed {
                let sh = if st.is_mobile { 32.0 } else { 20.0 };
                ui.allocate_ui_with_layout(
                    vec2(content_w, sh),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new("DESTROYED VEHICLES")
                                .family(theme::semibold_family())
                                .size(10.5)
                                .color(theme::MUTED),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let all_r = ui.add(theme::tile(
                                *st.destroyed_scope == FeedScope::All,
                                "ALL",
                                vec2(36.0, sh),
                            ));
                            record_max_x(&mut actions.scroll_widget_max_x, all_r.rect.right());
                            if all_r.clicked() {
                                *st.destroyed_scope = FeedScope::All;
                            }
                            if ui
                                .add(theme::tile(
                                    *st.destroyed_scope == FeedScope::Live,
                                    "LIVE",
                                    vec2(40.0, sh),
                                ))
                                .clicked()
                            {
                                *st.destroyed_scope = FeedScope::Live;
                            }
                        });
                    },
                );
                ui.add_space(4.0);

                let slice = if *st.destroyed_scope == FeedScope::Live {
                    replay.events.vehicles_destroyed_up_to(st.current_tick)
                } else {
                    &replay.events.vehicles_destroyed
                };
                if slice.is_empty() {
                    ui.label(
                        RichText::new("No vehicles destroyed yet at current playback time.")
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                    return;
                }
                for vd in slice.iter().rev() {
                    let meta = st.catalog.vehicle_meta(&vd.vehicle_template);
                    let clock = replay.elapsed_clock_at_tick(vd.tick);
                    let killer = if vd.destroyer_name.is_empty() {
                        "Destroyed".to_owned()
                    } else {
                        format!("by {}", vd.destroyer_name)
                    };
                    let is_future = vd.tick > st.current_tick;
                    let mut job = LayoutJob::default();
                    job.append(
                        &format!("{clock}  "),
                        0.0,
                        TextFormat::simple(FontId::monospace(10.5), TIMESTAMP_MUTED),
                    );
                    job.append(
                        &format!("{} ({killer})", meta.display_name),
                        0.0,
                        TextFormat::simple(
                            FontId::monospace(10.5),
                            if is_future {
                                TIMESTAMP_MUTED
                            } else {
                                theme::team_color(vd.vehicle_team)
                            },
                        ),
                    );
                    let btn = ui
                        .add(
                            eframe::egui::Button::new(job)
                                .fill(theme::INSET)
                                .stroke(Stroke::new(1.0, theme::HAIRLINE))
                                .corner_radius(CornerRadius::ZERO)
                                .wrap()
                                .min_size(vec2(content_w, row_h)),
                        )
                        .on_hover_text(format!("Template: {}", vd.vehicle_template));
                    record_max_x(&mut actions.scroll_widget_max_x, btn.rect.right());
                    if btn.clicked() {
                        actions.jump_to_event = Some((
                            vd.tick,
                            vd.vehicle_pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                        ));
                        if st.is_mobile {
                            actions.close_mobile_sheet = true;
                        }
                    }
                }
                return;
            }

            // Active vehicles & deployables WITH right-anchored `[F]` + live crew names underneath
            theme::section_header(ui, "VEHICLES & EMPLACEMENTS");
            ui.add_space(4.0);
            let mut vehs: Vec<_> = world
                .vehicles
                .values()
                .filter(|v| {
                    if v.is_climbing {
                        return false;
                    }
                    let meta = st.catalog.vehicle_meta(&v.template);
                    !(meta.minimap_icon == "empty" && meta.is_known)
                })
                .collect();
            vehs.sort_by(|a, b| {
                b.passengers
                    .len()
                    .cmp(&a.passengers.len())
                    .then(a.team.as_wire().cmp(&b.team.as_wire()))
                    .then(a.id.cmp(&b.id))
            });

            let f_w = if st.is_mobile { 36.0 } else { 22.0 };
            for v in vehs {
                let meta = st.catalog.vehicle_meta(&v.template);
                let is_sel = st.selection == Selection::Vehicle(v.id);
                let is_fol = st.follow == Some(FollowTarget::Vehicle(v.id));

                // Pixel-locked right-to-left geometry inside `content_w` so long vehicle names
                // truncate with `...` and `[F]` NEVER collides with the scrollbar gutter!
                let (row_rect, _) = ui.allocate_exact_size(vec2(content_w, row_h), Sense::hover());
                let f_rect =
                    Rect::from_min_max(pos2(row_rect.right() - f_w, row_rect.top()), row_rect.max);
                let veh_rect = Rect::from_min_max(
                    row_rect.min,
                    pos2(
                        (f_rect.left() - 4.0).max(row_rect.left() + 60.0),
                        row_rect.bottom(),
                    ),
                );
                record_max_x(&mut actions.scroll_widget_max_x, f_rect.right());

                let veh_resp = ui
                    .interact(
                        veh_rect,
                        ui.scope_id().with(("asset_veh", v.id)),
                        Sense::click(),
                    )
                    .on_hover_text(format!("{} ({})", meta.display_name, v.template));
                let f_resp = ui
                    .interact(
                        f_rect,
                        ui.scope_id().with(("asset_fol", v.id)),
                        Sense::click(),
                    )
                    .on_hover_text("Follow vehicle");

                let painter = ui.painter();
                let (bg, fg) = if veh_resp.hovered() {
                    (theme::INVERTED_BG, theme::INVERTED_FG)
                } else if is_sel {
                    (theme::IDLE_TILE, theme::SELECTED_ACCENT)
                } else {
                    (theme::INSET, theme::team_color(v.team))
                };
                painter.rect(
                    veh_rect,
                    CornerRadius::ZERO,
                    bg,
                    Stroke::new(
                        1.0,
                        if veh_resp.hovered() {
                            theme::INVERTED_BG
                        } else {
                            theme::HAIRLINE
                        },
                    ),
                    StrokeKind::Inside,
                );
                let lbl = format!(
                    "{} [{}]  HP {}/{}",
                    meta.display_name,
                    v.passengers.len(),
                    v.health,
                    v.max_health
                );
                let g = layout_ellipsized(
                    painter,
                    &lbl,
                    FontId::monospace(11.0),
                    fg,
                    (veh_rect.width() - 10.0).max(32.0),
                );
                painter.galley(
                    pos2(
                        veh_rect.left() + 6.0,
                        veh_rect.center().y - g.size().y * 0.5,
                    ),
                    g,
                    fg,
                );

                paint_mini_action_tile(painter, f_rect, "F", is_fol, f_resp.hovered());

                if veh_resp.clicked() {
                    actions.select_entity = Some(Selection::Vehicle(v.id));
                    if v.has_pos {
                        actions.focus_world = Some((f32::from(v.pos.x), f32::from(v.pos.z), true));
                    }
                    if st.is_mobile {
                        actions.close_mobile_sheet = true;
                    }
                }
                if f_resp.clicked() {
                    actions.select_entity = Some(Selection::Vehicle(v.id));
                    actions.follow_target = Some(if is_fol {
                        None
                    } else {
                        Some(FollowTarget::Vehicle(v.id))
                    });
                }

                if !v.passengers.is_empty() {
                    let crew_names: Vec<String> = v
                        .passengers
                        .iter()
                        .filter_map(|pid| {
                            world
                                .players
                                .get(pid)
                                .map(|p| format!("{} ({:?})", p.name, p.vehicle_slot))
                        })
                        .collect();
                    if !crew_names.is_empty() {
                        ui.label(
                            RichText::new(format!("  Crew: {}", crew_names.join(" · ")))
                                .size(10.5)
                                .color(theme::MUTED),
                        );
                    }
                }
            }

            // Active FOBs
            if !world.fobs.is_empty() {
                ui.add_space(6.0);
                theme::section_header(ui, "ACTIVE FOBS");
                ui.add_space(4.0);
                for fob in world.fobs.values() {
                    let grid = world_to_pr_grid(
                        f32::from(fob.pos.x),
                        f32::from(fob.pos.z),
                        replay.details.map_size_km,
                    )
                    .unwrap_or_else(|| "---".to_owned());
                    let lbl = format!("FOB #{} ({})  {grid}", fob.id, fob.team.label());
                    let r = draw_ellipsized_row_button(
                        ui,
                        ("asset_fob", fob.id),
                        &lbl,
                        content_w,
                        row_h,
                    );
                    record_max_x(&mut actions.scroll_widget_max_x, r.rect.right());
                    if r.clicked() {
                        actions.focus_world =
                            Some((f32::from(fob.pos.x), f32::from(fob.pos.z), true));
                        if st.is_mobile {
                            actions.close_mobile_sheet = true;
                        }
                    }
                }
            }

            // Active Placed Ordnance (Mines, IEDs, C4, Claymores, Traps)
            let mut active_ord = replay.events.active_placed_ordnance(st.current_tick);
            if !active_ord.is_empty() {
                active_ord.sort_by(|a, b| {
                    a.team
                        .as_wire()
                        .cmp(&b.team.as_wire())
                        .then(b.placed_tick().cmp(&a.placed_tick()))
                });
                ui.add_space(6.0);
                theme::section_header(ui, &format!("ACTIVE MINES & IEDS ({})", active_ord.len()));
                ui.add_space(4.0);
                for tr in active_ord {
                    let pos = tr.position_at_tick(st.current_tick);
                    let grid = world_to_pr_grid(
                        f32::from(pos.x),
                        f32::from(pos.z),
                        replay.details.map_size_km,
                    )
                    .unwrap_or_else(|| "---".to_owned());
                    let display = st
                        .catalog
                        .projectile_display_name(&tr.template, tr.proj_type.display_label());
                    let planter = if tr.owner_name.is_empty() {
                        "Unknown"
                    } else {
                        &tr.owner_name
                    };
                    let lbl = format!(
                        "[{}] {display} · {planter} · {grid}",
                        tr.ordnance_class.category_tag()
                    );
                    let armed = format_armed_duration(
                        tr.armed_duration_secs(st.current_tick, replay.details.demo_time_per_tick),
                    );
                    let r = draw_ellipsized_row_button(
                        ui,
                        ("asset_ord", tr.track_id),
                        &lbl,
                        content_w,
                        row_h,
                    )
                    .on_hover_text(format!(
                        "Placed @ {} · Armed: {armed}\nTemplate: {}",
                        replay.elapsed_clock_at_tick(tr.placed_tick()),
                        tr.template
                    ));
                    record_max_x(&mut actions.scroll_widget_max_x, r.rect.right());
                    if r.clicked() {
                        actions.select_entity = Some(Selection::Projectile(tr.track_id));
                        actions.focus_world = Some((f32::from(pos.x), f32::from(pos.z), true));
                        if st.is_mobile {
                            actions.close_mobile_sheet = true;
                        }
                    }
                }
            }

            // Flags
            if !world.flags.is_empty() {
                ui.add_space(6.0);
                theme::section_header(ui, "CONTROL POINTS");
                ui.add_space(4.0);
                for flag in world.flags.values() {
                    let grid = world_to_pr_grid(
                        f32::from(flag.pos.x),
                        f32::from(flag.pos.z),
                        replay.details.map_size_km,
                    )
                    .unwrap_or_else(|| "---".to_owned());
                    let lbl = format!(
                        "FLAG #{} · {}  {grid} (r={}m)",
                        flag.id,
                        flag.team.label(),
                        flag.radius
                    );
                    let r = draw_ellipsized_row_button(
                        ui,
                        ("asset_flag", flag.id),
                        &lbl,
                        content_w,
                        row_h,
                    );
                    record_max_x(&mut actions.scroll_widget_max_x, r.rect.right());
                    if r.clicked() {
                        actions.focus_world =
                            Some((f32::from(flag.pos.x), f32::from(flag.pos.z), true));
                        if st.is_mobile {
                            actions.close_mobile_sheet = true;
                        }
                    }
                }
            }
        },
    );
    actions.scroll_viewport_rect = Some(out.inner_rect);
}

fn draw_ellipsized_row_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    label: &str,
    width: f32,
    height: f32,
) -> eframe::egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let _ = id_salt;
    let painter = ui.painter();
    let (fill, stroke, fg) = if resp.hovered() {
        (theme::INVERTED_BG, theme::INVERTED_BG, theme::INVERTED_FG)
    } else {
        (theme::IDLE_TILE, theme::HAIRLINE, theme::TEXT)
    };
    painter.rect(
        rect,
        CornerRadius::ZERO,
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let g = layout_ellipsized(
        painter,
        label,
        FontId::new(11.5, theme::semibold_family()),
        fg,
        (rect.width() - 12.0).max(32.0),
    );
    painter.galley(
        pos2(rect.left() + 6.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp
}

fn draw_layers_tab(ui: &mut Ui, st: &mut InspectorState<'_>, actions: &mut InspectorActions) {
    let h = if st.is_mobile { 40.0 } else { 24.0 };
    let out = theme::show_tactical_scroll(
        ui,
        theme::tactical_scroll("layers_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible),
        |ui| {
            let content_w = ui.available_width().max(140.0);
            ui.set_max_width(content_w);

            theme::section_header(ui, "TACTICAL OVERLAYS");
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                let mut flag = |v: &mut bool, lbl: &str| {
                    let r = theme::toggle_tile(ui, *v, lbl, vec2(0.0, h));
                    record_max_x(&mut actions.scroll_widget_max_x, r.rect.right());
                    if r.clicked() {
                        *v = !*v;
                    }
                };
                flag(&mut st.layers.draw_fov_cones, "FOV CONES");
                flag(&mut st.layers.draw_player_names, "NAMES");
                flag(&mut st.layers.draw_kit_icons, "KITS");
                flag(&mut st.layers.draw_empty_vehicles, "EMPTY VEH");
                flag(&mut st.layers.draw_dead_players, "DEAD/INCAP");
                flag(&mut st.layers.draw_kill_lines, "KILL LINES");
                flag(&mut st.layers.draw_health_bars, "HEALTH");
                flag(&mut st.layers.draw_flag_radius, "FLAG RAD");
                flag(&mut st.layers.draw_dod, "DOD");
                flag(&mut st.layers.draw_sl_orders, "ORDERS");
                flag(&mut st.layers.draw_projectiles, "PROJ");
                flag(&mut st.layers.draw_mines_ieds, "MINES/IED");
                flag(&mut st.layers.draw_projectile_trails, "PROJ TRAILS");
                flag(&mut st.layers.draw_air_height, "AIR ALT");
                flag(&mut st.layers.draw_pr_grid, "PR GRID");
                flag(&mut st.layers.clamp_to_map, "CLAMP");
            });

            ui.add_space(6.0);
            theme::section_header(ui, "KILL LINE PERSISTENCE");
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                for mode in [
                    KillLineMode::Seconds5,
                    KillLineMode::Seconds15,
                    KillLineMode::Seconds60,
                    KillLineMode::SelectedPlayer,
                    KillLineMode::AllMatch,
                ] {
                    let r = ui.add(theme::tile(
                        st.layers.kill_line_mode == mode,
                        mode.label(),
                        vec2(44.0, h),
                    ));
                    record_max_x(&mut actions.scroll_widget_max_x, r.rect.right());
                    if r.clicked() {
                        st.layers.kill_line_mode = mode;
                        st.layers.draw_kill_lines = true;
                    }
                }
            });

            ui.add_space(6.0);
            theme::section_header(ui, "MOVEMENT TRAIL (SELECTED)");
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                for mode in [
                    TrailMode::Off,
                    TrailMode::Seconds30,
                    TrailMode::Seconds120,
                    TrailMode::CurrentLife,
                ] {
                    let r = ui.add(theme::tile(
                        st.layers.trail_mode == mode,
                        mode.label(),
                        vec2(52.0, h),
                    ));
                    record_max_x(&mut actions.scroll_widget_max_x, r.rect.right());
                    if r.clicked() {
                        st.layers.trail_mode = mode;
                    }
                }
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("ICON SCALE")
                        .family(theme::semibold_family())
                        .size(10.5)
                        .color(theme::MUTED),
                );
                let sr = ui.add(Slider::new(&mut st.layers.ui_scale, 0.5..=2.2).step_by(0.05));
                record_max_x(&mut actions.scroll_widget_max_x, sr.rect.right());
            });

            ui.add_space(8.0);
            theme::section_header(ui, "BOOKMARKS");
            ui.add_space(4.0);
            if let Some(replay) = st.replay {
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(st.bookmark_draft)
                            .hint_text("Note at current tick...")
                            .desired_width((content_w - 60.0).max(80.0)),
                    );
                    let add_r = ui.add(theme::tile(true, "ADD", vec2(54.0, h)));
                    record_max_x(&mut actions.scroll_widget_max_x, add_r.rect.right());
                    if add_r.clicked() {
                        let note = if st.bookmark_draft.trim().is_empty() {
                            format!("Mark @ {}", replay.elapsed_clock_at_tick(st.current_tick))
                        } else {
                            st.bookmark_draft.trim().to_owned()
                        };
                        actions.add_bookmark = Some(note);
                        st.bookmark_draft.clear();
                    }
                });
                ui.add_space(4.0);
                for (idx, bm) in replay.events.bookmarks.iter().enumerate() {
                    let (row_rect, _) = ui.allocate_exact_size(vec2(content_w, h), Sense::hover());
                    let x_w = if st.is_mobile { 36.0 } else { 26.0 };
                    let x_rect = Rect::from_min_max(
                        pos2(row_rect.right() - x_w, row_rect.top()),
                        row_rect.max,
                    );
                    let bm_rect = Rect::from_min_max(
                        row_rect.min,
                        pos2(
                            (x_rect.left() - 4.0).max(row_rect.left() + 60.0),
                            row_rect.bottom(),
                        ),
                    );
                    record_max_x(&mut actions.scroll_widget_max_x, x_rect.right());
                    let bm_resp = ui.interact(
                        bm_rect,
                        ui.scope_id().with(("bm_jump", idx)),
                        Sense::click(),
                    );
                    let x_resp = ui
                        .interact(x_rect, ui.scope_id().with(("bm_del", idx)), Sense::click())
                        .on_hover_text("Remove bookmark");
                    let painter = ui.painter();
                    let (fill, stroke, fg) = if bm_resp.hovered() {
                        (theme::INVERTED_BG, theme::INVERTED_BG, theme::INVERTED_FG)
                    } else {
                        (theme::IDLE_TILE, theme::HAIRLINE, theme::TEXT)
                    };
                    painter.rect(
                        bm_rect,
                        CornerRadius::ZERO,
                        fill,
                        Stroke::new(1.0, stroke),
                        StrokeKind::Inside,
                    );
                    let lbl = format!("{}  {}", replay.elapsed_clock_at_tick(bm.tick), bm.comment);
                    let g = layout_ellipsized(
                        painter,
                        &lbl,
                        FontId::new(11.0, theme::semibold_family()),
                        fg,
                        (bm_rect.width() - 10.0).max(32.0),
                    );
                    painter.galley(
                        pos2(bm_rect.left() + 6.0, bm_rect.center().y - g.size().y * 0.5),
                        g,
                        fg,
                    );
                    paint_mini_action_tile(painter, x_rect, "X", false, x_resp.hovered());
                    if bm_resp.clicked() {
                        actions.jump_to_event = Some((bm.tick, None));
                    }
                    if x_resp.clicked() {
                        actions.remove_bookmark = Some(idx);
                    }
                }

                ui.add_space(8.0);
                theme::section_header(ui, "DIAGNOSTICS");
                ui.add_space(4.0);
                let d = &replay.diagnostics;
                ui.label(
                    RichText::new(format!(
                        "PROTO v{} · {:?} · {} TICKS · {} KF · {:.1} MB · {} PROJ",
                        replay.details.protocol_version,
                        d.compression,
                        d.total_ticks,
                        d.keyframe_count,
                        replay.estimated_memory_bytes() as f64 / (1024.0 * 1024.0),
                        replay.events.projectile_tracks.len(),
                    ))
                    .monospace()
                    .size(10.5)
                    .color(theme::MUTED),
                );
                if let Some(world) = st.state {
                    let unknown_vehs: BTreeSet<&str> = world
                        .vehicles
                        .values()
                        .filter(|v| {
                            !v.is_climbing && !st.catalog.vehicle_meta(&v.template).is_known
                        })
                        .map(|v| v.template.as_str())
                        .collect();
                    if !unknown_vehs.is_empty() {
                        let list: Vec<&str> = unknown_vehs.into_iter().collect();
                        ui.label(
                            RichText::new(format!("UNMAPPED TEMPLATES: {}", list.join(", ")))
                                .monospace()
                                .size(10.5)
                                .color(theme::WARN_AMBER),
                        );
                    }
                }
                if !d.ended_cleanly || !d.warnings.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "WARNINGS: {} (truncated={}B, unknown_op={}, unknown_kits={})",
                            d.warnings.len(),
                            d.truncated_trailing_bytes,
                            d.unknown_opcodes.len(),
                            d.unknown_kits.len(),
                        ))
                        .monospace()
                        .size(10.5)
                        .color(theme::WARN_AMBER),
                    );
                }
            }
        },
    );
    actions.scroll_viewport_rect = Some(out.inner_rect);
}
