//! Armies, routes, battles and sieges drawn over the map with egui.

use super::camera::Camera;
use super::data::MapData;
use super::modes::display_color;
use crate::game::Game;
use eframe::egui::{self, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind};
use sim::ids::{ArmyId, ProvinceId};
use std::collections::BTreeMap;

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Draws all overlays and returns clickable army counters.
pub fn draw(
    painter: &Painter,
    rect: Rect,
    cam: &Camera,
    map: &MapData,
    game: &Game,
) -> Vec<(Rect, ArmyId)> {
    let view = [rect.width(), rect.height()];
    let defs = &game.sim.defs;
    let w = &game.sim.world;
    let anchor = |p: ProvinceId| -> Pos2 {
        let id = defs.province(p).map_id;
        let m = map.province(id).map(|i| i.label).unwrap_or([0.0, 0.0]);
        let s = cam.map_to_screen(m, view);
        rect.min + egui::vec2(s[0], s[1])
    };
    let mut hits = Vec::new();

    // Routes (under the counters).
    for a in w.armies.values() {
        if a.path.is_empty() {
            continue;
        }
        let mine = Some(a.owner) == game.player;
        let selected = game.sel_army == Some(a.id);
        if !mine && !selected && !a.retreating {
            continue;
        }
        let mut pts = vec![anchor(a.location)];
        pts.extend(a.path.iter().map(|&p| anchor(p)));
        let color = if a.retreating {
            Color32::from_rgba_unmultiplied(200, 200, 200, 120)
        } else if selected {
            Color32::from_rgb(255, 226, 140)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 150)
        };
        for seg in pts.windows(2) {
            painter.extend(egui::Shape::dashed_line(
                &[seg[0], seg[1]],
                Stroke::new(2.0, color),
                6.0,
                4.0,
            ));
        }
        if let Some(&end) = pts.last() {
            painter.circle_filled(end, 4.0, color);
        }
    }

    // Battles and sieges.
    for b in &w.battles {
        let p = anchor(b.province) + egui::vec2(0.0, -22.0);
        painter.circle_filled(p, 11.0, Color32::from_rgba_unmultiplied(140, 32, 28, 230));
        painter.circle_stroke(p, 11.0, Stroke::new(1.5, Color32::from_rgb(201, 168, 106)));
        // Crossed swords, drawn.
        let k = 5.5;
        let st = Stroke::new(2.0, Color32::WHITE);
        painter.line_segment([p + egui::vec2(-k, -k), p + egui::vec2(k, k)], st);
        painter.line_segment([p + egui::vec2(k, -k), p + egui::vec2(-k, k)], st);
    }
    for (i, prov) in w.provinces.iter().enumerate() {
        let Some(s) = &prov.siege else { continue };
        let p = anchor(ProvinceId(i as u16)) + egui::vec2(0.0, -20.0);
        let need = if prov.fort == 0 {
            defs.defines.military.occupy_days as f64
        } else {
            defs.defines.military.siege_threshold
        };
        let done = if prov.fort == 0 {
            s.days as f64
        } else {
            s.progress
        };
        let frac = (done / need).clamp(0.0, 1.0) as f32;
        let bar = Rect::from_center_size(p, egui::vec2(30.0, 5.0));
        painter.rect_filled(
            bar,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(0, 0, 0, 160),
        );
        let mut fill = bar;
        fill.set_width(bar.width() * frac);
        painter.rect_filled(fill, CornerRadius::same(2), c32(display_color(game, s.by)));
    }

    // Army counters, stacked per province.
    let mut by_loc: BTreeMap<ProvinceId, Vec<&sim::state::Army>> = BTreeMap::new();
    for a in w.armies.values() {
        by_loc.entry(a.location).or_default().push(a);
    }
    let max_morale = defs.defines.military.max_morale;
    for (loc, armies) in by_loc {
        let base = anchor(loc);
        if !rect.expand(40.0).contains(base) {
            continue;
        }
        for (i, a) in armies.iter().enumerate() {
            // Moving armies slide along their current step.
            let mut pos = base;
            if let Some(&next) = a.path.first() {
                let t = if a.step_days > 0 {
                    a.progress as f32 / a.step_days as f32
                } else {
                    0.0
                };
                pos = base + (anchor(next) - base) * t;
            }
            let center = pos + egui::vec2(0.0, i as f32 * 21.0);
            let r = Rect::from_center_size(center, egui::vec2(46.0, 18.0));
            let color = display_color(game, a.owner);
            let selected = game.sel_army == Some(a.id);
            let mine = Some(a.owner) == game.player;
            let gold = Color32::from_rgb(201, 168, 106);
            // Drop shadow, navy plate, country-colored flag on the left.
            painter.rect_filled(
                r.translate(egui::vec2(0.0, 2.0)).expand(1.0),
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(0, 0, 0, 110),
            );
            painter.rect_filled(r, CornerRadius::same(3), Color32::from_rgb(20, 31, 49));
            let flag = Rect::from_min_size(r.min, egui::vec2(10.0, r.height()));
            painter.rect_filled(
                flag,
                CornerRadius {
                    nw: 3,
                    sw: 3,
                    ne: 0,
                    se: 0,
                },
                c32(color),
            );
            let stroke = if selected {
                Stroke::new(2.0, Color32::from_rgb(255, 226, 140))
            } else if mine {
                Stroke::new(1.0, gold)
            } else {
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(160, 150, 130, 140))
            };
            painter.rect_stroke(r, CornerRadius::same(3), stroke, StrokeKind::Outside);
            let men = a.men();
            let label = if men >= 10.0 {
                format!("{men:.0}k")
            } else {
                format!("{men:.1}k")
            };
            painter.text(
                egui::pos2(
                    r.left() + 10.0 + (r.width() - 10.0) * 0.5,
                    r.center().y - 1.0,
                ),
                Align2::CENTER_CENTER,
                label,
                crate::theme::serif(12.5),
                Color32::from_rgb(240, 230, 208),
            );
            // Morale bar.
            let frac = (a.morale / max_morale).clamp(0.0, 1.0) as f32;
            let bar = Rect::from_min_size(
                egui::pos2(r.left() + 12.0, r.bottom() - 3.0),
                egui::vec2((r.width() - 14.0) * frac, 2.0),
            );
            painter.rect_filled(bar, CornerRadius::ZERO, Color32::from_rgb(140, 196, 120));
            if a.retreating {
                painter.text(
                    r.right_center() + egui::vec2(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    "retreating",
                    crate::theme::serif(11.5),
                    Color32::from_rgb(230, 200, 190),
                );
            }
            hits.push((r, a.id));
        }
    }
    hits
}
