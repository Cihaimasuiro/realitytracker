//! Bottom cinematic timeline bar (Desktop) and thumb-friendly playback dock (Mobile),
//! strictly respecting `SafeInsets.bottom`, with compact `- [speed] +` controls,
//! strictly clipped event ticks, and a dedicated non-overlapping elapsed clock readout.

use eframe::egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Sense, Stroke,
    StrokeKind, Ui,
};
use prdemo_core::{format_hms_padded, Replay};

use crate::safe_insets::SafeInsets;
use crate::theme;

pub const DESKTOP_SPEEDS: &[f32] = &[0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];
pub const MOBILE_SPEEDS: &[f32] = &[1.0, 4.0, 16.0, 64.0];

#[derive(Debug, Default)]
pub struct TimelineActions {
    pub toggle_play: bool,
    pub step_delta: isize,
    pub seek_to_tick: Option<usize>,
    pub set_speed: Option<f32>,
    pub add_bookmark_now: bool,
    pub toggle_mobile_sheet: bool,
    pub dock_rect: Option<Rect>,
    pub scrubber_rect: Option<Rect>,
    pub clock_rect: Option<Rect>,
}

pub struct TimelineInput<'a> {
    pub replay: Option<&'a Replay>,
    pub current_tick: usize,
    pub is_playing: bool,
    pub speed: f32,
    pub is_mobile: bool,
    pub mobile_sheet_open: bool,
    pub safe_insets: SafeInsets,
}

pub fn draw_timeline(ui: &mut Ui, input: &TimelineInput<'_>) -> TimelineActions {
    let mut actions = TimelineActions::default();

    let bottom_pad = if input.is_mobile {
        (input.safe_insets.bottom + 8.0).round().clamp(8.0, 127.0) as i8
    } else {
        (input.safe_insets.bottom + 6.0).round().clamp(6.0, 127.0) as i8
    };
    let left_pad = (input.safe_insets.left + 8.0).round().clamp(8.0, 127.0) as i8;
    let right_pad = (input.safe_insets.right + 8.0).round().clamp(8.0, 127.0) as i8;

    let frame = Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin {
            left: left_pad,
            right: right_pad,
            top: 6,
            bottom: bottom_pad,
        });

    let resp = frame.show(ui, |ui| {
        if input.is_mobile {
            draw_mobile_dock(ui, input, &mut actions);
        } else {
            draw_desktop_bar(ui, input, &mut actions);
        }
    });

    // Exclude transparent safe-area padding below interactive controls when reporting visual dock bounds.
    let full = resp.response.rect;
    let visual_bottom = if input.is_mobile {
        full.bottom() - input.safe_insets.bottom - 8.0
    } else {
        full.bottom() - input.safe_insets.bottom
    };
    actions.dock_rect = Some(Rect::from_min_max(
        full.min,
        pos2(full.right(), visual_bottom.max(full.top())),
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

fn draw_desktop_bar(ui: &mut Ui, input: &TimelineInput<'_>, actions: &mut TimelineActions) {
    let btn_h = 26.0;
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);

        let play_lbl = if input.is_playing { "PAUSE" } else { "PLAY" };
        if ui
            .add(theme::tile(input.is_playing, play_lbl, vec2(56.0, btn_h)))
            .clicked()
        {
            actions.toggle_play = true;
        }
        if ui
            .add(theme::action("<", vec2(24.0, btn_h)))
            .on_hover_text("Step back [Left]")
            .clicked()
        {
            actions.step_delta = -10;
        }
        if ui
            .add(theme::action(">", vec2(24.0, btn_h)))
            .on_hover_text("Step forward [Right]")
            .clicked()
        {
            actions.step_delta = 10;
        }

        // Compact BF5/BF6 speed stepper: `- [16x] +`
        ui.add_space(4.0);
        let cur_idx = DESKTOP_SPEEDS
            .iter()
            .position(|&s| (s - input.speed).abs() < 0.05)
            .unwrap_or(1);
        if ui
            .add(theme::action("-", vec2(22.0, btn_h)))
            .on_hover_text("Slower playback")
            .clicked()
            && cur_idx > 0
        {
            actions.set_speed = Some(DESKTOP_SPEEDS[cur_idx - 1]);
        }
        if ui
            .add(theme::tile(
                (input.speed - 1.0).abs() > 0.05,
                &format_speed(input.speed),
                vec2(40.0, btn_h),
            ))
            .on_hover_text("Click to cycle speed")
            .clicked()
        {
            let next_idx = (cur_idx + 1) % DESKTOP_SPEEDS.len();
            actions.set_speed = Some(DESKTOP_SPEEDS[next_idx]);
        }
        if ui
            .add(theme::action("+", vec2(22.0, btn_h)))
            .on_hover_text("Faster playback")
            .clicked()
            && cur_idx + 1 < DESKTOP_SPEEDS.len()
        {
            actions.set_speed = Some(DESKTOP_SPEEDS[cur_idx + 1]);
        }

        ui.add_space(4.0);
        if ui
            .add(theme::action("+BM", vec2(36.0, btn_h)))
            .on_hover_text("Add bookmark at current tick")
            .clicked()
        {
            actions.add_bookmark_now = true;
        }

        ui.add_space(6.0);

        // Pre-measure dedicated right-side clock column so scrubber & ticks NEVER collide with it!
        let (clock_primary, clock_sub, clock_tooltip) = if let Some(replay) = input.replay {
            let total_ticks = replay.tick_count().max(1);
            let elapsed = replay.elapsed_clock_at_tick(input.current_tick);
            let duration = format_hms_padded(replay.duration_seconds());
            let rem = replay.countdown_clock_at_tick(input.current_tick);
            (
                format!("{elapsed} / {duration}"),
                format!("T{}/{total_ticks}", input.current_tick),
                Some(format!(
                    "Elapsed: {elapsed} / {duration}\nRound Countdown: {rem}\nTick: {} / {total_ticks}",
                    input.current_tick
                )),
            )
        } else {
            ("--:--:-- / --:--:--".to_owned(), String::new(), None)
        };

        let primary_font = FontId::monospace(11.5);
        let sub_font = FontId::monospace(9.5);
        let p_galley = ui
            .painter()
            .layout_no_wrap(clock_primary, primary_font, theme::TEXT);
        let s_galley = if clock_sub.is_empty() {
            None
        } else {
            Some(ui.painter().layout_no_wrap(clock_sub, sub_font, theme::MUTED))
        };
        let clock_w = (p_galley.size().x
            + s_galley.as_ref().map_or(0.0, |g| g.size().x + 8.0)
            + 14.0)
            .max(132.0);

        let scrubber_w = (ui.available_width() - clock_w - 8.0).max(80.0);
        draw_scrubber(ui, input, vec2(scrubber_w, btn_h), actions);

        ui.add_space(6.0);
        let (clock_rect, clock_resp) = ui.allocate_exact_size(vec2(clock_w, btn_h), Sense::hover());
        actions.clock_rect = Some(clock_rect);
        let painter = ui.painter();
        painter.rect(
            clock_rect,
            CornerRadius::ZERO,
            theme::INSET,
            Stroke::new(1.0, theme::HAIRLINE),
            StrokeKind::Inside,
        );
        let px = clock_rect.left() + 7.0;
        painter.galley(
            pos2(px, clock_rect.center().y - p_galley.size().y * 0.5),
            p_galley,
            theme::TEXT,
        );
        if let Some(sg) = s_galley {
            painter.galley(
                pos2(
                    clock_rect.right() - sg.size().x - 7.0,
                    clock_rect.center().y - sg.size().y * 0.5,
                ),
                sg,
                theme::MUTED,
            );
        }
        if let Some(tip) = clock_tooltip {
            clock_resp.on_hover_text(tip);
        }
    });
}

fn draw_mobile_dock(ui: &mut Ui, input: &TimelineInput<'_>, actions: &mut TimelineActions) {
    let h = 44.0;
    ui.horizontal(|ui| {
        ui.set_min_height(h);

        // Large thumb Play/Pause (>= 44pt)
        let play_lbl = if input.is_playing { "||" } else { ">" };
        if ui
            .add(theme::tile(input.is_playing, play_lbl, vec2(46.0, h)))
            .clicked()
        {
            actions.toggle_play = true;
        }

        // Speed cycle pill (1x -> 4x -> 16x -> 64x)
        let spd_lbl = format_speed(input.speed);
        if ui.add(theme::action(&spd_lbl, vec2(46.0, h))).clicked() {
            let next_idx = MOBILE_SPEEDS
                .iter()
                .position(|&s| (s - input.speed).abs() < 0.1)
                .map_or(0, |i| (i + 1) % MOBILE_SPEEDS.len());
            actions.set_speed = Some(MOBILE_SPEEDS[next_idx]);
        }

        // Wide scrub bar filling middle space
        let menu_w = 58.0;
        let scrub_w = (ui.available_width() - menu_w - 8.0).max(80.0);
        draw_scrubber(ui, input, vec2(scrub_w, h), actions);

        // Single MENU toggle
        if ui
            .add(theme::tile(
                input.mobile_sheet_open,
                "MENU",
                vec2(menu_w, h),
            ))
            .clicked()
        {
            actions.toggle_mobile_sheet = true;
        }
    });
}

fn draw_scrubber(
    ui: &mut Ui,
    input: &TimelineInput<'_>,
    size: eframe::egui::Vec2,
    actions: &mut TimelineActions,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    actions.scrubber_rect = Some(rect);
    let painter = ui.painter();

    // Recessed track
    painter.rect(
        rect,
        CornerRadius::ZERO,
        theme::INSET,
        Stroke::new(1.0, theme::HAIRLINE),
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

    // Strictly clip fill + all event ticks inside `inner` so nothing can ever bleed outside the track!
    let clipped = painter.with_clip_rect(inner);

    // Progress fill
    let fill_rect = Rect::from_min_max(
        inner.min,
        pos2(inner.left() + inner.width() * frac, inner.bottom()),
    );
    clipped.rect_filled(
        fill_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0x4D, 0xB8, 0xFF, 44),
    );

    // Clickable event tick markers:
    // - Flag captures (Team color ticks, top 45%)
    for fc in &replay.events.flag_captures {
        let fx =
            inner.left() + (fc.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        let col = theme::team_color(fc.new_team);
        clipped.vline(
            fx,
            inner.top()..=(inner.top() + inner.height() * 0.45),
            Stroke::new(2.0, col),
        );
    }
    // - Major vehicle destructions (amber ticks, bottom 35%)
    for vd in &replay.events.vehicles_destroyed {
        let vx =
            inner.left() + (vd.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        clipped.vline(
            vx,
            (inner.bottom() - inner.height() * 0.35)..=inner.bottom(),
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 150)),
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

    // Playhead cursor
    let head_x = inner.left() + inner.width() * frac;
    painter.vline(
        head_x,
        rect.top()..=rect.bottom(),
        Stroke::new(2.0, theme::INVERTED_BG),
    );

    // Scrub interaction (click or drag)
    if (resp.clicked() || resp.dragged()) && inner.width() > 1.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t_frac = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
            let target = ((t_frac * total_ticks as f32).round() as usize).clamp(1, total_ticks);
            actions.seek_to_tick = Some(target);
        }
    }

    // Opaque `#080B0E` hover timestamp tooltip (elapsed primary + countdown secondary)
    if resp.hovered() && inner.width() > 1.0 {
        if let Some(hpos) = resp.hover_pos() {
            let t_frac = ((hpos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
            let hover_tick = ((t_frac * total_ticks as f32).round() as usize).clamp(1, total_ticks);
            let label = format!(
                "{}  (rem {})",
                replay.elapsed_clock_at_tick(hover_tick),
                replay.countdown_clock_at_tick(hover_tick)
            );
            let galley = painter.layout_no_wrap(label, FontId::monospace(10.5), theme::TEXT);
            let tip_sz = galley.size() + vec2(10.0, 6.0);
            let tip_x = (hpos.x - tip_sz.x * 0.5).clamp(rect.left(), rect.right() - tip_sz.x);
            let tip_rect = Rect::from_min_size(pos2(tip_x, rect.top() - tip_sz.y - 4.0), tip_sz);
            painter.rect(
                tip_rect,
                CornerRadius::ZERO,
                theme::POPUP_BG,
                Stroke::new(1.0, theme::POPUP_BORDER),
                StrokeKind::Inside,
            );
            painter.galley(tip_rect.min + vec2(5.0, 3.0), galley, theme::TEXT);
        }
    }
}
