//! Game UI: top bar, side panel tabs, and windows (peace, requests, AI inspector,
//! start screen, saves, event log).

use crate::game::{Game, SPEEDS};
use crate::map::modes::{display_color, MapMode};
use crate::theme::{
    self, display, serif, BAD, GOLD, GOLD_DIM, GOOD, PANEL_RAISED, PARCHMENT, SELECT_FILL,
    TEXT_DIM, WARN,
};
use eframe::egui::{self, Color32, RichText, Sense};
use sim::commands::Command;
use sim::defs::UnitKind;
use sim::ids::{CountryId, ProvinceId, WarId};
use sim::state::{PeaceOffer, PendingKind};
use sim::{rules, war};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Province,
    Army,
    Realm,
    Diplomacy,
    Wars,
}

pub struct PeaceDraft {
    pub war: WarId,
    pub to: CountryId,
    pub concede: bool,
    pub provinces: BTreeSet<ProvinceId>,
    pub gold: f64,
}

pub struct UiState {
    pub tab: Tab,
    pub peace: Option<PeaceDraft>,
    pub inspector: bool,
    pub inspector_country: Option<CountryId>,
    pub saves_open: bool,
    pub start_open: bool,
    pub log_expanded: bool,
    pub save_dir: PathBuf,
    /// Set when a save was loaded: the app replaces its `Game`.
    pub loaded: Option<sim::Sim>,
    pub center_on: Option<ProvinceId>,
}

impl UiState {
    pub fn new(start_open: bool) -> Self {
        let save_dir = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support/AgeOfPowers/saves"))
            .unwrap_or_else(|| PathBuf::from("saves"));
        UiState {
            tab: Tab::Province,
            peace: None,
            inspector: false,
            inspector_country: None,
            saves_open: false,
            start_open,
            log_expanded: false,
            save_dir,
            loaded: None,
            center_on: None,
        }
    }
}

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn chip(ui: &mut egui::Ui, color: [u8; 3], r: f32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(r * 2.0 + 2.0, r * 2.0 + 2.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), r, c32(color));
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let r = ui.label(
            RichText::new(text.to_uppercase())
                .font(display(12.5))
                .color(GOLD)
                .extra_letter_spacing(1.6),
        );
        let y = r.rect.center().y;
        let x0 = r.rect.right() + 8.0;
        let x1 = ui.max_rect().right();
        if x1 > x0 {
            ui.painter().hline(
                x0..=x1,
                y,
                egui::Stroke::new(1.0, GOLD_DIM.gamma_multiply(0.6)),
            );
        }
    });
    ui.add_space(2.0);
}

/// A large serif title, e.g. a province or country name.
fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(display(25.0)).color(PARCHMENT));
}

/// A tab in the gilt style: framed and filled when selected, plain text otherwise.
fn tab(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    size: f32,
    width: Option<f32>,
) -> egui::Response {
    let color = if selected { PARCHMENT } else { TEXT_DIM };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), serif(size), color);
    let w = width.unwrap_or(galley.size().x + 24.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, size + 12.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 3, SELECT_FILL);
        p.rect_stroke(
            rect.shrink(0.5),
            3,
            egui::Stroke::new(1.0, GOLD),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 3, Color32::from_rgba_unmultiplied(60, 80, 110, 70));
    }
    let text_color = if resp.hovered() && !selected {
        PARCHMENT
    } else {
        color
    };
    p.galley_with_override_text_color(rect.center() - galley.size() * 0.5, galley, text_color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A dim small-caps caption stacked above a value, used in the top bar.
fn stat(ui: &mut egui::Ui, caption: &str, value: RichText, extra: Option<RichText>, tip: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = -1.0;
        ui.label(
            RichText::new(caption.to_uppercase())
                .size(9.5)
                .extra_letter_spacing(1.0)
                .color(GOLD_DIM.linear_multiply(1.5)),
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(value.size(15.5));
            if let Some(e) = extra {
                ui.label(e.size(12.5));
            }
        });
    })
    .response
    .on_hover_text(tip);
    ui.add_space(8.0);
}

/// Pause / resume button with a drawn icon.
fn pause_button(ui: &mut egui::Ui, paused: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 24.0), Sense::click());
    let p = ui.painter();
    let stroke = if resp.hovered() { GOLD } else { GOLD_DIM };
    p.rect_filled(rect, 3, PANEL_RAISED);
    p.rect_stroke(
        rect,
        3,
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    if paused {
        p.add(egui::Shape::convex_polygon(
            vec![
                c + egui::vec2(-4.0, -6.0),
                c + egui::vec2(6.0, 0.0),
                c + egui::vec2(-4.0, 6.0),
            ],
            WARN,
            egui::Stroke::NONE,
        ));
    } else {
        for dx in [-3.5, 3.5] {
            p.rect_filled(
                egui::Rect::from_center_size(c + egui::vec2(dx, 0.0), egui::vec2(3.0, 11.0)),
                1,
                PARCHMENT,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Gilt trim along the bottom of the top bar and the left edge of the side panel.
pub fn chrome(ctx: &egui::Context, top: egui::Rect, side: egui::Rect) {
    let p = ctx.layer_painter(egui::LayerId::background());
    let y = top.bottom() - 4.5;
    theme::gilt_rule(&p, top.x_range(), y, 3.0);
    for x in [top.left() + 250.0, top.center().x, top.right() - 250.0] {
        theme::diamond(&p, egui::pos2(x, y + 1.5), 4.0);
    }
    let x = side.left() + 0.5;
    p.vline(x, side.top()..=side.bottom(), egui::Stroke::new(1.0, GOLD));
    p.vline(
        x + 3.0,
        side.top()..=side.bottom(),
        egui::Stroke::new(1.0, GOLD_DIM.gamma_multiply(0.7)),
    );
}

/// A faint compass rose in the map's upper-left corner.
pub fn compass(painter: &egui::Painter, rect: egui::Rect) {
    let c = rect.left_top() + egui::vec2(96.0, 92.0);
    let ink = Color32::from_rgba_unmultiplied(196, 170, 120, 120);
    let faint = Color32::from_rgba_unmultiplied(196, 170, 120, 60);
    painter.circle_stroke(c, 34.0, egui::Stroke::new(1.0, faint));
    painter.circle_stroke(c, 30.0, egui::Stroke::new(0.8, faint));
    for i in 0..16 {
        let a = i as f32 * std::f32::consts::TAU / 16.0;
        let len = if i % 4 == 0 {
            62.0
        } else if i % 2 == 0 {
            40.0
        } else {
            26.0
        };
        let w = if i % 4 == 0 { 6.0 } else { 4.0 };
        let dir = egui::vec2(a.sin(), -a.cos());
        let n = egui::vec2(-dir.y, dir.x);
        let tip = c + dir * len;
        // Each point is two half-blades: one lit, one shaded.
        painter.add(egui::Shape::convex_polygon(
            vec![c, c + n * w, tip],
            if i % 4 == 0 { ink } else { faint },
            egui::Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![c, tip, c - n * w],
            Color32::from_rgba_unmultiplied(20, 30, 45, if i % 4 == 0 { 110 } else { 50 }),
            egui::Stroke::new(0.6, faint),
        ));
    }
    painter.circle_filled(c, 2.5, ink);
    painter.text(
        c + egui::vec2(0.0, -72.0),
        egui::Align2::CENTER_CENTER,
        "N",
        display(14.0),
        ink,
    );
}

fn row(ui: &mut egui::Ui, k: &str, v: impl Into<egui::WidgetText>) -> egui::Response {
    ui.label(RichText::new(k).color(TEXT_DIM));
    let r = ui.label(v);
    ui.end_row();
    r
}

/// A button that runs `validate` to decide whether it is enabled (with the reason as tooltip).
fn action(ui: &mut egui::Ui, game: &Game, label: &str, cmd: &Command) -> bool {
    let check = game.player.map_or(Err("observer mode".to_string()), |c| {
        game.sim.validate(c, cmd)
    });
    let resp = ui.add_enabled(check.is_ok(), egui::Button::new(label));
    let resp = match &check {
        Err(e) => resp.on_disabled_hover_text(e),
        Ok(()) => resp,
    };
    resp.clicked()
}

// ---------------------------------------------------------------- top bar

pub fn top_bar(ui: &mut egui::Ui, game: &mut Game, st: &mut UiState, mode: &mut MapMode, fps: f32) {
    ui.horizontal_centered(|ui| {
        ui.label(
            RichText::new("Age of Powers")
                .font(display(23.0))
                .color(GOLD),
        );
        ui.add_space(14.0);
        match game.player {
            Some(c) => {
                chip(ui, game.sim.defs.country(c).color, 6.0);
                ui.label(
                    RichText::new(&game.sim.defs.country(c).name)
                        .font(display(17.0))
                        .color(PARCHMENT),
                );
            }
            None => {
                ui.label(
                    RichText::new("Observer")
                        .font(display(17.0))
                        .color(PARCHMENT),
                );
            }
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new(game.sim.date().long())
                .font(serif(16.0))
                .color(PARCHMENT),
        );
        ui.add_space(4.0);
        if pause_button(ui, game.paused)
            .on_hover_text("Pause / resume (Space)")
            .clicked()
        {
            game.paused = !game.paused;
        }
        for i in 0..SPEEDS.len() {
            let on = game.speed >= i;
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(8.0, 18.0), Sense::click());
            let h = 5.0 + 2.6 * i as f32;
            let bar = egui::Rect::from_min_size(
                egui::pos2(rect.center().x - 2.5, rect.bottom() - 2.0 - h),
                egui::vec2(5.0, h),
            );
            let col = match (on, game.paused) {
                (true, false) => GOLD,
                (true, true) => GOLD_DIM,
                _ => Color32::from_rgb(52, 62, 76),
            };
            ui.painter().rect_filled(bar, 1.0, col);
            if resp
                .on_hover_text(format!("Speed {} (key {})", i + 1, i + 1))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                game.speed = i;
            }
        }
        ui.add_space(12.0);
        if let Some(c) = game.player {
            let (d, w) = (&*game.sim.defs, &game.sim.world);
            let country = w.country(c);
            let bal = country.ledger.balance();
            let bal_color = if bal >= 0.0 { GOOD } else { BAD };
            stat(
                ui,
                "Treasury",
                RichText::new(format!("{:.0}", country.treasury)).color(PARCHMENT),
                Some(RichText::new(format!("{bal:+.1}")).color(bal_color)),
                "Treasury (crowns) and last month's balance",
            );
            stat(
                ui,
                "Manpower",
                RichText::new(format!(
                    "{:.0}k/{:.0}k",
                    country.manpower,
                    rules::max_manpower(d, w, c)
                ))
                .color(PARCHMENT),
                None,
                "Manpower available / maximum (thousands of men)",
            );
            stat(
                ui,
                "Army",
                RichText::new(format!(
                    "{}/{:.0}",
                    w.regiments_of(c),
                    rules::force_limit(d, w, c)
                ))
                .color(PARCHMENT),
                None,
                "Regiments / force limit (upkeep rises above the limit)",
            );
            let stab = country.stability;
            stat(
                ui,
                "Stability",
                RichText::new(format!("{stab:+}")).color(if stab < 0 { BAD } else { PARCHMENT }),
                None,
                "Stability (-3..+3): affects taxes",
            );
            if country.war_exhaustion > 0.05 {
                stat(
                    ui,
                    "Exhaustion",
                    RichText::new(format!("{:.1}", country.war_exhaustion)).color(WARN),
                    None,
                    "War exhaustion: lowers taxes; makes peace more acceptable",
                );
            }
            let pending = w.pending.iter().filter(|p| p.to == c).count();
            if pending > 0 {
                ui.label(
                    RichText::new(format!(
                        " {pending} request{} ",
                        if pending == 1 { "" } else { "s" }
                    ))
                    .size(13.0)
                    .color(Color32::from_rgb(30, 22, 10))
                    .background_color(WARN),
                )
                .on_hover_text("Answer in the Requests window");
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{fps:>3.0} fps"))
                    .monospace()
                    .size(10.5)
                    .color(TEXT_DIM.gamma_multiply(0.7)),
            );
            ui.add_space(4.0);
            if tab(ui, st.saves_open, "Saves", 14.0, None).clicked() {
                st.saves_open = !st.saves_open;
            }
            if tab(ui, st.inspector, "AI", 14.0, None)
                .on_hover_text("AI inspector (F9)")
                .clicked()
            {
                st.inspector = !st.inspector;
            }
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(1.0, 22.0), Sense::hover());
            ui.painter()
                .vline(r.center().x, r.y_range(), egui::Stroke::new(1.0, GOLD_DIM));
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, m) in MapMode::ALL.into_iter().enumerate().rev() {
                if tab(ui, *mode == m, m.label(), 15.0, None)
                    .on_hover_text(format!("F{}", i + 1))
                    .clicked()
                {
                    *mode = m;
                }
            }
        });
    });
}

// ---------------------------------------------------------------- side panel

pub fn side_panel(ui: &mut egui::Ui, game: &mut Game, st: &mut UiState) {
    ui.add_space(4.0);
    let tabs = [
        (Tab::Province, "Province"),
        (Tab::Army, "Army"),
        (Tab::Realm, "Realm"),
        (Tab::Diplomacy, "Diplomacy"),
        (Tab::Wars, "Wars"),
    ];
    // Share the width in proportion to each label's length.
    let size = 14.0;
    let widths: Vec<f32> = tabs
        .iter()
        .map(|(_, l)| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), serif(size), PARCHMENT)
                .size()
                .x
        })
        .collect();
    let avail = ui.available_width();
    let pad = ((avail - widths.iter().sum::<f32>()) / tabs.len() as f32).max(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for ((t, label), w) in tabs.into_iter().zip(widths) {
            if tab(ui, st.tab == t, label, size, Some(w + pad)).clicked() {
                st.tab = t;
            }
        }
    });
    ui.add_space(6.0);
    let y = ui.cursor().top();
    theme::gilt_rule(ui.painter(), ui.max_rect().x_range(), y, 3.0);
    ui.add_space(10.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| match st.tab {
            Tab::Province => province_tab(ui, game, st),
            Tab::Army => army_tab(ui, game, st),
            Tab::Realm => realm_tab(ui, game),
            Tab::Diplomacy => diplomacy_tab(ui, game),
            Tab::Wars => wars_tab(ui, game, st),
        });
}

fn province_tab(ui: &mut egui::Ui, game: &mut Game, st: &mut UiState) {
    let Some(p) = game.sel_province else {
        ui.label(RichText::new("Click a province on the map.").color(TEXT_DIM));
        ui.add_space(8.0);
        heading(ui, "Controls");
        for (k, v) in [
            ("Left-click", "Select province / army"),
            ("Right-click", "Move selected army"),
            ("Space, 1-5", "Pause, speed"),
            ("Drag / WASD / wheel", "Pan and zoom"),
            ("F1-F4", "Map modes"),
            ("F9", "AI inspector"),
        ] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(k).color(PARCHMENT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(v).color(TEXT_DIM));
                });
            });
        }
        return;
    };
    let defs = game.sim.defs.clone();
    let pd = defs.province(p);
    let w = &game.sim.world;
    let prov = w.province(p).clone();
    title(ui, &pd.name);
    if let Some(o) = prov.owner {
        ui.horizontal(|ui| {
            chip(ui, display_color(game, o), 5.5);
            ui.label(RichText::new(&defs.country(o).name).color(PARCHMENT));
            if !w.country(o).active {
                ui.label(
                    RichText::new("not in this scenario")
                        .size(10.0)
                        .color(TEXT_DIM),
                );
            }
        });
        if let Some(ctl) = prov.controller.filter(|&c| c != o) {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Occupied by").color(Color32::from_rgb(230, 150, 120)));
                chip(ui, display_color(game, ctl), 5.0);
                ui.label(&defs.country(ctl).name);
            });
        }
    }
    ui.add_space(6.0);
    egui::Grid::new("prov")
        .num_columns(2)
        .spacing([16.0, 5.0])
        .show(ui, |ui| {
            row(ui, "Population", format!("≈ {:.0}k", prov.pop_k))
                .on_hover_text("Estimated from 1750 country totals (confidence C)");
            row(ui, "Trade good", prov.good.key());
            row(ui, "Terrain", pd.terrain.key());
            row(
                ui,
                "Fort",
                if prov.fort == 0 {
                    "none".to_string()
                } else {
                    format!("level {}", prov.fort)
                },
            );
            row(
                ui,
                "Production",
                format!("{:.1} / month", rules::province_production(&defs, w, p)),
            );
            if let Some(c) = game.player {
                row(
                    ui,
                    "Supply limit",
                    format!("{:.0}k men", rules::supply_limit(&defs, w, c, p)),
                );
            }
            if prov.devastation > 0.01 {
                row(
                    ui,
                    "Devastation",
                    format!("{:.0}%", prov.devastation * 100.0),
                );
            }
            if let Some(s) = &prov.siege {
                let what = if prov.fort == 0 {
                    format!(
                        "occupation {}/{} days",
                        s.days, defs.defines.military.occupy_days
                    )
                } else {
                    format!(
                        "siege {:.0}/{:.0}",
                        s.progress, defs.defines.military.siege_threshold
                    )
                };
                row(
                    ui,
                    "Under siege",
                    format!("by {}: {what}", defs.country(s.by).tag),
                );
            }
            let claims: Vec<String> = w
                .claims
                .iter()
                .filter(|((_, q), until)| *q == p && **until > w.date)
                .map(|((c, _), _)| defs.country(*c).tag.clone())
                .collect();
            if !claims.is_empty() {
                row(ui, "Claimed by", claims.join(", "));
            }
        });

    let Some(me) = game.player else { return };
    let owner = prov.owner;
    if owner == Some(me) {
        heading(ui, "Recruit");
        for kind in UnitKind::ALL {
            let u = defs.unit(kind);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{:<10}", kind.key())).monospace());
                for n in [1u32, 5] {
                    let cmd = Command::Recruit {
                        province: p,
                        kind,
                        count: n,
                    };
                    if action(
                        ui,
                        game,
                        &format!("+{n}  ({:.0}c)", u.cost * n as f64),
                        &cmd,
                    ) {
                        game.command(cmd);
                    }
                }
                ui.label(
                    RichText::new(format!("{} days", u.days))
                        .size(10.0)
                        .color(TEXT_DIM),
                );
            });
        }
        let queued: Vec<String> = game
            .sim
            .world
            .recruits
            .iter()
            .filter(|r| r.province == p && r.country == me)
            .map(|r| format!("{} {} → {}", r.count, r.kind.key(), r.done))
            .collect();
        for q in queued {
            ui.label(RichText::new(q).size(11.0).color(TEXT_DIM));
        }
    } else if let Some(o) = owner.filter(|&o| game.sim.world.country(o).active) {
        heading(ui, "Actions");
        let fab = Command::FabricateClaim { province: p };
        if action(
            ui,
            game,
            &format!(
                "Fabricate claim ({:.0}c, 180 days)",
                defs.defines.war.claim_cost
            ),
            &fab,
        ) {
            game.command(fab);
        }
        let claim = war::has_claim(&game.sim.world, me, p);
        let label = if claim {
            format!("Declare war on {} (claim)", defs.country(o).name)
        } else {
            format!(
                "Declare war on {} (no casus belli: -{} stability)",
                defs.country(o).name,
                defs.defines.war.no_cb_stability_cost
            )
        };
        let dw = Command::DeclareWar { goal: p };
        if action(ui, game, &label, &dw) {
            game.command(dw);
            st.tab = Tab::Wars;
        }
    }
}

fn army_tab(ui: &mut egui::Ui, game: &mut Game, st: &mut UiState) {
    let defs = game.sim.defs.clone();
    if let Some(id) = game.sel_army {
        if let Some(a) = game.sim.world.armies.get(&id).cloned() {
            title(ui, &a.name);
            ui.horizontal(|ui| {
                chip(ui, display_color(game, a.owner), 5.0);
                ui.label(&defs.country(a.owner).name);
            });
            let comp = rules::composition(&a);
            egui::Grid::new("army")
                .num_columns(2)
                .spacing([16.0, 5.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Strength",
                        format!("{:.1}k men in {} regiments", a.men(), a.regiments.len()),
                    );
                    row(
                        ui,
                        "Composition",
                        format!("{} inf · {} cav · {} art", comp[0], comp[1], comp[2]),
                    );
                    row(
                        ui,
                        "Morale",
                        format!("{:.2} / {:.2}", a.morale, defs.defines.military.max_morale),
                    );
                    row(ui, "Location", defs.province(a.location).name.clone());
                    if let Some(&dest) = a.path.last() {
                        let days =
                            rules::path_days(&defs, a.location, &a.path).saturating_sub(a.progress);
                        row(
                            ui,
                            "Marching to",
                            format!("{} (~{days} days)", defs.province(dest).name),
                        );
                    }
                    if a.retreating {
                        row(ui, "Status", "retreating");
                    }
                    if game.sim.world.in_battle(id) {
                        row(ui, "Status", RichText::new("in battle").color(BAD));
                    }
                });
            if Some(a.owner) == game.player {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, cmd) in [
                        ("Stop", Command::StopArmy { army: id }),
                        ("Split", Command::SplitArmy { army: id }),
                        (
                            "Merge here",
                            Command::MergeArmies {
                                province: a.location,
                            },
                        ),
                        ("Disband", Command::DisbandArmy { army: id }),
                    ] {
                        if action(ui, game, label, &cmd) {
                            game.command(cmd);
                        }
                    }
                });
                ui.label(
                    RichText::new("Right-click a province to march there.")
                        .size(11.0)
                        .color(TEXT_DIM),
                );
            }
        } else {
            game.sel_army = None;
        }
    }
    if let Some(me) = game.player {
        heading(ui, "Your armies");
        let mut armies: Vec<_> = game
            .sim
            .world
            .armies_of(me)
            .map(|a| (a.id, a.name.clone(), a.men(), a.location))
            .collect();
        armies.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        for (id, name, men, loc) in armies {
            let label = format!("{name} · {men:.0}k · {}", defs.province(loc).name);
            if ui
                .selectable_label(game.sel_army == Some(id), label)
                .clicked()
            {
                game.sel_army = Some(id);
                st.center_on = Some(loc);
            }
        }
    }
}

fn realm_tab(ui: &mut egui::Ui, game: &mut Game) {
    let Some(me) = game.player else {
        ui.label(RichText::new("Observer mode.").color(TEXT_DIM));
        return;
    };
    let defs = game.sim.defs.clone();
    let w = &game.sim.world;
    let country = w.country(me).clone();
    title(ui, &defs.country(me).name);
    heading(ui, "Budget (last month)");
    let l = &country.ledger;
    egui::Grid::new("ledger")
        .num_columns(2)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            row(
                ui,
                "Taxes",
                RichText::new(format!("+{:.1}", l.tax)).color(GOOD),
            );
            row(ui, "Army upkeep", format!("-{:.1}", l.army_upkeep.abs()));
            row(ui, "Administration", format!("-{:.1}", l.admin.abs()));
            row(ui, "Interest", format!("-{:.1}", l.interest.abs()));
            row(
                ui,
                "Balance",
                RichText::new(format!("{:+.1}", l.balance())).strong(),
            );
        });
    heading(ui, "Tax rate");
    ui.horizontal(|ui| {
        for (lvl, name) in [(0u8, "Low"), (1, "Normal"), (2, "High")] {
            if tab(ui, country.tax_level == lvl, name, 14.0, None).clicked()
                && country.tax_level != lvl
            {
                game.command(Command::SetTax { level: lvl });
            }
        }
    });
    heading(ui, "Army maintenance");
    let mut m = country.maintenance;
    let pct = format!("{:.0}%", m * 100.0);
    let resp = ui.add(
        egui::Slider::new(&mut m, 0.5..=1.0)
            .show_value(false)
            .text(pct),
    );
    ui.label(
        RichText::new("Lower maintenance saves money but lowers morale and discipline.")
            .size(11.0)
            .color(TEXT_DIM),
    );
    if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
        game.command(Command::SetMaintenance {
            value: (m * 20.0).round() / 20.0,
        });
    }
    heading(ui, "Loans");
    let w = &game.sim.world;
    for l in &w.country(me).loans {
        ui.label(format!("{:.0} crowns at {:.0}%", l.amount, l.rate * 100.0));
    }
    let (size, rate) = rules::next_loan(&defs, w, me);
    ui.horizontal(|ui| {
        if action(
            ui,
            game,
            &format!("Take loan ({size:.0} at {:.0}%)", rate * 100.0),
            &Command::TakeLoan,
        ) {
            game.command(Command::TakeLoan);
        }
        if action(ui, game, "Repay", &Command::RepayLoan) {
            game.command(Command::RepayLoan);
        }
    });
    let w = &game.sim.world;
    heading(ui, "Military");
    egui::Grid::new("mil")
        .num_columns(2)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            row(
                ui,
                "Regiments",
                format!(
                    "{} (force limit {:.0})",
                    w.regiments_of(me),
                    rules::force_limit(&defs, w, me)
                ),
            );
            row(
                ui,
                "Manpower",
                format!(
                    "{:.1}k / {:.0}k",
                    country.manpower,
                    rules::max_manpower(&defs, w, me)
                ),
            );
            row(ui, "Stability", format!("{:+}", country.stability));
            row(
                ui,
                "War exhaustion",
                format!("{:.1}", country.war_exhaustion),
            );
        });
    let claims: Vec<String> = w
        .claims
        .iter()
        .filter(|((c, _), until)| *c == me && **until > w.date)
        .map(|((_, p), _)| defs.province(*p).name.clone())
        .collect();
    let fabs: Vec<String> = w
        .fabrications
        .iter()
        .filter(|f| f.country == me)
        .map(|f| format!("{} ({})", defs.province(f.province).name, f.done))
        .collect();
    if !claims.is_empty() || !fabs.is_empty() {
        heading(ui, "Claims");
        if !claims.is_empty() {
            ui.label(claims.join(", "));
        }
        if !fabs.is_empty() {
            ui.label(RichText::new(format!("Fabricating: {}", fabs.join(", "))).color(TEXT_DIM));
        }
    }
}

fn diplomacy_tab(ui: &mut egui::Ui, game: &mut Game) {
    let defs = game.sim.defs.clone();
    let me = game.player;
    let others: Vec<CountryId> = (0..defs.countries.len())
        .map(|i| CountryId(i as u16))
        .filter(|&c| {
            Some(c) != me && game.sim.world.country(c).active && game.sim.world.country(c).alive
        })
        .collect();
    for c in others {
        let w = &game.sim.world;
        ui.horizontal(|ui| {
            chip(ui, display_color(game, c), 5.5);
            ui.label(RichText::new(&defs.country(c).name).color(PARCHMENT));
            if let Some(me) = me {
                let op = rules::opinion(&defs, w, c, me).round() + 0.0;
                let terms = rules::opinion_terms(&defs, w, c, me);
                let tip = terms
                    .iter()
                    .map(|(k, v)| format!("{k}: {v:+.0}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let color = if op >= 0.0 { GOOD } else { BAD };
                ui.label(RichText::new(format!("{op:+.0}")).color(color))
                    .on_hover_text(format!("Their opinion of you\n{tip}"));
                let mut badges = Vec::new();
                if w.relations.allied(c, me) {
                    badges.push(("ally", Color32::from_rgb(111, 191, 122)));
                }
                if w.hostile(c, me) {
                    badges.push(("at war", Color32::from_rgb(209, 96, 90)));
                }
                if w.relations.rivals.contains(&(c, me)) || w.relations.rivals.contains(&(me, c)) {
                    badges.push(("rival", Color32::from_rgb(224, 149, 79)));
                }
                if w.relations.truce(c, me).is_some_and(|d| d > w.date) {
                    badges.push(("truce", Color32::from_rgb(138, 160, 184)));
                }
                for (b, col) in badges {
                    ui.label(
                        RichText::new(format!(" {b} "))
                            .size(10.0)
                            .color(Color32::BLACK)
                            .background_color(col),
                    );
                }
            }
        });
        if me.is_some() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                let ally = Command::ProposeAlliance { target: c };
                if action(ui, game, "Propose alliance", &ally) {
                    game.command(ally);
                }
                let brk = Command::BreakAlliance { target: c };
                if game
                    .player
                    .is_some_and(|m| game.sim.world.relations.allied(m, c))
                    && action(ui, game, "Break alliance", &brk)
                {
                    game.command(brk);
                }
            });
        }
        ui.add_space(2.0);
    }
}

fn wars_tab(ui: &mut egui::Ui, game: &mut Game, st: &mut UiState) {
    let defs = game.sim.defs.clone();
    let wars = game.sim.world.wars.clone();
    if wars.is_empty() {
        ui.label(RichText::new("Peace reigns.").color(TEXT_DIM));
    }
    for war in wars {
        let ws = war::war_score(&game.sim.world, &war);
        let mine = game.player.and_then(|p| war.side_of(p));
        egui::Frame::new()
            .fill(PANEL_RAISED)
            .stroke(egui::Stroke::new(1.0, GOLD_DIM.gamma_multiply(0.7)))
            .corner_radius(4)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(&war.name)
                        .font(display(17.0))
                        .color(PARCHMENT),
                );
                ui.label(
                    RichText::new(format!(
                        "for {} · since {}",
                        defs.province(war.goal).name,
                        war.started
                    ))
                    .size(11.0)
                    .color(TEXT_DIM),
                );
                let side = |cs: &[CountryId]| {
                    cs.iter()
                        .map(|&c| defs.country(c).tag.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                ui.label(format!("Attackers: {}", side(&war.attackers)));
                ui.label(format!("Defenders: {}", side(&war.defenders)));
                // War score from the player's side (or attacker side for observers).
                let sign = if mine == Some(1) { -1.0 } else { 1.0 };
                let score = ws.total * sign;
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, 3, Color32::from_rgb(12, 20, 32));
                let mid = rect.center().x;
                let x = mid + rect.width() * 0.5 * (score as f32 / 100.0);
                let bar = egui::Rect::from_min_max(
                    egui::pos2(mid.min(x), rect.top()),
                    egui::pos2(mid.max(x), rect.bottom()),
                );
                let col = if score >= 0.0 {
                    Color32::from_rgb(111, 191, 122)
                } else {
                    Color32::from_rgb(209, 96, 90)
                };
                ui.painter().rect_filled(bar, 3, col);
                ui.label(format!(
                    "War score {:+.0}  (occupation {:+.0}, battles {:+.0}, war goal {:+.0})",
                    score,
                    ws.occupation * sign,
                    ws.battles * sign,
                    ws.goal * sign
                ));
                if let (Some(me), Some(s)) = (game.player, mine) {
                    let enemy_leader = if s == 0 {
                        war.defender_leader()
                    } else {
                        war.attacker_leader()
                    };
                    if ui.button("Negotiate peace…").clicked() {
                        st.peace = Some(PeaceDraft {
                            war: war.id,
                            to: enemy_leader,
                            concede: false,
                            provinces: BTreeSet::new(),
                            gold: 0.0,
                        });
                    }
                    let _ = me;
                }
            });
        ui.add_space(6.0);
    }
}

// ---------------------------------------------------------------- windows

pub fn windows(ctx: &egui::Context, game: &mut Game, st: &mut UiState) {
    peace_window(ctx, game, st);
    pending_window(ctx, game, st);
    inspector_window(ctx, game, st);
    saves_window(ctx, game, st);
    start_window(ctx, game, st);
    log_area(ctx, game, st);
}

fn peace_window(ctx: &egui::Context, game: &mut Game, st: &mut UiState) {
    let Some(draft) = st.peace.as_mut() else {
        return;
    };
    let Some(me) = game.player else { return };
    let defs = game.sim.defs.clone();
    let Some(war) = game.sim.world.war(draft.war).cloned() else {
        st.peace = None;
        return;
    };
    let Some(my_side) = war.side_of(me) else {
        st.peace = None;
        return;
    };
    let mut open = true;
    let mut send = None;
    egui::Window::new(format!("Peace: {}", war.name))
        .open(&mut open)
        .resizable(false)
        .default_width(380.0)
        .show(ctx, |ui| {
            // Who can we negotiate with?
            let enemies: Vec<CountryId> = war.side(1 - my_side).to_vec();
            let i_lead = war.is_leader(me);
            let options: Vec<CountryId> = if i_lead { enemies } else { vec![enemies[0]] };
            egui::ComboBox::from_label("with")
                .selected_text(defs.country(draft.to).name.clone())
                .show_ui(ui, |ui| {
                    for c in options {
                        if ui
                            .selectable_value(&mut draft.to, c, defs.country(c).name.clone())
                            .clicked()
                        {
                            draft.provinces.clear();
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui.radio(!draft.concede, "Demand").clicked() && draft.concede {
                    draft.concede = false;
                    draft.provinces.clear();
                }
                if ui.radio(draft.concede, "Offer concessions").clicked() && !draft.concede {
                    draft.concede = true;
                    draft.provinces.clear();
                }
            });
            let giver = if draft.concede { me } else { draft.to };
            let w = &game.sim.world;
            let mut provs: Vec<ProvinceId> = w.provinces_of(giver).collect();
            provs.sort_by_key(|&p| {
                (
                    w.province(p).controller == Some(giver),
                    defs.province(p).name.clone(),
                )
            });
            ui.label(
                RichText::new(format!(
                    "Provinces of {} (occupied first):",
                    defs.country(giver).name
                ))
                .color(TEXT_DIM),
            );
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .show(ui, |ui| {
                    for p in provs {
                        let mut on = draft.provinces.contains(&p);
                        let occupied = w.province(p).controller != Some(giver);
                        let label = format!(
                            "{}{}  ({:.0}k)",
                            defs.province(p).name,
                            if occupied { "  [occupied]" } else { "" },
                            w.province(p).pop_k
                        );
                        if ui.checkbox(&mut on, label).changed() {
                            if on {
                                draft.provinces.insert(p);
                            } else {
                                draft.provinces.remove(&p);
                            }
                        }
                    }
                });
            let income = w.country(giver).ledger.tax * 12.0;
            ui.add(
                egui::Slider::new(&mut draft.gold, 0.0..=(income * 2.0).max(1.0))
                    .text("gold")
                    .step_by(10.0),
            );
            let offer = PeaceOffer {
                war: war.id,
                from: me,
                to: draft.to,
                concede: draft.concede,
                provinces: draft.provinces.iter().copied().collect(),
                gold: draft.gold,
            };
            let acc = war::evaluate(&defs, w, &offer);
            ui.separator();
            ui.label(
                RichText::new(format!("{}'s view", defs.country(draft.to).name)).color(TEXT_DIM),
            );
            egui::Grid::new("acc").num_columns(2).show(ui, |ui| {
                for (k, v) in acc.terms() {
                    row(ui, k, format!("{v:+.1}"));
                }
                let col = if acc.accepts() { GOOD } else { BAD };
                row(
                    ui,
                    "Acceptance",
                    RichText::new(format!(
                        "{:+.1} — {}",
                        acc.total,
                        if acc.accepts() {
                            "would accept"
                        } else {
                            "would refuse"
                        }
                    ))
                    .color(col)
                    .strong(),
                );
            });
            let label = if offer.is_white() {
                "Offer white peace"
            } else {
                "Send offer"
            };
            if ui.button(label).clicked() {
                send = Some(offer);
            }
        });
    if let Some(o) = send {
        if game.command(Command::OfferPeace(o)) {
            st.peace = None;
        }
    }
    if !open {
        st.peace = None;
    }
}

fn pending_window(ctx: &egui::Context, game: &mut Game, _st: &mut UiState) {
    let Some(me) = game.player else { return };
    let defs = game.sim.defs.clone();
    let items: Vec<_> = game
        .sim
        .world
        .pending
        .iter()
        .filter(|p| p.to == me)
        .cloned()
        .collect();
    if items.is_empty() {
        return;
    }
    let mut respond = None;
    egui::Window::new("Requests")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
        .show(ctx, |ui| {
            for p in items {
                let from = defs.country(p.from).name.clone();
                let text = match &p.kind {
                    PendingKind::AllianceProposal => format!("{from} proposes an alliance."),
                    PendingKind::CallToArms { war } => {
                        let name = game
                            .sim
                            .world
                            .war(*war)
                            .map(|w| w.name.clone())
                            .unwrap_or_default();
                        format!(
                            "{from} calls you to arms in the {name}. Refusing ends the alliance."
                        )
                    }
                    PendingKind::Peace(o) => {
                        let names: Vec<String> = o
                            .provinces
                            .iter()
                            .map(|&q| defs.province(q).name.clone())
                            .collect();
                        let what = if o.is_white() {
                            "a white peace".to_string()
                        } else if o.concede {
                            format!(
                                "to give you {}{}",
                                names.join(", "),
                                if o.gold > 0.0 {
                                    format!(" and {:.0} crowns", o.gold)
                                } else {
                                    String::new()
                                }
                            )
                        } else {
                            format!(
                                "that you cede {}{}",
                                if names.is_empty() {
                                    "nothing".into()
                                } else {
                                    names.join(", ")
                                },
                                if o.gold > 0.0 {
                                    format!(" and pay {:.0} crowns", o.gold)
                                } else {
                                    String::new()
                                }
                            )
                        };
                        format!("{from} proposes {what}.")
                    }
                };
                ui.label(text);
                ui.label(
                    RichText::new(format!("expires {}", p.expires))
                        .size(10.0)
                        .color(TEXT_DIM),
                );
                ui.horizontal(|ui| {
                    if ui.button("Accept").clicked() {
                        respond = Some((p.id, true));
                    }
                    if ui.button("Decline").clicked() {
                        respond = Some((p.id, false));
                    }
                });
                ui.separator();
            }
        });
    if let Some((id, accept)) = respond {
        game.command(Command::Respond {
            pending: id,
            accept,
        });
    }
}

fn inspector_window(ctx: &egui::Context, game: &mut Game, st: &mut UiState) {
    if !st.inspector {
        return;
    }
    let defs = game.sim.defs.clone();
    let mut open = true;
    egui::Window::new("AI inspector")
        .open(&mut open)
        .default_size([520.0, 520.0])
        .show(ctx, |ui| {
            let current = st.inspector_country.unwrap_or(CountryId(0));
            egui::ComboBox::from_label("country")
                .selected_text(defs.country(current).name.clone())
                .show_ui(ui, |ui| {
                    for (i, c) in defs.countries.iter().enumerate() {
                        if c.playable {
                            ui.selectable_value(
                                &mut st.inspector_country,
                                Some(CountryId(i as u16)),
                                c.name.clone(),
                            );
                        }
                    }
                });
            let c = st.inspector_country.unwrap_or(current);
            if Some(c) == game.player {
                ui.label(
                    RichText::new("This is your country; the AI does not decide for it.")
                        .color(TEXT_DIM),
                );
            }
            let Some(records) = game.sim.ai_log.per_country.get(&c) else {
                ui.label(RichText::new("No decisions recorded yet.").color(TEXT_DIM));
                return;
            };
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (i, r) in records.iter().rev().enumerate() {
                        let title = format!("{} [{:?}] {} → {}", r.date, r.layer, r.kind, r.chosen);
                        egui::CollapsingHeader::new(title)
                            .id_salt(("rec", i))
                            .show(ui, |ui| {
                                for o in &r.options {
                                    ui.label(
                                        RichText::new(format!("{:+.1}  {}", o.score, o.label))
                                            .strong(),
                                    );
                                    for (k, v) in &o.terms {
                                        ui.label(
                                            RichText::new(format!("      {k}: {v:+.1}"))
                                                .size(11.0)
                                                .color(TEXT_DIM),
                                        );
                                    }
                                }
                            });
                    }
                });
        });
    if !open {
        st.inspector = false;
    }
}

fn saves_window(ctx: &egui::Context, game: &mut Game, st: &mut UiState) {
    if !st.saves_open {
        return;
    }
    let mut open = true;
    egui::Window::new("Saves").open(&mut open).resizable(false).show(ctx, |ui| {
        ui.label(RichText::new(st.save_dir.display().to_string()).size(10.0).color(TEXT_DIM));
        if ui.button("Save now").clicked() {
            let tag = game.player.map(|c| game.tag(c).to_string()).unwrap_or_else(|| "observer".into());
            let name = format!("{tag}_{}.aopsave", game.sim.date());
            let result = std::fs::create_dir_all(&st.save_dir)
                .map_err(|e| e.to_string())
                .and_then(|_| game.sim.save())
                .and_then(|bytes| std::fs::write(st.save_dir.join(&name), bytes).map_err(|e| e.to_string()));
            match result {
                Ok(()) => game.notify(format!("Saved {name}"), true),
                Err(e) => game.notify(format!("Save failed: {e}"), true),
            }
        }
        ui.separator();
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&st.save_dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "aopsave"))
            .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.0));
        if files.is_empty() {
            ui.label(RichText::new("No saves yet.").color(TEXT_DIM));
        }
        for (_, path) in files.into_iter().take(15) {
            ui.horizontal(|ui| {
                ui.label(path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                if ui.button("Load").clicked() {
                    match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| sim::Sim::load(game.sim.defs.clone(), &b)) {
                        Ok((sim, matches)) => {
                            if !matches {
                                game.notify("This save was made with different data files; results may differ.".into(), true);
                            }
                            st.loaded = Some(sim);
                        }
                        Err(e) => game.notify(format!("Load failed: {e}"), true),
                    }
                }
            });
        }
    });
    if !open {
        st.saves_open = false;
    }
}

fn start_window(ctx: &egui::Context, game: &mut Game, st: &mut UiState) {
    if !st.start_open {
        return;
    }
    let defs = game.sim.defs.clone();
    egui::Window::new("Choose your country — Central Europe, 1750")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(
                RichText::new(
                    "Nine states are simulated in this slice; the rest of the map is scenery.",
                )
                .color(TEXT_DIM),
            );
            ui.add_space(6.0);
            egui::Grid::new("start")
                .num_columns(6)
                .spacing([14.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    for h in [
                        "",
                        "Country",
                        "Provinces",
                        "Population",
                        "Regiments",
                        "Income",
                    ] {
                        ui.label(RichText::new(h).color(TEXT_DIM));
                    }
                    ui.end_row();
                    let mut chosen = None;
                    for (i, cdef) in defs.countries.iter().enumerate() {
                        if !cdef.playable {
                            continue;
                        }
                        let c = CountryId(i as u16);
                        let w = &game.sim.world;
                        chip(ui, cdef.color, 6.0);
                        if ui.button(RichText::new(&cdef.name).strong()).clicked() {
                            chosen = Some((c, cdef.capital));
                        }
                        ui.label(w.provinces_of(c).count().to_string());
                        ui.label(format!("{:.1}M", rules::country_pop(&defs, w, c) / 1000.0));
                        ui.label(w.regiments_of(c).to_string());
                        ui.label(format!("{:.0}/mo", rules::tax_income(&defs, w, c)));
                        ui.end_row();
                    }
                    if let Some((c, cap)) = chosen {
                        game.set_player(Some(c));
                        st.start_open = false;
                        st.tab = Tab::Realm;
                        st.center_on = Some(cap);
                    }
                });
            ui.add_space(6.0);
            if ui.button("Observe (all countries AI)").clicked() {
                game.set_player(None);
                st.start_open = false;
            }
        });
}

fn log_area(ctx: &egui::Context, game: &mut Game, st: &mut UiState) {
    if game.notices.is_empty() {
        return;
    }
    let n = if st.log_expanded { 40 } else { 6 };
    egui::Area::new(egui::Id::unique("event_log"))
        .anchor(egui::Align2::LEFT_BOTTOM, [10.0, -10.0])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(13, 22, 36, 228))
                .stroke(egui::Stroke::new(1.0, GOLD_DIM))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_max_width(460.0);
                    let max_h = if st.log_expanded { 360.0 } else { 140.0 };
                    egui::ScrollArea::vertical()
                        .max_height(max_h)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            let start = game.notices.len().saturating_sub(n);
                            for notice in game.notices.iter().skip(start) {
                                let color = if notice.important {
                                    GOLD
                                } else {
                                    Color32::from_rgb(200, 196, 184)
                                };
                                ui.label(
                                    RichText::new(format!("{}  {}", notice.date, notice.text))
                                        .size(13.0)
                                        .color(color),
                                );
                            }
                        });
                    if ui
                        .small_button(if st.log_expanded { "less" } else { "more" })
                        .clicked()
                    {
                        st.log_expanded = !st.log_expanded;
                    }
                });
        });
}
