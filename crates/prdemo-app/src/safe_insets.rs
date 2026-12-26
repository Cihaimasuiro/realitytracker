//! Responsive breakpoints (portrait/landscape phones vs. tablets/desktop)
//! and cross-platform `SafeInsets` enforcement (Android JNI, iOS/Web CSS `env()`, CLI override).

use eframe::egui::Rect;

/// Viewports narrower than `720 pt` switch to the touch-first mobile HUD.
pub const MOBILE_BREAKPOINT: f32 = 720.0;

/// Short viewports (`height < 520 pt`, e.g. rotated landscape phones `844×390`) also stay in
/// compact touch mode so a docked sidebar never crushes the tactical map canvas.
pub const COMPACT_HEIGHT_BREAKPOINT: f32 = 520.0;

/// Minimum vertical clearance above `screen_rect.bottom() - safe_insets.bottom` for popups/docks.
pub const SAFE_BOTTOM_CLEARANCE: f32 = 8.0;

/// Display safe-area insets (points) for Android nav bars, iOS Dynamic Island / home indicator, and notches.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SafeInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl SafeInsets {
    #[must_use]
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    #[must_use]
    pub fn safe_top_y(&self, screen_rect: Rect) -> f32 {
        screen_rect.top() + self.top.max(0.0)
    }

    #[must_use]
    pub fn safe_left_x(&self, screen_rect: Rect) -> f32 {
        screen_rect.left() + self.left.max(0.0)
    }

    #[must_use]
    pub fn safe_right_x(&self, screen_rect: Rect) -> f32 {
        (screen_rect.right() - self.right.max(0.0)).max(self.safe_left_x(screen_rect) + 120.0)
    }

    /// Strict Y ceiling that all bottom docks, sheets, and dropdowns must remain above.
    #[must_use]
    pub fn safe_bottom_limit(&self, screen_rect: Rect) -> f32 {
        (screen_rect.bottom() - self.bottom.max(0.0) - SAFE_BOTTOM_CLEARANCE)
            .max(self.safe_top_y(screen_rect) + 64.0)
    }

    /// Clamps a popup/dropdown height so it never crosses `safe_bottom_limit`.
    #[must_use]
    pub fn clamp_popup_height(&self, screen_rect: Rect, top_y: f32, desired_h: f32) -> f32 {
        let max_h = (self.safe_bottom_limit(screen_rect) - top_y).max(48.0);
        desired_h.min(max_h)
    }

    /// Reads live CSS `env(safe-area-inset-*)` custom properties (`--sat/--sar/--sab/--sal`) on Web/iOS.
    #[cfg(target_arch = "wasm32")]
    #[must_use]
    pub fn read_from_dom() -> Self {
        let Some(window) = web_sys::window() else {
            return Self::default();
        };
        let Some(document) = window.document() else {
            return Self::default();
        };
        let Some(root) = document.document_element() else {
            return Self::default();
        };
        let Ok(Some(style)) = window.get_computed_style(&root) else {
            return Self::default();
        };
        let px = |prop: &str| -> f32 {
            style
                .get_property_value(prop)
                .ok()
                .and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0)
        };
        Self {
            top: px("--sat"),
            right: px("--sar"),
            bottom: px("--sab"),
            left: px("--sal"),
        }
    }
}

/// Returns `true` for portrait phones (`width < 720 pt`) and rotated landscape phones (`height < 520 pt`).
#[must_use]
pub fn is_mobile_layout(screen_rect: Rect) -> bool {
    screen_rect.width() < MOBILE_BREAKPOINT || screen_rect.height() < COMPACT_HEIGHT_BREAKPOINT
}
