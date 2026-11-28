//! "Cartographer" UI theme: deep navy panels, gilt trim, parchment text and serif type.
//!
//! Serif fonts are loaded at startup, first from `assets/fonts/` in the repository
//! (`serif.ttf`, `display.ttf`; drop OFL fonts such as EB Garamond / Cinzel there),
//! then from common system locations. Without any serif font the default egui fonts are used.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke,
    TextStyle, Theme,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const NAVY_DEEP: Color32 = Color32::from_rgb(13, 22, 36);
pub const PANEL: Color32 = Color32::from_rgb(18, 29, 46);
pub const PANEL_RAISED: Color32 = Color32::from_rgb(26, 40, 61);
pub const GOLD: Color32 = Color32::from_rgb(201, 168, 106);
pub const GOLD_DIM: Color32 = Color32::from_rgb(122, 101, 64);
pub const PARCHMENT: Color32 = Color32::from_rgb(234, 224, 200);
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 156, 160);
pub const GOOD: Color32 = Color32::from_rgb(150, 200, 130);
pub const BAD: Color32 = Color32::from_rgb(222, 120, 100);
pub const WARN: Color32 = Color32::from_rgb(232, 190, 100);
pub const SELECT_FILL: Color32 = Color32::from_rgb(38, 62, 96);

/// Body text family (serif when available).
pub fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("serif".into()))
}

/// Title / map label family (serif display face when available).
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

fn load_first(candidates: &[(PathBuf, u32)]) -> Option<FontData> {
    candidates.iter().find_map(|(p, index)| {
        let bytes = std::fs::read(p).ok()?;
        let mut fd = FontData::from_owned(bytes);
        fd.index = *index;
        Some(fd)
    })
}

fn candidates(root: &Path, repo_file: &str, system: &[(&str, u32)]) -> Vec<(PathBuf, u32)> {
    let mut v = vec![(root.join("assets/fonts").join(repo_file), 0)];
    v.extend(system.iter().map(|(p, i)| (PathBuf::from(p), *i)));
    v
}

fn install_fonts(ctx: &egui::Context) {
    let root = data::find_root();
    let mut fonts = FontDefinitions::default();
    let body = load_first(&candidates(
        &root,
        "serif.ttf",
        &[
            ("/System/Library/Fonts/Supplemental/Baskerville.ttc", 0),
            ("/System/Library/Fonts/Supplemental/Georgia.ttf", 0),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf", 0),
            (
                "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
                0,
            ),
            ("C:\\Windows\\Fonts\\georgia.ttf", 0),
        ],
    ));
    let title = load_first(&candidates(
        &root,
        "display.ttf",
        &[
            ("/System/Library/Fonts/Supplemental/Baskerville.ttc", 0),
            ("/System/Library/Fonts/Supplemental/Georgia.ttf", 0),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf", 0),
            ("C:\\Windows\\Fonts\\georgia.ttf", 0),
        ],
    ));
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, data) in [("serif", body), ("display", title)] {
        let mut list = Vec::new();
        if let Some(fd) = data {
            fonts.font_data.insert(family.to_owned(), Arc::new(fd));
            list.push(family.to_owned());
        }
        list.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    // Serif for all proportional text; the egui defaults remain as glyph fallbacks.
    if fonts.font_data.contains_key("serif") {
        let prop = fonts.families.entry(FontFamily::Proportional).or_default();
        prop.insert(0, "serif".to_owned());
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Heading, display(21.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
        let v = &mut style.visuals;
        v.override_text_color = None;
        v.panel_fill = PANEL;
        v.window_fill = Color32::from_rgb(20, 32, 50);
        v.window_stroke = Stroke::new(1.0, GOLD_DIM);
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(140),
        };
        v.popup_shadow = Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(120),
        };
        v.extreme_bg_color = NAVY_DEEP;
        v.faint_bg_color = Color32::from_rgb(23, 36, 55);
        v.code_bg_color = NAVY_DEEP;
        v.hyperlink_color = GOLD;
        v.warn_fg_color = WARN;
        v.error_fg_color = BAD;
        v.selection.bg_fill = SELECT_FILL;
        v.selection.stroke = Stroke::new(1.0, GOLD);
        v.window_corner_radius = CornerRadius::same(6);
        v.menu_corner_radius = CornerRadius::same(4);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.6 };
        let r = CornerRadius::same(4);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_fill = PANEL;
        v.widgets.noninteractive.weak_bg_fill = PANEL;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(52, 60, 70));
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, PARCHMENT);

        v.widgets.inactive.bg_fill = PANEL_RAISED;
        v.widgets.inactive.weak_bg_fill = PANEL_RAISED;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(64, 70, 72));
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, PARCHMENT);

        v.widgets.hovered.bg_fill = Color32::from_rgb(36, 54, 80);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(36, 54, 80);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, GOLD);
        v.widgets.hovered.fg_stroke = Stroke::new(1.5, Color32::from_rgb(250, 242, 222));

        v.widgets.active.bg_fill = Color32::from_rgb(46, 68, 100);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(46, 68, 100);
        v.widgets.active.bg_stroke = Stroke::new(1.0, GOLD);
        v.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);

        v.widgets.open.bg_fill = PANEL_RAISED;
        v.widgets.open.weak_bg_fill = PANEL_RAISED;
        v.widgets.open.bg_stroke = Stroke::new(1.0, GOLD_DIM);

        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.window_margin = egui::Margin::same(14);
        style.spacing.interact_size.y = 24.0;
    });
}

/// Paints a gilt double rule (bright line, then a fainter one `gap` below).
pub fn gilt_rule(painter: &egui::Painter, x: impl Into<egui::Rangef> + Copy, y: f32, gap: f32) {
    painter.hline(x, y, Stroke::new(1.0, GOLD));
    painter.hline(x, y + gap, Stroke::new(1.0, GOLD_DIM.gamma_multiply(0.7)));
}

/// A small gilt diamond ornament.
pub fn diamond(painter: &egui::Painter, c: egui::Pos2, r: f32) {
    let pts = vec![
        c + egui::vec2(0.0, -r),
        c + egui::vec2(r, 0.0),
        c + egui::vec2(0.0, r),
        c + egui::vec2(-r, 0.0),
    ];
    painter.add(egui::Shape::convex_polygon(pts, GOLD, Stroke::NONE));
}
