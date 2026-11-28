//! Country and province name labels drawn with egui on top of the map.
//!
//! Country names are placed first; province names are then placed greedily
//! (largest provinces first) wherever they do not collide with anything already drawn.

use super::camera::Camera;
use super::data::MapData;
use super::dynamic::CountryLabel;
use super::modes::luminance;
use eframe::egui::{self, text::LayoutJob, Align2, Color32, Painter, Pos2, Rect, TextFormat};
use eframe::epaint::TextShape;
use std::sync::Arc;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Dark text on light fills, light text on dark fills; returns (text, halo).
fn contrast(fill: [u8; 3], alpha: f32) -> (Color32, Color32) {
    // Ink on light paper, chalk on dark: warm tones to match the painted map.
    if luminance(fill) > 0.2 {
        (
            Color32::from_rgba_unmultiplied(38, 28, 22, (215.0 * alpha) as u8),
            Color32::from_rgba_unmultiplied(250, 240, 218, (55.0 * alpha) as u8),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(246, 238, 220, (235.0 * alpha) as u8),
            Color32::from_rgba_unmultiplied(16, 20, 30, (95.0 * alpha) as u8),
        )
    }
}

fn job(text: &str, size: f32, spacing: f32) -> LayoutJob {
    LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: crate::theme::display(size),
            color: Color32::PLACEHOLDER,
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    )
}

/// Axis-aligned bounds of a galley of `size` rotated by `angle` around `center`.
fn rotated_bounds(center: Pos2, size: egui::Vec2, angle: f32) -> Rect {
    let (s, c) = angle.sin_cos();
    let hw = 0.5 * (size.x * c.abs() + size.y * s.abs());
    let hh = 0.5 * (size.x * s.abs() + size.y * c.abs());
    Rect::from_center_size(center, egui::vec2(2.0 * hw, 2.0 * hh))
}

fn draw(
    painter: &Painter,
    center: Pos2,
    galley: Arc<egui::Galley>,
    angle: f32,
    color: Color32,
    halo: Color32,
) {
    let pos = center - galley.rect.size() * 0.5;
    for d in [
        egui::vec2(-0.8, 0.0),
        egui::vec2(0.8, 0.0),
        egui::vec2(0.0, -0.8),
        egui::vec2(0.0, 0.8),
    ] {
        let mut s = TextShape::new(pos + d, galley.clone(), halo)
            .with_angle_and_anchor(angle, Align2::CENTER_CENTER);
        s.override_text_color = Some(halo);
        painter.add(s);
    }
    painter.add(
        TextShape::new(pos, galley, color).with_angle_and_anchor(angle, Align2::CENTER_CENTER),
    );
}

/// Draws country names (uppercase, letter-spaced, along each country's main axis,
/// sized to fit its largest piece), then province names where they fit.
/// `fill_of(map_id)` gives the current fill color under a province label.
pub fn draw_labels(
    painter: &Painter,
    rect: Rect,
    cam: &Camera,
    map: &MapData,
    countries: &[CountryLabel],
    fill_of: &dyn Fn(u16) -> [u8; 3],
) {
    let view = [rect.width(), rect.height()];
    let to_screen = |m: [f32; 2]| {
        let s = cam.map_to_screen(m, view);
        rect.min + egui::vec2(s[0], s[1])
    };
    let mut taken: Vec<Rect> = Vec::new();

    for c in countries {
        if c.len <= 0.0 {
            continue;
        }
        let center = to_screen(c.pos);
        if !rect.expand(300.0).contains(center) {
            continue;
        }
        let text = c.name.to_uppercase();
        // Measure at a reference size, then scale to fit the country's axis length.
        const REF: f32 = 20.0;
        let probe = painter.layout_job(job(&text, REF, REF * 0.30));
        let fit_len = c.len * cam.zoom * 0.9 / probe.rect.width() * REF;
        let fit_thick = 2.0 * c.r * cam.zoom * 0.62;
        let size = fit_len.min(fit_thick).min(48.0);
        let alpha = smoothstep(8.5, 12.0, size);
        if alpha <= 0.0 {
            continue;
        }
        let galley = painter.layout_job(job(&text, size, size * 0.30));
        taken.push(rotated_bounds(center, galley.rect.size(), c.angle));
        let (color, halo) = contrast(c.color, alpha);
        draw(painter, center, galley, c.angle, color, halo);
    }

    // Province names: only once zoomed in a little, biggest provinces first.
    let gate = smoothstep(0.5, 0.75, cam.zoom);
    if gate <= 0.0 {
        return;
    }
    let mut order: Vec<_> = map.provinces.iter().flatten().collect();
    order.sort_by(|a, b| {
        b.label_r
            .partial_cmp(&a.label_r)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for p in order {
        let r_pt = p.label_r * cam.zoom;
        let size = (r_pt * 0.42).min(13.0);
        let alpha = smoothstep(9.0, 11.0, size) * gate;
        if alpha <= 0.0 {
            continue;
        }
        let center = to_screen(p.label);
        if !rect.expand(60.0).contains(center) {
            continue;
        }
        let galley = painter.layout_job(job(&p.name, size, 0.0));
        if galley.rect.width() > 2.6 * r_pt {
            continue;
        }
        // Leave room for army counters drawn at the label point.
        let bounds =
            Rect::from_center_size(center + egui::vec2(0.0, 12.0), galley.rect.size()).expand(3.0);
        if taken.iter().any(|t| t.intersects(bounds)) {
            continue;
        }
        taken.push(bounds);
        let (color, halo) = contrast(fill_of(p.id), alpha * 0.85);
        draw(painter, bounds.center(), galley, 0.0, color, halo);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_bounds_grow_with_angle() {
        let c = Pos2::new(0.0, 0.0);
        let flat = rotated_bounds(c, egui::vec2(100.0, 10.0), 0.0);
        let tilted = rotated_bounds(c, egui::vec2(100.0, 10.0), 0.5);
        assert!((flat.width() - 100.0).abs() < 1e-3);
        assert!(tilted.height() > flat.height());
    }
}
