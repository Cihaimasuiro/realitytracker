//! BF5 / BF6 Tactical Dark HUD design system:
//! sharp 0px corners, `#0A0D11` obsidian surfaces, `#2A313A` hairline borders,
//! 100% opaque `#080B0E` popups/dropdowns/sheets with `#3A434E` borders,
//! crisp `#F5F7FA` inverted active states, condensed uppercase headers + tabular monospace numbers.

use std::sync::Arc;

use eframe::egui::{
    pos2, vec2, Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Margin, Rect, Response, RichText, Role, Sense, Shadow, Stroke, StrokeKind,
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
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["jost_regular".to_owned(), "jost_semibold".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["barlow_num".to_owned(), "jost_semibold".to_owned()],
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
        style.spacing.scroll.fade.strength = 0.0;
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
