//! Top HUD strip (Desktop centered BF5/BF6 scoreboard / Mobile compact elapsed ticket+clock pill)
//! plus 100% opaque `#080B0E` URL/Examples popups clamped strictly inside SafeInsets.

use eframe::egui::{
    pos2, vec2, Align, Area, CornerRadius, Frame, Id, Image, Layout, Margin, Order, Rect, RichText,
    Sense, Stroke, TextEdit, TextureId, Ui, UiBuilder,
};
use prdemo_assets::AssetCatalog;
use prdemo_core::{format_hms_padded, Replay, WorldState};

use crate::fetch::EXAMPLES;
use crate::safe_insets::SafeInsets;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopPopup {
    None,
    Examples,
    UrlInput,
    MobileOpen,
}

#[derive(Debug, Default)]
pub struct TopHudActions {
    pub open_file_dialog: bool,
    pub load_source: Option<String>,
    pub copy_share_link: bool,
    pub toggle_inspector: bool,
    pub toggle_scoreboard: bool,
    pub top_bar_rect: Option<Rect>,
    pub popup_rect: Option<Rect>,
    pub scoreboard_strip_rect: Option<Rect>,
}

pub struct TopHudInput<'a> {
    pub replay: Option<&'a Replay>,
    pub state: Option<&'a WorldState>,
    pub current_tick: usize,
    pub prev_tickets: Option<(i16, i16)>,
    pub catalog: &'a AssetCatalog,
    pub atlas_tex: Option<TextureId>,
    pub inspector_open: bool,
    pub scoreboard_open: bool,
    pub is_mobile: bool,
    pub safe_insets: SafeInsets,
    pub screen_rect: Rect,
    pub active_popup: &'a mut TopPopup,
    pub url_draft: &'a mut String,
    pub loading_label: Option<&'a str>,
}

pub fn draw_top_hud(ui: &mut Ui, input: &mut TopHudInput<'_>) -> TopHudActions {
    let mut actions = TopHudActions::default();

    let top_margin = input.safe_insets.top.round().clamp(0.0, 127.0) as i8;
    let left_margin = (input.safe_insets.left + 8.0).round().clamp(8.0, 127.0) as i8;
    let right_margin = (input.safe_insets.right + 8.0).round().clamp(8.0, 127.0) as i8;
    let frame = Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin {
            left: left_margin,
            right: right_margin,
            top: top_margin.saturating_add(4),
            bottom: 4,
        });

    let bar_resp = frame.show(ui, |ui| {
        if input.is_mobile {
            draw_mobile_bar(ui, input);
        } else {
            draw_desktop_bar(ui, input, &mut actions);
        }
    });
    actions.top_bar_rect = Some(bar_resp.response.rect);

    // Draw opaque `#080B0E` popups strictly above `safe_insets.safe_bottom_limit`
    if *input.active_popup != TopPopup::None {
        draw_active_popup(ui, bar_resp.response.rect, input, &mut actions);
    }

    actions
}

fn draw_desktop_bar(ui: &mut Ui, input: &mut TopHudInput<'_>, actions: &mut TopHudActions) {
    let bar_h = 28.0;
    let full_rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), bar_h));
    ui.allocate_rect(full_rect, Sense::hover());

    // 1. Left: Match title (MAP · LAYER · MODE) or Brand Title
    let mut left_end_x = full_rect.left();
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(full_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if let Some(replay) = input.replay {
                let map_label = replay
                    .details
                    .map_name
                    .replace('_', " ")
                    .to_ascii_uppercase();
                let mode_short = short_gamemode(&replay.details.gamemode);
                let r = ui.label(
                    RichText::new(format!(
                        "{map_label}  ·  {}  ·  {mode_short}",
                        replay.details.layer
                    ))
                    .family(theme::semibold_family())
                    .size(12.5)
                    .color(theme::TEXT),
                );
                left_end_x = r.rect.right();
            } else {
                let r = ui.label(
                    RichText::new("REALITY TRACKER")
                        .family(theme::semibold_family())
                        .size(12.5)
                        .color(theme::TEXT),
                );
                let vr = ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .monospace()
                        .size(11.0)
                        .color(theme::MUTED),
                );
                left_end_x = r.rect.right().max(vr.rect.right());
            }

            if let Some(msg) = input.loading_label {
                ui.separator();
                let r = ui.label(
                    RichText::new(msg)
                        .monospace()
                        .size(11.0)
                        .color(theme::WARN_AMBER),
                );
                left_end_x = r.rect.right();
            }
        },
    );

    // 2. Right controls — hidden while on the home screen so actions never duplicate
    let mut right_start_x = full_rect.right();
    if input.replay.is_some() {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(full_rect)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                let btn_sz = vec2(0.0, 24.0);
                let r = ui.add(theme::tile(input.inspector_open, "PANEL", btn_sz));
                right_start_x = right_start_x.min(r.rect.left());
                if r.clicked() {
                    actions.toggle_inspector = true;
                }

                let r = ui.add(theme::action("LINK", btn_sz));
                right_start_x = right_start_x.min(r.rect.left());
                if r.clicked() {
                    actions.copy_share_link = true;
                }

                let r = ui
                    .add(theme::tile(input.scoreboard_open, "SCORES", btn_sz))
                    .on_hover_text("Match Scoreboard [Tab]");
                right_start_x = right_start_x.min(r.rect.left());
                if r.clicked() {
                    actions.toggle_scoreboard = true;
                }

                let r = ui.add(theme::tile(
                    *input.active_popup == TopPopup::Examples,
                    "EXAMPLES",
                    btn_sz,
                ));
                right_start_x = right_start_x.min(r.rect.left());
                if r.clicked() {
                    *input.active_popup = if *input.active_popup == TopPopup::Examples {
                        TopPopup::None
                    } else {
                        TopPopup::Examples
                    };
                }

                let r = ui.add(theme::tile(
                    *input.active_popup == TopPopup::UrlInput,
                    "URL",
                    btn_sz,
                ));
                right_start_x = right_start_x.min(r.rect.left());
                if r.clicked() {
                    *input.active_popup = if *input.active_popup == TopPopup::UrlInput {
                        TopPopup::None
                    } else {
                        TopPopup::UrlInput
                    };
                }

                let r = ui.add(theme::action("OPEN", btn_sz));
                right_start_x = right_start_x.min(r.rect.left());
                if r.clicked() {
                    *input.active_popup = TopPopup::None;
                    actions.open_file_dialog = true;
                }
            },
        );
    }

    // 3. Visually centered BF5/BF6 Scoreboard Strip over the map canvas area
    if let (Some(replay), Some(state)) = (input.replay, input.state) {
        let gap_left = left_end_x + 12.0;
        let gap_right = right_start_x - 12.0;
        let avail = (gap_right - gap_left).max(0.0);
        if avail >= 180.0 {
            let strip_w = avail.min(360.0);
            // Center visually over the map canvas when docked right inspector is open,
            // clamped strictly inside `[gap_left, gap_right]` so zero overlap can occur.
            let target_cx = if input.inspector_open {
                let est_panel_w = (input.screen_rect.width() * 0.34).clamp(248.0, 320.0);
                (full_rect.left() + (full_rect.width() - est_panel_w) * 0.5).max(gap_left)
            } else {
                full_rect.center().x
            };
            let min_x = (target_cx - strip_w * 0.5).clamp(gap_left, gap_right - strip_w);
            let strip_rect =
                Rect::from_min_size(pos2(min_x, full_rect.top()), vec2(strip_w, bar_h));
            let resp = ui.scope_builder(
                UiBuilder::new()
                    .max_rect(strip_rect)
                    .layout(Layout::centered_and_justified(
                        eframe::egui::Direction::LeftToRight,
                    )),
                |ui| {
                    ui.horizontal(|ui| {
                        draw_ticket_strip_ltr(ui, replay, state, input);
                    });
                },
            );
            actions.scoreboard_strip_rect = Some(resp.response.rect);
        }
    }
}

fn draw_mobile_bar(ui: &mut Ui, input: &mut TopHudInput<'_>) {
    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        ui.set_min_height(40.0);
        if let (Some(replay), Some(state)) = (input.replay, input.state) {
            // Compact OPFOR | ELAPSED CLOCK | BLUFOR pill
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    short_faction(&replay.details.opfor_team),
                    state.tickets_opfor
                ))
                .monospace()
                .size(13.5)
                .color(theme::OPFOR_RED),
            );
            ui.label(RichText::new("|").color(theme::POPUP_BORDER));
            ui.label(
                RichText::new(replay.elapsed_clock_at_tick(input.current_tick))
                    .monospace()
                    .size(13.5)
                    .color(theme::TEXT),
            );
            ui.label(RichText::new("|").color(theme::POPUP_BORDER));
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    short_faction(&replay.details.blufor_team),
                    state.tickets_blufor
                ))
                .monospace()
                .size(13.5)
                .color(theme::BLUFOR_BLUE),
            );
        } else {
            ui.label(
                RichText::new("REALITY TRACKER")
                    .family(theme::semibold_family())
                    .size(12.5)
                    .color(theme::TEXT),
            );
            ui.label(
                RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                    .monospace()
                    .size(11.0)
                    .color(theme::MUTED),
            );
        }

        if input.replay.is_some() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(theme::tile(
                        *input.active_popup == TopPopup::MobileOpen,
                        "OPEN",
                        vec2(58.0, 40.0),
                    ))
                    .clicked()
                {
                    *input.active_popup = if *input.active_popup == TopPopup::MobileOpen {
                        TopPopup::None
                    } else {
                        TopPopup::MobileOpen
                    };
                }
            });
        }
    });
}

fn draw_ticket_strip_ltr(
    ui: &mut Ui,
    replay: &Replay,
    state: &WorldState,
    input: &TopHudInput<'_>,
) {
    let (d_op, d_blu) = input.prev_tickets.map_or((0, 0), |(po, pb)| {
        (state.tickets_opfor - po, state.tickets_blufor - pb)
    });

    // OPFOR (Team 1 — Red, left side)
    paint_hud_flag(
        ui,
        input.catalog,
        input.atlas_tex,
        &replay.details.opfor_team,
    );
    if d_op != 0 {
        ui.label(
            RichText::new(format!("{d_op:+}"))
                .monospace()
                .size(10.5)
                .color(theme::MUTED),
        );
    }
    ui.label(
        RichText::new(format!(
            "{} {}",
            short_faction(&replay.details.opfor_team),
            state.tickets_opfor
        ))
        .monospace()
        .size(14.0)
        .color(theme::OPFOR_RED),
    );

    ui.label(RichText::new("|").color(theme::POPUP_BORDER));

    // Unified Elapsed Match Clock (hover shows countdown & total duration)
    let elapsed_str = replay.elapsed_clock_at_tick(input.current_tick);
    let dur_str = format_hms_padded(replay.duration_seconds());
    let rem_str = replay.countdown_clock_at_tick(input.current_tick);
    ui.label(
        RichText::new(elapsed_str)
            .monospace()
            .size(14.0)
            .color(theme::TEXT),
    )
    .on_hover_text(format!(
        "Elapsed: {} / {dur_str}\nRound Countdown: {rem_str}\nTick: {} / {}",
        replay.elapsed_clock_at_tick(input.current_tick),
        input.current_tick,
        replay.tick_count()
    ));

    if replay
        .details
        .gamemode
        .eq_ignore_ascii_case("gpm_insurgency")
    {
        ui.label(
            RichText::new(format!("INT {}", state.intel))
                .monospace()
                .size(11.0)
                .color(theme::WARN_AMBER),
        );
    }

    ui.label(RichText::new("|").color(theme::POPUP_BORDER));

    // BLUFOR (Team 2 — Blue, right side)
    ui.label(
        RichText::new(format!(
            "{} {}",
            state.tickets_blufor,
            short_faction(&replay.details.blufor_team)
        ))
        .monospace()
        .size(14.0)
        .color(theme::BLUFOR_BLUE),
    );
    if d_blu != 0 {
        ui.label(
            RichText::new(format!("{d_blu:+}"))
                .monospace()
                .size(10.5)
                .color(theme::MUTED),
        );
    }
    paint_hud_flag(
        ui,
        input.catalog,
        input.atlas_tex,
        &replay.details.blufor_team,
    );
}

fn paint_hud_flag(
    ui: &mut Ui,
    catalog: &AssetCatalog,
    atlas_tex: Option<TextureId>,
    faction: &str,
) {
    let Some(tex_id) = atlas_tex else { return };
    let key = catalog
        .hud_flag_key(faction)
        .unwrap_or_else(|| catalog.cp_flag_key(faction));
    let Some(([u0, v0], [u1, v1], w, h)) = catalog.sprite_uv(&key) else {
        return;
    };
    let aspect = (w as f32 / h.max(1) as f32).clamp(1.0, 2.0);
    let draw_h = 15.0;
    let draw_w = draw_h * aspect;
    let img = Image::new((tex_id, vec2(draw_w, draw_h)))
        .uv(Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)));
    ui.add(img);
}

fn draw_active_popup(
    ui: &mut Ui,
    bar_rect: Rect,
    input: &mut TopHudInput<'_>,
    actions: &mut TopHudActions,
) {
    let screen = input.screen_rect;
    let safe_left = input.safe_insets.safe_left_x(screen) + 8.0;
    let safe_right = input.safe_insets.safe_right_x(screen) - 8.0;
    let avail_w = (safe_right - safe_left).max(200.0);
    let top_y = bar_rect.bottom() + 2.0;
    let width = if input.is_mobile {
        avail_w.clamp(200.0, 380.0)
    } else {
        360.0_f32.min(avail_w)
    };
    let left_x = (safe_right - width).max(safe_left);
    let max_h = input.safe_insets.clamp_popup_height(screen, top_y, 320.0);

    // Full-screen translucent click-catcher behind popup so tapping outside closes it
    // WITHOUT selecting an entity on the map underneath!
    Area::new(Id::unique("top_popup_backdrop"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ui.ctx(), |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            if resp.clicked() {
                *input.active_popup = TopPopup::None;
            }
        });

    let popup_area = Area::new(Id::unique("top_popup_foreground"))
        .order(Order::Foreground)
        .fixed_pos(pos2(left_x, top_y))
        .show(ui.ctx(), |ui| {
            theme::opaque_popup_frame(Margin::same(10)).show(ui, |ui| {
                ui.set_width(width - 20.0);
                let inner_max_h = (max_h - 24.0).max(40.0);
                ui.set_max_height(inner_max_h);
                let row_h = if input.is_mobile { 40.0 } else { 26.0 };

                theme::show_tactical_scroll(
                    ui,
                    theme::tactical_scroll("top_popup_scroll")
                        .auto_shrink([false, true])
                        .max_height(inner_max_h),
                    |ui| match *input.active_popup {
                        TopPopup::Examples => {
                            theme::section_header(ui, "BUNDLED EXAMPLES");
                            ui.add_space(4.0);
                            for ex in EXAMPLES {
                                if ui
                                    .add(theme::action(ex.label, vec2(ui.available_width(), row_h)))
                                    .clicked()
                                {
                                    actions.load_source = Some(ex.rel_path.to_owned());
                                    *input.active_popup = TopPopup::None;
                                }
                            }
                        }
                        TopPopup::UrlInput => {
                            theme::section_header(ui, "LOAD .PRDEMO FROM URL");
                            ui.add_space(4.0);
                            let edit = ui.add(
                                TextEdit::singleline(input.url_draft)
                                    .hint_text("https://.../tracker_xxx.PRdemo")
                                    .desired_width(ui.available_width()),
                            );
                            let enter = edit.lost_focus()
                                && ui.ctx().input(|i| i.key_pressed(eframe::egui::Key::Enter));
                            #[cfg(target_arch = "wasm32")]
                            ui.label(
                                RichText::new(
                                    "Browser CORS may block some PR archives — download & use OPEN FILE if blocked.",
                                )
                                .size(10.5)
                                .color(theme::MUTED),
                            );
                            ui.add_space(6.0);
                            if (ui
                                .add(theme::tile(
                                    true,
                                    "FETCH & PARSE",
                                    vec2(ui.available_width(), row_h),
                                ))
                                .clicked()
                                || enter)
                                && !input.url_draft.trim().is_empty()
                            {
                                actions.load_source = Some(input.url_draft.trim().to_owned());
                                *input.active_popup = TopPopup::None;
                            }
                        }
                        TopPopup::MobileOpen => {
                            theme::section_header(ui, "OPEN REPLAY");
                            ui.add_space(4.0);
                            if ui
                                .add(theme::tile(
                                    true,
                                    "OPEN LOCAL .PRDEMO FILE",
                                    vec2(ui.available_width(), row_h),
                                ))
                                .clicked()
                            {
                                actions.open_file_dialog = true;
                                *input.active_popup = TopPopup::None;
                            }
                            ui.add_space(6.0);
                            theme::section_header(ui, "LOAD FROM URL");
                            ui.add_space(4.0);
                            ui.add(
                                TextEdit::singleline(input.url_draft)
                                    .hint_text("https://.../match.PRdemo")
                                    .desired_width(ui.available_width()),
                            );
                            #[cfg(target_arch = "wasm32")]
                            ui.label(
                                RichText::new(
                                    "CORS blocked? Download the .PRdemo and tap OPEN LOCAL FILE.",
                                )
                                .size(10.5)
                                .color(theme::MUTED),
                            );
                            if ui
                                .add(theme::action(
                                    "FETCH URL",
                                    vec2(ui.available_width(), row_h),
                                ))
                                .clicked()
                                && !input.url_draft.trim().is_empty()
                            {
                                actions.load_source = Some(input.url_draft.trim().to_owned());
                                *input.active_popup = TopPopup::None;
                            }
                            ui.add_space(6.0);
                            theme::section_header(ui, "EXAMPLES");
                            ui.add_space(4.0);
                            for ex in EXAMPLES {
                                if ui
                                    .add(theme::action(ex.label, vec2(ui.available_width(), row_h)))
                                    .clicked()
                                {
                                    actions.load_source = Some(ex.rel_path.to_owned());
                                    *input.active_popup = TopPopup::None;
                                }
                            }
                        }
                        TopPopup::None => {}
                    });
            });
        });

    actions.popup_rect = Some(popup_area.response.rect);
}

#[must_use]
pub fn short_gamemode(gm: &str) -> &'static str {
    match gm.to_ascii_lowercase().as_str() {
        "gpm_cq" => "AAS",
        "gpm_insurgency" => "INS",
        "gpm_skirmish" => "SKIRMISH",
        "gpm_cnc" => "CNC",
        "gpm_vehicles" => "VEH",
        "gpm_coop" => "COOP",
        "gpm_gungame" => "GG",
        "gpm_tutorial" => "TUT",
        _ => "PR",
    }
}

#[must_use]
fn short_faction(code: &str) -> String {
    let up = code.trim().to_ascii_uppercase();
    if up.len() <= 5 {
        up
    } else {
        up.chars().take(5).collect()
    }
}
