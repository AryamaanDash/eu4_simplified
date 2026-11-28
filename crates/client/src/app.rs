use crate::game::Game;
use crate::map::camera::Camera;
use crate::map::data::{MapData, Segment};
use crate::map::dynamic::{self, CountryLabel};
use crate::map::labels::draw_labels;
use crate::map::modes::{build_palette, MapMode};
use crate::map::overlay;
use crate::map::renderer::{MapCallback, MapGpu, Uniforms};
use crate::theme;
use crate::ui::{self, Tab, UiState};
use eframe::egui::{self, Key, MouseWheelUnit, Sense, Vec2};
use eframe::egui_wgpu;
use sim::commands::Command;
use sim::ids::ArmyId;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct Options {
    pub map_dir: PathBuf,
    /// Save a screenshot after this many frames, then quit (for automated checks).
    pub screenshot: Option<(PathBuf, u64)>,
    /// Initial view: map-pixel center and zoom (points per map pixel).
    pub view: Option<[f32; 3]>,
    /// Map raster id of a province to select at start.
    pub select: Option<u16>,
    /// Measure frame times for this many seconds, print a summary, then quit.
    pub bench: Option<f32>,
    /// Country tag to play (skips the start screen).
    pub play: Option<String>,
    pub observe: bool,
    /// Simulate this many days before the first frame (for screenshots of later states).
    pub run_days: u32,
    pub speed: usize,
    pub unpause: bool,
    pub tab: Option<String>,
    pub seed: u64,
}

pub struct GameApp {
    map: MapData,
    camera: Camera,
    mode: MapMode,
    game: Game,
    ui: UiState,
    seen_owner: u64,
    palette_key: Option<(MapMode, Option<sim::ids::CountryId>, u64)>,
    labels: Vec<CountryLabel>,
    pending_segments: Option<Vec<Segment>>,
    pending_fields: Option<Vec<u8>>,
    hovered: Option<u16>,
    hits: Vec<(egui::Rect, ArmyId)>,
    initialized: bool,
    fps: f32,
    frame: u64,
    opts: Options,
    screenshot_done: Arc<AtomicBool>,
    bench_samples: Vec<(f32, f32)>,
    started: Option<f64>,
}

const KEY_PAN_SPEED: f32 = 900.0; // screen points per second

/// Miller projection y (radians-equivalent units) of a latitude in degrees.
fn miller_y(lat: f32) -> f32 {
    1.25 * (std::f32::consts::FRAC_PI_4 + 0.4 * lat.to_radians())
        .tan()
        .ln()
}

impl GameApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        map: MapData,
        sim: sim::Sim,
        opts: Options,
    ) -> Result<Self, String> {
        theme::apply(&cc.egui_ctx);
        let rs = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("wgpu renderer not available")?;
        let mut game = Game::new(sim, &map);
        if let Some(tag) = &opts.play {
            let c = game
                .sim
                .defs
                .country_by_tag(tag)
                .ok_or_else(|| format!("unknown country tag {tag}"))?;
            if !game.sim.defs.country(c).playable {
                return Err(format!("{tag} is not playable in this scenario"));
            }
            game.set_player(Some(c));
        }
        for _ in 0..opts.run_days {
            game.step_once();
        }
        game.speed = opts.speed.min(4);
        game.paused = !opts.unpause;
        let start_open = opts.play.is_none() && !opts.observe;
        let mut ui = UiState::new(start_open);
        if let Some(t) = &opts.tab {
            ui.tab = match t.as_str() {
                "army" => Tab::Army,
                "realm" => Tab::Realm,
                "diplomacy" => Tab::Diplomacy,
                "wars" => Tab::Wars,
                _ => Tab::Province,
            };
        }
        if let Some(id) = opts.select {
            game.sel_province = game.by_map_id.get(id as usize).copied().flatten();
        }
        let palette = build_palette(&map, &game, MapMode::Political, game.player);
        MapGpu::install(rs, &map, &palette);
        let camera = Camera::new(map.width as f32, map.height as f32);
        Ok(Self {
            map,
            camera,
            mode: MapMode::Political,
            game,
            ui,
            seen_owner: u64::MAX,
            palette_key: None,
            labels: Vec::new(),
            pending_segments: None,
            pending_fields: None,
            hovered: None,
            hits: Vec::new(),
            initialized: false,
            fps: 0.0,
            frame: 0,
            opts,
            screenshot_done: Arc::new(AtomicBool::new(false)),
            bench_samples: Vec::new(),
            started: None,
        })
    }

    /// Rebuilds ownership-dependent map data when provinces changed hands.
    fn refresh_map(&mut self) {
        if self.game.owner_version != self.seen_owner {
            self.seen_owner = self.game.owner_version;
            self.pending_segments = Some(dynamic::classify_segments(&self.map, &self.game));
            self.pending_fields = Some(dynamic::country_fields(&self.map, &self.game));
            self.labels = dynamic::country_labels(&self.map, &self.game);
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            if i.key_pressed(Key::Space) {
                self.game.paused = !self.game.paused;
            }
            for (k, s) in [
                (Key::Num1, 0),
                (Key::Num2, 1),
                (Key::Num3, 2),
                (Key::Num4, 3),
                (Key::Num5, 4),
            ] {
                if i.key_pressed(k) {
                    self.game.speed = s;
                }
            }
            for (k, m) in [
                (Key::F1, MapMode::Political),
                (Key::F2, MapMode::Diplomatic),
                (Key::F3, MapMode::Military),
                (Key::F4, MapMode::Provinces),
            ] {
                if i.key_pressed(k) {
                    self.mode = m;
                }
            }
            if i.key_pressed(Key::F9) {
                self.ui.inspector = !self.ui.inspector;
            }
            if i.key_pressed(Key::Escape) {
                self.game.sel_army = None;
                self.game.sel_province = None;
                self.ui.peace = None;
            }
        });
    }

    fn map_view(&mut self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let view = [rect.width(), rect.height()];
        if !self.initialized && view[0] > 0.0 {
            self.camera.zoom = self.camera.fit_zoom(view) * 1.6;
            if let Some(c) = self.game.player {
                let cap = self.game.sim.defs.country(c).capital;
                if let Some(p) = self.map.province(self.game.sim.defs.province(cap).map_id) {
                    self.camera.center = p.label;
                }
            }
            if let Some([x, y, z]) = self.opts.view {
                self.camera.center = [x, y];
                self.camera.zoom = z;
            }
            self.initialized = true;
        }
        if let Some(p) = self.ui.center_on.take() {
            if let Some(info) = self.map.province(self.game.sim.defs.province(p).map_id) {
                self.camera.center = info.label;
            }
        }

        if response.dragged_by(egui::PointerButton::Primary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            let d = response.drag_delta();
            self.camera.pan_screen([d.x, d.y]);
        }
        let pointer = response.hover_pos().map(|p| p - rect.min);
        let anchor = pointer
            .map(|p| [p.x, p.y])
            .unwrap_or([view[0] / 2.0, view[1] / 2.0]);

        let (events, zoom_delta, dt, keys) = ui.input(|i| {
            let keys = [
                i.key_down(Key::A) || i.key_down(Key::ArrowLeft),
                i.key_down(Key::D) || i.key_down(Key::ArrowRight),
                i.key_down(Key::W) || i.key_down(Key::ArrowUp),
                i.key_down(Key::S) || i.key_down(Key::ArrowDown),
            ];
            (i.events.clone(), i.zoom_delta(), i.stable_dt.min(0.1), keys)
        });
        if response.hovered() {
            for e in &events {
                if let egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } = e
                {
                    if modifiers.ctrl || modifiers.command {
                        continue; // handled by zoom_delta
                    }
                    match unit {
                        MouseWheelUnit::Line => {
                            self.camera.zoom_at(1.2f32.powf(delta.y), anchor, view)
                        }
                        MouseWheelUnit::Page => {
                            self.camera
                                .zoom_at(1.2f32.powf(delta.y * 3.0), anchor, view)
                        }
                        MouseWheelUnit::Point => self.camera.pan_screen([delta.x, delta.y]),
                    }
                }
            }
            if zoom_delta != 1.0 {
                self.camera.zoom_at(zoom_delta, anchor, view);
            }
        }
        let mut pan = Vec2::ZERO;
        if !ui.ctx().egui_wants_keyboard_input() {
            if keys[0] {
                pan.x += 1.0;
            }
            if keys[1] {
                pan.x -= 1.0;
            }
            if keys[2] {
                pan.y += 1.0;
            }
            if keys[3] {
                pan.y -= 1.0;
            }
        }
        if pan != Vec2::ZERO {
            let d = pan * KEY_PAN_SPEED * dt;
            self.camera.pan_screen([d.x, d.y]);
        }
        self.camera.clamp();

        self.hovered = pointer.and_then(|p| {
            let m = self.camera.screen_to_map([p.x, p.y], view);
            self.map.province_at(m[0], m[1]).map(|p| p.id)
        });
        let hit_army = response.hover_pos().and_then(|pos| {
            self.hits
                .iter()
                .rev()
                .find(|(r, _)| r.contains(pos))
                .map(|h| h.1)
        });
        if response.clicked() {
            if let Some(a) = hit_army {
                self.game.sel_army = Some(a);
                self.ui.tab = Tab::Army;
            } else {
                self.game.sel_province = self
                    .hovered
                    .and_then(|id| self.game.by_map_id.get(id as usize).copied().flatten());
                if self.game.sel_province.is_some() {
                    self.ui.tab = Tab::Province;
                }
            }
        }
        if response.secondary_clicked() {
            let target = self
                .hovered
                .and_then(|id| self.game.by_map_id.get(id as usize).copied().flatten());
            let mine = self
                .game
                .sel_army
                .and_then(|a| self.game.sim.world.armies.get(&a))
                .is_some_and(|a| Some(a.owner) == self.game.player);
            match (self.game.sel_army, target, mine) {
                (Some(army), Some(to), true) => {
                    self.game.command(Command::MoveArmy { army, to });
                }
                _ => self.game.sel_army = None,
            }
        }

        let ppp = ui.ctx().pixels_per_point();
        let geo = self.map.geo;
        let sel_map_id = self
            .game
            .sel_province
            .map(|p| self.game.sim.defs.province(p).map_id as f32);
        let uniforms = Uniforms {
            view: [
                view[0] * ppp,
                view[1] * ppp,
                self.camera.center[0],
                self.camera.center[1],
            ],
            p0: [
                self.camera.zoom * ppp,
                self.map.width as f32,
                self.map.height as f32,
                self.hovered.map_or(-1.0, f32::from),
            ],
            p1: [sel_map_id.unwrap_or(-1.0), 0.0, ppp, 0.0],
            geo: [
                geo.lon_min,
                geo.ppd,
                miller_y(geo.lat_max),
                geo.ppd * 180.0 / std::f32::consts::PI,
            ],
        };
        let focus = self.game.player.or_else(|| {
            self.game
                .sel_province
                .and_then(|p| self.game.sim.world.province(p).owner)
        });
        let key = (self.mode, focus, self.game.control_version);
        let palette = (self.palette_key != Some(key)).then(|| {
            self.palette_key = Some(key);
            build_palette(&self.map, &self.game, self.mode, focus)
        });
        let painter = ui.painter_at(rect);
        painter.add(egui_wgpu::Callback::new_paint_callback(
            rect,
            MapCallback {
                uniforms,
                palette,
                segments: self.pending_segments.take(),
                fields: self.pending_fields.take(),
            },
        ));
        ui::compass(&painter, rect);
        if self.mode != MapMode::Provinces {
            let game = &self.game;
            let fill_of = |map_id: u16| {
                game.owner_of_map_id(map_id).map_or([120, 120, 120], |c| {
                    crate::map::modes::display_color(game, c)
                })
            };
            draw_labels(
                &painter,
                rect,
                &self.camera,
                &self.map,
                &self.labels,
                &fill_of,
            );
        }
        self.hits = overlay::draw(&painter, rect, &self.camera, &self.map, &self.game);

        if let Some(id) = hit_army {
            if let Some(a) = self.game.sim.world.armies.get(&id) {
                let defs = &self.game.sim.defs;
                let c = sim::rules::composition(a);
                response.on_hover_text_at_pointer(format!(
                    "{} ({})\n{:.1}k men: {} inf, {} cav, {} art\nmorale {:.2}",
                    a.name,
                    defs.country(a.owner).name,
                    a.men(),
                    c[0],
                    c[1],
                    c[2],
                    a.morale
                ));
            }
        } else if let Some(p) = self
            .hovered
            .and_then(|id| self.game.by_map_id.get(id as usize).copied().flatten())
        {
            let defs = &self.game.sim.defs;
            let prov = self.game.sim.world.province(p);
            let mut text = defs.province(p).name.clone();
            if let Some(o) = prov.owner {
                text.push_str(&format!("\n{}", defs.country(o).name));
            }
            if let Some(ctl) = prov.controller.filter(|&c| Some(c) != prov.owner) {
                text.push_str(&format!("\noccupied by {}", defs.country(ctl).name));
            }
            if self.game.sel_army.is_some() {
                text.push_str("\nright-click: march here");
            }
            response.on_hover_text_at_pointer(text);
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, at)) = self.opts.screenshot.clone() else {
            return;
        };
        if self.screenshot_done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.frame == at {
            let done = self.screenshot_done.clone();
            ctx.request_screenshot(move |img| {
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                let [w, h] = img.size;
                match image::save_buffer(
                    &path,
                    &rgba,
                    w as u32,
                    h as u32,
                    image::ExtendedColorType::Rgba8,
                ) {
                    Ok(()) => println!("screenshot saved to {}", path.display()),
                    Err(e) => eprintln!("screenshot failed: {e}"),
                }
                done.store(true, Ordering::SeqCst);
            });
        }
    }

    fn bench(&mut self, ui: &egui::Ui, frame: &eframe::Frame, dt: f32) {
        let Some(secs) = self.opts.bench else { return };
        let now = ui.input(|i| i.time);
        let start = *self.started.get_or_insert(now);
        // Skip the first second (shader compilation, texture upload).
        if now - start > 1.0 {
            self.bench_samples
                .push((dt, frame.info().cpu_usage.unwrap_or(0.0)));
        }
        if now - start > 1.0 + secs as f64 {
            let n = self.bench_samples.len().max(1) as f32;
            let mean_dt = self.bench_samples.iter().map(|s| s.0).sum::<f32>() / n;
            let mean_cpu = self.bench_samples.iter().map(|s| s.1).sum::<f32>() / n;
            let mut dts: Vec<f32> = self.bench_samples.iter().map(|s| s.0).collect();
            dts.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let p95 = dts[(dts.len() * 95 / 100).min(dts.len().saturating_sub(1))];
            println!(
                "bench: {} frames, {:.1} fps mean, frame {:.2} ms mean / {:.2} ms p95, cpu {:.2} ms, date {}",
                self.bench_samples.len(),
                1.0 / mean_dt,
                mean_dt * 1000.0,
                p95 * 1000.0,
                mean_cpu * 1000.0,
                self.game.sim.date()
            );
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for GameApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let dt = ui.input(|i| i.unstable_dt);
        if dt > 0.0 {
            self.fps = if self.fps == 0.0 {
                1.0 / dt
            } else {
                self.fps * 0.95 + 0.05 / dt
            };
        }
        self.bench(ui, frame, dt);
        let ctx = ui.ctx().clone();
        self.keyboard(&ctx);
        if !self.ui.start_open {
            self.game.tick(dt as f64);
        }
        if let Some(sim) = self.ui.loaded.take() {
            let player = sim.world.player;
            self.game = Game::new(sim, &self.map);
            self.game.player = player;
            self.seen_owner = u64::MAX;
            self.palette_key = None;
            self.game.notify("Game loaded".into(), true);
        }
        self.refresh_map();

        let bar = egui::Frame::new()
            .fill(theme::NAVY_DEEP)
            .inner_margin(egui::Margin {
                left: 14,
                right: 12,
                top: 7,
                bottom: 10,
            });
        let (game, uis, mode, fps) = (&mut self.game, &mut self.ui, &mut self.mode, self.fps);
        let top = egui::Panel::top("top_bar")
            .frame(bar)
            .show_separator_line(false)
            .show(ui, |ui| ui::top_bar(ui, game, uis, mode, fps))
            .response
            .rect;
        let side = egui::Frame::new()
            .fill(theme::PANEL)
            .inner_margin(egui::Margin {
                left: 18,
                right: 14,
                top: 10,
                bottom: 8,
            });
        let side_rect = egui::Panel::right("info")
            .frame(side)
            .show_separator_line(false)
            .default_size(340.0)
            .show(ui, |ui| ui::side_panel(ui, game, uis))
            .response
            .rect;
        egui::CentralPanel::no_frame().show(ui, |ui| self.map_view(ui));
        ui::chrome(&ctx, top, side_rect);
        ui::windows(&ctx, &mut self.game, &mut self.ui);

        self.handle_screenshot(&ctx);
        self.frame += 1;
        ctx.request_repaint();
    }
}
