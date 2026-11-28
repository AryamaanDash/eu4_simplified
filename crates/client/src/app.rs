use crate::map::camera::Camera;
use crate::map::data::MapData;
use crate::map::labels::draw_labels;
use crate::map::modes::{build_palette, MapMode};
use crate::map::renderer::{MapCallback, MapGpu, Uniforms};
use crate::theme::{self, ACCENT, TEXT_DIM};
use eframe::egui::{
    self, Color32, CornerRadius, Key, MouseWheelUnit, RichText, Sense, Stroke, Vec2,
};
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
    /// Measure frame times for this many seconds, print a summary, then quit.
    pub bench: Option<f32>,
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
    bench_samples: Vec<(f32, f32)>,
    started: Option<f64>,
}

const KEY_PAN_SPEED: f32 = 900.0; // screen points per second

fn color32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Miller projection y (radians-equivalent units) of a latitude in degrees.
fn miller_y(lat: f32) -> f32 {
    1.25 * (std::f32::consts::FRAC_PI_4 + 0.4 * lat.to_radians())
        .tan()
        .ln()
}

/// Approximate area in km² of `pixels` map pixels around map row `y`.
fn area_km2(geo: crate::map::data::Geo, pixels: u32, y: f32) -> f32 {
    let px_per_unit = geo.ppd * 180.0 / std::f32::consts::PI;
    let ym = miller_y(geo.lat_max) - y / px_per_unit;
    let lat = ((ym / 1.25).exp().atan() - std::f32::consts::FRAC_PI_4) / 0.4;
    let km_x = 111.32 * lat.cos() / geo.ppd;
    let km_y = 6371.0 * (0.8 * lat).cos() / px_per_unit;
    pixels as f32 * km_x * km_y
}

impl GameApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        map: MapData,
        opts: Options,
    ) -> Result<Self, String> {
        theme::apply(&cc.egui_ctx);
        let rs = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("wgpu renderer not available")?;
        let mode = MapMode::Political;
        MapGpu::install(rs, &map, &build_palette(&map, mode));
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
            bench_samples: Vec::new(),
            started: None,
        })
    }

    fn set_mode(&mut self, mode: MapMode) {
        if mode != self.mode {
            self.mode = mode;
            self.palette_dirty = true;
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new("AGE OF POWERS")
                    .strong()
                    .size(13.0)
                    .color(Color32::WHITE)
                    .extra_letter_spacing(2.0),
            );
            ui.add_space(10.0);
            ui.label(RichText::new("1 January 1750").color(TEXT_DIM));
            ui.add_space(18.0);
            for (i, m) in MapMode::ALL.into_iter().enumerate() {
                let on = self.mode == m;
                let text =
                    RichText::new(m.label()).color(if on { Color32::WHITE } else { TEXT_DIM });
                let b = egui::Button::new(text)
                    .fill(if on {
                        Color32::from_rgb(34, 110, 100)
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6));
                if ui.add(b).on_hover_text(format!("Key {}", i + 1)).clicked() {
                    self.set_mode(m);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("{:>3.0} fps", self.fps))
                        .monospace()
                        .size(11.0)
                        .color(TEXT_DIM),
                );
                ui.label(
                    RichText::new(format!("zoom {:.2}", self.camera.zoom))
                        .monospace()
                        .size(11.0)
                        .color(TEXT_DIM),
                );
            });
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        let Some(p) = self.selected.and_then(|id| self.map.province(id)).cloned() else {
            ui.label(
                RichText::new("No province selected")
                    .size(16.0)
                    .color(Color32::WHITE),
            );
            ui.add_space(6.0);
            ui.label(RichText::new("Click a province on the map to inspect it.").color(TEXT_DIM));
            ui.add_space(16.0);
            ui.label(
                RichText::new("CONTROLS")
                    .size(11.0)
                    .color(TEXT_DIM)
                    .extra_letter_spacing(1.5),
            );
            for (k, v) in [
                ("Drag / WASD", "Pan"),
                ("Wheel / pinch", "Zoom"),
                ("Two-finger scroll", "Pan"),
                ("Right-click", "Deselect"),
                ("1 / 2", "Map mode"),
            ] {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(k).color(Color32::WHITE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(v).color(TEXT_DIM));
                    });
                });
            }
            return;
        };
        let owner = &self.map.countries[p.owner as usize];
        ui.label(RichText::new(&p.name).size(22.0).color(Color32::WHITE));
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
            ui.painter()
                .circle_filled(r.center(), 5.5, color32(owner.color));
            ui.label(RichText::new(&owner.name).color(Color32::WHITE));
            ui.label(
                RichText::new(&owner.tag)
                    .monospace()
                    .size(11.0)
                    .color(TEXT_DIM),
            );
            if owner.slice {
                ui.label(
                    RichText::new(" playable ")
                        .size(10.0)
                        .color(Color32::BLACK)
                        .background_color(ACCENT),
                );
            }
        });
        ui.add_space(12.0);
        egui::Grid::new("prov")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Province ID").color(TEXT_DIM));
                ui.label(RichText::new(p.id.to_string()).monospace());
                ui.end_row();
                ui.label(RichText::new("Area").color(TEXT_DIM));
                let km2 = area_km2(self.map.geo, p.pixels, p.centroid[1]);
                ui.label(format!("≈ {} km²", (km2 / 100.0).round() as u32 * 100));
                ui.end_row();
                ui.label(RichText::new("Borders").color(TEXT_DIM));
                let (label, tip) = match p.confidence.as_str() {
                    "A" => (
                        "Well documented",
                        "Ownership confirmed against general references.",
                    ),
                    "B" => (
                        "≈ Approximate",
                        "Owner is right; the exact border line is approximate.",
                    ),
                    _ => (
                        "≈ Rough",
                        "Simplified: small territories merged or placed approximately.",
                    ),
                };
                ui.label(label).on_hover_text(tip);
                ui.end_row();
                ui.label(RichText::new("Country data").color(TEXT_DIM));
                ui.label(format!("confidence {}", owner.confidence));
                ui.end_row();
            });
        ui.add_space(14.0);
        ui.label(
            RichText::new(format!("NEIGHBORS · {}", p.neighbors.len()))
                .size(11.0)
                .color(TEXT_DIM)
                .extra_letter_spacing(1.5),
        );
        ui.add_space(2.0);
        let mut goto = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for &n in &p.neighbors {
                let Some(np) = self.map.province(n) else {
                    continue;
                };
                let c = &self.map.countries[np.owner as usize];
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter()
                        .circle_filled(r.center(), 4.0, color32(c.color));
                    if ui.link(&np.name).clicked() {
                        goto = Some(n);
                    }
                    if np.owner != p.owner {
                        ui.label(RichText::new(&c.tag).monospace().size(10.0).color(TEXT_DIM));
                    }
                });
            }
        });
        if let Some(n) = goto {
            self.selected = Some(n);
            if let Some(np) = self.map.province(n) {
                self.camera.center = np.label;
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
        let geo = self.map.geo;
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
            p1: [self.selected.map_or(-1.0, f32::from), 0.0, ppp, 0.0],
            geo: [
                geo.lon_min,
                geo.ppd,
                miller_y(geo.lat_max),
                geo.ppd * 180.0 / std::f32::consts::PI,
            ],
        };
        let palette =
            std::mem::take(&mut self.palette_dirty).then(|| build_palette(&self.map, self.mode));
        let painter = ui.painter_at(rect);
        painter.add(egui_wgpu::Callback::new_paint_callback(
            rect,
            MapCallback { uniforms, palette },
        ));
        if self.mode == MapMode::Political {
            draw_labels(&painter, rect, &self.camera, &self.map);
        }

        if let Some(p) = self.hovered.and_then(|id| self.map.province(id)) {
            let owner = &self.map.countries[p.owner as usize].name;
            response.on_hover_text_at_pointer(format!("{}\n{owner}", p.name));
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
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let dt = ui.input(|i| i.unstable_dt);
        if let Some(secs) = self.opts.bench {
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
                    "bench: {} frames, {:.1} fps mean, frame {:.2} ms mean / {:.2} ms p95, cpu {:.2} ms",
                    self.bench_samples.len(),
                    1.0 / mean_dt,
                    mean_dt * 1000.0,
                    p95 * 1000.0,
                    mean_cpu * 1000.0
                );
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if dt > 0.0 {
            self.fps = if self.fps == 0.0 {
                1.0 / dt
            } else {
                self.fps * 0.95 + 0.05 / dt
            };
        }
        let bar = egui::Frame::new()
            .fill(theme::PANEL)
            .inner_margin(egui::Margin::symmetric(8, 6));
        egui::Panel::top("top_bar")
            .frame(bar)
            .show(ui, |ui| self.top_bar(ui));
        let side = egui::Frame::new()
            .fill(theme::PANEL)
            .inner_margin(egui::Margin::symmetric(16, 8));
        egui::Panel::right("info")
            .frame(side)
            .default_size(290.0)
            .show(ui, |ui| self.side_panel(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| self.map_view(ui));

        let ctx = ui.ctx().clone();
        self.handle_screenshot(&ctx);
        self.frame += 1;
        // The game will run continuously; keep repainting so FPS is meaningful.
        ctx.request_repaint();
    }
}
