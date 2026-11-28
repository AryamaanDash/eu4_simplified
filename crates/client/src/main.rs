//! Game client. M0: map spike (province-ID raster rendered with wgpu, pan/zoom, hover).

mod app;
mod map;
mod theme;

use app::{GameApp, Options};
use eframe::egui;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: client [--map DIR] [--view X,Y,ZOOM] [--select ID] [--screenshot FILE.png [--frames N]] [--bench SECONDS]";

fn parse_args() -> Result<Options, String> {
    let mut opts = Options {
        map_dir: PathBuf::from("data/map/build"),
        screenshot: None,
        view: None,
        select: None,
        bench: None,
    };
    let mut frames = 60u64;
    let mut shot: Option<PathBuf> = None;
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut val = || {
            it.next()
                .ok_or_else(|| format!("missing value for {flag}\n{USAGE}"))
        };
        match flag.as_str() {
            "--map" => opts.map_dir = val()?.into(),
            "--screenshot" => shot = Some(val()?.into()),
            "--bench" => opts.bench = Some(val()?.parse().map_err(|e| format!("--bench: {e}"))?),
            "--frames" => frames = val()?.parse().map_err(|e| format!("--frames: {e}"))?,
            "--select" => opts.select = Some(val()?.parse().map_err(|e| format!("--select: {e}"))?),
            "--view" => {
                let v: Vec<f32> = val()?
                    .split(',')
                    .map(|s| s.trim().parse())
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("--view: {e}"))?;
                let [x, y, z] = v[..] else {
                    return Err("--view needs X,Y,ZOOM".into());
                };
                opts.view = Some([x, y, z]);
            }
            "-h" | "--help" => return Err(USAGE.into()),
            _ => return Err(format!("unknown flag {flag}\n{USAGE}")),
        }
    }
    opts.screenshot = shot.map(|p| (p, frames));
    Ok(opts)
}

fn main() -> ExitCode {
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let map = match map::data::MapData::load(&opts.map_dir) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let native = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("Age of Powers")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([800.0, 500.0])
            .with_active(true),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Age of Powers",
        native,
        Box::new(move |cc| Ok(Box::new(GameApp::new(cc, map, opts)?))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
