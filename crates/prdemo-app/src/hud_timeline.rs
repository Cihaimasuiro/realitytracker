//! Bottom cinematic timeline bar (Desktop) and thumb-friendly playback dock (Mobile),
//! strictly respecting `SafeInsets.bottom`, with clickable event ticks and speed controls.

use eframe::egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Sense, Stroke,
    StrokeKind, Ui,
};
use prdemo_core::Replay;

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

    // Exclude the transparent safe-area padding below the interactive controls when reporting visual dock bounds.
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

fn draw_desktop_bar(ui: &mut Ui, input: &TimelineInput<'_>, actions: &mut TimelineActions) {
    let btn_h = 26.0;
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);

        let play_lbl = if input.is_playing { "PAUSE" } else { "PLAY" };
        if ui
            .add(theme::tile(input.is_playing, play_lbl, vec2(56.0, btn_h)))
            .clicked()
        {
            actions.toggle_play = true;
        }
        if ui.add(theme::action("<", vec2(26.0, btn_h))).clicked() {
            actions.step_delta = -10;
        }
        if ui.add(theme::action(">", vec2(26.0, btn_h))).clicked() {
            actions.step_delta = 10;
        }

        ui.add_space(4.0);
        for &spd in DESKTOP_SPEEDS {
            let lbl = if (spd - 0.5).abs() < 0.01 {
                "0.5x".to_owned()
            } else {
                format!("{}x", spd as u32)
            };
            let active = (input.speed - spd).abs() < 0.05;
            if ui
                .add(theme::tile(active, &lbl, vec2(32.0, btn_h)))
                .clicked()
            {
                actions.set_speed = Some(spd);
            }
        }

        ui.add_space(4.0);
        if ui.add(theme::action("+BM", vec2(38.0, btn_h))).clicked() {
            actions.add_bookmark_now = true;
        }

        ui.add_space(6.0);
        let scrubber_w = ui.available_width().max(120.0);
        draw_scrubber(ui, input, vec2(scrubber_w, btn_h), actions);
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
        let spd_lbl = if input.speed < 1.0 {
            "0.5x".to_owned()
        } else {
            format!("{}x", input.speed.round() as u32)
        };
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

    // Progress fill
    let fill_rect = Rect::from_min_max(
        inner.min,
        pos2(inner.left() + inner.width() * frac, inner.bottom()),
    );
    painter.rect_filled(
        fill_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0x4D, 0xB8, 0xFF, 44),
    );

    // Clickable event tick markers:
    // - Flag captures (Team color ticks, top half)
    for fc in &replay.events.flag_captures {
        let fx =
            inner.left() + (fc.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        let col = theme::team_color(fc.new_team);
        painter.vline(
            fx,
            inner.top()..=(inner.top() + inner.height() * 0.45),
            Stroke::new(2.0, col),
        );
    }
    // - Major vehicle destructions (amber ticks, bottom 35%)
    for vd in &replay.events.vehicles_destroyed {
        let vx =
            inner.left() + (vd.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        painter.vline(
            vx,
            (inner.bottom() - inner.height() * 0.35)..=inner.bottom(),
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 140)),
        );
    }
    // - User bookmarks (gold full-height ticks)
    for bm in &replay.events.bookmarks {
        let bx =
            inner.left() + (bm.tick as f32 / total_ticks as f32).clamp(0.0, 1.0) * inner.width();
        painter.vline(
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

    // Subtle tick/clock overlay on desktop
    if !input.is_mobile {
        let info = format!(
            "{}  /  {}  (T{}/{})",
            replay.countdown_clock_at_tick(input.current_tick),
            prdemo_core::format_hms(replay.duration_seconds()),
            input.current_tick,
            total_ticks
        );
        painter.text(
            pos2(inner.right() - 6.0, inner.center().y),
            Align2::RIGHT_CENTER,
            info,
            FontId::monospace(10.5),
            theme::MUTED,
        );
    }

    // Scrub interaction (click or drag)
    if (resp.clicked() || resp.dragged()) && inner.width() > 1.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t_frac = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
            let target = ((t_frac * total_ticks as f32).round() as usize).clamp(1, total_ticks);
            actions.seek_to_tick = Some(target);
        }
    }

    // Opaque `#080B0E` hover timestamp tooltip
    if resp.hovered() && inner.width() > 1.0 {
        if let Some(hpos) = resp.hover_pos() {
            let t_frac = ((hpos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
            let hover_tick = ((t_frac * total_ticks as f32).round() as usize).clamp(1, total_ticks);
            let label = replay.countdown_clock_at_tick(hover_tick);
            let galley = painter.layout_no_wrap(label, FontId::monospace(11.0), theme::TEXT);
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
