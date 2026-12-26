//! Docked collapsible Right Inspector (Desktop) & slide-up 100% opaque `#080B0E` Bottom Sheet (Mobile),
//! plus compact Mobile Tap-Entity Detail Card.
//!
//! Tabs: `SQUADS` | `FEED` | `ASSETS` | `LAYERS`

use eframe::egui::{
    pos2, vec2, Align, Area, Color32, CornerRadius, Frame, Id, Image, Layout, Margin, Order, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, TextureId, Ui,
};
use prdemo_assets::AssetCatalog;
use prdemo_core::{Replay, Team, WorldState};

use crate::camera::FollowTarget;
use crate::canvas::{LayerSettings, Selection};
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

#[derive(Debug, Default)]
pub struct InspectorActions {
    pub select_entity: Option<Selection>,
    pub toggle_squad: Option<(Team, u8)>,
    pub follow_target: Option<Option<FollowTarget>>,
    pub focus_world: Option<(f32, f32, bool)>,
    pub jump_to_event: Option<(usize, Option<(f32, f32)>)>,
    pub add_bookmark: Option<String>,
    pub remove_bookmark: Option<usize>,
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
    pub feed_query: &'a mut String,
    pub bookmark_draft: &'a mut String,
    pub layers: &'a mut LayerSettings,
    pub selection: Selection,
    pub selected_squad: Option<(Team, u8)>,
    pub follow: Option<FollowTarget>,
    pub is_mobile: bool,
}

/// Renders the docked Desktop right panel (`320 pt`, zero floating jQuery popups).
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

    // Click-outside backdrop covers only the map canvas below the top bar so the scoreboard stays bright
    // while still absorbing taps before they can hit map entities underneath.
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

/// Renders the compact Mobile tap-entity detail card right above the playback dock.
pub fn draw_mobile_entity_card(
    ui: &mut Ui,
    screen_rect: Rect,
    safe_insets: SafeInsets,
    dock_top_y: f32,
    st: &InspectorState<'_>,
) -> InspectorActions {
    let mut actions = InspectorActions::default();
    let Some(world) = st.state else {
        return actions;
    };
    if matches!(st.selection, Selection::None) {
        return actions;
    }

    let max_bottom = dock_top_y.min(safe_insets.safe_bottom_limit(screen_rect)) - 6.0;
    let safe_left = safe_insets.safe_left_x(screen_rect) + 8.0;
    let safe_right = safe_insets.safe_right_x(screen_rect) - 8.0;
    let card_w = (safe_right - safe_left).max(200.0);
    let card_h = 76.0;
    let card_min = pos2(
        safe_left,
        (max_bottom - card_h).max(safe_insets.safe_top_y(screen_rect) + 52.0),
    );

    let resp = Area::new(Id::unique("mobile_entity_card"))
        .order(Order::Foreground)
        .fixed_pos(card_min)
        .show(ui.ctx(), |ui| {
            theme::opaque_popup_frame(Margin::same(8)).show(ui, |ui| {
                ui.set_width(card_w - 18.0);
                match st.selection {
                    Selection::Player(pid) => {
                        if let Some(p) = world.players.get(&pid) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&p.name)
                                        .family(theme::semibold_family())
                                        .size(13.0)
                                        .color(theme::team_color(p.team)),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.add(theme::action("CLOSE", vec2(58.0, 40.0))).clicked() {
                                        actions.select_entity = Some(Selection::None);
                                        actions.follow_target = Some(None);
                                    }
                                    let is_following = st.follow == Some(FollowTarget::Player(pid));
                                    if ui
                                        .add(theme::tile(is_following, "FOLLOW", vec2(68.0, 40.0)))
                                        .clicked()
                                    {
                                        actions.follow_target = Some(if is_following {
                                            None
                                        } else {
                                            Some(FollowTarget::Player(pid))
                                        });
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(format!(
                                    "SQ {}  ·  K/D {}/{}  ·  HP {}  ·  {}",
                                    p.squad, p.kills, p.deaths, p.health, p.kit
                                ))
                                .monospace()
                                .size(11.0)
                                .color(theme::MUTED),
                            );
                        }
                    }
                    Selection::Vehicle(vid) => {
                        if let Some(v) = world.vehicles.get(&vid) {
                            let meta = st.catalog.vehicle_meta(&v.template);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(meta.display_name)
                                        .family(theme::semibold_family())
                                        .size(13.0)
                                        .color(theme::team_color(v.team)),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.add(theme::action("CLOSE", vec2(58.0, 40.0))).clicked() {
                                        actions.select_entity = Some(Selection::None);
                                        actions.follow_target = Some(None);
                                    }
                                    let is_following =
                                        st.follow == Some(FollowTarget::Vehicle(vid));
                                    if ui
                                        .add(theme::tile(is_following, "FOLLOW", vec2(68.0, 40.0)))
                                        .clicked()
                                    {
                                        actions.follow_target = Some(if is_following {
                                            None
                                        } else {
                                            Some(FollowTarget::Vehicle(vid))
                                        });
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(format!(
                                    "HP {}/{}  ·  CREW {}",
                                    v.health,
                                    v.max_health,
                                    v.passengers.len()
                                ))
                                .monospace()
                                .size(11.0)
                                .color(theme::MUTED),
                            );
                        }
                    }
                    Selection::None => {}
                }
            });
        });
    actions.detail_card_rect = Some(resp.response.rect);
    actions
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

fn draw_squads_tab(ui: &mut Ui, st: &InspectorState<'_>, actions: &mut InspectorActions) {
    let (Some(replay), Some(world)) = (st.replay, st.state) else {
        ui.label(RichText::new("Load a replay to inspect squads.").color(theme::MUTED));
        return;
    };

    let row_h = if st.is_mobile { 40.0 } else { 21.0 };
    ScrollArea::vertical()
        .id_salt("squads_scroll")
        .show(ui, |ui| {
            for (team, team_code) in [
                (Team::Opfor, replay.details.opfor_team.as_str()),
                (Team::Blufor, replay.details.blufor_team.as_str()),
            ] {
                let team_players: Vec<_> =
                    world.players.values().filter(|p| p.team == team).collect();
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
                        ui.horizontal(|ui| {
                            ui.set_min_height(row_h);
                            let name_color = if is_sel {
                                theme::SELECTED_ACCENT
                            } else if p.is_alive {
                                theme::TEXT
                            } else {
                                theme::MUTED
                            };
                            let prefix = if p.is_squad_leader { "SL " } else { "" };
                            let row_w = (ui.available_width() - 62.0).max(110.0);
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
                                    .add(theme::tile(is_fol, "F", vec2(22.0, row_h - 2.0)))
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
                                ui.label(
                                    RichText::new(format!("{}/{}", p.kills, p.deaths))
                                        .monospace()
                                        .size(11.0)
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

    ui.add(
        TextEdit::singleline(st.feed_query)
            .hint_text("Search player, weapon, chat...")
            .desired_width(ui.available_width()),
    );
    ui.add_space(4.0);

    let chip_h = if st.is_mobile { 40.0 } else { 22.0 };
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
    let row_h = if st.is_mobile { 40.0 } else { 22.0 };

    // Build filtered unified feed list (capped to keep UI super fast on 20k-tick matches)
    struct FeedRow {
        tick: usize,
        tag: &'static str,
        color: Color32,
        text: String,
        pos: Option<(f32, f32)>,
    }

    let mut rows: Vec<FeedRow> = Vec::new();
    let include = |f: FeedFilter| *st.feed_filter == FeedFilter::All || *st.feed_filter == f;

    if include(FeedFilter::Kills) {
        for k in &replay.events.kills {
            let line = format!(
                "{} [{}] {} ({}m)",
                k.attacker_name,
                k.weapon,
                k.victim_name,
                k.distance_m.unwrap_or(0)
            );
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                rows.push(FeedRow {
                    tick: k.tick,
                    tag: if k.is_teamkill { "TK" } else { "KILL" },
                    color: if k.is_teamkill {
                        theme::WARN_AMBER
                    } else {
                        theme::team_color(k.attacker_team)
                    },
                    text: line,
                    pos: k.victim_pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                });
            }
        }
    }
    if include(FeedFilter::Chat) {
        for c in &replay.events.chats {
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
                });
            }
        }
    }
    if include(FeedFilter::Revives) {
        for r in &replay.events.revives {
            let line = format!("{} revived {}", r.medic_name, r.revived_name);
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                rows.push(FeedRow {
                    tick: r.tick,
                    tag: "REV",
                    color: theme::SQUAD_HIGHLIGHT,
                    text: line,
                    pos: r.pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                });
            }
        }
    }
    if include(FeedFilter::Flags) {
        for f in &replay.events.flag_captures {
            let line = format!("Flag #{} -> {}", f.flag_id, f.new_team.label());
            if q.is_empty() || line.to_ascii_lowercase().contains(&q) {
                rows.push(FeedRow {
                    tick: f.tick,
                    tag: "CAP",
                    color: theme::team_color(f.new_team),
                    text: line,
                    pos: f.pos.map(|p| (f32::from(p.x), f32::from(p.z))),
                });
            }
        }
    }
    if include(FeedFilter::Vehicles) {
        for v in &replay.events.vehicles_destroyed {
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
                });
            }
        }
    }

    rows.sort_by_key(|r| r.tick);

    ScrollArea::vertical().id_salt("feed_scroll").show_rows(
        ui,
        row_h,
        rows.len(),
        |ui, row_range| {
            for row in &rows[row_range] {
                let is_future = row.tick > st.current_tick;
                let clock = replay.countdown_clock_at_tick(row.tick);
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
                    actions.jump_to_event = Some((row.tick, row.pos));
                    if st.is_mobile {
                        actions.close_mobile_sheet = true;
                    }
                }
            }
        },
    );
}

fn draw_assets_tab(ui: &mut Ui, st: &InspectorState<'_>, actions: &mut InspectorActions) {
    let Some(world) = st.state else {
        ui.label(RichText::new("Load a replay to inspect vehicles & FOBs.").color(theme::MUTED));
        return;
    };

    let row_h = if st.is_mobile { 40.0 } else { 22.0 };
    ScrollArea::vertical()
        .id_salt("assets_scroll")
        .show(ui, |ui| {
            // Selected vehicle HD 80x35 silhouette banner
            if let Selection::Vehicle(vid) = st.selection {
                if let Some(v) = world.vehicles.get(&vid) {
                    let meta = st.catalog.vehicle_meta(&v.template);
                    theme::opaque_popup_frame(Margin::same(6)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if let (Some(tex), Some(sil_key)) = (st.atlas_tex, meta.hud_silhouette)
                            {
                                if let Some(([u0, v0], [u1, v1], w, h)) =
                                    st.catalog.sprite_uv(sil_key)
                                {
                                    let img =
                                        Image::new((tex, vec2(w as f32 * 0.85, h as f32 * 0.85)))
                                            .uv(Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)))
                                            .tint(theme::team_color(v.team));
                                    ui.add(img);
                                }
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(meta.display_name)
                                        .family(theme::semibold_family())
                                        .size(12.0)
                                        .color(theme::team_color(v.team)),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "HP {}/{}  ·  CREW {}",
                                        v.health,
                                        v.max_health,
                                        v.passengers.len()
                                    ))
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::MUTED),
                                );
                            });
                        });
                        for pid in &v.passengers {
                            if let Some(p) = world.players.get(pid) {
                                ui.label(
                                    RichText::new(format!("  · {} ({:?})", p.name, p.vehicle_slot))
                                        .size(11.0)
                                        .color(theme::TEXT),
                                );
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            }

            // Active vehicles
            theme::section_header(ui, "VEHICLES & DEPLOYABLES");
            ui.add_space(4.0);
            let mut vehs: Vec<_> = world.vehicles.values().filter(|v| !v.is_climbing).collect();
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
            }

            // Active FOBs
            if !world.fobs.is_empty() {
                ui.add_space(6.0);
                theme::section_header(ui, "ACTIVE FOBS");
                ui.add_space(4.0);
                for fob in world.fobs.values() {
                    let lbl = format!(
                        "FOB #{} ({})  [{}, {}]",
                        fob.id,
                        fob.team.label(),
                        fob.pos.x,
                        fob.pos.z
                    );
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
                    let lbl = format!(
                        "FLAG #{} · {}  (r={}m)",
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
                flag(&mut st.layers.draw_air_height, "AIR ALT");
                flag(&mut st.layers.draw_pr_grid, "PR GRID");
                flag(&mut st.layers.clamp_to_map, "CLAMP");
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
                            format!("Mark @ {}", replay.countdown_clock_at_tick(st.current_tick))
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
                        let lbl = format!(
                            "{}  {}",
                            replay.countdown_clock_at_tick(bm.tick),
                            bm.comment
                        );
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

                // Diagnostics summary
                ui.add_space(8.0);
                theme::section_header(ui, "DIAGNOSTICS");
                ui.add_space(4.0);
                let d = &replay.diagnostics;
                ui.label(
                    RichText::new(format!(
                        "PROTO v{} · {:?} · {} TICKS · {} KF · {:.1} MB",
                        replay.details.protocol_version,
                        d.compression,
                        d.total_ticks,
                        d.keyframe_count,
                        replay.estimated_memory_bytes() as f64 / (1024.0 * 1024.0),
                    ))
                    .monospace()
                    .size(10.5)
                    .color(theme::MUTED),
                );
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
