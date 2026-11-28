use crate::map::camera::Camera;
use crate::map::data::MapData;
use crate::map::modes::{build_palette, MapMode};
use crate::map::renderer::{MapCallback, MapGpu, Uniforms};
use eframe::egui::{self, Key, MouseWheelUnit, Sense, Vec2};
use eframe::egui_wgpu;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct Options {
    pub map_dir: PathBuf,
    /// Save a screenshot after this many frames, then quit (for automated checks).
    pub screenshot: Option<(PathBuf, u64)>,
    /// Initial view: map-pixel center and zoom (points per map pixel).
    pub view: Option<[f32; 3]>,
    pub select: Option<u16>,
}

pub struct GameApp {
    map: MapData,
    camera: Camera,
    mode: MapMode,
    palette_dirty: bool,
    hovered: Option<u16>,
    selected: Option<u16>,
    initialized: bool,
    fps: f32,
    frame: u64,
    opts: Options,
    screenshot_done: Arc<AtomicBool>,
}

const KEY_PAN_SPEED: f32 = 900.0; // screen points per second

impl GameApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        map: MapData,
        opts: Options,
    ) -> Result<Self, String> {
        let rs = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("wgpu renderer not available")?;
        let mode = MapMode::Political;
        MapGpu::install(
            rs,
            map.width,
            map.height,
            &map.ids,
            &build_palette(&map, mode),
        );
        let camera = Camera::new(map.width as f32, map.height as f32);
        Ok(Self {
            map,
            camera,
            mode,
            palette_dirty: false,
            hovered: None,
            selected: opts.select,
            initialized: false,
            fps: 0.0,
            frame: 0,
            opts,
            screenshot_done: Arc::new(AtomicBool::new(false)),
        })
    }

    fn set_mode(&mut self, mode: MapMode) {
        if mode != self.mode {
            self.mode = mode;
            self.palette_dirty = true;
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Age of Powers");
            ui.label("· M0 map spike");
            ui.separator();
            for (i, m) in MapMode::ALL.into_iter().enumerate() {
                if ui
                    .selectable_label(self.mode == m, format!("{} {}", i + 1, m.label()))
                    .clicked()
                {
                    self.set_mode(m);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.monospace(format!("{:>3.0} fps", self.fps));
                ui.separator();
                ui.monospace(format!("zoom {:.2}", self.camera.zoom));
                ui.separator();
                let n = self.map.provinces.iter().flatten().count();
                ui.label(format!(
                    "{n} provinces · {} countries",
                    self.map.countries.len()
                ));
            });
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Province");
        let Some(p) = self
            .selected
            .and_then(|id| self.map.provinces.get(id as usize)?.as_ref())
        else {
            ui.label("Click a province to select it.");
            ui.add_space(8.0);
            ui.weak("Drag or WASD to pan. Scroll wheel or pinch to zoom. Two-finger scroll pans.");
            return;
        };
        egui::Grid::new("prov")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                ui.label("ID");
                ui.monospace(p.id.to_string());
                ui.end_row();
                ui.label("Name");
                ui.label(&p.name);
                ui.end_row();
                ui.label("Modern country");
                ui.label(&p.country);
                ui.end_row();
                ui.label("Source code");
                ui.monospace(&p.code);
                ui.end_row();
                ui.label("Area");
                ui.label(format!("{} px", p.pixels));
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.label(format!("Neighbors ({})", p.neighbors.len()));
        let mut goto = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for &n in &p.neighbors {
                if let Some(np) = &self.map.provinces[n as usize] {
                    if ui.link(format!("#{n} {}", np.name)).clicked() {
                        goto = Some(n);
                    }
                }
            }
        });
        if let Some(n) = goto {
            self.selected = Some(n);
            if let Some(np) = &self.map.provinces[n as usize] {
                self.camera.center = np.centroid;
            }
        }
    }

    fn map_view(&mut self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let view = [rect.width(), rect.height()];
        if !self.initialized && view[0] > 0.0 {
            self.camera.zoom = self.camera.fit_zoom(view);
            if let Some([x, y, z]) = self.opts.view {
                self.camera.center = [x, y];
                self.camera.zoom = z;
            }
            self.initialized = true;
        }

        if response.dragged() {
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
                i.key_pressed(Key::Num1),
                i.key_pressed(Key::Num2),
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
                        // Mouse wheel: zoom like a strategy game.
                        MouseWheelUnit::Line => {
                            self.camera.zoom_at(1.2f32.powf(delta.y), anchor, view)
                        }
                        MouseWheelUnit::Page => {
                            self.camera
                                .zoom_at(1.2f32.powf(delta.y * 3.0), anchor, view)
                        }
                        // Trackpad two-finger scroll: pan.
                        MouseWheelUnit::Point => self.camera.pan_screen([delta.x, delta.y]),
                    }
                }
            }
            if zoom_delta != 1.0 {
                self.camera.zoom_at(zoom_delta, anchor, view);
            }
        }
        let mut pan = Vec2::ZERO;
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
        if pan != Vec2::ZERO {
            let d = pan * KEY_PAN_SPEED * dt;
            self.camera.pan_screen([d.x, d.y]);
        }
        if keys[4] {
            self.set_mode(MapMode::Political);
        }
        if keys[5] {
            self.set_mode(MapMode::Provinces);
        }
        self.camera.clamp();

        self.hovered = pointer.and_then(|p| {
            let m = self.camera.screen_to_map([p.x, p.y], view);
            self.map.province_at(m[0], m[1]).map(|p| p.id)
        });
        if response.clicked() {
            self.selected = self.hovered;
        }
        if response.secondary_clicked() {
            self.selected = None;
        }

        let ppp = ui.ctx().pixels_per_point();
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
            p1: [self.selected.map_or(-1.0, f32::from), 0.0, 0.0, 0.0],
        };
        let palette =
            std::mem::take(&mut self.palette_dirty).then(|| build_palette(&self.map, self.mode));
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            MapCallback { uniforms, palette },
        ));

        if let Some(p) = self
            .hovered
            .and_then(|id| self.map.provinces[id as usize].as_ref())
        {
            response.on_hover_text_at_pointer(format!("#{}  {}\n{}", p.id, p.name, p.country));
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
}

impl eframe::App for GameApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dt = ui.input(|i| i.unstable_dt);
        if dt > 0.0 {
            self.fps = if self.fps == 0.0 {
                1.0 / dt
            } else {
                self.fps * 0.95 + 0.05 / dt
            };
        }
        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));
        egui::Panel::right("info")
            .default_size(260.0)
            .show(ui, |ui| self.side_panel(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| self.map_view(ui));

        let ctx = ui.ctx().clone();
        self.handle_screenshot(&ctx);
        self.frame += 1;
        // The game will run continuously; keep repainting so FPS is meaningful.
        ctx.request_repaint();
    }
}
