//! 2D map camera: a center point in map pixels and a zoom in screen points per map pixel.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: [f32; 2],
    pub zoom: f32,
    pub map_size: [f32; 2],
}

pub const MAX_ZOOM: f32 = 24.0;

impl Camera {
    pub fn new(map_w: f32, map_h: f32) -> Self {
        Self {
            center: [map_w / 2.0, map_h / 2.0],
            zoom: 1.0,
            map_size: [map_w, map_h],
        }
    }

    /// Zoom at which the whole map fits in a view of `view` points.
    pub fn fit_zoom(&self, view: [f32; 2]) -> f32 {
        (view[0] / self.map_size[0]).min(view[1] / self.map_size[1])
    }

    /// Screen point (relative to view's top-left) → map pixel.
    pub fn screen_to_map(&self, p: [f32; 2], view: [f32; 2]) -> [f32; 2] {
        [
            self.center[0] + (p[0] - view[0] / 2.0) / self.zoom,
            self.center[1] + (p[1] - view[1] / 2.0) / self.zoom,
        ]
    }

    #[cfg_attr(not(test), allow(dead_code))] // used for unit counters in M1
    pub fn map_to_screen(&self, m: [f32; 2], view: [f32; 2]) -> [f32; 2] {
        [
            (m[0] - self.center[0]) * self.zoom + view[0] / 2.0,
            (m[1] - self.center[1]) * self.zoom + view[1] / 2.0,
        ]
    }

    /// Pans by a screen-space delta (content follows the pointer).
    pub fn pan_screen(&mut self, delta: [f32; 2]) {
        self.center[0] -= delta[0] / self.zoom;
        self.center[1] -= delta[1] / self.zoom;
    }

    /// Multiplies zoom by `factor`, keeping the map point under `anchor` fixed on screen.
    pub fn zoom_at(&mut self, factor: f32, anchor: [f32; 2], view: [f32; 2]) {
        let before = self.screen_to_map(anchor, view);
        let min = self.fit_zoom(view) * 0.5;
        self.zoom = (self.zoom * factor).clamp(min, MAX_ZOOM);
        let after = self.screen_to_map(anchor, view);
        self.center[0] += before[0] - after[0];
        self.center[1] += before[1] - after[1];
    }

    /// Keeps the center inside the map.
    pub fn clamp(&mut self) {
        self.center[0] = self.center[0].clamp(0.0, self.map_size[0]);
        self.center[1] = self.center[1].clamp(0.0, self.map_size[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: [f32; 2] = [800.0, 600.0];

    #[test]
    fn screen_map_roundtrip() {
        let mut c = Camera::new(2000.0, 1000.0);
        c.zoom = 2.5;
        c.center = [700.0, 300.0];
        let m = c.screen_to_map([123.0, 456.0], VIEW);
        let s = c.map_to_screen(m, VIEW);
        assert!((s[0] - 123.0).abs() < 1e-3 && (s[1] - 456.0).abs() < 1e-3);
    }

    #[test]
    fn zoom_keeps_anchor_fixed() {
        let mut c = Camera::new(2000.0, 1000.0);
        let anchor = [100.0, 500.0];
        let before = c.screen_to_map(anchor, VIEW);
        c.zoom_at(3.0, anchor, VIEW);
        let after = c.screen_to_map(anchor, VIEW);
        assert!((before[0] - after[0]).abs() < 1e-3 && (before[1] - after[1]).abs() < 1e-3);
        assert_eq!(c.zoom, 3.0);
    }

    #[test]
    fn zoom_is_clamped() {
        let mut c = Camera::new(2000.0, 1000.0);
        c.zoom_at(1000.0, [0.0, 0.0], VIEW);
        assert_eq!(c.zoom, MAX_ZOOM);
        c.zoom_at(1e-6, [0.0, 0.0], VIEW);
        assert_eq!(c.zoom, c.fit_zoom(VIEW) * 0.5);
    }
}
