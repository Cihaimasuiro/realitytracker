//! Docked collapsible Right Inspector (Desktop), 100% opaque `#080B0E` Bottom Sheet (Mobile),
//! Desktop Bottom-Left & Mobile Selected-Entity Tactical Cards (with Vehicle Crew, Player Combat
//! Profile, Projectile Launch Forensics), and BF5/BF6 `Tab` Match Scoreboard Modal.

use std::collections::BTreeSet;

use eframe::egui::{
    pos2, vec2, Align, Area, Color32, CornerRadius, Frame, Id, Image, Layout, Margin, Order, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, TextureId, Ui,
};
use prdemo_assets::AssetCatalog;
use prdemo_core::{world_to_pr_grid, KillEvent, Replay, Team, WorldState};

use crate::camera::FollowTarget;
use crate::canvas::{short_kit, KillLineMode, LayerSettings, Selection, TrailMode};
use crate::safe_insets::SafeInsets;
use crate::theme;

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
    pub sheet_rect: Option<Rect>,
    pub detail_card_rect: Option<Rect>,
    pub first_feed_row_rect: Option<Rect>,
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

/// Formats a kill event cleanly: self-kills as `SUICIDE`, omitting `[?]` when weapon is absent.
#[must_use]
pub fn format_kill_feed_entry(k: &KillEvent) -> (&'static str, String) {
    if k.is_suicide() {
        let text = if k.has_weapon() {
            format!("{} [{}] (suicide)", k.victim_name, k.weapon)
        } else {
            format!("{} (suicide)", k.victim_name)
        };
        return ("SUICIDE", text);
    }
    let tag = if k.is_teamkill { "TK" } else { "KILL" };
    let weap = if k.has_weapon() {
        format!(" [{}]", k.weapon)
    } else {
        String::new()
    };
    let dist = k.distance_m.map(|d| format!(" ({d}m)")).unwrap_or_default();
    (
        tag,
        format!("{}{weap} -> {}{dist}", k.attacker_name, k.victim_name),
    )
}

/// Renders the docked Desktop right panel (`zero floating jQuery popups`).
pub fn draw_desktop_inspector(ui: &mut Ui, st: &mut InspectorState<'_>) -> InspectorActions {
    let mut actions = InspectorActions::default();
    Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            draw_tab_bar(ui, st.active_tab, false);
            ui.add_space(6.0);
            draw_tab_body(ui, st, &mut actions);
        });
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

    let card_w = (canvas_rect.width() - 24.0).clamp(260.0, 340.0);
    let max_h = (canvas_rect.height() * 0.44).clamp(130.0, 290.0);
    let anchor_pos = pos2(canvas_rect.left() + 10.0, canvas_rect.bottom() - 10.0);

    let resp = Area::new(Id::unique("desktop_entity_card"))
        .order(Order::Foreground)
        .pivot(eframe::egui::Align2::LEFT_BOTTOM)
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
    let max_h = (max_bottom - safe_top).clamp(80.0, 170.0);

    let resp = Area::new(Id::unique("mobile_entity_card"))
        .order(Order::Foreground)
        .pivot(eframe::egui::Align2::LEFT_BOTTOM)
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
                        let img = Image::new((tex, vec2(w as f32 * 0.72, h as f32 * 0.72)))
                            .uv(Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)))
                            .tint(theme::team_color(v.team));
                        ui.add(img);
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
                ScrollArea::vertical()
                    .id_salt("card_veh_crew")
                    .max_height(if is_mobile { 64.0 } else { 96.0 })
                    .show(ui, |ui| {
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
                    });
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
            let prof = replay.events.player_combat_profile(pid, None);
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
            ui.label(
                RichText::new(format!(
                    "K {}  ·  D {}  ·  REV {}  ·  TK {}",
                    prof.kills, prof.deaths, prof.revives_given, prof.teamkills
                ))
                .monospace()
                .size(11.0)
                .color(theme::TEXT),
            );

            // Clickable vehicle chip if player is inside a vehicle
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

            // Combat Profile: scrollable Kills & Deaths ("Where was I shot from?" -5s replay!)
            if !is_mobile && !prof.kill_event_indices.is_empty() {
                ui.add_space(6.0);
                theme::section_header(ui, "COMBAT LOG (CLICK DEATH = -5s REPLAY)");
                ui.add_space(2.0);
                ScrollArea::vertical()
                    .id_salt("card_player_combat_log")
                    .max_height(110.0)
                    .show(ui, |ui| {
                        for &k_idx in prof.kill_event_indices.iter().rev() {
                            let Some(k) = replay.events.kills.get(k_idx) else {
                                continue;
                            };
                            let clock = replay.elapsed_clock_at_tick(k.tick);
                            let is_death = k.victim_id == pid;
                            let weap = if k.has_weapon() {
                                format!(" [{}]", k.weapon)
                            } else {
                                String::new()
                            };
                            let dist = k.distance_m.map(|d| format!(" {d}m")).unwrap_or_default();
                            let (lbl, col, pre_roll) = if k.is_suicide() {
                                (format!("{clock}  SUICIDE{weap}"), theme::WARN_AMBER, 5.0)
                            } else if is_death {
                                (
                                    format!("{clock}  SHOT BY {}{weap}{dist}", k.attacker_name),
                                    theme::OPFOR_RED,
                                    5.0,
                                )
                            } else {
                                (
                                    format!("{clock}  KILLED {}{weap}{dist}", k.victim_name),
                                    theme::SQUAD_HIGHLIGHT,
                                    3.0,
                                )
                            };
                            let btn = ui.add(
                                eframe::egui::Button::new(
                                    RichText::new(lbl).monospace().size(10.5).color(col),
                                )
                                .fill(theme::INSET)
                                .stroke(Stroke::new(1.0, theme::HAIRLINE))
                                .corner_radius(CornerRadius::ZERO)
                                .min_size(vec2(ui.available_width(), 20.0)),
                            );
                            if btn.clicked() {
                                actions.jump_to_kill = Some((k_idx, pre_roll));
                            }
                        }
                    });
            }
        }
        Selection::Projectile(track_id) => {
            let Some(tr) = replay.events.projectile_tracks.get(track_id) else {
                return;
            };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(tr.proj_type.display_label())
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
            let origin_grid = world_to_pr_grid(
                f32::from(tr.spawn_pos.x),
                f32::from(tr.spawn_pos.z),
                map_size_km,
            )
            .unwrap_or_else(|| "---".to_owned());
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
        Selection::None => {}
    }
}

/// Renders the BF5/BF6 `Tab` Full Match Scoreboard Modal (100% opaque `#080B0E`).
pub fn draw_scoreboard_modal(
    ui: &mut Ui,
    screen_rect: Rect,
    safe_insets: SafeInsets,
    replay: &Replay,
    world: &WorldState,
    current_tick: usize,
    is_mobile: bool,
) -> (bool, InspectorActions) {
    let mut close = false;
    let mut actions = InspectorActions::default();

    // Backdrop click-catcher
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
    let modal_w = (safe_right - safe_left).clamp(260.0, 920.0);
    let modal_h = (safe_bottom - safe_top).clamp(180.0, 620.0);
    let modal_min = pos2(
        safe_left + ((safe_right - safe_left) - modal_w) * 0.5,
        safe_top + ((safe_bottom - safe_top) - modal_h) * 0.5,
    );

    let rows = replay.scoreboard_at_tick(current_tick, world);

    Area::new(Id::unique("scoreboard_foreground"))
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

                let body_h = (modal_h - 80.0).max(100.0);
                if is_mobile || modal_w < 640.0 {
                    ScrollArea::vertical()
                        .id_salt("sb_mobile_scroll")
                        .max_height(body_h)
                        .show(ui, |ui| {
                            draw_sb_team_table(
                                ui,
                                &replay.details.opfor_team,
                                Team::Opfor,
                                world.tickets_opfor,
                                &opfor_rows,
                                world,
                                &mut actions,
                                &mut close,
                            );
                            ui.add_space(10.0);
                            draw_sb_team_table(
                                ui,
                                &replay.details.blufor_team,
                                Team::Blufor,
                                world.tickets_blufor,
                                &blufor_rows,
                                world,
                                &mut actions,
                                &mut close,
                            );
                        });
                } else {
                    let col_w = ((modal_w - 42.0) * 0.5).max(200.0);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(col_w, body_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("sb_opfor_scroll")
                                    .max_height(body_h)
                                    .show(ui, |ui| {
                                        draw_sb_team_table(
                                            ui,
                                            &replay.details.opfor_team,
                                            Team::Opfor,
                                            world.tickets_opfor,
                                            &opfor_rows,
                                            world,
                                            &mut actions,
                                            &mut close,
                                        );
                                    });
                            },
                        );
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            vec2(col_w, body_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("sb_blufor_scroll")
                                    .max_height(body_h)
                                    .show(ui, |ui| {
                                        draw_sb_team_table(
                                            ui,
                                            &replay.details.blufor_team,
                                            Team::Blufor,
                                            world.tickets_blufor,
                                            &blufor_rows,
                                            world,
                                            &mut actions,
                                            &mut close,
                                        );
                                    });
                            },
                        );
                    });
                }
            });
        });

    (close, actions)
}

#[allow(clippy::too_many_arguments)]
fn draw_sb_team_table(
    ui: &mut Ui,
    faction: &str,
    team: Team,
    tickets: i16,
    rows: &[&prdemo_core::ScoreboardRow],
    world: &WorldState,
    actions: &mut InspectorActions,
    close: &mut bool,
) {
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
    ui.label(
        RichText::new("SQ  PLAYER                  KIT       K   D  REV  TK")
            .monospace()
            .size(10.0)
            .color(theme::MUTED),
    );
    for r in rows {
        let sq = if r.squad == 0 {
            "--".to_owned()
        } else {
            format!("S{}", r.squad)
        };
        let sl = if r.is_squad_leader { "*" } else { " " };
        let name: String = r.name.chars().take(20).collect();
        let kit: String = short_kit(&r.kit).chars().take(8).collect();
        let line = format!(
            "{sq}{sl} {name:<20}  {kit:<8} {:>3} {:>3}  {:>3} {:>3}",
            r.kills, r.deaths, r.revives, r.teamkills
        );
        let btn = ui.add(
            eframe::egui::Button::new(RichText::new(line).monospace().size(10.5).color(
                if r.is_alive {
                    theme::TEXT
                } else {
                    theme::MUTED
                },
            ))
            .fill(theme::INSET)
            .stroke(Stroke::new(1.0, theme::HAIRLINE))
            .corner_radius(CornerRadius::ZERO)
            .min_size(vec2(ui.available_width(), 20.0)),
        );
        if btn.clicked() {
            actions.select_entity = Some(Selection::Player(r.player_id));
            if let Some(p) = world.players.get(&r.player_id) {
                if p.has_pos {
                    actions.focus_world = Some((f32::from(p.pos.x), f32::from(p.pos.z), true));
                }
            }
            *close = true;
        }
    }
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
    let row_h = if st.is_mobile { 40.0 } else { 21.0 };

    ScrollArea::vertical()
        .id_salt("squads_scroll")
        .show(ui, |ui| {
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
                        if ui
                            .add(theme::tile(
                                is_sq_sel,
                                &sq_label,
                                vec2(ui.available_width(), if st.is_mobile { 34.0 } else { 20.0 }),
                            ))
                            .clicked()
                        {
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
                        ui.horizontal(|ui| {
                            ui.set_min_height(row_h);
                            let name_color = if is_sel || is_pin {
                                theme::SELECTED_ACCENT
                            } else if p.is_alive {
                                theme::TEXT
                            } else {
                                theme::MUTED
                            };
                            let prefix = if p.is_squad_leader { "SL " } else { "" };
                            let row_w = (ui.available_width() - 86.0).max(95.0);
                            let (row_rect, btn) =
                                ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
                            if is_sel || btn.hovered() {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::ZERO,
                                    if is_sel {
                                        theme::IDLE_TILE
                                    } else {
                                        Color32::from_rgb(0x16, 0x1D, 0x25)
                                    },
                                );
                            }
                            let mut job = eframe::egui::text::LayoutJob::default();
                            if !prefix.is_empty() {
                                job.append(
                                    prefix,
                                    0.0,
                                    eframe::egui::TextFormat::simple(
                                        eframe::egui::FontId::new(11.5, theme::semibold_family()),
                                        theme::SELECTED_ACCENT,
                                    ),
                                );
                            }
                            job.append(
                                &p.name,
                                0.0,
                                eframe::egui::TextFormat::simple(
                                    eframe::egui::FontId::proportional(12.0),
                                    name_color,
                                ),
                            );
                            job.wrap.max_rows = 1;
                            job.wrap.break_anywhere = true;
                            job.wrap.max_width = (row_w - 6.0).max(40.0);
                            let galley = ui.painter().layout_job(job);
                            ui.painter().galley(
                                pos2(
                                    row_rect.left() + 4.0,
                                    row_rect.center().y - galley.size().y * 0.5,
                                ),
                                galley,
                                name_color,
                            );
                            if btn.clicked() {
                                actions.select_entity = Some(Selection::Player(p.id));
                                if p.has_pos {
                                    actions.focus_world =
                                        Some((f32::from(p.pos.x), f32::from(p.pos.z), false));
                                }
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(theme::tile(is_fol, "F", vec2(20.0, row_h - 2.0)))
                                    .on_hover_text("Follow camera")
                                    .clicked()
                                {
                                    actions.select_entity = Some(Selection::Player(p.id));
                                    actions.follow_target = Some(if is_fol {
                                        None
                                    } else {
                                        Some(FollowTarget::Player(p.id))
                                    });
                                }
                                if ui
                                    .add(theme::tile(is_pin, "P", vec2(20.0, row_h - 2.0)))
                                    .on_hover_text("Pin player (Find Me gold ring)")
                                    .clicked()
                                {
                                    actions.pin_player =
                                        Some(if is_pin { None } else { Some(p.id) });
                                }
                                ui.label(
                                    RichText::new(format!("{}/{}", p.kills, p.deaths))
                                        .monospace()
                                        .size(10.5)
                                        .color(theme::MUTED),
                                );
                            });
                        });
                    }
                }
                ui.add_space(6.0);
            }
        });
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
    // Typing into the search bar automatically searches ALL events across the match.
    let live_only = *st.feed_scope == FeedScope::Live && q.is_empty();
    let row_h = if st.is_mobile { 40.0 } else { 22.0 };

    struct FeedRow {
        tick: usize,
        tag: &'static str,
        color: Color32,
        text: String,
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
            let (tag, line) = format_kill_feed_entry(k);
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                let color = if k.is_suicide() || k.is_teamkill {
                    theme::WARN_AMBER
                } else {
                    theme::team_color(k.attacker_team)
                };
                rows.push(FeedRow {
                    tick: k.tick,
                    tag,
                    color,
                    text: line,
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
                    color: theme::team_color(c.team),
                    text: line,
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
                    color: theme::SQUAD_HIGHLIGHT,
                    text: line,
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
                    color: theme::team_color(f.new_team),
                    text: line,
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
                    color: theme::WARN_AMBER,
                    text: line,
                    pos: v.vehicle_pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                    kill_index: None,
                });
            }
        }
    }

    if live_only {
        // Spoiler-free live playback: newest event at top!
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

    ScrollArea::vertical().id_salt("feed_scroll").show_rows(
        ui,
        row_h,
        rows.len(),
        |ui, row_range| {
            for row in &rows[row_range] {
                let is_future = row.tick > st.current_tick;
                let clock = replay.elapsed_clock_at_tick(row.tick);
                let label = format!("{clock}  {}  {}", row.tag, row.text);
                let fg = if is_future { theme::MUTED } else { row.color };
                let btn = ui.add(
                    eframe::egui::Button::new(
                        RichText::new(label).monospace().size(11.0).color(fg),
                    )
                    .fill(theme::INSET)
                    .stroke(Stroke::new(1.0, theme::HAIRLINE))
                    .corner_radius(CornerRadius::ZERO)
                    .wrap()
                    .min_size(vec2(ui.available_width(), row_h - 2.0)),
                );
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
        if ui
            .add(theme::tile(
                *st.assets_tab == AssetsSubTab::Destroyed,
                &format!("DESTROYED ({})", replay.events.vehicles_destroyed.len()),
                vec2(half, sub_h),
            ))
            .clicked()
        {
            *st.assets_tab = AssetsSubTab::Destroyed;
        }
    });
    ui.add_space(4.0);

    let row_h = if st.is_mobile { 40.0 } else { 22.0 };
    ScrollArea::vertical()
        .id_salt("assets_scroll")
        .show(ui, |ui| {
            if *st.assets_tab == AssetsSubTab::Destroyed {
                theme::section_header(ui, "DESTROYED VEHICLES");
                ui.add_space(4.0);
                for vd in replay.events.vehicles_destroyed.iter().rev() {
                    let meta = st.catalog.vehicle_meta(&vd.vehicle_template);
                    let clock = replay.elapsed_clock_at_tick(vd.tick);
                    let killer = if vd.destroyer_name.is_empty() {
                        "Destroyed".to_owned()
                    } else {
                        format!("by {}", vd.destroyer_name)
                    };
                    let lbl = format!("{clock}  {}  ({killer})", meta.display_name);
                    let fg = if vd.tick > st.current_tick {
                        theme::MUTED
                    } else {
                        theme::team_color(vd.vehicle_team)
                    };
                    let btn = ui.add(
                        eframe::egui::Button::new(
                            RichText::new(lbl).monospace().size(10.5).color(fg),
                        )
                        .fill(theme::INSET)
                        .stroke(Stroke::new(1.0, theme::HAIRLINE))
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(vec2(ui.available_width(), row_h)),
                    );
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

            // Active vehicles & deployables WITH live crew names underneath!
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

            for v in vehs {
                let meta = st.catalog.vehicle_meta(&v.template);
                let is_sel = st.selection == Selection::Vehicle(v.id);
                let is_fol = st.follow == Some(FollowTarget::Vehicle(v.id));
                ui.horizontal(|ui| {
                    let lbl = format!(
                        "{} [{}]  HP {}/{}",
                        meta.display_name,
                        v.passengers.len(),
                        v.health,
                        v.max_health
                    );
                    let btn = ui.add(
                        eframe::egui::Button::new(RichText::new(lbl).monospace().size(11.0).color(
                            if is_sel {
                                theme::SELECTED_ACCENT
                            } else {
                                theme::team_color(v.team)
                            },
                        ))
                        .fill(if is_sel {
                            theme::IDLE_TILE
                        } else {
                            theme::INSET
                        })
                        .stroke(Stroke::new(1.0, theme::HAIRLINE))
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(vec2((ui.available_width() - 28.0).max(120.0), row_h)),
                    );
                    if btn.clicked() {
                        actions.select_entity = Some(Selection::Vehicle(v.id));
                        if v.has_pos {
                            actions.focus_world =
                                Some((f32::from(v.pos.x), f32::from(v.pos.z), true));
                        }
                        if st.is_mobile {
                            actions.close_mobile_sheet = true;
                        }
                    }
                    if ui
                        .add(theme::tile(is_fol, "F", vec2(22.0, row_h)))
                        .clicked()
                    {
                        actions.select_entity = Some(Selection::Vehicle(v.id));
                        actions.follow_target = Some(if is_fol {
                            None
                        } else {
                            Some(FollowTarget::Vehicle(v.id))
                        });
                    }
                });
                // Direct crew visibility beneath each occupied vehicle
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
                    if ui
                        .add(theme::action(&lbl, vec2(ui.available_width(), row_h)))
                        .clicked()
                    {
                        actions.focus_world =
                            Some((f32::from(fob.pos.x), f32::from(fob.pos.z), true));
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
                    if ui
                        .add(theme::action(&lbl, vec2(ui.available_width(), row_h)))
                        .clicked()
                    {
                        actions.focus_world =
                            Some((f32::from(flag.pos.x), f32::from(flag.pos.z), true));
                        if st.is_mobile {
                            actions.close_mobile_sheet = true;
                        }
                    }
                }
            }
        });
}

fn draw_layers_tab(ui: &mut Ui, st: &mut InspectorState<'_>, actions: &mut InspectorActions) {
    let h = if st.is_mobile { 40.0 } else { 24.0 };
    ScrollArea::vertical()
        .id_salt("layers_scroll")
        .show(ui, |ui| {
            theme::section_header(ui, "TACTICAL OVERLAYS");
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                let mut flag = |v: &mut bool, lbl: &str| {
                    if theme::toggle_tile(ui, *v, lbl, vec2(0.0, h)).clicked() {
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
                flag(&mut st.layers.draw_projectile_trails, "PROJ TRAILS");
                flag(&mut st.layers.draw_air_height, "AIR ALT");
                flag(&mut st.layers.draw_pr_grid, "PR GRID");
                flag(&mut st.layers.clamp_to_map, "CLAMP");
            });

            // Kill-line persistence selector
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
                    if ui
                        .add(theme::tile(
                            st.layers.kill_line_mode == mode,
                            mode.label(),
                            vec2(44.0, h),
                        ))
                        .clicked()
                    {
                        st.layers.kill_line_mode = mode;
                        st.layers.draw_kill_lines = true;
                    }
                }
            });

            // Breadcrumb movement trail selector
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
                    if ui
                        .add(theme::tile(
                            st.layers.trail_mode == mode,
                            mode.label(),
                            vec2(52.0, h),
                        ))
                        .clicked()
                    {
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
                ui.add(Slider::new(&mut st.layers.ui_scale, 0.5..=2.2).step_by(0.05));
            });

            // Bookmarks
            ui.add_space(8.0);
            theme::section_header(ui, "BOOKMARKS");
            ui.add_space(4.0);
            if let Some(replay) = st.replay {
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(st.bookmark_draft)
                            .hint_text("Note at current tick...")
                            .desired_width((ui.available_width() - 62.0).max(80.0)),
                    );
                    if ui.add(theme::tile(true, "ADD", vec2(54.0, h))).clicked() {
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
                    ui.horizontal(|ui| {
                        let lbl =
                            format!("{}  {}", replay.elapsed_clock_at_tick(bm.tick), bm.comment);
                        if ui
                            .add(theme::action(
                                &lbl,
                                vec2((ui.available_width() - 32.0).max(100.0), h),
                            ))
                            .clicked()
                        {
                            actions.jump_to_event = Some((bm.tick, None));
                        }
                        if ui.add(theme::action("X", vec2(26.0, h))).clicked() {
                            actions.remove_bookmark = Some(idx);
                        }
                    });
                }

                // Diagnostics summary (including any unknown vehicle templates!)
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
        });
}
