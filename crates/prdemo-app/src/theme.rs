//! BF5 / BF6 Tactical Dark HUD design system:
//! sharp 0px corners, `#0A0D11` obsidian surfaces, `#2A313A` hairline borders,
//! 100% opaque `#080B0E` popups/dropdowns/sheets with `#3A434E` borders,
//! crisp `#F5F7FA` inverted active states, condensed uppercase headers + tabular monospace numbers.

use std::sync::Arc;

use eframe::egui::{
    pos2,
    scroll_area::{ScrollAreaOutput, ScrollBarVisibility},
    style::ScrollStyle,
    vec2, Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Margin, Rect, Response, RichText, Role, ScrollArea, Sense, Shadow, Stroke, StrokeKind,
    TextStyle, Theme, Ui, Vec2, Visuals, WidgetInfo,
};
use prdemo_core::Team;

const JOST_REGULAR: &[u8] = include_bytes!("../assets/fonts/Jost-Regular.ttf");
const JOST_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Jost-SemiBold.ttf");
const BARLOW_NUM: &[u8] = include_bytes!("../assets/fonts/BarlowSemiCondensed-SemiBold.ttf");

/// Condensed uppercase HUD font family.
#[must_use]
pub fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Core BF5 / BF6 obsidian palette tokens.
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x06, 0x08, 0x0B);
pub const SURFACE: Color32 = Color32::from_rgb(0x0A, 0x0D, 0x11);
/// 100% opaque backdrop for every popup, dropdown, tooltip, modal, and mobile bottom sheet.
pub const POPUP_BG: Color32 = Color32::from_rgb(0x08, 0x0B, 0x0E);
pub const POPUP_BORDER: Color32 = Color32::from_rgb(0x3A, 0x43, 0x4E);
pub const HAIRLINE: Color32 = Color32::from_rgb(0x2A, 0x31, 0x3A);
pub const INSET: Color32 = Color32::from_rgb(0x06, 0x08, 0x0B);
pub const IDLE_TILE: Color32 = Color32::from_rgb(0x11, 0x16, 0x1C);
pub const INVERTED_BG: Color32 = Color32::from_rgb(0xF5, 0xF7, 0xFA);
pub const INVERTED_FG: Color32 = Color32::from_rgb(0x08, 0x0B, 0x0E);
pub const TEXT: Color32 = Color32::from_rgb(0xF5, 0xF7, 0xFA);
pub const MUTED: Color32 = Color32::from_rgb(0x8A, 0x96, 0xA3);
/// Slim BF5/BF6 tactical scrollbar track (`#2A313A`) and idle thumb (`#6B7785`).
pub const SCROLL_TRACK: Color32 = HAIRLINE;
pub const SCROLL_THUMB: Color32 = Color32::from_rgb(0x6B, 0x77, 0x85);
/// Inner right clearance inside scrollable bodies before the dedicated scrollbar gutter.
pub const SCROLL_RIGHT_PAD: i8 = 6;

/// Wire Team 1 = OPFOR (Crimson Red).
pub const OPFOR_RED: Color32 = Color32::from_rgb(0xE8, 0x45, 0x45);
/// Wire Team 2 = BLUFOR (Tactical Blue).
pub const BLUFOR_BLUE: Color32 = Color32::from_rgb(0x4D, 0xB8, 0xFF);
pub const NEUTRAL_GRAY: Color32 = Color32::from_rgb(0x9A, 0xA5, 0xB1);

pub const SQUAD_HIGHLIGHT: Color32 = Color32::from_rgb(0x39, 0xE5, 0x8C);
pub const SELECTED_ACCENT: Color32 = Color32::from_rgb(0xFF, 0xD1, 0x66);
pub const WARN_AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
pub const HEALTH_GREEN: Color32 = Color32::from_rgb(0x2E, 0xCC, 0x71);
pub const HEALTH_WRECK: Color32 = Color32::from_rgb(0xEE, 0xD2, 0x02);

/// High-contrast 10-color squad palette legible over both bright desert and dark/snow maps.
/// Index `0` = Commander/Unassigned, `1..=9` = Squads 1–9.
pub const SQUAD_COLORS: [Color32; 10] = [
    Color32::from_rgb(0xD8, 0xDE, 0xE6), // 0: CMD/Unassigned
    Color32::from_rgb(0x93, 0x95, 0xFA), // 1: Periwinkle
    Color32::from_rgb(0xE6, 0xD6, 0x2E), // 2: Tactical Yellow
    Color32::from_rgb(0xC0, 0x6C, 0xF0), // 3: Orchid Violet
    Color32::from_rgb(0x4E, 0xD8, 0xC8), // 4: Teal
    Color32::from_rgb(0xFF, 0x8C, 0x38), // 5: Signal Orange
    Color32::from_rgb(0x44, 0xDD, 0x55), // 6: Signal Green
    Color32::from_rgb(0x26, 0xE6, 0xFF), // 7: Cyan
    Color32::from_rgb(0xFF, 0x4D, 0xA6), // 8: Magenta
    Color32::from_rgb(0xD2, 0x96, 0x6E), // 9: Sand Bronze
];

#[must_use]
pub const fn team_color(team: Team) -> Color32 {
    match team {
        Team::Opfor => OPFOR_RED,
        Team::Blufor => BLUFOR_BLUE,
        Team::Neutral => NEUTRAL_GRAY,
    }
}

#[must_use]
pub fn squad_color(team: Team, squad: u8) -> Color32 {
    if squad == 0 {
        team_color(team)
    } else {
        SQUAD_COLORS[(squad as usize).min(SQUAD_COLORS.len() - 1)]
    }
}

/// Installs SIL-OFL BF5 fonts and razor-sharp dark tactical visuals onto an egui `Context`.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(
        "jost_regular".to_owned(),
        Arc::new(FontData::from_static(JOST_REGULAR)),
    );
    fonts.font_data.insert(
        "jost_semibold".to_owned(),
        Arc::new(FontData::from_static(JOST_SEMIBOLD)),
    );
    fonts.font_data.insert(
        "barlow_num".to_owned(),
        Arc::new(FontData::from_static(BARLOW_NUM)),
    );
    fonts.font_data.insert(
        "barlow_tabular".to_owned(),
        Arc::new(FontData::from_owned(enable_barlow_tnum_digits(BARLOW_NUM))),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["jost_regular".to_owned(), "jost_semibold".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["barlow_tabular".to_owned(), "jost_semibold".to_owned()],
    );
    fonts.families.insert(
        semibold_family(),
        vec!["jost_semibold".to_owned(), "barlow_num".to_owned()],
    );
    ctx.set_fonts(fonts);

    let mut v = Visuals::dark();
    v.panel_fill = SURFACE;
    // 100% opaque `#080B0E` backdrop for all popups, dropdowns, tooltips, and modals.
    v.window_fill = POPUP_BG;
    v.extreme_bg_color = INSET;
    v.faint_bg_color = IDLE_TILE;
    v.override_text_color = None;

    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_stroke = Stroke::new(1.0, POPUP_BORDER);
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;

    v.selection.bg_fill = INVERTED_BG;
    v.selection.stroke = Stroke::new(1.0, INVERTED_FG);

    let w = &mut v.widgets;
    w.noninteractive.corner_radius = CornerRadius::ZERO;
    w.noninteractive.bg_fill = SURFACE;
    w.noninteractive.weak_bg_fill = SURFACE;
    w.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);

    w.inactive.corner_radius = CornerRadius::ZERO;
    w.inactive.bg_fill = IDLE_TILE;
    w.inactive.weak_bg_fill = IDLE_TILE;
    w.inactive.bg_stroke = Stroke::new(1.0, HAIRLINE);
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);

    w.hovered.corner_radius = CornerRadius::ZERO;
    w.hovered.bg_fill = INVERTED_BG;
    w.hovered.weak_bg_fill = INVERTED_BG;
    w.hovered.bg_stroke = Stroke::new(1.0, INVERTED_BG);
    w.hovered.fg_stroke = Stroke::new(1.0, INVERTED_FG);
    w.hovered.expansion = 0.0;

    w.active.corner_radius = CornerRadius::ZERO;
    w.active.bg_fill = INVERTED_BG;
    w.active.weak_bg_fill = INVERTED_BG;
    w.active.bg_stroke = Stroke::new(1.0, INVERTED_BG);
    w.active.fg_stroke = Stroke::new(1.0, INVERTED_FG);
    w.active.expansion = 0.0;

    w.open.corner_radius = CornerRadius::ZERO;
    w.open.bg_fill = INVERTED_BG;
    w.open.weak_bg_fill = INVERTED_BG;
    w.open.bg_stroke = Stroke::new(1.0, INVERTED_BG);
    w.open.fg_stroke = Stroke::new(1.0, INVERTED_FG);

    ctx.set_visuals_of(Theme::Dark, v);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(6.0, 4.0);
        style.spacing.button_padding = vec2(7.0, 3.0);
        style.spacing.combo_height = 280.0;
        style.spacing.scroll = build_scroll_style(false);
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::new(11.5, semibold_family()));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(13.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::new(13.0, semibold_family()));
    });
}

/// Builds the global solid (non-floating) BF5/BF6 `ScrollStyle` so scrollbars always occupy a
/// dedicated right gutter and never paint on top of row content or action buttons.
#[must_use]
pub fn build_scroll_style(is_mobile: bool) -> ScrollStyle {
    let bar_w = if is_mobile { 4.0 } else { 6.0 };
    let mut scroll = ScrollStyle::solid();
    scroll.floating = false;
    scroll.bar_width = bar_w;
    scroll.bar_inner_margin = 4.0;
    scroll.bar_outer_margin = 2.0;
    scroll.floating_width = bar_w;
    scroll.floating_allocated_width = 0.0;
    scroll.handle_min_length = 24.0;
    scroll.foreground_color = false;
    scroll.content_margin = Margin::ZERO;
    scroll.fade.strength = 0.0;
    scroll
}

/// Ensures global `ScrollStyle` matches the current desktop/touch breakpoint (`6px` vs `4px` bar)
/// without allocating on steady frames.
pub fn configure_scroll_style(ctx: &Context, is_mobile: bool) {
    let target_w = if is_mobile { 4.0 } else { 6.0 };
    let current = ctx.global_style().spacing.scroll;
    if !current.floating
        && (current.bar_width - target_w).abs() < 0.01
        && (current.bar_inner_margin - 4.0).abs() < 0.01
        && (current.bar_outer_margin - 2.0).abs() < 0.01
    {
        return;
    }
    ctx.all_styles_mut(|style| {
        style.spacing.scroll = build_scroll_style(is_mobile);
    });
}

/// Constructs a standardized vertical `ScrollArea` with non-shrinking horizontal fit and crisp
/// `6 px` inner right padding separating row borders/buttons from the solid scrollbar gutter.
pub fn tactical_scroll(id_salt: &str) -> ScrollArea {
    ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
        .content_margin(Margin {
            left: 0,
            right: SCROLL_RIGHT_PAD,
            top: 0,
            bottom: 0,
        })
}

fn apply_scrollbar_visuals(ui: &mut Ui) {
    let v = ui.visuals_mut();
    v.extreme_bg_color = SCROLL_TRACK;
    v.widgets.inactive.bg_fill = SCROLL_THUMB;
    v.widgets.hovered.bg_fill = INVERTED_BG;
    v.widgets.active.bg_fill = INVERTED_BG;
}

fn restore_content_visuals(ui: &mut Ui) {
    let v = ui.visuals_mut();
    v.extreme_bg_color = INSET;
    v.widgets.inactive.bg_fill = IDLE_TILE;
}

/// Renders a `ScrollArea` using our slim BF5/BF6 scrollbar track (`#2A313A`), idle thumb
/// (`#6B7785`), and crisp `#F5F7FA` hover handle (`0px` corners), while preserving authentic
/// `INSET` / `IDLE_TILE` fills for all child widgets inside the scroll body.
pub fn show_tactical_scroll<R>(
    ui: &mut Ui,
    area: ScrollArea,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    ui.scope(|ui| {
        apply_scrollbar_visuals(ui);
        area.show(ui, |ui| {
            restore_content_visuals(ui);
            add_contents(ui)
        })
    })
    .inner
}

/// Virtualized `show_rows` variant of [`show_tactical_scroll`] for high-volume lists (`FEED`).
pub fn show_tactical_scroll_rows<R>(
    ui: &mut Ui,
    area: ScrollArea,
    row_height_sans_spacing: f32,
    total_rows: usize,
    add_contents: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R,
) -> ScrollAreaOutput<R> {
    ui.scope(|ui| {
        apply_scrollbar_visuals(ui);
        area.show_rows(ui, row_height_sans_spacing, total_rows, |ui, range| {
            restore_content_visuals(ui);
            add_contents(ui, range)
        })
    })
    .inner
}

/// Patches `BarlowSemiCondensed-SemiBold.ttf`'s in-memory `cmap` format-4 segment for ASCII
/// digits `U+0030..=U+0039` (`'0'..='9'`) to point to its built-in OpenType `tnum` (tabular
/// figures) glyph range (`gid + 10`, identical `507` advance width for all 10 digits).
///
/// `egui`/`ab_glyph` ignores OpenType GSUB `tnum`, so remapping `cmap` in RAM gives 100%
/// zero-jitter tabular numerals across every `FontFamily::Monospace` widget at zero extra bytes
/// while leaving the upstream SIL-OFL font file on disk untouched.
fn enable_barlow_tnum_digits(ttf: &[u8]) -> Vec<u8> {
    let mut out = ttf.to_vec();
    if out.len() < 12 {
        return out;
    }
    let num_tables = u16::from_be_bytes([out[4], out[5]]) as usize;
    let mut cmap_entry: Option<(usize, usize, usize)> = None;
    for i in 0..num_tables {
        let rec = 12 + i * 16;
        if rec + 16 > out.len() {
            break;
        }
        if &out[rec..rec + 4] == b"cmap" {
            let off = u32::from_be_bytes([out[rec + 8], out[rec + 9], out[rec + 10], out[rec + 11]])
                as usize;
            let len =
                u32::from_be_bytes([out[rec + 12], out[rec + 13], out[rec + 14], out[rec + 15]])
                    as usize;
            if off.saturating_add(len) <= out.len() && len >= 4 {
                cmap_entry = Some((rec, off, len));
            }
            break;
        }
    }
    let Some((rec, cmap_off, cmap_len)) = cmap_entry else {
        return out;
    };

    let num_subtables = u16::from_be_bytes([out[cmap_off + 2], out[cmap_off + 3]]) as usize;
    let mut patched_offsets = Vec::new();
    for i in 0..num_subtables {
        let enc = cmap_off + 4 + i * 8;
        if enc + 8 > cmap_off + cmap_len {
            break;
        }
        let sub_rel =
            u32::from_be_bytes([out[enc + 4], out[enc + 5], out[enc + 6], out[enc + 7]]) as usize;
        if patched_offsets.contains(&sub_rel) {
            continue;
        }
        let sub = cmap_off.saturating_add(sub_rel);
        if sub + 14 > cmap_off + cmap_len {
            continue;
        }
        let fmt = u16::from_be_bytes([out[sub], out[sub + 1]]);
        if fmt != 4 {
            continue;
        }
        let seg_cnt = (u16::from_be_bytes([out[sub + 6], out[sub + 7]]) / 2) as usize;
        let end_off = sub + 14;
        let start_off = end_off + seg_cnt * 2 + 2;
        let delta_off = start_off + seg_cnt * 2;
        let ro_off = delta_off + seg_cnt * 2;
        if ro_off + seg_cnt * 2 > cmap_off + cmap_len {
            continue;
        }
        for s in 0..seg_cnt {
            let ec = u16::from_be_bytes([out[end_off + s * 2], out[end_off + s * 2 + 1]]);
            let sc = u16::from_be_bytes([out[start_off + s * 2], out[start_off + s * 2 + 1]]);
            let ro = u16::from_be_bytes([out[ro_off + s * 2], out[ro_off + s * 2 + 1]]);
            if sc == 0x0030 && ec == 0x0039 && ro == 0 {
                let delta_pos = delta_off + s * 2;
                let delta = i16::from_be_bytes([out[delta_pos], out[delta_pos + 1]]);
                // BarlowSemiCondensed-SemiBold.ttf maps '0'..'9' -> gid 489..498 (delta=441);
                // its GSUB `tnum` glyphs sit at gid 499..508 (delta=451, identical 507 advance).
                if delta == 441 {
                    let tnum_delta = (delta + 10).to_be_bytes();
                    out[delta_pos] = tnum_delta[0];
                    out[delta_pos + 1] = tnum_delta[1];
                    patched_offsets.push(sub_rel);
                }
            }
        }
    }

    if !patched_offsets.is_empty() {
        // Recompute TTF table checksum for the patched `cmap` table.
        let mut sum: u32 = 0;
        let mut idx = cmap_off;
        let end = cmap_off + cmap_len;
        while idx < end {
            let b0 = out[idx];
            let b1 = if idx + 1 < end { out[idx + 1] } else { 0 };
            let b2 = if idx + 2 < end { out[idx + 2] } else { 0 };
            let b3 = if idx + 3 < end { out[idx + 3] } else { 0 };
            sum = sum.wrapping_add(u32::from_be_bytes([b0, b1, b2, b3]));
            idx += 4;
        }
        let csum = sum.to_be_bytes();
        out[rec + 4..rec + 8].copy_from_slice(&csum);
    }

    out
}

/// 100% opaque `#080B0E` frame with `#3A434E` 1px border (zero bleed-through).
pub fn opaque_popup_frame(margin: Margin) -> Frame {
    Frame::NONE
        .fill(POPUP_BG)
        .stroke(Stroke::new(1.0, POPUP_BORDER))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(margin)
}

/// Sharp 0px BF5 selectable tab/button (inverted `#F5F7FA` bg + dark ink when active).
pub fn tile(selected: bool, label: &str, min_size: Vec2) -> Button<'static> {
    if selected {
        Button::new(
            RichText::new(label.to_owned())
                .family(semibold_family())
                .size(11.5)
                .color(INVERTED_FG),
        )
        .fill(INVERTED_BG)
        .stroke(Stroke::new(1.0, INVERTED_BG))
        .corner_radius(CornerRadius::ZERO)
        .min_size(min_size)
    } else {
        Button::new(
            RichText::new(label.to_owned())
                .family(semibold_family())
                .size(11.5),
        )
        .corner_radius(CornerRadius::ZERO)
        .min_size(min_size)
    }
}

/// Sharp 0px compact action button.
pub fn action(label: &str, min_size: Vec2) -> Button<'static> {
    Button::new(
        RichText::new(label.to_owned())
            .family(semibold_family())
            .size(11.5),
    )
    .corner_radius(CornerRadius::ZERO)
    .min_size(min_size)
}

/// Sharp 0px boolean layer toggle with a 2px crisp white bottom bar when enabled.
pub fn toggle_tile(ui: &mut Ui, active: bool, label: &str, min_size: Vec2) -> Response {
    let font = FontId::new(11.0, semibold_family());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let size = vec2(min_size.x.max(galley.size().x + 14.0), min_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, label));
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered() || response.is_pointer_button_down_on();
        let (fill, stroke, fg) = if hovered {
            (INVERTED_BG, Stroke::new(1.0, INVERTED_BG), INVERTED_FG)
        } else if active {
            (IDLE_TILE, Stroke::new(1.0, POPUP_BORDER), TEXT)
        } else {
            (INSET, Stroke::new(1.0, HAIRLINE), MUTED)
        };
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::ZERO, fill, stroke, StrokeKind::Inside);
        if active && !hovered {
            let bar = Rect::from_min_max(
                pos2(rect.left() + 1.0, rect.bottom() - 2.0),
                pos2(rect.right() - 1.0, rect.bottom()),
            );
            painter.rect_filled(bar, CornerRadius::ZERO, INVERTED_BG);
        }
        painter.galley(rect.center() - galley.size() * 0.5, galley, fg);
    }
    response
}

/// Uppercase condensed section header with 1px right-extending hairline.
pub fn section_header(ui: &mut Ui, title: &str) {
    let right = ui.cursor().left() + ui.available_width();
    let resp = ui.label(
        RichText::new(title)
            .family(semibold_family())
            .size(10.5)
            .color(MUTED),
    );
    let left = resp.rect.right() + 6.0;
    if right > left {
        let y = resp.rect.center().y;
        ui.painter()
            .hline(left..=right, y, Stroke::new(1.0, HAIRLINE));
    }
}
