//! AI v0: utility-based decisions for economy, diplomacy, war, military operations
//! and peace. Every decision is logged as a `DecisionRecord` with the score of each
//! option broken into named terms, so behaviour can be inspected and explained.
//!
//! AI decisions depend only on `World` + `Defs` (never on the log), so the log can be
//! disabled without changing outcomes.

use crate::calendar::Date;
use crate::defs::{Defs, UnitKind};
use crate::diplomacy;
use crate::economy;
use crate::ids::{ArmyId, CountryId, ProvinceId, WarId};
use crate::military;
use crate::rules;
use crate::state::{PeaceOffer, Pending, PendingKind, RecruitOrder, World};
use crate::war;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Layer {
    Economy,
    Diplomacy,
    War,
    Operations,
    Peace,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    pub label: String,
    pub score: f64,
    pub terms: Vec<(String, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DecisionRecord {
    pub date: Date,
    pub country: String,
    pub layer: Layer,
    pub kind: String,
    pub chosen: String,
    pub options: Vec<Choice>,
}

/// Ring buffer of recent decisions per country, plus an optional full trace.
#[derive(Clone, Debug, Default)]
pub struct AiLog {
    pub per_country: BTreeMap<CountryId, VecDeque<DecisionRecord>>,
    pub cap: usize,
    /// When set, every record for these countries is also appended to `trace`.
    pub trace_countries: Option<BTreeSet<CountryId>>,
    pub trace: Vec<DecisionRecord>,
}

impl AiLog {
    pub fn new(cap: usize) -> Self {
        AiLog {
            cap,
            ..Default::default()
        }
    }
    fn push(&mut self, c: CountryId, r: DecisionRecord) {
        if self.cap == 0 && self.trace_countries.is_none() {
            return;
        }
        if self
            .trace_countries
            .as_ref()
            .is_some_and(|s| s.contains(&c))
        {
            self.trace.push(r.clone());
        }
        if self.cap > 0 {
            let q = self.per_country.entry(c).or_default();
            q.push_back(r);
            while q.len() > self.cap {
                q.pop_front();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn record(
    log: &mut AiLog,
    defs: &Defs,
    w: &World,
    c: CountryId,
    layer: Layer,
    kind: &str,
    chosen: String,
    options: Vec<Choice>,
) {
    if log.cap == 0 && log.trace_countries.is_none() {
        return;
    }
    log.push(
        c,
        DecisionRecord {
            date: w.date,
            country: defs.country(c).tag.clone(),
            layer,
            kind: kind.into(),
            chosen,
            options,
        },
    );
}

fn choice(label: impl Into<String>, terms: Vec<(&str, f64)>) -> Choice {
    let score = terms.iter().map(|t| t.1).sum();
    Choice {
        label: label.into(),
        score,
        terms: terms.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
    }
}

fn is_ai(w: &World, c: CountryId) -> bool {
    let country = w.country(c);
    country.active && country.alive && w.player != Some(c)
}

fn ai_countries(w: &World) -> Vec<CountryId> {
    (0..w.countries.len())
        .map(|i| CountryId(i as u16))
        .filter(|&c| is_ai(w, c))
        .collect()
}

// ---------------------------------------------------------------- economy

pub fn monthly(defs: &Defs, w: &mut World, log: &mut AiLog) {
    for c in ai_countries(w) {
        economy_turn(defs, w, log, c);
    }
    for c in ai_countries(w) {
        peace_turn(defs, w, log, c);
    }
    for c in ai_countries(w) {
        war_turn(defs, w, log, c);
    }
    // At peace: armies go home and merge.
    for c in ai_countries(w) {
        if !w.at_war(c) {
            peacetime_armies(defs, w, c);
        }
    }
}

fn threat(defs: &Defs, w: &World, c: CountryId) -> f64 {
    let mine = rules::military_power(defs, w, c).max(1.0);
    let mut worst: f64 = 0.0;
    let mut others: BTreeSet<CountryId> = rules::neighbor_countries(defs, w, c);
    others.extend(w.relations.rivals.iter().filter(|r| r.0 == c).map(|r| r.1));
    for o in others {
        if !w.country(o).active || !w.country(o).alive || w.relations.allied(o, c) {
            continue;
        }
        worst = worst.max(rules::military_power(defs, w, o) / mine);
    }
    worst
}

fn economy_turn(defs: &Defs, w: &mut World, log: &mut AiLog, c: CountryId) {
    let income = rules::tax_income(defs, w, c);
    let fl = rules::force_limit(defs, w, c);
    let queued: u32 = w
        .recruits
        .iter()
        .filter(|r| r.country == c)
        .map(|r| r.count)
        .sum();
    let regs = w.regiments_of(c) as f64 + queued as f64;
    let at_war = w.at_war(c);
    let threat = threat(defs, w, c);
    let admin = defs.defines.economy.admin_cost_share;
    let spend_share = if at_war { 1.0 } else { 0.85 };
    let mix_upkeep = 0.7 * defs.unit(UnitKind::Infantry).upkeep
        + 0.2 * defs.unit(UnitKind::Cavalry).upkeep
        + 0.1 * defs.unit(UnitKind::Artillery).upkeep;
    let avg_upkeep = mix_upkeep * w.country(c).maintenance.max(0.5);
    // Savings fund a bigger army too (spent down over five years).
    let savings = w.country(c).treasury.max(0.0) / 60.0;
    let affordable = ((income * (1.0 - admin) * spend_share - rules::interest(w, c) + savings)
        / avg_upkeep)
        .max(0.0);
    let rich = w.country(c).treasury > 24.0 * income.max(1.0);
    let desire_share = if at_war {
        1.0
    } else {
        (0.55 + 0.35 * (threat - 0.6).clamp(0.0, 1.0) + if rich { 0.3 } else { 0.0 }).min(1.0)
    };
    let target = (fl * desire_share).min(affordable);
    let treasury = w.country(c).treasury;
    let reserve = if at_war { 0.0 } else { 2.0 * income };
    let mut chosen = "hold".to_string();

    if regs + 0.5 < target && w.country(c).bankrupt_until.is_none() {
        let mut n = ((target - regs).ceil() as u32).min(8);
        let manpower = w.country(c).manpower;
        n = n.min(manpower.floor() as u32);
        let cost_each = 0.7 * defs.unit(UnitKind::Infantry).cost
            + 0.2 * defs.unit(UnitKind::Cavalry).cost
            + 0.1 * defs.unit(UnitKind::Artillery).cost;
        n = n.min(((treasury - reserve) / cost_each).max(0.0).floor() as u32);
        if n > 0 {
            let site = recruit_site(defs, w, c);
            let cav = (n as f64 * 0.2).round() as u32;
            let art = (n as f64 * 0.1).floor() as u32;
            let inf = n - cav - art;
            for (kind, count) in [
                (UnitKind::Infantry, inf),
                (UnitKind::Cavalry, cav),
                (UnitKind::Artillery, art),
            ] {
                if count > 0 {
                    let _ = recruit(defs, w, c, site, kind, count);
                }
            }
            chosen = format!("recruit {n} at {}", defs.province(site).name);
        }
    } else if !at_war && regs > affordable * 1.15 + 1.0 {
        let excess = (regs - affordable * 1.05).ceil() as usize;
        disband_regiments(w, c, excess);
        chosen = format!("disband {excess}");
    }

    if !at_war {
        if let Some(loan) = w.country(c).loans.first().cloned() {
            if w.country(c).treasury > loan.amount + 3.0 * income {
                economy::repay_loan(w, c);
                chosen.push_str(", repay loan");
            }
        }
    }
    let months_saved = w.country(c).treasury / income.max(1.0);
    let tax_level = if !w.country(c).loans.is_empty() || months_saved < 3.0 {
        2
    } else if months_saved > 36.0 && !at_war && regs + 1.0 >= target {
        0
    } else {
        1
    };
    w.country_mut(c).tax_level = tax_level;
    let balance = w.country(c).ledger.balance();
    let maint = if at_war || threat > 1.2 || balance > 0.0 {
        1.0
    } else {
        0.6
    };
    w.country_mut(c).maintenance = maint;

    let options = vec![choice(
        format!("army target {target:.0}"),
        vec![
            ("force limit", fl),
            ("desire share", desire_share),
            ("affordable regiments", affordable),
            ("current+queued", regs),
            ("threat ratio", threat),
            ("treasury", treasury),
        ],
    )];
    record(log, defs, w, c, Layer::Economy, "budget", chosen, options);
}

/// Men of `c` stationed in or marching to each province.
fn garrisoned(w: &World, c: CountryId) -> BTreeMap<ProvinceId, f64> {
    let mut m = BTreeMap::new();
    for a in w.armies_of(c) {
        let at = a.path.last().copied().unwrap_or(a.location);
        *m.entry(at).or_insert(0.0) += a.men();
    }
    for r in w.recruits.iter().filter(|r| r.country == c) {
        *m.entry(r.province).or_insert(0.0) += r.count as f64;
    }
    m
}

/// Own, controlled province with the most spare supply (capital wins ties).
fn recruit_site(defs: &Defs, w: &World, c: CountryId) -> ProvinceId {
    let cap = defs.country(c).capital;
    let here = garrisoned(w, c);
    let spare =
        |p: ProvinceId| rules::supply_limit(defs, w, c, p) - here.get(&p).copied().unwrap_or(0.0);
    w.provinces_of(c)
        .filter(|&p| w.province(p).controller == Some(c))
        .max_by(|&a, &b| {
            spare(a)
                .partial_cmp(&spare(b))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then((a == cap).cmp(&(b == cap)))
                .then(b.cmp(&a))
        })
        .unwrap_or(cap)
}

/// Validates and queues a recruitment order (shared with player commands).
pub fn recruit(
    defs: &Defs,
    w: &mut World,
    c: CountryId,
    p: ProvinceId,
    kind: UnitKind,
    count: u32,
) -> Result<(), String> {
    if count == 0 {
        return Err("nothing to recruit".into());
    }
    let prov = w.province(p);
    if prov.owner != Some(c) || prov.controller != Some(c) {
        return Err("you must own and control the province".into());
    }
    let u = defs.unit(kind);
    let cost = u.cost * count as f64;
    if w.country(c).treasury < cost {
        return Err(format!("needs {cost:.0} crowns"));
    }
    if w.country(c).manpower < count as f64 {
        return Err(format!("needs {count}k manpower"));
    }
    let done = w.date.add_days(u.days as i64);
    let country = w.country_mut(c);
    country.treasury -= cost;
    country.manpower -= count as f64;
    w.recruits.push(RecruitOrder {
        country: c,
        province: p,
        kind,
        count,
        done,
    });
    Ok(())
}

fn disband_regiments(w: &mut World, c: CountryId, mut n: usize) {
    let mut ids: Vec<(usize, ArmyId)> = w.armies_of(c).map(|a| (a.regiments.len(), a.id)).collect();
    ids.sort_by(|a, b| b.cmp(a));
    for (_, id) in ids {
        if n == 0 {
            break;
        }
        if w.in_battle(id) {
            continue;
        }
        let a = w.armies.get_mut(&id).expect("army");
        a.regiments.sort_by(|x, y| {
            y.strength
                .partial_cmp(&x.strength)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let drop = n.min(a.regiments.len());
        let keep = a.regiments.len() - drop;
        a.regiments.truncate(keep);
        n -= drop;
    }
    w.armies.retain(|_, a| !a.regiments.is_empty());
}

// ---------------------------------------------------------------- diplomacy

fn alliance_terms(defs: &Defs, w: &World, c: CountryId, k: CountryId) -> Vec<(&'static str, f64)> {
    let mut t = Vec::new();
    t.push(("opinion", rules::opinion(defs, w, c, k) * 0.3));
    if w.relations.rivals.contains(&(c, k)) || w.relations.rivals.contains(&(k, c)) {
        t.push(("rival", -100.0));
    }
    let my_rivals: BTreeSet<CountryId> = w
        .relations
        .rivals
        .iter()
        .filter(|r| r.0 == c)
        .map(|r| r.1)
        .collect();
    let their_rivals: BTreeSet<CountryId> = w
        .relations
        .rivals
        .iter()
        .filter(|r| r.0 == k)
        .map(|r| r.1)
        .collect();
    if my_rivals.intersection(&their_rivals).next().is_some() {
        t.push(("common rival", 30.0));
    }
    let mine = rules::military_power(defs, w, c).max(1.0);
    let theirs = rules::military_power(defs, w, k);
    t.push(("their strength", (theirs / mine * 10.0).clamp(0.0, 20.0)));
    let threat = threat(defs, w, c);
    if threat > 1.0 {
        t.push(("we feel threatened", ((threat - 1.0) * 20.0).min(25.0)));
    }
    let near = rules::neighbor_countries(defs, w, c);
    let theirs_near = rules::neighbor_countries(defs, w, k);
    if near.contains(&k) {
        t.push(("neighbors", 5.0));
    } else if near.intersection(&theirs_near).next().is_none() {
        t.push(("far away", -20.0));
    }
    // Allied to someone we consider a rival.
    if w.relations.allies(k).iter().any(|a| my_rivals.contains(a)) {
        t.push(("allied to our rival", -40.0));
    }
    t.push(("base", -5.0));
    t
}

pub fn accepts_alliance(
    defs: &Defs,
    w: &World,
    log: &mut AiLog,
    c: CountryId,
    from: CountryId,
) -> bool {
    if diplomacy::can_ally(defs, w, c, from).is_err() {
        return false;
    }
    let ch = choice(
        defs.country(from).tag.clone(),
        alliance_terms(defs, w, c, from),
    );
    let ok = ch.score >= 25.0;
    let chosen = if ok {
        "accept alliance"
    } else {
        "decline alliance"
    };
    record(
        log,
        defs,
        w,
        c,
        Layer::Diplomacy,
        "alliance offer",
        chosen.into(),
        vec![ch],
    );
    ok
}

pub fn quarterly(defs: &Defs, w: &mut World, log: &mut AiLog) {
    for c in ai_countries(w) {
        diplomacy_turn(defs, w, log, c);
    }
}

fn diplomacy_turn(defs: &Defs, w: &mut World, log: &mut AiLog, c: CountryId) {
    // Drop allies we have come to dislike (not mid-war).
    if !w.at_war(c) {
        for ally in w.relations.allies(c) {
            let op = rules::opinion(defs, w, c, ally);
            if op < -25.0 && !w.at_war(ally) {
                let _ = diplomacy::break_alliance(w, c, ally);
                record(
                    log,
                    defs,
                    w,
                    c,
                    Layer::Diplomacy,
                    "review alliances",
                    format!("break alliance with {}", defs.country(ally).tag),
                    vec![choice(
                        defs.country(ally).tag.clone(),
                        rules::opinion_terms(defs, w, c, ally),
                    )],
                );
            }
        }
    }
    // Alliances.
    if w.relations.allies(c).len() < 2 && !w.at_war(c) {
        let mut options = Vec::new();
        for i in 0..w.countries.len() {
            let k = CountryId(i as u16);
            if diplomacy::can_ally(defs, w, c, k).is_err() {
                continue;
            }
            let mine = choice(defs.country(k).tag.clone(), alliance_terms(defs, w, c, k));
            let theirs: f64 = alliance_terms(defs, w, k, c).iter().map(|t| t.1).sum();
            let mut ch = mine;
            ch.terms.push((
                "their interest (est.)".into(),
                if theirs >= 25.0 { 0.0 } else { -50.0 },
            ));
            ch.score = ch.terms.iter().map(|t| t.1).sum();
            options.push((k, ch));
        }
        options.sort_by(|a, b| {
            b.1.score
                .partial_cmp(&a.1.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        let best = options
            .first()
            .filter(|(_, ch)| ch.score >= 30.0)
            .map(|(k, _)| *k);
        let chosen = match best {
            Some(k) => {
                let _ = diplomacy::propose_alliance(defs, w, log, c, k);
                format!("propose alliance to {}", defs.country(k).tag)
            }
            None => "no alliance".into(),
        };
        let opts = options.into_iter().take(5).map(|(_, ch)| ch).collect();
        record(
            log,
            defs,
            w,
            c,
            Layer::Diplomacy,
            "seek alliance",
            chosen,
            opts,
        );
    }

    // Claims.
    let aggression = defs.country(c).aggression;
    let fabricating = w.fabrications.iter().any(|f| f.country == c);
    let claims = w.claims.keys().filter(|(k, _)| *k == c).count();
    if aggression >= 0.25 && !fabricating && claims < 2 && !w.at_war(c) {
        let mine = rules::military_power(defs, w, c).max(1.0);
        let mut options: Vec<(ProvinceId, Choice)> = Vec::new();
        for t in rules::neighbor_countries(defs, w, c) {
            if !w.country(t).active || w.relations.allied(c, t) {
                continue;
            }
            let ratio = rules::military_power(defs, w, t) / mine;
            for p in w.provinces_of(t) {
                if diplomacy::can_fabricate(defs, w, c, p).is_err() {
                    continue;
                }
                let terms = vec![
                    ("value", w.province(p).pop_k / 20.0),
                    ("target weakness", (1.0 - ratio) * 20.0),
                    (
                        "rival",
                        if w.relations.rivals.contains(&(c, t)) {
                            10.0
                        } else {
                            0.0
                        },
                    ),
                    ("aggression", aggression * 10.0),
                ];
                options.push((p, choice(defs.province(p).name.clone(), terms)));
            }
        }
        options.sort_by(|a, b| {
            b.1.score
                .partial_cmp(&a.1.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        let best = options
            .first()
            .filter(|(_, ch)| ch.score > 10.0)
            .map(|(p, _)| *p);
        let chosen = match best {
            Some(p) => match diplomacy::fabricate(defs, w, c, p) {
                Ok(()) => format!("fabricate claim on {}", defs.province(p).name),
                Err(e) => format!("cannot fabricate: {e}"),
            },
            None => "no claim".into(),
        };
        let opts = options.into_iter().take(5).map(|(_, ch)| ch).collect();
        record(log, defs, w, c, Layer::Diplomacy, "claims", chosen, opts);
    }
}

// ---------------------------------------------------------------- war

fn p_join_offensive(
    defs: &Defs,
    w: &World,
    ally: CountryId,
    leader: CountryId,
    target: CountryId,
) -> f64 {
    if !w.country(ally).active || w.at_war(ally) || w.relations.allied(ally, target) {
        return 0.0;
    }
    let op = rules::opinion(defs, w, ally, leader);
    if op > 30.0 {
        0.8
    } else if op > 0.0 {
        0.5
    } else {
        0.2
    }
}

fn p_join_defensive(
    defs: &Defs,
    w: &World,
    ally: CountryId,
    leader: CountryId,
    attacker: CountryId,
) -> f64 {
    if !w.country(ally).active || w.relations.allied(ally, attacker) {
        return 0.0;
    }
    if rules::opinion(defs, w, ally, leader) > -10.0 {
        0.9
    } else {
        0.4
    }
}

/// Expected (attacker side, defender side) power if `c` attacks `t` now.
pub fn expected_power(defs: &Defs, w: &World, c: CountryId, t: CountryId) -> (f64, f64) {
    let mut ours = rules::military_power(defs, w, c);
    for a in w.relations.allies(c) {
        ours += rules::military_power(defs, w, a) * p_join_offensive(defs, w, a, c, t);
    }
    let mut theirs = rules::military_power(defs, w, t);
    for a in w.relations.allies(t) {
        theirs += rules::military_power(defs, w, a) * p_join_defensive(defs, w, a, t, c);
    }
    (ours, theirs)
}

fn war_turn(defs: &Defs, w: &mut World, log: &mut AiLog, c: CountryId) {
    let country = w.country(c);
    if w.at_war(c)
        || country.stability < 0
        || country.bankrupt_until.is_some()
        || country.treasury < 0.0
        || country.war_exhaustion > 3.0
    {
        return;
    }
    // Only consider war once a quarter to avoid flip-flopping.
    if !(w.date.month - 1).is_multiple_of(3) {
        return;
    }
    let aggression = defs.country(c).aggression;
    let risk = defs.country(c).risk;
    let threshold = 1.6 - 0.6 * risk;
    let mobilized = w.regiments_of(c) as f64 / (rules::force_limit(defs, w, c) * 0.6).max(1.0);
    let ledger = &w.country(c).ledger;
    let monthly_costs = (ledger.army_upkeep + ledger.admin + ledger.interest).max(1.0);
    let war_chest = w.country(c).treasury / monthly_costs;
    let loans = w.country(c).loans.len();
    let mut options: Vec<(ProvinceId, Choice)> = Vec::new();
    let claims: Vec<ProvinceId> = w
        .claims
        .iter()
        .filter(|((k, _), until)| *k == c && **until > w.date)
        .map(|((_, p), _)| *p)
        .collect();
    for p in claims {
        let Ok(t) = war::can_declare(defs, w, c, p) else {
            continue;
        };
        let (ours, theirs) = expected_power(defs, w, c, t);
        let ratio = ours / theirs.max(1.0);
        let own_pop = rules::country_pop(defs, w, c).max(1.0);
        let gain = (10.0 + 100.0 * w.province(p).pop_k / own_pop).min(30.0);
        let rival = if w.relations.rivals.contains(&(c, t)) {
            15.0
        } else {
            0.0
        };
        // A stronger rival (with its allies) at our back makes side wars dangerous.
        let own = rules::military_power(defs, w, c).max(1.0);
        let back_threat = w
            .relations
            .rivals
            .iter()
            .filter(|r| r.0 == c && r.1 != t && w.country(r.1).active && !w.at_war(r.1))
            .map(|r| {
                let rival = r.1;
                let theirs: f64 = rules::military_power(defs, w, rival)
                    + w.relations
                        .allies(rival)
                        .iter()
                        .map(|&a| 0.5 * rules::military_power(defs, w, a))
                        .sum::<f64>();
                ((theirs / own - 0.8) / 0.7).clamp(0.0, 1.0)
            })
            .fold(0.0, f64::max);
        let neighbors = rules::neighbor_countries(defs, w, c);
        let ae_sum: f64 = neighbors.iter().map(|&k| w.relations.ae(k, c)).sum();
        let ae_fear = ae_sum / neighbors.len().max(1) as f64;
        let terms = vec![
            ("gain", aggression * gain),
            ("neighbors' fear of us (AE)", -0.5 * ae_fear),
            ("rivalry", aggression * rival),
            (
                "power ratio shortfall",
                -60.0 * (threshold - ratio).max(0.0),
            ),
            ("power ratio", ratio),
            ("stronger rival at our back", -30.0 * back_threat),
            ("army not mobilized", -30.0 * (1.0 - mobilized).max(0.0)),
            (
                "debt",
                -5.0 * loans as f64 - if war_chest < 0.0 { 10.0 } else { 0.0 },
            ),
            ("base caution", -8.0),
        ];
        let mut ch = choice(
            format!("{} ({})", defs.province(p).name, defs.country(t).tag),
            terms,
        );
        ch.score -= ratio; // "power ratio" is informational only
        options.push((p, ch));
    }
    if options.is_empty() {
        return;
    }
    options.sort_by(|a, b| {
        b.1.score
            .partial_cmp(&a.1.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    let best = options
        .first()
        .filter(|(_, ch)| ch.score > 0.0)
        .map(|(p, _)| *p);
    let chosen = match best {
        Some(p) => match war::declare_war(defs, w, log, c, p) {
            Ok(_) => format!("declare war for {}", defs.province(p).name),
            Err(e) => format!("cannot declare: {e}"),
        },
        None => "stay at peace".into(),
    };
    let opts = options.into_iter().take(5).map(|(_, ch)| ch).collect();
    record(log, defs, w, c, Layer::War, "declare war?", chosen, opts);
}

pub fn accepts_call(
    defs: &Defs,
    w: &World,
    log: &mut AiLog,
    ally: CountryId,
    war: WarId,
    attacker_side: bool,
) -> bool {
    let Some(wr) = w.war(war) else { return false };
    let leader = if attacker_side {
        wr.attacker_leader()
    } else {
        wr.defender_leader()
    };
    let enemy = if attacker_side {
        wr.defender_leader()
    } else {
        wr.attacker_leader()
    };
    let side: Vec<CountryId> = if attacker_side {
        wr.attackers.clone()
    } else {
        wr.defenders.clone()
    };
    let mut ours: f64 = side
        .iter()
        .map(|&c| rules::military_power(defs, w, c))
        .sum();
    ours += rules::military_power(defs, w, ally);
    let theirs = rules::military_power(defs, w, enemy);
    let ratio = theirs / ours.max(1.0);
    let mut terms = vec![(
        "opinion of leader",
        rules::opinion(defs, w, ally, leader) * 0.5,
    )];
    if w.at_war(ally) {
        terms.push(("already at war", -100.0));
    }
    if attacker_side {
        terms.push(("offensive war", 10.0));
        terms.push(("enemy too strong", -40.0 * (ratio - 0.8).max(0.0)));
    } else {
        terms.push(("defensive duty", 40.0));
        terms.push(("enemy too strong", -30.0 * (ratio - 1.5).max(0.0)));
    }
    if w.relations.rivals.contains(&(ally, enemy)) {
        terms.push(("enemy is our rival", 30.0));
    }
    let ch = choice(defs.country(leader).tag.clone(), terms);
    let ok = ch.score > 0.0;
    record(
        log,
        defs,
        w,
        ally,
        Layer::War,
        "call to arms",
        if ok { "join" } else { "refuse" }.into(),
        vec![ch],
    );
    ok
}

// ---------------------------------------------------------------- peace

fn peace_turn(defs: &Defs, w: &mut World, log: &mut AiLog, c: CountryId) {
    let wars: Vec<WarId> = w.wars_of(c).map(|x| x.id).collect();
    for id in wars {
        let Some(wr) = w.war(id).cloned() else {
            continue;
        };
        let months = (wr.started.days_until(w.date) / 30) as u32;
        if months < 3 || !months.is_multiple_of(2) {
            continue;
        }
        let side = wr.side_of(c).expect("participant");
        let ws = war::war_score(w, &wr).total;
        let ws_me = if side == 0 { ws } else { -ws };
        let enemy_leader = if side == 0 {
            wr.defender_leader()
        } else {
            wr.attacker_leader()
        };
        if !wr.is_leader(c) {
            // Minor participants seek a separate peace when it goes badly.
            let occ = economy::occupied_share(w, c);
            if occ > 0.4 || w.country(c).war_exhaustion > 10.0 {
                let offer = PeaceOffer {
                    war: id,
                    from: c,
                    to: enemy_leader,
                    concede: false,
                    provinces: vec![],
                    gold: 0.0,
                };
                send_offer(defs, w, log, offer, "separate white peace");
            }
            continue;
        }
        // War leader: ask for what we can get (after a year, unless decisive), or cut losses.
        if ws_me >= 50.0 || (ws_me >= 10.0 && months >= 12) {
            let offer = best_demand(defs, w, &wr, c, enemy_leader);
            if !offer.is_white() {
                send_offer(defs, w, log, offer, "demand");
                continue;
            }
        }
        let weary = w.country(c).war_exhaustion >= 8.0 && ws_me <= 5.0;
        if months >= 12 && (ws_me <= -20.0 || weary || months >= 60) {
            let white = PeaceOffer {
                war: id,
                from: c,
                to: enemy_leader,
                concede: false,
                provinces: vec![],
                gold: 0.0,
            };
            if war::evaluate(defs, w, &white).accepts() || w.player == Some(enemy_leader) {
                send_offer(defs, w, log, white, "white peace");
            } else if ws_me <= -35.0 {
                let offer = best_concession(defs, w, &wr, c, enemy_leader);
                send_offer(defs, w, log, offer, "concede");
            }
        }
    }
}

/// Greedy: goal first, then most valuable occupied provinces, while the enemy would accept.
fn best_demand(
    defs: &Defs,
    w: &World,
    wr: &crate::state::War,
    c: CountryId,
    enemy: CountryId,
) -> PeaceOffer {
    let side = wr.side_of(c).expect("participant");
    let mut cands: Vec<ProvinceId> = w
        .provinces_of(enemy)
        .filter(|&p| {
            w.province(p)
                .controller
                .is_some_and(|ctl| wr.side(side).contains(&ctl))
        })
        .collect();
    cands.sort_by(|&a, &b| {
        let ga = a == wr.goal;
        let gb = b == wr.goal;
        gb.cmp(&ga)
            .then(
                w.province(b)
                    .pop_k
                    .partial_cmp(&w.province(a).pop_k)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.cmp(&b))
    });
    let mut offer = PeaceOffer {
        war: wr.id,
        from: c,
        to: enemy,
        concede: false,
        provinces: vec![],
        gold: 0.0,
    };
    let acceptable = |o: &PeaceOffer| {
        if w.player == Some(enemy) {
            // Ask the player for no more than we have earned.
            let _ = side;
            war::offer_cost(defs, w, o) <= -war::individual_score(w, wr, enemy)
        } else {
            war::evaluate(defs, w, o).accepts()
        }
    };
    // Only provinces we can hold: the goal, our claims, or land contiguous with ours
    // (or with provinces already in this demand).
    let mut held: BTreeSet<ProvinceId> = w.provinces_of(c).collect();
    let mut pending = cands;
    loop {
        let mut progressed = false;
        let mut rest = Vec::new();
        for p in pending {
            if offer.provinces.len() + 1 >= w.provinces_of(enemy).count() {
                break; // never annex a whole country in one go
            }
            let contiguous = defs
                .province(p)
                .neighbors
                .iter()
                .any(|(n, _)| held.contains(n));
            if !(p == wr.goal || war::has_claim(w, c, p) || contiguous) {
                rest.push(p);
                continue;
            }
            offer.provinces.push(p);
            if acceptable(&offer) {
                held.insert(p);
                progressed = true;
            } else {
                offer.provinces.pop();
            }
        }
        pending = rest;
        if !progressed || pending.is_empty() {
            break;
        }
    }
    if offer.provinces.is_empty() {
        let income = w.country(enemy).ledger.tax * 12.0;
        for frac in [0.5, 0.25, 0.1] {
            offer.gold = (income * frac).round();
            if offer.gold > 0.0 && acceptable(&offer) {
                break;
            }
            offer.gold = 0.0;
        }
    }
    offer
}

fn best_concession(
    defs: &Defs,
    w: &World,
    wr: &crate::state::War,
    c: CountryId,
    enemy: CountryId,
) -> PeaceOffer {
    let side = wr.side_of(c).expect("participant");
    let mut cands: Vec<ProvinceId> = w
        .provinces_of(c)
        .filter(|&p| {
            w.province(p)
                .controller
                .is_some_and(|ctl| wr.side(1 - side).contains(&ctl))
        })
        .collect();
    cands.sort_by(|&a, &b| {
        (b == wr.goal)
            .cmp(&(a == wr.goal))
            .then(
                w.province(a)
                    .pop_k
                    .partial_cmp(&w.province(b).pop_k)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.cmp(&b))
    });
    let mut offer = PeaceOffer {
        war: wr.id,
        from: c,
        to: enemy,
        concede: true,
        provinces: vec![],
        gold: 0.0,
    };
    for p in cands {
        if offer.provinces.len() + 1 >= w.provinces_of(c).count() {
            break;
        }
        offer.provinces.push(p);
        if war::evaluate(defs, w, &offer).accepts() {
            break;
        }
    }
    offer
}

fn send_offer(defs: &Defs, w: &mut World, log: &mut AiLog, offer: PeaceOffer, label: &str) {
    if war::validate_offer(defs, w, &offer).is_err() {
        return;
    }
    let acc = war::evaluate(defs, w, &offer);
    let terms: Vec<(&str, f64)> = acc.terms();
    let names: Vec<String> = offer
        .provinces
        .iter()
        .map(|&p| defs.province(p).name.clone())
        .collect();
    let desc = format!(
        "{label} to {}: {}{}",
        defs.country(offer.to).tag,
        if names.is_empty() {
            "nothing".to_string()
        } else {
            names.join(", ")
        },
        if offer.gold > 0.0 {
            format!(" + {:.0} gold", offer.gold)
        } else {
            String::new()
        }
    );
    let from = offer.from;
    if w.player == Some(offer.to) {
        let already = w.pending.iter().any(|p| {
            p.from == from && matches!(&p.kind, PendingKind::Peace(o) if o.war == offer.war)
        });
        if !already {
            let id = crate::ids::PendingId(w.next_pending);
            w.next_pending += 1;
            let to = offer.to;
            w.pending.push(Pending {
                id,
                from,
                to,
                kind: PendingKind::Peace(offer),
                expires: w.date.add_days(30),
            });
        }
        record(
            log,
            defs,
            w,
            from,
            Layer::Peace,
            "peace offer",
            format!("{desc} (sent to player)"),
            vec![choice(label, terms)],
        );
        return;
    }
    let accepted = acc.accepts();
    record(
        log,
        defs,
        w,
        from,
        Layer::Peace,
        "peace offer",
        format!("{desc}: {}", if accepted { "accepted" } else { "rejected" }),
        vec![choice(label, terms)],
    );
    if accepted {
        war::apply_peace(defs, w, &offer);
    }
}

// ---------------------------------------------------------------- operations

/// Every 5 days (staggered by country): military operations for AI countries at war.
pub fn daily(defs: &Defs, w: &mut World, log: &mut AiLog) {
    let day = w.date.ordinal();
    for c in ai_countries(w) {
        if (day + c.0 as i64).rem_euclid(5) == 0 && w.at_war(c) {
            operations(defs, w, log, c);
        }
    }
}

/// Merges idle own armies sharing a province while the result stays within
/// `supply_mult` x the local supply limit.
fn merge_idle(defs: &Defs, w: &mut World, c: CountryId, supply_mult: f64) {
    let mut by_loc: BTreeMap<ProvinceId, Vec<ArmyId>> = BTreeMap::new();
    for a in w.armies_of(c) {
        if a.path.is_empty() && !a.retreating {
            by_loc.entry(a.location).or_default().push(a.id);
        }
    }
    for (loc, ids) in by_loc {
        let ids: Vec<ArmyId> = ids.into_iter().filter(|id| !w.in_battle(*id)).collect();
        if ids.len() < 2 {
            continue;
        }
        let cap = (rules::supply_limit(defs, w, c, loc) * supply_mult).max(1.0);
        let mut total = w.armies[&ids[0]].men();
        for id in &ids[1..] {
            let men = w.armies[id].men();
            if total + men > cap {
                continue;
            }
            total += men;
            let a = w.armies.remove(id).expect("army");
            let first = w.armies.get_mut(&ids[0]).expect("army");
            let m0 = first.men();
            first.morale = (first.morale * m0 + a.morale * men) / (m0 + men).max(1e-6);
            first.regiments.extend(a.regiments);
        }
    }
}

fn peacetime_armies(defs: &Defs, w: &mut World, c: CountryId) {
    let cap = defs.country(c).capital;
    let ids: Vec<ArmyId> = w.armies_of(c).map(|a| a.id).collect();
    for id in &ids {
        let a = &w.armies[id];
        if a.retreating || a.is_moving() || w.in_battle(*id) {
            continue;
        }
        if w.province(a.location).owner != Some(c) {
            military::order_move(defs, w, *id, cap);
        }
    }
    merge_idle(defs, w, c, 1.0);
    // Split armies that exceed the local supply limit and station the surplus elsewhere.
    let ids: Vec<ArmyId> = w.armies_of(c).map(|a| a.id).collect();
    for id in ids {
        let Some(a) = w.armies.get(&id) else { continue };
        if a.retreating
            || a.is_moving()
            || w.in_battle(id)
            || w.province(a.location).owner != Some(c)
        {
            continue;
        }
        let limit = rules::supply_limit(defs, w, c, a.location);
        let men = a.men();
        if men <= limit * 1.05 || a.regiments.len() < 2 {
            continue;
        }
        let here = garrisoned(w, c);
        let from = a.location;
        let dist = rules::days_to_all(defs, w, c, from);
        let target = w
            .provinces_of(c)
            .filter(|&p| {
                p != from && dist[p.index()] != u32::MAX && w.province(p).controller == Some(c)
            })
            .map(|p| {
                (
                    p,
                    rules::supply_limit(defs, w, c, p) - here.get(&p).copied().unwrap_or(0.0),
                )
            })
            .filter(|&(_, spare)| spare >= 3.0)
            .max_by(|x, y| {
                let sx = x.1 - dist[x.0.index()] as f64 * 0.2;
                let sy = y.1 - dist[y.0.index()] as f64 * 0.2;
                sx.partial_cmp(&sy)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(y.0.cmp(&x.0))
            });
        let Some((dest, spare)) = target else {
            continue;
        };
        let detach = ((men - limit).min(spare)).ceil() as usize;
        if detach == 0 {
            continue;
        }
        let a = w.armies.get_mut(&id).expect("army");
        // Detach a proportional slice so every garrison keeps a mix of arms.
        a.regiments.sort_by(|x, y| {
            x.kind.cmp(&y.kind).then(
                y.strength
                    .partial_cmp(&x.strength)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
        });
        let n = a.regiments.len();
        let detach = detach.min(n - 1);
        let step = n as f64 / detach as f64;
        let mut picked: Vec<usize> = (0..detach)
            .map(|i| ((i as f64 * step) as usize).min(n - 1))
            .collect();
        picked.dedup();
        let mut moved = Vec::new();
        for &i in picked.iter().rev() {
            moved.push(a.regiments.remove(i));
        }
        let morale = a.morale;
        let name = format!("Garrison of {}", defs.province(dest).name);
        let nid = military::spawn_army(defs, w, c, from, name, [0, 0, 0]);
        let b = w.armies.get_mut(&nid).expect("new army");
        b.regiments = moved;
        b.morale = morale;
        military::order_move(defs, w, nid, dest);
    }
}

fn operations(defs: &Defs, w: &mut World, log: &mut AiLog, c: CountryId) {
    merge_idle(defs, w, c, 2.5);
    let enemies: BTreeSet<CountryId> = w
        .wars_of(c)
        .flat_map(|wr| wr.side(1 - wr.side_of(c).expect("participant")).to_vec())
        .collect();
    let goals: BTreeSet<ProvinceId> = w.wars_of(c).map(|wr| wr.goal).collect();
    let hostile_armies: Vec<(ArmyId, ProvinceId, f64)> = w
        .armies
        .values()
        .filter(|a| enemies.contains(&a.owner) && !a.retreating)
        .map(|a| (a.id, a.location, rules::army_power(defs, w, a)))
        .collect();
    let mut taken: BTreeSet<ProvinceId> = BTreeSet::new();
    let my_armies: Vec<ArmyId> = w.armies_of(c).map(|a| a.id).collect();
    // The main army: the largest one not retreating.
    let main = w
        .armies_of(c)
        .filter(|a| !a.retreating)
        .max_by(|a, b| {
            a.men()
                .partial_cmp(&b.men())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.id.cmp(&a.id))
        })
        .map(|a| (a.id, a.location, a.path.last().copied(), a.men()));
    let max_morale = defs.defines.military.max_morale * w.country(c).maintenance;
    for id in my_armies {
        let Some(a) = w.armies.get(&id) else { continue };
        if a.retreating || w.in_battle(id) {
            continue;
        }
        let here = a.location;
        let power = rules::army_power(defs, w, a);
        let men = a.men();
        let artillery = a.count(UnitKind::Artillery);
        let current_dest = a.path.last().copied();
        let mut options: Vec<(ProvinceId, Choice)> = Vec::new();

        // Threats nearby: flee if a much stronger enemy is close.
        let dist = rules::days_to_all(defs, w, c, here);
        let reach = |to: ProvinceId| (dist[to.index()] != u32::MAX).then(|| (dist[to.index()], ()));
        let mut threatened = false;
        for &(_, loc, hp) in &hostile_armies {
            if hp > 1.3 * power {
                if let Some((days, _)) = reach(loc) {
                    if days <= 10 {
                        threatened = true;
                    }
                }
            }
        }
        // Exhausted armies recover before doing anything else.
        let rested = a.morale >= 0.6 * max_morale;
        if !rested {
            let safe = w
                .provinces_of(c)
                .filter(|&p| w.province(p).controller == Some(c))
                .min_by_key(|&p| (dist[p.index()], p.0));
            if let Some(safe) = safe {
                options.push((
                    safe,
                    choice(
                        format!("recover at {}", defs.province(safe).name),
                        vec![("low morale", 90.0)],
                    ),
                ));
            }
        }
        // Detachments join the main army instead of fighting alone.
        if let Some((main_id, main_loc, main_dest, main_men)) = main {
            if main_id != id && men < 0.4 * main_men {
                let meet = main_dest.unwrap_or(main_loc);
                if let Some((days, _)) = reach(meet) {
                    if days <= 25 {
                        options.push((
                            meet,
                            choice(
                                "join the main army",
                                vec![("concentrate forces", 65.0), ("distance", -(days as f64))],
                            ),
                        ));
                    }
                }
            }
        }
        if threatened {
            let cap = defs.country(c).capital;
            let safe = w
                .provinces_of(c)
                .filter(|&p| w.province(p).fort > 0 && w.province(p).controller == Some(c))
                .min_by_key(|&p| (dist[p.index()], p.0))
                .unwrap_or(cap);
            options.push((
                safe,
                choice(
                    format!("fall back to {}", defs.province(safe).name),
                    vec![("outnumbered nearby", 70.0)],
                ),
            ));
        }

        // Attack weaker enemy armies.
        for &(_, loc, hp) in &hostile_armies {
            let def_steps = defs.terrain(defs.province(loc).terrain).defense as f64;
            let effective = hp / (1.0 - 0.25 * def_steps).max(0.25);
            if power < 1.2 * effective || !rested {
                continue;
            }
            let Some((days, _)) = reach(loc) else {
                continue;
            };
            if days > 20 {
                continue;
            }
            let terms = vec![
                ("destroy enemy army", 80.0),
                ("distance", -2.0 * days as f64),
                (
                    "our advantage",
                    ((power / effective.max(1.0)) - 1.2).min(2.0) * 10.0,
                ),
                (
                    "keep plan",
                    if current_dest == Some(loc) { 8.0 } else { 0.0 },
                ),
            ];
            options.push((
                loc,
                choice(format!("attack army at {}", defs.province(loc).name), terms),
            ));
        }

        // Sieges, occupation and liberation.
        for pi in 0..w.provinces.len() {
            let p = ProvinceId(pi as u16);
            let prov = w.province(p);
            let Some(ctl) = prov.controller else { continue };
            let liberate = prov
                .owner
                .is_some_and(|o| o == c || w.relations.allied(o, c))
                && enemies.contains(&ctl);
            let occupy = enemies.contains(&ctl) && !liberate;
            if !liberate && !occupy {
                continue;
            }
            if (prov.fort as f64) * defs.defines.military.siege_men_per_fort_level > men {
                continue;
            }
            let Some((days, _)) = reach(p) else { continue };
            if days > 45 {
                continue;
            }
            let enemy_near = hostile_armies.iter().any(|&(_, loc, hp)| {
                hp > power
                    && (loc == p || defs.province(p).neighbors.iter().any(|&(n, _)| n == loc))
            });
            let terms = vec![
                ("take ground", 50.0),
                ("value", prov.pop_k / 20.0),
                ("war goal", if goals.contains(&p) { 25.0 } else { 0.0 }),
                ("liberate our land", if liberate { 20.0 } else { 0.0 }),
                (
                    "fort",
                    -(prov.fort as f64) * (12.0 - 2.0 * artillery.min(5) as f64),
                ),
                ("distance", -(days as f64)),
                (
                    "already targeted",
                    if taken.contains(&p) { -30.0 } else { 0.0 },
                ),
                ("enemy army nearby", if enemy_near { -40.0 } else { 0.0 }),
                (
                    "keep plan",
                    if current_dest == Some(p) || (here == p && prov.siege.is_some()) {
                        10.0
                    } else {
                        0.0
                    },
                ),
            ];
            options.push((
                p,
                choice(format!("besiege {}", defs.province(p).name), terms),
            ));
        }

        options.sort_by(|a, b| {
            b.1.score
                .partial_cmp(&a.1.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        let chosen = match options.first() {
            Some((p, ch)) if ch.score > 0.0 => {
                let p = *p;
                taken.insert(p);
                if p != here && current_dest != Some(p) {
                    military::order_move(defs, w, id, p);
                } else if p == here {
                    if let Some(a) = w.armies.get_mut(&id) {
                        a.path.clear();
                        a.progress = 0;
                    }
                }
                ch.label.clone()
            }
            _ => "hold".into(),
        };
        let opts = options.into_iter().take(6).map(|(_, ch)| ch).collect();
        let name = w
            .armies
            .get(&id)
            .map(|a| a.name.clone())
            .unwrap_or_default();
        record(
            log,
            defs,
            w,
            c,
            Layer::Operations,
            &format!("orders for {name}"),
            chosen,
            opts,
        );
    }
}
