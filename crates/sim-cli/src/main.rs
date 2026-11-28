//! Headless runner: `validate`, `run`, `batch`, `explain`, `hash`, `bench`.

mod runner;

use runner::{health_checks, metrics_csv, run, winners, RunOptions};
use sim::calendar::Date;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

const USAGE: &str = "usage:
  sim-cli validate
  sim-cli run     [--seed N] [--years Y] [--player TAG] [--out DIR] [--events 1]
  sim-cli batch   [--seeds A..B] [--years Y] [--out DIR] [--threads N]
  sim-cli explain --country TAG --until YYYY-MM-DD [--seed N] [--layer war|economy|diplomacy|operations|peace]
  sim-cli hash    [--seed N] [--years Y]
  sim-cli bench   [--years Y]";

struct Args {
    cmd: String,
    flags: std::collections::BTreeMap<String, String>,
}

fn parse() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().ok_or(USAGE)?;
    let mut flags = std::collections::BTreeMap::new();
    while let Some(f) = it.next() {
        let key = f
            .strip_prefix("--")
            .ok_or_else(|| format!("unexpected argument {f}\n{USAGE}"))?
            .to_string();
        let val = it
            .next()
            .ok_or_else(|| format!("missing value for --{key}"))?;
        flags.insert(key, val);
    }
    Ok(Args { cmd, flags })
}

impl Args {
    fn num<T: std::str::FromStr>(&self, k: &str, default: T) -> Result<T, String> {
        match self.flags.get(k) {
            Some(v) => v.parse().map_err(|_| format!("--{k}: bad value {v}")),
            None => Ok(default),
        }
    }
}

fn load(seed: u64) -> Result<data::Scenario, String> {
    data::load(&data::find_root(), seed).map_err(|e| format!("data errors:\n  {}", e.join("\n  ")))
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match dispatch(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(a: &Args) -> Result<ExitCode, String> {
    match a.cmd.as_str() {
        "validate" => {
            let s = load(1)?;
            let active = s.defs.countries.iter().filter(|c| c.playable).count();
            println!(
                "OK: {} provinces, {} countries ({active} active), {} armies",
                s.defs.provinces.len(),
                s.defs.countries.len(),
                s.world.armies.len()
            );
            Ok(ExitCode::SUCCESS)
        }
        "run" => {
            let seed = a.num("seed", 1u64)?;
            let years = a.num("years", 50u32)?;
            let s = load(seed)?;
            let defs = Arc::new(s.defs);
            let t = Instant::now();
            let r = run(
                defs.clone(),
                s.world,
                &RunOptions {
                    years,
                    player: a.flags.get("player").cloned(),
                    hashes: false,
                    ai_log_cap: 0,
                },
            );
            let secs = t.elapsed().as_secs_f64();
            print_summary(&r);
            if a.flags.get("events").is_some_and(|v| v == "1") {
                for e in &r.sim.world.log {
                    if matches!(
                        e.event,
                        sim::state::Event::RecruitDone { .. } | sim::state::Event::LoanTaken { .. }
                    ) {
                        continue;
                    }
                    println!(
                        "  {} {}",
                        e.date,
                        sim::describe::event(&r.sim.defs, &r.sim.world, &e.event)
                    );
                }
            }
            println!(
                "final hash {:016x}; {years} years in {secs:.2}s",
                r.final_hash
            );
            if let Some(dir) = a.flags.get("out") {
                write_out(dir, std::slice::from_ref(&r))?;
            }
            Ok(if r.violations.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        "batch" => {
            let range = a
                .flags
                .get("seeds")
                .cloned()
                .unwrap_or_else(|| "1..20".into());
            let (lo, hi) = range.split_once("..").ok_or("--seeds A..B")?;
            let (lo, hi): (u64, u64) = (
                lo.parse().map_err(|_| "bad seed")?,
                hi.parse().map_err(|_| "bad seed")?,
            );
            let years = a.num("years", 50u32)?;
            let threads = a.num(
                "threads",
                std::thread::available_parallelism().map_or(4, |n| n.get()),
            )?;
            let base = load(lo)?;
            let defs = Arc::new(base.defs);
            let world = base.world;
            let seeds: Vec<u64> = (lo..=hi).collect();
            let t = Instant::now();
            let results = std::thread::scope(|scope| {
                let chunks: Vec<Vec<u64>> = seeds
                    .chunks(seeds.len().div_ceil(threads.max(1)))
                    .map(|c| c.to_vec())
                    .collect();
                let handles: Vec<_> = chunks
                    .into_iter()
                    .map(|chunk| {
                        let defs = defs.clone();
                        let world = world.clone();
                        scope.spawn(move || {
                            chunk
                                .into_iter()
                                .map(|seed| {
                                    let mut w = world.clone();
                                    w.seed = seed;
                                    run(
                                        defs.clone(),
                                        w,
                                        &RunOptions {
                                            years,
                                            player: None,
                                            hashes: false,
                                            ai_log_cap: 0,
                                        },
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().expect("worker panicked"))
                    .collect::<Vec<_>>()
            });
            println!(
                "{} campaigns x {years} years in {:.1}s",
                results.len(),
                t.elapsed().as_secs_f64()
            );
            let checks = health_checks(&results);
            let mut ok = true;
            println!(
                "\n{:<28} {:>10} {:>10}  result",
                "check", "value", "threshold"
            );
            for c in &checks {
                ok &= c.pass;
                println!(
                    "{:<28} {:>10} {:>10}  {}",
                    c.name,
                    c.value,
                    c.threshold,
                    if c.pass { "PASS" } else { "FAIL" }
                );
            }
            println!("\nbiggest gainer by seed:");
            for (tag, n) in winners(&results) {
                println!("  {tag:<16} {n}");
            }
            let wars: usize = results.iter().map(|r| r.wars.len()).sum();
            println!("total wars: {wars}");
            if let Some(dir) = a.flags.get("out") {
                write_out(dir, &results)?;
            }
            Ok(if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        "explain" => {
            let seed = a.num("seed", 1u64)?;
            let tag = a.flags.get("country").ok_or("--country TAG")?;
            let until = a
                .flags
                .get("until")
                .and_then(|d| Date::parse(d))
                .ok_or("--until YYYY-MM-DD")?;
            let layer = a.flags.get("layer").map(|l| l.to_lowercase());
            let s = load(seed)?;
            let defs = Arc::new(s.defs);
            let c = defs
                .country_by_tag(tag)
                .ok_or_else(|| format!("unknown tag {tag}"))?;
            let mut sim = sim::Sim::new(defs.clone(), s.world);
            sim.ai_log.cap = 0;
            sim.ai_log.trace_countries = Some([c].into_iter().collect());
            while sim.date() < until {
                sim.step();
            }
            for r in &sim.ai_log.trace {
                if layer
                    .as_ref()
                    .is_some_and(|l| format!("{:?}", r.layer).to_lowercase() != *l)
                {
                    continue;
                }
                println!("{} [{:?}] {} -> {}", r.date, r.layer, r.kind, r.chosen);
                for o in &r.options {
                    let terms: Vec<String> = o
                        .terms
                        .iter()
                        .map(|(k, v)| format!("{k} {v:+.1}"))
                        .collect();
                    println!("    {:>7.1}  {}  ({})", o.score, o.label, terms.join(", "));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "hash" => {
            let seed = a.num("seed", 1u64)?;
            let years = a.num("years", 20u32)?;
            let s = load(seed)?;
            let r = run(
                Arc::new(s.defs),
                s.world,
                &RunOptions {
                    years,
                    player: None,
                    hashes: false,
                    ai_log_cap: 0,
                },
            );
            println!("{:016x}", r.final_hash);
            Ok(ExitCode::SUCCESS)
        }
        "bench" => {
            let years = a.num("years", 50u32)?;
            let s = load(1)?;
            let t = Instant::now();
            let r = run(
                Arc::new(s.defs),
                s.world,
                &RunOptions {
                    years,
                    player: None,
                    hashes: false,
                    ai_log_cap: 0,
                },
            );
            let secs = t.elapsed().as_secs_f64();
            let days = years as f64 * 365.0;
            println!(
                "{years} years ({days} ticks) in {secs:.2}s: {:.3} ms/tick; {} wars",
                secs * 1000.0 / days,
                r.wars.len()
            );
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}

fn print_summary(r: &runner::RunResult) {
    let last = r.years.iter().map(|y| y.year).max().unwrap_or(0);
    println!(
        "{:<5} {:>5} {:>8} {:>8} {:>9} {:>6} {:>5} {:>5}",
        "tag", "prov", "pop(k)", "income", "treasury", "regs", "loans", "stab"
    );
    let mut rows: Vec<_> = r.years.iter().filter(|y| y.year == last).collect();
    rows.sort_by_key(|y| std::cmp::Reverse(y.provinces));
    for y in rows {
        println!(
            "{:<5} {:>5} {:>8.0} {:>8.1} {:>9.0} {:>6} {:>5} {:>5}{}",
            y.tag,
            y.provinces,
            y.pop_k,
            y.income,
            y.treasury,
            y.regiments,
            y.loans,
            y.stability,
            if y.alive { "" } else { "  (gone)" }
        );
    }
    let w = &r.sim.world;
    let d = &r.sim.defs;
    let allies: Vec<String> = w
        .relations
        .alliances
        .iter()
        .map(|(a, b)| format!("{}+{}", d.country(*a).tag, d.country(*b).tag))
        .collect();
    println!("alliances: {}", allies.join(" "));
    let claims: Vec<String> = w
        .claims
        .iter()
        .filter(|(_, until)| **until > w.date)
        .map(|((c, p), _)| format!("{}→{}", d.country(*c).tag, d.province(*p).name))
        .collect();
    println!("claims: {}", claims.join(", "));
    println!("wars: {}", r.wars.len());
    for w in &r.wars {
        println!(
            "  {} {} – {} ({:.1} y)",
            w.name,
            w.start,
            w.end.map_or("ongoing".into(), |d| d.to_string()),
            w.years(r.end)
        );
    }
    if !r.violations.is_empty() {
        println!("INVARIANT VIOLATIONS:");
        for v in &r.violations {
            println!("  {v}");
        }
    }
}

fn write_out(dir: &str, results: &[runner::RunResult]) -> Result<(), String> {
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("metrics.csv"), metrics_csv(results)).map_err(|e| e.to_string())?;
    let mut wars = String::from("seed,war,start,end,years\n");
    for r in results {
        for w in &r.wars {
            wars.push_str(&format!(
                "{},\"{}\",{},{},{:.2}\n",
                r.seed,
                w.name,
                w.start,
                w.end.map_or(String::new(), |d| d.to_string()),
                w.years(r.end)
            ));
        }
    }
    std::fs::write(dir.join("wars.csv"), wars).map_err(|e| e.to_string())?;
    println!("wrote {}", dir.display());
    Ok(())
}
