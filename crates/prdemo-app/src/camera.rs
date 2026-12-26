//! Map camera projection, zoom-to-cursor, pinch-to-zoom, and Follow/Lock tracking.

use eframe::egui::{pos2, Pos2, Rect, Vec2};
use prdemo_core::{meters_to_uv, uv_to_world, world_to_uv};

pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 32.0;

/// Entity currently locked onto by the camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowTarget {
    Player(u8),
    Vehicle(i16),
}

#[derive(Debug, Clone)]
pub struct Camera {
    /// World `(x, z)` meters currently centered in the canvas.
    pub center_x: f32,
    pub center_z: f32,
    /// Zoom factor where `1.0` fits the square map cleanly inside the canvas's shortest edge.
    pub zoom: f32,
    pub follow: Option<FollowTarget>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center_x: 0.0,
            center_z: 0.0,
            zoom: 1.0,
            follow: None,
        }
    }
}

impl Camera {
    pub fn reset(&mut self) {
        self.center_x = 0.0;
        self.center_z = 0.0;
        self.zoom = 1.0;
        self.follow = None;
    }

    pub fn focus_world(&mut self, x: f32, z: f32, min_zoom: Option<f32>) {
        self.center_x = x;
        self.center_z = z;
        if let Some(z_min) = min_zoom {
            if self.zoom < z_min {
                self.zoom = z_min.clamp(ZOOM_MIN, ZOOM_MAX);
            }
        }
    }

    /// Drawn pixel side length of the square map image at current `zoom`.
    #[must_use]
    pub fn map_pixel_size(&self, canvas: Rect) -> f32 {
        canvas.width().min(canvas.height()).max(64.0) * self.zoom
    }

    /// Screen rectangle occupied by the square minimap `[0..1, 0..1]`.
    #[must_use]
    pub fn map_screen_rect(&self, canvas: Rect, map_size_km: f32) -> Rect {
        let size = self.map_pixel_size(canvas);
        let (cu, cv) = world_to_uv(self.center_x, self.center_z, map_size_km);
        let top_left = pos2(canvas.center().x - cu * size, canvas.center().y - cv * size);
        Rect::from_min_size(top_left, Vec2::splat(size))
    }

    #[must_use]
    pub fn world_to_screen(&self, canvas: Rect, map_size_km: f32, x: f32, z: f32) -> Pos2 {
        let map_rect = self.map_screen_rect(canvas, map_size_km);
        let (u, v) = world_to_uv(x, z, map_size_km);
        pos2(
            map_rect.left() + u * map_rect.width(),
            map_rect.top() + v * map_rect.height(),
        )
    }

    #[must_use]
    pub fn screen_to_world(&self, canvas: Rect, map_size_km: f32, screen: Pos2) -> (f32, f32) {
        let map_rect = self.map_screen_rect(canvas, map_size_km);
        if map_rect.width() <= 0.0 || map_rect.height() <= 0.0 {
            return (0.0, 0.0);
        }
        let u = (screen.x - map_rect.left()) / map_rect.width();
        let v = (screen.y - map_rect.top()) / map_rect.height();
        uv_to_world(u, v, map_size_km)
    }

    #[must_use]
    pub fn meters_to_px(&self, canvas: Rect, map_size_km: f32, meters: f32) -> f32 {
        meters_to_uv(meters, map_size_km) * self.map_pixel_size(canvas)
    }

    /// Pans the camera by a screen-space pixel delta (automatically cancels `follow` lock).
    pub fn pan_by_screen_delta(&mut self, canvas: Rect, map_size_km: f32, delta_px: Vec2) {
        let map_px = self.map_pixel_size(canvas);
        if map_px <= 0.0 {
            return;
        }
        let extent_m = map_size_km * 1024.0;
        self.center_x -= (delta_px.x / map_px) * extent_m;
        self.center_z += (delta_px.y / map_px) * extent_m;
        self.clamp_center(map_size_km);
        self.follow = None;
    }

    /// Zooms smoothly keeping the world point under `anchor_screen` pinned to the cursor/pinch midpoint.
    pub fn zoom_around(
        &mut self,
        canvas: Rect,
        map_size_km: f32,
        anchor_screen: Pos2,
        factor: f32,
    ) {
        let (wx_before, wz_before) = self.screen_to_world(canvas, map_size_km, anchor_screen);
        self.zoom = (self.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        if self.follow.is_none() {
            let (wx_after, wz_after) = self.screen_to_world(canvas, map_size_km, anchor_screen);
            self.center_x += wx_before - wx_after;
            self.center_z += wz_before - wz_after;
            self.clamp_center(map_size_km);
        }
    }

    pub fn clamp_center(&mut self, map_size_km: f32) {
        let limit = (map_size_km * 512.0) * 1.15;
        self.center_x = self.center_x.clamp(-limit, limit);
        self.center_z = self.center_z.clamp(-limit, limit);
    }
}
