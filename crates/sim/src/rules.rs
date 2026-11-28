//! Derived quantities shared by systems, AI and UI. Pure functions of (defs, world).

use crate::calendar::Date;
use crate::defs::{Defs, UnitKind};
use crate::ids::{CountryId, ProvinceId};
use crate::state::{Army, World};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

pub fn country_pop(defs: &Defs, w: &World, c: CountryId) -> f64 {
    let _ = defs;
    w.provinces_of(c).map(|p| w.province(p).pop_k).sum()
}

pub fn force_limit(defs: &Defs, w: &World, c: CountryId) -> f64 {
    let m = &defs.defines.manpower;
    m.force_limit_base
        + country_pop(defs, w, c) * m.force_limit_per_pop_k * defs.country(c).army_mult
}

pub fn max_manpower(defs: &Defs, w: &World, c: CountryId) -> f64 {
    country_pop(defs, w, c) * defs.defines.manpower.per_pop_k * defs.country(c).army_mult
}

/// Share of a province's taxes collected by its owner after a recent conquest.
pub fn conquest_factor(conquered: Option<Date>, now: Date) -> f64 {
    match conquered {
        None => 1.0,
        Some(d) => {
            let years = d.days_until(now) as f64 / 365.0;
            0.5 + 0.5 * (years / 10.0).clamp(0.0, 1.0)
        }
    }
}

/// Monthly production value of a province (before tax).
pub fn province_production(defs: &Defs, w: &World, p: ProvinceId) -> f64 {
    let prov = w.province(p);
    prov.pop_k * defs.good(prov.good).value * (1.0 - prov.devastation)
}

/// Effective tax rate for a country (rate, stability, war exhaustion, efficiency).
pub fn tax_rate(defs: &Defs, w: &World, c: CountryId) -> f64 {
    let e = &defs.defines.economy;
    let country = w.country(c);
    let base = e.tax_rates[country.tax_level.min(2) as usize];
    let modifier = 1.0 + e.stability_tax_per_point * country.stability as f64
        - e.war_exhaustion_tax_per_point * country.war_exhaustion;
    (base * modifier.max(0.1) * defs.country(c).tax_efficiency).max(0.0)
}

/// Monthly tax income.
pub fn tax_income(defs: &Defs, w: &World, c: CountryId) -> f64 {
    let rate = tax_rate(defs, w, c);
    let bankrupt = w.country(c).bankrupt_until.is_some_and(|d| d > w.date);
    let mut total = 0.0;
    for p in w.provinces_of(c) {
        let prov = w.province(p);
        let controlled = if prov.controller == Some(c) {
            1.0
        } else {
            defs.defines.economy.occupied_income_share
        };
        total += province_production(defs, w, p)
            * rate
            * controlled
            * conquest_factor(prov.conquered, w.date);
    }
    if bankrupt {
        total *= 0.75;
    }
    total
}

pub fn army_upkeep(defs: &Defs, w: &World, c: CountryId) -> f64 {
    let mut base = 0.0;
    let mut regs = 0usize;
    for a in w.armies_of(c) {
        for r in &a.regiments {
            base += defs.unit(r.kind).upkeep;
            regs += 1;
        }
    }
    let fl = force_limit(defs, w, c).max(1.0);
    let over = (regs as f64 - fl).max(0.0) / (regs.max(1) as f64);
    base * w.country(c).maintenance
        * (1.0 + over * (defs.defines.manpower.over_limit_upkeep_mult - 1.0))
}

pub fn interest(w: &World, c: CountryId) -> f64 {
    w.country(c)
        .loans
        .iter()
        .map(|l| l.amount * l.rate / 12.0)
        .sum()
}

pub fn next_loan(defs: &Defs, w: &World, c: CountryId) -> (f64, f64) {
    let e = &defs.defines.economy;
    let size = (tax_income(defs, w, c) * e.loan_months_of_income).max(e.loan_min_size);
    let rate = e.loan_base_interest + e.loan_interest_per_loan * w.country(c).loans.len() as f64;
    (size.round(), rate)
}

/// Supply limit (thousands of men) for armies of `c` in province `p`.
pub fn supply_limit(defs: &Defs, w: &World, c: CountryId, p: ProvinceId) -> f64 {
    let m = &defs.defines.military;
    let prov = w.province(p);
    let friendly = match prov.controller {
        Some(x) => x == c || w.relations.allied(x, c),
        None => false,
    };
    let terrain = defs.terrain(defs.province(p).terrain);
    (m.supply_base + prov.pop_k * m.supply_per_pop_k)
        * terrain.supply
        * (1.0 - 0.5 * prov.devastation)
        * if friendly {
            m.supply_friendly_mult
        } else {
            1.0
        }
}

/// Countries with at least one province bordering one of `c`'s provinces.
pub fn neighbor_countries(defs: &Defs, w: &World, c: CountryId) -> BTreeSet<CountryId> {
    let mut out = BTreeSet::new();
    for p in w.provinces_of(c) {
        for &(n, _) in &defs.province(p).neighbors {
            if let Some(o) = w.province(n).owner {
                if o != c {
                    out.insert(o);
                }
            }
        }
    }
    out
}

/// Opinion of `a` towards `b`, with named terms for tooltips and AI explanations.
pub fn opinion_terms(
    defs: &Defs,
    w: &World,
    a: CountryId,
    b: CountryId,
) -> Vec<(&'static str, f64)> {
    let d = &defs.defines.diplomacy;
    let r = &w.relations;
    let mut t = Vec::new();
    if r.allied(a, b) {
        t.push(("alliance", d.alliance_opinion));
    }
    if r.rivals.contains(&(a, b)) {
        t.push(("rival", d.rival_opinion));
    }
    if r.truce(a, b).is_some_and(|until| until > w.date) {
        t.push(("recent war", d.truce_opinion));
    }
    if w.hostile(a, b) {
        t.push(("at war", -100.0));
    }
    if neighbor_countries(defs, w, a).contains(&b) {
        t.push(("border friction", d.neighbor_opinion));
    }
    let mem = r.memory(a, b);
    if mem != 0.0 {
        t.push(("past dealings", mem));
    }
    let ae = r.ae(a, b);
    if ae > 0.0 {
        t.push(("aggressive expansion", -ae));
    }
    t
}

pub fn opinion(defs: &Defs, w: &World, a: CountryId, b: CountryId) -> f64 {
    opinion_terms(defs, w, a, b)
        .iter()
        .map(|t| t.1)
        .sum::<f64>()
        .clamp(-200.0, 200.0)
}

/// Whether armies of `c` may enter province `p`.
pub fn passable(defs: &Defs, w: &World, c: CountryId, p: ProvinceId) -> bool {
    let prov = w.province(p);
    let Some(owner) = prov.owner else {
        return false;
    };
    if !w.country(owner).active {
        return false;
    }
    let _ = defs;
    let ok = |x: CountryId| x == c || w.relations.allied(x, c) || w.hostile(x, c);
    ok(owner)
        || prov
            .controller
            .is_some_and(|ctl| ctl == c || w.relations.allied(ctl, c))
}

/// Whole days to march from `a` into neighboring `b`.
pub fn travel_days(defs: &Defs, a: ProvinceId, b: ProvinceId) -> u32 {
    let km = defs
        .province(a)
        .neighbors
        .iter()
        .find(|(n, _)| *n == b)
        .map(|&(_, km)| km)
        .unwrap_or_else(|| defs.distance_km(a, b));
    let days =
        km / defs.defines.military.march_km_per_day * defs.terrain(defs.province(b).terrain).r#move;
    (days.ceil() as u32).max(1)
}

/// Fastest route (excluding `from`, including `to`) using only passable provinces.
pub fn find_path(
    defs: &Defs,
    w: &World,
    c: CountryId,
    from: ProvinceId,
    to: ProvinceId,
) -> Option<Vec<ProvinceId>> {
    if from == to {
        return Some(Vec::new());
    }
    if !passable(defs, w, c, to) {
        return None;
    }
    let n = defs.provinces.len();
    let mut dist = vec![u32::MAX; n];
    let mut prev = vec![u16::MAX; n];
    let mut heap = BinaryHeap::new();
    dist[from.index()] = 0;
    heap.push(Reverse((0u32, from.0)));
    while let Some(Reverse((d, p))) = heap.pop() {
        let p = ProvinceId(p);
        if d > dist[p.index()] {
            continue;
        }
        if p == to {
            break;
        }
        for &(nb, _) in &defs.province(p).neighbors {
            if !passable(defs, w, c, nb) {
                continue;
            }
            let nd = d + travel_days(defs, p, nb);
            if nd < dist[nb.index()] || (nd == dist[nb.index()] && p.0 < prev[nb.index()]) {
                dist[nb.index()] = nd;
                prev[nb.index()] = p.0;
                heap.push(Reverse((nd, nb.0)));
            }
        }
    }
    if dist[to.index()] == u32::MAX {
        return None;
    }
    let mut path = vec![to];
    let mut cur = to;
    while prev[cur.index()] != from.0 {
        cur = ProvinceId(prev[cur.index()]);
        path.push(cur);
    }
    path.reverse();
    Some(path)
}

/// March days from `from` to every province (u32::MAX if unreachable for `c`).
pub fn days_to_all(defs: &Defs, w: &World, c: CountryId, from: ProvinceId) -> Vec<u32> {
    let n = defs.provinces.len();
    let mut dist = vec![u32::MAX; n];
    let mut heap = BinaryHeap::new();
    dist[from.index()] = 0;
    heap.push(Reverse((0u32, from.0)));
    while let Some(Reverse((d, p))) = heap.pop() {
        let p = ProvinceId(p);
        if d > dist[p.index()] {
            continue;
        }
        for &(nb, _) in &defs.province(p).neighbors {
            if !passable(defs, w, c, nb) {
                continue;
            }
            let nd = d + travel_days(defs, p, nb);
            if nd < dist[nb.index()] {
                dist[nb.index()] = nd;
                heap.push(Reverse((nd, nb.0)));
            }
        }
    }
    dist
}

/// Total days along a path starting at `from`.
pub fn path_days(defs: &Defs, from: ProvinceId, path: &[ProvinceId]) -> u32 {
    let mut cur = from;
    let mut total = 0;
    for &p in path {
        total += travel_days(defs, cur, p);
        cur = p;
    }
    total
}

/// Combat value of an army: strength x unit power x morale x maintenance.
pub fn army_power(defs: &Defs, w: &World, a: &Army) -> f64 {
    let max_m = defs.defines.military.max_morale;
    let base: f64 = a
        .regiments
        .iter()
        .map(|r| r.strength * defs.unit(r.kind).power)
        .sum();
    base * (0.5 + 0.5 * (a.morale / max_m).clamp(0.0, 1.0))
        * (0.5 + 0.5 * w.country(a.owner).maintenance)
        * defs.country(a.owner).discipline
}

/// Military strength estimate used by the AI (armies plus a share of manpower).
pub fn military_power(defs: &Defs, w: &World, c: CountryId) -> f64 {
    let armies: f64 = w.armies_of(c).map(|a| army_power(defs, w, a)).sum();
    armies + 0.3 * w.country(c).manpower
}

/// Regiment counts by kind.
pub fn composition(a: &Army) -> [usize; 3] {
    [
        a.count(UnitKind::Infantry),
        a.count(UnitKind::Cavalry),
        a.count(UnitKind::Artillery),
    ]
}

/// Graph distance in province hops from `p` (BFS, capped).
pub fn hops_from(defs: &Defs, p: ProvinceId, max: u32) -> Vec<u32> {
    let mut dist = vec![u32::MAX; defs.provinces.len()];
    let mut queue = std::collections::VecDeque::new();
    dist[p.index()] = 0;
    queue.push_back(p);
    while let Some(cur) = queue.pop_front() {
        let d = dist[cur.index()];
        if d >= max {
            continue;
        }
        for &(n, _) in &defs.province(cur).neighbors {
            if dist[n.index()] == u32::MAX {
                dist[n.index()] = d + 1;
                queue.push_back(n);
            }
        }
    }
    dist
}
