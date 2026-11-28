//! Headless campaigns: run a scenario with AI for every country and collect metrics.

use sim::calendar::Date;
use sim::ids::{CountryId, WarId};
use sim::{invariants, rules, Sim};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct CountryYear {
    pub year: i16,
    pub tag: String,
    pub alive: bool,
    pub provinces: usize,
    pub pop_k: f64,
    pub income: f64,
    pub balance: f64,
    pub treasury: f64,
    pub loans: usize,
    pub regiments: usize,
    pub manpower: f64,
    pub at_war: bool,
    pub stability: i8,
    pub war_exhaustion: f64,
    pub bankrupt: bool,
}

#[derive(Clone, Debug)]
pub struct WarRecord {
    pub id: WarId,
    pub name: String,
    pub start: Date,
    pub end: Option<Date>,
}

impl WarRecord {
    pub fn years(&self, now: Date) -> f64 {
        self.start.days_until(self.end.unwrap_or(now)) as f64 / 365.0
    }
}

pub struct RunResult {
    pub seed: u64,
    pub years: Vec<CountryYear>,
    pub wars: Vec<WarRecord>,
    pub violations: Vec<String>,
    pub final_hash: u64,
    pub monthly_hashes: Vec<u64>,
    pub end: Date,
    pub provinces_total: usize,
    pub sim: Sim,
}

pub struct RunOptions {
    pub years: u32,
    pub player: Option<String>,
    pub hashes: bool,
    pub ai_log_cap: usize,
}

pub fn run(defs: Arc<sim::defs::Defs>, world: sim::state::World, opts: &RunOptions) -> RunResult {
    let seed = world.seed;
    let mut sim = Sim::new(defs.clone(), world);
    sim.ai_log.cap = opts.ai_log_cap;
    if let Some(tag) = &opts.player {
        sim.world.player = defs.country_by_tag(tag);
    }
    let end = Date::START.add_years(opts.years as i16);
    let mut out = RunResult {
        seed,
        years: Vec::new(),
        wars: Vec::new(),
        violations: Vec::new(),
        final_hash: 0,
        monthly_hashes: Vec::new(),
        end,
        provinces_total: 0,
        sim: Sim::new(defs.clone(), sim.world.clone()),
    };
    out.provinces_total = sim
        .world
        .provinces
        .iter()
        .filter(|p| p.owner.is_some_and(|o| defs.country(o).playable))
        .count();
    let mut wars: BTreeMap<WarId, WarRecord> = BTreeMap::new();
    while sim.date() < end {
        sim.step();
        let date = sim.date();
        if date.is_month_start() {
            for w in &sim.world.wars {
                wars.entry(w.id).or_insert_with(|| WarRecord {
                    id: w.id,
                    name: w.name.clone(),
                    start: w.started,
                    end: None,
                });
            }
            for rec in wars.values_mut() {
                if rec.end.is_none() && sim.world.war(rec.id).is_none() {
                    rec.end = Some(date);
                }
            }
            for v in invariants::check(&defs, &sim.world) {
                if out.violations.len() < 50 {
                    out.violations.push(format!("{}: {v}", date));
                }
            }
            if opts.hashes {
                out.monthly_hashes.push(sim.hash());
            }
        }
        if date.is_year_start() {
            let w = &sim.world;
            for (i, c) in w.countries.iter().enumerate() {
                if !c.active {
                    continue;
                }
                let id = CountryId(i as u16);
                out.years.push(CountryYear {
                    year: date.year,
                    tag: defs.countries[i].tag.clone(),
                    alive: c.alive,
                    provinces: w.provinces_of(id).count(),
                    pop_k: rules::country_pop(&defs, w, id),
                    income: c.ledger.tax,
                    balance: c.ledger.balance(),
                    treasury: c.treasury,
                    loans: c.loans.len(),
                    regiments: w.regiments_of(id),
                    manpower: c.manpower,
                    at_war: w.at_war(id),
                    stability: c.stability,
                    war_exhaustion: c.war_exhaustion,
                    bankrupt: c.bankrupt_until.is_some_and(|d| d > date),
                });
            }
        }
    }
    out.wars = wars.into_values().collect();
    out.final_hash = sim.hash();
    out.sim = sim;
    out
}

pub fn metrics_csv(results: &[RunResult]) -> String {
    let mut s = String::from(
        "seed,year,tag,alive,provinces,pop_k,income,balance,treasury,loans,regiments,manpower,at_war,stability,war_exhaustion,bankrupt\n",
    );
    for r in results {
        for y in &r.years {
            s.push_str(&format!(
                "{},{},{},{},{},{:.0},{:.1},{:.1},{:.0},{},{},{:.1},{},{},{:.1},{}\n",
                r.seed,
                y.year,
                y.tag,
                y.alive as u8,
                y.provinces,
                y.pop_k,
                y.income,
                y.balance,
                y.treasury,
                y.loans,
                y.regiments,
                y.manpower,
                y.at_war as u8,
                y.stability,
                y.war_exhaustion,
                y.bankrupt as u8
            ));
        }
    }
    s
}

#[derive(Debug)]
pub struct Check {
    pub name: &'static str,
    pub value: String,
    pub threshold: String,
    pub pass: bool,
}

/// Campaign health checks (docs/plan.md §5.3, slice-scale thresholds from M1).
pub fn health_checks(results: &[RunResult]) -> Vec<Check> {
    let n = results.len().max(1) as f64;
    let mut checks = Vec::new();

    let violations: usize = results.iter().map(|r| r.violations.len()).sum();
    checks.push(Check {
        name: "invariant violations",
        value: violations.to_string(),
        threshold: "0".into(),
        pass: violations == 0,
    });

    let wars: usize = results.iter().map(|r| r.wars.len()).sum();
    let per_run = wars as f64 / n;
    checks.push(Check {
        name: "wars per run",
        value: format!("{per_run:.2}"),
        threshold: ">= 1".into(),
        pass: per_run >= 1.0,
    });

    let longest = results
        .iter()
        .flat_map(|r| r.wars.iter().map(|w| w.years(r.end)))
        .fold(0.0f64, f64::max);
    checks.push(Check {
        name: "longest war (years)",
        value: format!("{longest:.1}"),
        threshold: "<= 15".into(),
        pass: longest <= 15.0,
    });

    // Bankrupt country-decades: a country-decade counts if bankrupt in any year of it.
    let mut decades = 0usize;
    let mut bankrupt_decades = 0usize;
    for r in results {
        let mut per: BTreeMap<(String, i16), bool> = BTreeMap::new();
        for y in &r.years {
            if y.alive {
                *per.entry((y.tag.clone(), y.year / 10)).or_default() |= y.bankrupt;
            }
        }
        decades += per.len();
        bankrupt_decades += per.values().filter(|&&b| b).count();
    }
    let share = bankrupt_decades as f64 / decades.max(1) as f64;
    checks.push(Check {
        name: "bankrupt country-decades",
        value: format!("{:.1}%", share * 100.0),
        threshold: "< 10%".into(),
        pass: share < 0.10,
    });

    // Runaway treasuries: savings above 10 years of income.
    let rows: Vec<&CountryYear> = results
        .iter()
        .flat_map(|r| r.years.iter())
        .filter(|y| y.alive && y.income > 0.0)
        .collect();
    let hoard = rows
        .iter()
        .filter(|y| y.treasury > 10.0 * 12.0 * y.income)
        .count();
    let share = hoard as f64 / rows.len().max(1) as f64;
    checks.push(Check {
        name: "treasury > 10y income",
        value: format!("{:.1}%", share * 100.0),
        threshold: "< 5%".into(),
        pass: share < 0.05,
    });

    // Snowballing: one country owning > 60% of slice provinces at the end.
    let mut dominated = 0usize;
    for r in results {
        let last = r.years.iter().map(|y| y.year).max().unwrap_or(0);
        let max = r
            .years
            .iter()
            .filter(|y| y.year == last)
            .map(|y| y.provinces)
            .max()
            .unwrap_or(0);
        if max as f64 > 0.6 * r.provinces_total as f64 {
            dominated += 1;
        }
    }
    let share = dominated as f64 / n;
    checks.push(Check {
        name: "seeds with a >60% owner",
        value: format!("{:.0}%", share * 100.0),
        threshold: "<= 10%".into(),
        pass: share <= 0.10,
    });
    checks
}

/// Who gained the most provinces, per seed.
pub fn winners(results: &[RunResult]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for r in results {
        let first = r.years.iter().map(|y| y.year).min().unwrap_or(0);
        let last = r.years.iter().map(|y| y.year).max().unwrap_or(0);
        let start: BTreeMap<&str, usize> = r
            .years
            .iter()
            .filter(|y| y.year == first)
            .map(|y| (y.tag.as_str(), y.provinces))
            .collect();
        let best = r
            .years
            .iter()
            .filter(|y| y.year == last)
            .map(|y| {
                (
                    y.provinces as i64 - *start.get(y.tag.as_str()).unwrap_or(&0) as i64,
                    y.tag.clone(),
                )
            })
            .max();
        if let Some((gain, tag)) = best {
            let key = if gain > 0 {
                tag
            } else {
                "(nobody gained)".into()
            };
            *out.entry(key).or_insert(0) += 1;
        }
    }
    out
}
