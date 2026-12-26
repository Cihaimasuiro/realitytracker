//! Bottom cinematic timeline bar (Desktop) and thumb-friendly playback dock (Mobile).
//!
//! Engineered for **zero frame-to-frame layout jitter**:
//! - Fixed `Panel::bottom` height (`panel_exact_height`) so `CentralPanel` & `Panel::right` never shift.
//! - 100% pre-allocated fixed pixel slots (left controls, center scrubber, worst-case right clock).
//! - Tabular monospace digits (`FontFamily::Monospace` via Barlow `tnum`) so `0`–`9` have identical width.
//! - Non-interactive `Order::Tooltip` hover previews positioned strictly above the bottom panel so
//!   they always render above the map/inspector and can never steal pointer focus or oscillate.

use eframe::egui::{
    pos2, vec2, Align2, Area, Color32, CornerRadius, FontId, Frame, Id, Margin, Order, Rect,
    Response, Sense, Stroke, StrokeKind, Ui,
};
use prdemo_assets::AssetCatalog;
use prdemo_core::{format_hms_padded, Replay};

use crate::safe_insets::SafeInsets;
use crate::theme;

pub const DESKTOP_SPEEDS: &[f32] = &[0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];
pub const MOBILE_SPEEDS: &[f32] = &[1.0, 4.0, 16.0, 64.0];

pub const DESKTOP_BAR_CONTENT_H: f32 = 28.0;
pub const DESKTOP_BAR_PAD_TOP: f32 = 6.0;
pub const DESKTOP_BAR_PAD_BOTTOM: f32 = 6.0;

pub const MOBILE_DOCK_CONTENT_H: f32 = 44.0;
pub const MOBILE_DOCK_PAD_TOP: f32 = 6.0;
pub const MOBILE_DOCK_PAD_BOTTOM: f32 = 8.0;

/// Exact locked pixel height for `Panel::bottom("prdemo_timeline_bar")`.
#[must_use]
pub fn panel_exact_height(is_mobile: bool, safe_insets: SafeInsets) -> f32 {
    if is_mobile {
        MOBILE_DOCK_PAD_TOP + MOBILE_DOCK_CONTENT_H + MOBILE_DOCK_PAD_BOTTOM + safe_insets.bottom
    } else {
        DESKTOP_BAR_PAD_TOP + DESKTOP_BAR_CONTENT_H + DESKTOP_BAR_PAD_BOTTOM + safe_insets.bottom
    }
}

#[derive(Debug, Default)]
pub struct TimelineActions {
    pub toggle_play: bool,
    pub step_delta: isize,
    pub seek_to_tick: Option<usize>,
    pub set_speed: Option<f32>,
    pub add_bookmark_now: bool,
    pub toggle_mobile_sheet: bool,
    pub panel_rect: Option<Rect>,
    pub dock_rect: Option<Rect>,
    pub scrubber_rect: Option<Rect>,
    pub clock_rect: Option<Rect>,
    pub hover_preview_rect: Option<Rect>,
    pub hover_preview_order: Option<Order>,
    pub hover_preview_interactable: Option<bool>,
}

pub struct TimelineInput<'a> {
    pub replay: Option<&'a Replay>,
    pub catalog: &'a AssetCatalog,
    pub current_tick: usize,
    pub is_playing: bool,
    pub speed: f32,
    pub is_mobile: bool,
    pub mobile_sheet_open: bool,
    pub safe_insets: SafeInsets,
    pub screen_rect: Rect,
}

pub fn draw_timeline(ui: &mut Ui, input: &TimelineInput<'_>) -> TimelineActions {
    let mut actions = TimelineActions::default();

    let panel_rect = ui.max_rect();
    ui.expand_to_include_rect(panel_rect);
    actions.panel_rect = Some(panel_rect);

    // Paint solid BF5/BF6 obsidian surface + crisp top 1px hairline border.
    let painter = ui.painter();
    painter.rect_filled(panel_rect, CornerRadius::ZERO, theme::SURFACE);
    painter.hline(
        panel_rect.left()..=panel_rect.right(),
        panel_rect.top() + 0.5,
        Stroke::new(1.0, theme::HAIRLINE),
    );

    let left_pad = input.safe_insets.left + 8.0;
    let right_pad = input.safe_insets.right + 8.0;
    let top_pad = if input.is_mobile {
        MOBILE_DOCK_PAD_TOP
    } else {
        DESKTOP_BAR_PAD_TOP
    };
    let content_h = if input.is_mobile {
        MOBILE_DOCK_CONTENT_H
    } else {
        DESKTOP_BAR_CONTENT_H
    };

    let content_rect = Rect::from_min_max(
        pos2(panel_rect.left() + left_pad, panel_rect.top() + top_pad),
        pos2(
            (panel_rect.right() - right_pad).max(panel_rect.left() + left_pad + 120.0),
            panel_rect.top() + top_pad + content_h,
        ),
    );

    if input.is_mobile {
        draw_mobile_dock(ui, input, content_rect, &mut actions);
    } else {
        draw_desktop_bar(ui, input, panel_rect, content_rect, &mut actions);
    }

    // Report visual dock bounds excluding transparent safe-area clearance below controls.
    let visual_bottom = if input.is_mobile {
        content_rect.bottom()
    } else {
        (panel_rect.bottom() - input.safe_insets.bottom).max(panel_rect.top())
    };
    actions.dock_rect = Some(Rect::from_min_max(
        panel_rect.min,
        pos2(panel_rect.right(), visual_bottom),
    ));
    actions
}

fn format_speed(spd: f32) -> String {
    if (spd - 0.5).abs() < 0.05 {
        "0.5x".to_owned()
    } else {
        format!("{}x", spd.round() as u32)
    }
}

/// Paints a fixed-rect BF5/BF6 tactical button without contributing dynamic flow width.
fn fixed_button(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    label: &str,
    active: bool,
    monospace: bool,
) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(id_salt), Sense::click());
    let hovered = resp.hovered() || resp.is_pointer_button_down_on();
    let (fill, stroke, fg) = if active || hovered {
        (theme::INVERTED_BG, theme::INVERTED_BG, theme::INVERTED_FG)
    } else {
        (theme::IDLE_TILE, theme::HAIRLINE, theme::TEXT)
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::ZERO,
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let font = if monospace {
        FontId::monospace(11.5)
    } else {
        FontId::new(11.5, theme::semibold_family())
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    resp
}

fn draw_desktop_bar(
    ui: &mut Ui,
    input: &TimelineInput<'_>,
    panel_rect: Rect,
    content_rect: Rect,
    actions: &mut TimelineActions,
) {
    let btn_h = 26.0;
    let y0 = content_rect.center().y - btn_h * 0.5;
    let y1 = y0 + btn_h;
    let gap = 4.0;
    let group_gap = 8.0;

    let mut x = content_rect.left();
    let mut next_slot = |w: f32, after_gap: f32| -> Rect {
        let r = Rect::from_min_max(pos2(x, y0), pos2(x + w, y1));
        x += w + after_gap;
        r
    };

    // --- 1. Fixed-width left playback control cluster (100% invariant across states) ---
    let play_rect = next_slot(58.0, gap);
    let play_lbl = if input.is_playing { "PAUSE" } else { "PLAY" };
    let play_resp = fixed_button(ui, "tl_play", play_rect, play_lbl, input.is_playing, false);
    if play_resp.clicked() {
        actions.toggle_play = true;
    }

    let step_back_rect = next_slot(24.0, gap);
    let step_back_resp = fixed_button(ui, "tl_step_back", step_back_rect, "<", false, false);
    if step_back_resp.clicked() {
        actions.step_delta = -10;
    }

    let step_fwd_rect = next_slot(24.0, group_gap);
    let step_fwd_resp = fixed_button(ui, "tl_step_fwd", step_fwd_rect, ">", false, false);
    if step_fwd_resp.clicked() {
        actions.step_delta = 10;
    }

    let cur_idx = DESKTOP_SPEEDS
        .iter()
        .position(|&s| (s - input.speed).abs() < 0.05)
        .unwrap_or(1);

    let slower_rect = next_slot(22.0, gap);
    let slower_resp = fixed_button(ui, "tl_slower", slower_rect, "-", false, false);
    if slower_resp.clicked() && cur_idx > 0 {
        actions.set_speed = Some(DESKTOP_SPEEDS[cur_idx - 1]);
    }

    let speed_rect = next_slot(44.0, gap);
    let speed_lbl = format_speed(input.speed);
    let speed_resp = fixed_button(
        ui,
        "tl_speed",
        speed_rect,
        &speed_lbl,
        (input.speed - 1.0).abs() > 0.05,
        true,
    );
    if speed_resp.clicked() {
        let next_idx = (cur_idx + 1) % DESKTOP_SPEEDS.len();
        actions.set_speed = Some(DESKTOP_SPEEDS[next_idx]);
    }

    let faster_rect = next_slot(22.0, group_gap);
    let faster_resp = fixed_button(ui, "tl_faster", faster_rect, "+", false, false);
    if faster_resp.clicked() && cur_idx + 1 < DESKTOP_SPEEDS.len() {
        actions.set_speed = Some(DESKTOP_SPEEDS[cur_idx + 1]);
    }

    let bm_rect = next_slot(36.0, group_gap);
    let bm_resp = fixed_button(ui, "tl_bm", bm_rect, "+BM", false, false);
    if bm_resp.clicked() {
        actions.add_bookmark_now = true;
    }

    let scrubber_left = x;

    // --- 2. Fixed worst-case right clock box (never resizes as digits or tick width change) ---
    let primary_font = FontId::monospace(11.5);
    let sub_font = FontId::monospace(9.5);
    let worst_primary_w = ui
        .painter()
        .layout_no_wrap(
            "00:00:00 / 00:00:00".to_owned(),
            primary_font.clone(),
            theme::TEXT,
        )
        .size()
        .x;
    let worst_sub_w = ui
        .painter()
        .layout_no_wrap("T99999/99999".to_owned(), sub_font.clone(), theme::MUTED)
        .size()
        .x;
    let clock_w = (worst_primary_w + 10.0 + worst_sub_w + 16.0)
        .ceil()
        .max(196.0);

    let clock_left = (content_rect.right() - clock_w).max(scrubber_left + 88.0);
    let clock_rect = Rect::from_min_max(pos2(clock_left, y0), pos2(content_rect.right(), y1));
    actions.clock_rect = Some(clock_rect);

    // --- 3. Center scrubber strictly filling remaining span between left cluster & clock box ---
    let scrubber_right = (clock_rect.left() - group_gap).max(scrubber_left + 80.0);
    let scrubber_rect = Rect::from_min_max(pos2(scrubber_left, y0), pos2(scrubber_right, y1));
    draw_scrubber(ui, input, panel_rect, scrubber_rect, actions);

    // --- 4. Paint fixed right clock box with tabular monospace readouts ---
    let (clock_primary, clock_sub, clock_tip_lines) = if let Some(replay) = input.replay {
        let total_ticks = replay.tick_count().max(1);
        let elapsed = replay.elapsed_clock_at_tick(input.current_tick);
        let duration = format_hms_padded(replay.duration_seconds());
        let rem = replay.countdown_clock_at_tick(input.current_tick);
        (
            format!("{elapsed} / {duration}"),
            format!("T{}/{total_ticks}", input.current_tick),
            Some((
                format!("ELAPSED  {elapsed} / {duration}"),
                Some(format!(
                    "COUNTDOWN  {rem}  ·  TICK {} / {total_ticks}",
                    input.current_tick
                )),
            )),
        )
    } else {
        ("--:--:-- / --:--:--".to_owned(), String::new(), None)
    };

    let clock_resp = ui.interact(clock_rect, ui.scope_id().with("tl_clock"), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        clock_rect,
        CornerRadius::ZERO,
        theme::INSET,
        Stroke::new(1.0, theme::HAIRLINE),
        StrokeKind::Inside,
    );
    let p_galley = painter.layout_no_wrap(clock_primary, primary_font, theme::TEXT);
    painter.galley(
        pos2(
            clock_rect.left() + 8.0,
            clock_rect.center().y - p_galley.size().y * 0.5,
        ),
        p_galley,
        theme::TEXT,
    );
    if !clock_sub.is_empty() {
        let s_galley = painter.layout_no_wrap(clock_sub, sub_font, theme::MUTED);
        painter.galley(
            pos2(
                clock_rect.right() - s_galley.size().x - 8.0,
                clock_rect.center().y - s_galley.size().y * 0.5,
            ),
            s_galley,
            theme::MUTED,
        );
    }

    // Non-interactive `Order::Tooltip` hints for desktop timeline controls (only when scrubber
    // preview isn't already visible).
    if actions.hover_preview_rect.is_none() {
        let hint: Option<(f32, String, Option<String>)> = if clock_resp.hovered() {
            clock_tip_lines.map(|(l1, l2)| (clock_rect.center().x, l1, l2))
        } else if play_resp.hovered() {
            Some((
                play_rect.center().x,
                "Play / Pause  [Space]".to_owned(),
                None,
            ))
        } else if step_back_resp.hovered() {
            Some((
                step_back_rect.center().x,
                "Step back  [Left]".to_owned(),
                None,
            ))
        } else if step_fwd_resp.hovered() {
            Some((
                step_fwd_rect.center().x,
                "Step forward  [Right]".to_owned(),
                None,
            ))
        } else if slower_resp.hovered() {
            Some((slower_rect.center().x, "Slower playback".to_owned(), None))
        } else if speed_resp.hovered() {
            Some((
                speed_rect.center().x,
                "Click to cycle speed".to_owned(),
                None,
            ))
        } else if faster_resp.hovered() {
            Some((faster_rect.center().x, "Faster playback".to_owned(), None))
        } else if bm_resp.hovered() {
            Some((
                bm_rect.center().x,
                "Add bookmark at current tick".to_owned(),
                None,
            ))
        } else {
            None
        };

        if let Some((anchor_x, line1, line2)) = hint {
            show_floating_preview(
                ui,
                "timeline_control_hint",
                anchor_x,
                panel_rect.top(),
                input.screen_rect,
                &line1,
                line2.as_deref(),
            );
        }
    }
}

fn draw_mobile_dock(
    ui: &mut Ui,
    input: &TimelineInput<'_>,
    content_rect: Rect,
    actions: &mut TimelineActions,
) {
    let h = MOBILE_DOCK_CONTENT_H;
    let y0 = content_rect.top();
    let y1 = y0 + h;
    let gap = 6.0;

    let play_rect = Rect::from_min_max(
        pos2(content_rect.left(), y0),
        pos2(content_rect.left() + 46.0, y1),
    );
    let play_lbl = if input.is_playing { "||" } else { ">" };
    if fixed_button(
        ui,
        "tl_m_play",
        play_rect,
        play_lbl,
        input.is_playing,
        false,
    )
    .clicked()
    {
        actions.toggle_play = true;
    }

    let speed_rect = Rect::from_min_max(
        pos2(play_rect.right() + gap, y0),
        pos2(play_rect.right() + gap + 46.0, y1),
    );
    let spd_lbl = format_speed(input.speed);
    if fixed_button(ui, "tl_m_speed", speed_rect, &spd_lbl, false, true).clicked() {
        let next_idx = MOBILE_SPEEDS
            .iter()
            .position(|&s| (s - input.speed).abs() < 0.1)
            .map_or(0, |i| (i + 1) % MOBILE_SPEEDS.len());
        actions.set_speed = Some(MOBILE_SPEEDS[next_idx]);
    }

    let menu_w = 58.0;
    let menu_rect = Rect::from_min_max(
        pos2(content_rect.right() - menu_w, y0),
        pos2(content_rect.right(), y1),
    );
    if fixed_button(
        ui,
        "tl_m_menu",
        menu_rect,
        "MENU",
        input.mobile_sheet_open,
        false,
    )
    .clicked()
    {
        actions.toggle_mobile_sheet = true;
    }

    let scrub_left = speed_rect.right() + gap;
    let scrub_right = (menu_rect.left() - gap).max(scrub_left + 64.0);
    let scrubber_rect = Rect::from_min_max(pos2(scrub_left, y0), pos2(scrub_right, y1));
    draw_scrubber(ui, input, content_rect, scrubber_rect, actions);
}

fn draw_scrubber(
    ui: &mut Ui,
    input: &TimelineInput<'_>,
    panel_rect: Rect,
    rect: Rect,
    actions: &mut TimelineActions,
) {
    let resp = ui.interact(
        rect,
        ui.scope_id().with("timeline_scrubber"),
        Sense::click_and_drag(),
    );
    actions.scrubber_rect = Some(rect);
    let painter = ui.painter();

    // Recessed BF5/BF6 track (100% clipped inside `rect`)
    painter.rect(
        rect,
        CornerRadius::ZERO,
        theme::INSET,
        Stroke::new(
            1.0,
            if resp.hovered() || resp.dragged() {
                theme::POPUP_BORDER
            } else {
                theme::HAIRLINE
            },
        ),
        StrokeKind::Inside,
    );

    let Some(replay) = input.replay else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "NO REPLAY LOADED",
            FontId::new(10.5, theme::semibold_family()),
            theme::MUTED,
        );
        return;
    };

    let total_ticks = replay.tick_count().max(1);
    let frac = (input.current_tick as f32 / total_ticks as f32).clamp(0.0, 1.0);
    let inner = rect.shrink2(vec2(2.0, 2.0));

    // Strictly clip all fills, event ticks, and playhead inside `inner` so nothing ever bleeds out.
    let clipped = painter.with_clip_rect(inner);

    // Subtle played-progress fill
    let head_x = inner.left() + inner.width() * frac;
    let fill_rect = Rect::from_min_max(inner.min, pos2(head_x, inner.bottom()));
    clipped.rect_filled(
        fill_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0x4D, 0xB8, 0xFF, 44),
    );
    // Crisp 2px top progress accent line along played span
    clipped.hline(
        inner.left()..=head_x,
        inner.top() + 1.0,
        Stroke::new(2.0, Color32::from_rgba_unmultiplied(0x4D, 0xB8, 0xFF, 150)),
    );

    // Clickable event tick markers strictly clipped inside `inner`:
    // - Flag captures (Team color ticks, top 45%)
    for fc in &replay.events.flag_captures {
        let fx =
            inner.left() + (fc.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        clipped.vline(
            fx,
            inner.top()..=(inner.top() + inner.height() * 0.45),
            Stroke::new(2.0, theme::team_color(fc.new_team)),
        );
    }
    // - Major vehicle destructions (amber ticks, bottom 35%)
    for vd in &replay.events.vehicles_destroyed {
        let vx =
            inner.left() + (vd.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        clipped.vline(
            vx,
            (inner.bottom() - inner.height() * 0.35)..=inner.bottom(),
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 160)),
        );
    }
    // - User bookmarks (gold full-height ticks)
    for bm in &replay.events.bookmarks {
        let bx =
            inner.left() + (bm.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        clipped.vline(
            bx,
            inner.top()..=inner.bottom(),
            Stroke::new(2.5, theme::SELECTED_ACCENT),
        );
    }

    // Subtle vertical ghost cursor line when hovering/scrubbing on desktop
    let preview_pos = if !input.is_mobile && inner.width() > 1.0 {
        if resp.dragged() {
            resp.interact_pointer_pos()
        } else if resp.hovered() {
            resp.hover_pos()
        } else {
            None
        }
    } else {
        None
    };

    if let Some(hpos) = preview_pos {
        let gx = hpos.x.clamp(inner.left(), inner.right());
        if (gx - head_x).abs() >= 1.5 {
            clipped.vline(
                gx,
                inner.top()..=inner.bottom(),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xF5, 0xF7, 0xFA, 115)),
            );
        }
    }

    // Vertical white playhead needle + crisp 6×3 top grip cap (strictly inside `rect`)
    clipped.vline(
        head_x,
        inner.top()..=inner.bottom(),
        Stroke::new(2.0, theme::INVERTED_BG),
    );
    let cap_rect = Rect::from_min_max(
        pos2((head_x - 3.0).max(inner.left()), inner.top()),
        pos2(
            (head_x + 3.0).min(inner.right()),
            (inner.top() + 3.0).min(inner.bottom()),
        ),
    );
    clipped.rect_filled(cap_rect, CornerRadius::ZERO, theme::INVERTED_BG);

    // Smooth click/drag scrubbing (pointer may drift vertically outside bar while dragging)
    if (resp.clicked() || resp.dragged()) && inner.width() > 1.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t_frac = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
            let target = ((t_frac * total_ticks as f32).round() as usize).clamp(1, total_ticks);
            actions.seek_to_tick = Some(target);
        }
    }

    // Floating 100% opaque `#080B0E` preview pill in `Order::Tooltip` + `.interactable(false)`
    // cleanly above `panel_rect.top()` — NEVER clipped behind `CentralPanel` or `Panel::right`!
    if let Some(hpos) = preview_pos {
        let gx = hpos.x.clamp(inner.left(), inner.right());
        let t_frac = ((gx - inner.left()) / inner.width()).clamp(0.0, 1.0);
        let hover_tick = ((t_frac * total_ticks as f32).round() as usize).clamp(1, total_ticks);
        let primary = format!(
            "{}   (REM {})",
            replay.elapsed_clock_at_tick(hover_tick),
            replay.countdown_clock_at_tick(hover_tick)
        );
        let nearby = find_nearby_event_label(replay, input.catalog, inner, gx, total_ticks);
        let preview_rect = show_floating_preview(
            ui,
            "timeline_hover_preview",
            gx,
            panel_rect.top(),
            input.screen_rect,
            &primary,
            nearby.as_deref(),
        );
        actions.hover_preview_rect = Some(preview_rect);
        actions.hover_preview_order = Some(Order::Tooltip);
        actions.hover_preview_interactable = Some(false);
    }
}

/// Returns the closest notable timeline event label within `8 px` of the hovered scrubber X.
fn find_nearby_event_label(
    replay: &Replay,
    catalog: &AssetCatalog,
    inner: Rect,
    hover_x: f32,
    total_ticks: usize,
) -> Option<String> {
    const HIT_PX: f32 = 8.0;
    let tick_to_x = |tick: usize| {
        inner.left() + (tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width()
    };

    // 1. Highest priority: user bookmarks
    let mut best_bm: Option<(f32, &str)> = None;
    for bm in &replay.events.bookmarks {
        let d = (tick_to_x(bm.tick) - hover_x).abs();
        if d <= HIT_PX && best_bm.is_none_or(|(bd, _)| d < bd) {
            best_bm = Some((d, bm.comment.as_str()));
        }
    }
    if let Some((_, comment)) = best_bm {
        return Some(format!("BM  {comment}"));
    }

    // 2. Flag captures
    let mut best_cap: Option<(f32, prdemo_core::Team)> = None;
    for fc in &replay.events.flag_captures {
        let d = (tick_to_x(fc.tick) - hover_x).abs();
        if d <= HIT_PX && best_cap.is_none_or(|(bd, _)| d < bd) {
            best_cap = Some((d, fc.new_team));
        }
    }
    if let Some((_, team)) = best_cap {
        return Some(format!("FLAG CAPTURED · {}", team.label()));
    }

    // 3. Major vehicle destructions
    let mut best_veh: Option<(f32, &str)> = None;
    for vd in &replay.events.vehicles_destroyed {
        let d = (tick_to_x(vd.tick) - hover_x).abs();
        if d <= HIT_PX && best_veh.is_none_or(|(bd, _)| d < bd) {
            best_veh = Some((d, vd.vehicle_template.as_str()));
        }
    }
    if let Some((_, tpl)) = best_veh {
        let meta = catalog.vehicle_meta(tpl);
        return Some(format!("DESTROYED · {}", meta.display_name));
    }

    None
}

/// Paints a non-interactive `Order::Tooltip` floating preview cleanly above the bottom timeline,
/// horizontally clamped strictly inside `screen_rect`.
fn show_floating_preview(
    ui: &Ui,
    id_salt: &str,
    anchor_x: f32,
    panel_top_y: f32,
    screen_rect: Rect,
    line1: &str,
    line2: Option<&str>,
) -> Rect {
    let font1 = FontId::monospace(11.0);
    let font2 = FontId::monospace(10.0);

    // Measure upfront via the current painter so clamped X/Y is exact on frame 0 (zero 1-frame pop).
    let g1 = ui
        .painter()
        .layout_no_wrap(line1.to_owned(), font1, theme::TEXT);
    let g2 = line2.map(|l2| {
        ui.painter()
            .layout_no_wrap(l2.to_owned(), font2, theme::SELECTED_ACCENT)
    });
    let w1 = g1.size().x;
    let h1 = g1.size().y;
    let (w2, h2) = g2.as_ref().map_or((0.0, 0.0), |g| (g.size().x, g.size().y));

    let pad_x = 8.0;
    let pad_y = 5.0;
    let line_gap = if g2.is_some() { 3.0 } else { 0.0 };
    let inner_w = w1.max(w2);
    let inner_h = h1 + h2 + line_gap;
    let box_w = inner_w + pad_x * 2.0 + 2.0;
    let box_h = inner_h + pad_y * 2.0 + 2.0;

    let min_x = screen_rect.left() + 6.0;
    let max_x = (screen_rect.right() - 6.0 - box_w).max(min_x);
    let left_x = (anchor_x - box_w * 0.5).clamp(min_x, max_x);
    let top_y = (panel_top_y - 6.0 - box_h).max(screen_rect.top() + 4.0);

    let area_resp = Area::new(Id::unique(id_salt))
        .order(Order::Tooltip)
        .interactable(false)
        .fixed_pos(pos2(left_x, top_y))
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(theme::POPUP_BG)
                .stroke(Stroke::new(1.0, theme::POPUP_BORDER))
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::symmetric(pad_x as i8, pad_y as i8))
                .show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(inner_w, inner_h), Sense::empty());
                    let p = ui.painter();
                    p.galley(pos2(r.left(), r.top()), g1, theme::TEXT);
                    if let Some(g2) = g2 {
                        p.galley(
                            pos2(r.left(), r.top() + h1 + line_gap),
                            g2,
                            theme::SELECTED_ACCENT,
                        );
                    }
                });
        });

    area_resp.response.rect
}
