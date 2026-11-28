//! Dark UI theme: deep slate panels, teal accent, rounded widgets.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Theme};

pub const ACCENT: Color32 = Color32::from_rgb(70, 190, 172);
pub const PANEL: Color32 = Color32::from_rgb(18, 23, 29);
pub const TEXT_DIM: Color32 = Color32::from_rgb(140, 152, 165);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        let v = &mut style.visuals;
        v.panel_fill = PANEL;
        v.window_fill = Color32::from_rgb(22, 28, 35);
        v.window_stroke = Stroke::new(1.0, Color32::from_rgb(38, 48, 58));
        v.extreme_bg_color = Color32::from_rgb(12, 16, 21);
        v.faint_bg_color = Color32::from_rgb(24, 30, 37);
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = Color32::from_rgb(34, 110, 100);
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.window_corner_radius = CornerRadius::same(8);
        let r = CornerRadius::same(6);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(34, 42, 51));
        v.widgets.inactive.bg_fill = Color32::from_rgb(30, 37, 46);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(30, 37, 46);
        v.widgets.hovered.bg_fill = Color32::from_rgb(39, 49, 59);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(39, 49, 59);
        v.widgets.active.bg_fill = Color32::from_rgb(47, 59, 70);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(47, 59, 70);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
    });
}
