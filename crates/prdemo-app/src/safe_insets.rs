//! Responsive breakpoint (`< 720 pt` mobile) and safe-area inset enforcement.

use eframe::egui::Rect;

/// Viewports strictly narrower than `720 pt` switch to the touch-first mobile HUD.
pub const MOBILE_BREAKPOINT: f32 = 720.0;

/// Minimum vertical clearance above `screen_rect.bottom() - safe_insets.bottom` for popups/docks.
pub const SAFE_BOTTOM_CLEARANCE: f32 = 8.0;

/// Display safe-area insets (points) for Android nav bars, iOS home indicator, and notches.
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
}

#[must_use]
pub fn is_mobile_layout(screen_rect: Rect) -> bool {
    screen_rect.width() < MOBILE_BREAKPOINT
}
