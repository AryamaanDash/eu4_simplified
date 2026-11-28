//! Game client: Central Europe 1750 vertical slice.

mod app;
mod game;
mod map;
mod theme;
mod ui;

use app::{GameApp, Options};
use eframe::egui;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

const USAGE: &str =
    "usage: client [--play TAG | --observe] [--seed N] [--speed 1-5] [--unpause] [--run-days N]
              [--view X,Y,ZOOM] [--select MAP_ID] [--tab province|army|realm|diplomacy|wars]
              [--screenshot FILE.png [--frames N]] [--bench SECONDS] [--map DIR]";

fn parse_args() -> Result<Options, String> {
    let root = data::find_root();
    let mut opts = Options {
        map_dir: root.join("data/map/build"),
        screenshot: None,
        view: None,
        select: None,
        bench: None,
        play: None,
        observe: false,
        run_days: 0,
        speed: 2,
        unpause: false,
        tab: None,
        seed: 1,
    };
    let mut frames = 60u64;
    let mut shot: Option<PathBuf> = None;
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        if flag == "--observe" {
            opts.observe = true;
            continue;
        }
        if flag == "--unpause" {
            opts.unpause = true;
            continue;
        }
        if flag == "-h" || flag == "--help" {
            return Err(USAGE.into());
        }
        let mut val = || {
            it.next()
                .ok_or_else(|| format!("missing value for {flag}\n{USAGE}"))
        };
        let num_err = |e: std::num::ParseIntError| format!("{flag}: {e}");
        match flag.as_str() {
            "--map" => opts.map_dir = val()?.into(),
            "--screenshot" => shot = Some(val()?.into()),
            "--bench" => opts.bench = Some(val()?.parse().map_err(|e| format!("--bench: {e}"))?),
            "--frames" => frames = val()?.parse().map_err(num_err)?,
            "--select" => opts.select = Some(val()?.parse().map_err(num_err)?),
            "--play" => opts.play = Some(val()?.to_uppercase()),
            "--seed" => opts.seed = val()?.parse().map_err(num_err)?,
            "--speed" => opts.speed = val()?.parse::<usize>().map_err(num_err)?.clamp(1, 5) - 1,
            "--run-days" => opts.run_days = val()?.parse().map_err(num_err)?,
            "--tab" => opts.tab = Some(val()?),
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
    let scenario = match data::load(&data::find_root(), opts.seed) {
        Ok(s) => s,
        Err(errors) => {
            eprintln!("data errors:\n  {}", errors.join("\n  "));
            return ExitCode::FAILURE;
        }
    };
    let sim = sim::Sim::new(Arc::new(scenario.defs), scenario.world);
    let native = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("Age of Powers")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0])
            .with_active(true),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Age of Powers",
        native,
        Box::new(move |cc| Ok(Box::new(GameApp::new(cc, map, sim, opts)?))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
