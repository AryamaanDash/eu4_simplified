//! Armies: movement, recruitment, battles, retreats, occupation and sieges, attrition,
//! reinforcement and morale.

use crate::defs::{Defs, UnitKind};
use crate::ids::{ArmyId, CountryId, ProvinceId, WarId};
use crate::rng::{roll, stream, System};
use crate::rules;
use crate::state::{Army, Battle, Event, Regiment, Siege, World};
use std::collections::BTreeMap;

pub fn spawn_army(
    defs: &Defs,
    w: &mut World,
    owner: CountryId,
    location: ProvinceId,
    name: String,
    counts: [u32; 3],
) -> ArmyId {
    let id = ArmyId(w.next_army);
    w.next_army += 1;
    let mut regiments = Vec::new();
    for (k, &n) in UnitKind::ALL.iter().zip(&counts) {
        for _ in 0..n {
            regiments.push(Regiment {
                kind: *k,
                strength: 1.0,
            });
        }
    }
    let morale = defs.defines.military.max_morale * w.country(owner).maintenance;
    w.armies.insert(
        id,
        Army {
            id,
            owner,
            name,
            location,
            regiments,
            morale,
            path: Vec::new(),
            progress: 0,
            step_days: 0,
            retreating: false,
            arrived: w.date.ordinal(),
        },
    );
    id
}

/// Sets an army's route. Returns false if no route exists.
pub fn order_move(defs: &Defs, w: &mut World, army: ArmyId, to: ProvinceId) -> bool {
    let Some(a) = w.armies.get(&army) else {
        return false;
    };
    let Some(path) = rules::find_path(defs, w, a.owner, a.location, to) else {
        return false;
    };
    let first_step = path
        .first()
        .map(|&p| rules::travel_days(defs, a.location, p))
        .unwrap_or(0);
    let a = w.armies.get_mut(&army).expect("army exists");
    // Keep progress if the next step is unchanged.
    let same_next = a.path.first() == path.first();
    a.path = path;
    if !same_next {
        a.progress = 0;
    }
    a.step_days = first_step;
    true
}

pub fn daily_movement(defs: &Defs, w: &mut World) {
    let today = w.date.ordinal();
    let ids: Vec<ArmyId> = w.armies.keys().copied().collect();
    for id in ids {
        if w.in_battle(id) {
            continue;
        }
        let Some(a) = w.armies.get(&id) else { continue };
        let Some(&next) = a.path.first() else {
            continue;
        };
        // Abort if the next province became impassable (e.g. peace was signed).
        if !a.retreating && !rules::passable(defs, w, a.owner, next) {
            let a = w.armies.get_mut(&id).expect("army");
            a.path.clear();
            a.progress = 0;
            continue;
        }
        let a = w.armies.get_mut(&id).expect("army");
        a.progress += 1;
        if a.progress >= a.step_days {
            let from = a.location;
            a.location = next;
            a.path.remove(0);
            a.progress = 0;
            a.arrived = today;
            a.step_days = a
                .path
                .first()
                .map(|&p| rules::travel_days(defs, next, p))
                .unwrap_or(0);
            if a.path.is_empty() {
                a.retreating = false;
            }
            let _ = from;
        }
    }
}

pub fn daily_recruitment(defs: &Defs, w: &mut World) {
    let today = w.date;
    let (done, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut w.recruits)
        .into_iter()
        .partition(|r| r.done <= today);
    w.recruits = rest;
    for r in done {
        if w.province(r.province).owner != Some(r.country) {
            continue; // province lost meanwhile; money and men are gone
        }
        let mut counts = [0u32; 3];
        counts[r.kind as usize] = r.count;
        let name = format!("{} levy", defs.province(r.province).name);
        // Merge into an idle own army in the province if there is one.
        let target = w
            .armies
            .values()
            .find(|a| {
                a.owner == r.country
                    && a.location == r.province
                    && a.path.is_empty()
                    && !a.retreating
            })
            .map(|a| a.id);
        match target {
            Some(id) if !w.in_battle(id) => {
                let a = w.armies.get_mut(&id).expect("army");
                for _ in 0..r.count {
                    a.regiments.push(Regiment {
                        kind: r.kind,
                        strength: 1.0,
                    });
                }
            }
            _ => {
                spawn_army(defs, w, r.country, r.province, name, counts);
            }
        }
        w.push_log(Event::RecruitDone {
            country: r.country,
            province: r.province,
            count: r.count,
        });
    }
}

/// Which side of `war` an army fights for, if any.
fn army_side(w: &World, war: WarId, a: &Army) -> Option<usize> {
    w.war(war)?.side_of(a.owner)
}

pub fn start_battles(defs: &Defs, w: &mut World) {
    let _ = defs;
    let mut by_loc: BTreeMap<ProvinceId, Vec<ArmyId>> = BTreeMap::new();
    for a in w.armies.values() {
        if !a.retreating {
            by_loc.entry(a.location).or_default().push(a.id);
        }
    }
    for (loc, ids) in by_loc {
        if ids.len() < 2 {
            continue;
        }
        // Join an existing battle here.
        if let Some(bi) = w.battles.iter().position(|b| b.province == loc) {
            let war = w.battles[bi].war;
            for id in &ids {
                if w.in_battle(*id) {
                    continue;
                }
                let Some(side) = army_side(w, war, &w.armies[id]) else {
                    continue;
                };
                let owner = w.armies[id].owner;
                let b = &mut w.battles[bi];
                b.sides[side].push(*id);
                if !b.countries[side].contains(&owner) {
                    b.countries[side].push(owner);
                }
                let a = w.armies.get_mut(id).expect("army");
                a.path.clear();
                a.progress = 0;
            }
            continue;
        }
        // Find a hostile pair and the war between them.
        let mut war = None;
        'outer: for (i, x) in ids.iter().enumerate() {
            for y in &ids[i + 1..] {
                if let Some(wr) = w.war_between(w.armies[x].owner, w.armies[y].owner) {
                    war = Some(wr.id);
                    break 'outer;
                }
            }
        }
        let Some(war) = war else { continue };
        let mut sides: [Vec<ArmyId>; 2] = [Vec::new(), Vec::new()];
        for id in &ids {
            if let Some(s) = army_side(w, war, &w.armies[id]) {
                sides[s].push(*id);
            }
        }
        if sides[0].is_empty() || sides[1].is_empty() {
            continue;
        }
        // The side whose army arrived most recently is attacking.
        let latest = |s: &Vec<ArmyId>| s.iter().map(|id| w.armies[id].arrived).max().unwrap_or(0);
        let (att, def) = if latest(&sides[0]) >= latest(&sides[1]) {
            (0, 1)
        } else {
            (1, 0)
        };
        let mut ordered = [
            std::mem::take(&mut sides[att]),
            std::mem::take(&mut sides[def]),
        ];
        for s in &mut ordered {
            s.sort();
        }
        let countries = ordered.clone().map(|s| {
            let mut cs: Vec<CountryId> = s.iter().map(|id| w.armies[id].owner).collect();
            cs.sort();
            cs.dedup();
            cs
        });
        for s in &ordered {
            for id in s {
                let a = w.armies.get_mut(id).expect("army");
                a.path.clear();
                a.progress = 0;
            }
        }
        w.battles.push(Battle {
            province: loc,
            war,
            sides: ordered,
            countries,
            day: 0,
            casualties: [0.0; 2],
            started: w.date,
        });
    }
}

struct SideStats {
    front: Vec<(ArmyId, usize)>,
    back: Vec<(ArmyId, usize)>,
    strength: f64,
    morale_weighted: f64,
    cavalry: f64,
    discipline: f64,
}

fn side_stats(defs: &Defs, w: &World, armies: &[ArmyId]) -> SideStats {
    let width = defs.defines.military.combat_width;
    let mut inf = Vec::new();
    let mut cav = Vec::new();
    let mut art = Vec::new();
    let mut strength = 0.0;
    let mut morale_weighted = 0.0;
    let mut cavalry = 0.0;
    let mut maint = 0.0;
    for id in armies {
        let Some(a) = w.armies.get(id) else { continue };
        let men = a.men();
        strength += men;
        morale_weighted += a.morale * men;
        maint +=
            (0.5 + 0.5 * w.country(a.owner).maintenance) * defs.country(a.owner).discipline * men;
        for (i, r) in a.regiments.iter().enumerate() {
            if r.strength <= 0.0 {
                continue;
            }
            match r.kind {
                UnitKind::Infantry => inf.push((*id, i, r.strength)),
                UnitKind::Cavalry => {
                    cavalry += r.strength;
                    cav.push((*id, i, r.strength))
                }
                UnitKind::Artillery => art.push((*id, i, r.strength)),
            }
        }
    }
    // Strongest regiments fight first; cavalry holds the flanks (up to a third of the line).
    let by_strength = |v: &mut Vec<(ArmyId, usize, f64)>| {
        v.sort_by(|a, b| {
            b.2.partial_cmp(&a.2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then((a.0, a.1).cmp(&(b.0, b.1)))
        })
    };
    by_strength(&mut inf);
    by_strength(&mut cav);
    by_strength(&mut art);
    let flank = cav.len().min(width / 3);
    let mut front: Vec<(ArmyId, usize)> = cav[..flank].iter().map(|x| (x.0, x.1)).collect();
    for x in inf.iter().chain(cav[flank..].iter()).chain(art.iter()) {
        if front.len() >= width {
            break;
        }
        // Artillery only joins the front line if nothing else is left.
        front.push((x.0, x.1));
    }
    let back: Vec<(ArmyId, usize)> = art
        .iter()
        .filter(|x| !front.contains(&(x.0, x.1)))
        .take(width)
        .map(|x| (x.0, x.1))
        .collect();
    SideStats {
        front,
        back,
        strength,
        morale_weighted: if strength > 0.0 {
            morale_weighted / strength
        } else {
            0.0
        },
        cavalry: if strength > 0.0 {
            cavalry / strength
        } else {
            0.0
        },
        discipline: if strength > 0.0 {
            maint / strength
        } else {
            1.0
        },
    }
}

fn damage(
    defs: &Defs,
    w: &World,
    s: &SideStats,
    dice: u32,
    terrain_steps: u8,
    attacking: bool,
) -> f64 {
    let m = &defs.defines.military;
    let mut fire = 0.0;
    for (id, i) in &s.front {
        let r = &w.armies[id].regiments[*i];
        fire += defs.unit(r.kind).power * r.strength;
    }
    for (id, i) in &s.back {
        let r = &w.armies[id].regiments[*i];
        fire += defs.unit(r.kind).power * r.strength * m.artillery_back_row;
    }
    let terrain = if attacking {
        (1.0 - 0.25 * terrain_steps as f64).max(0.25)
    } else {
        1.0
    };
    fire * m.base_lethality * (0.75 + 0.1 * dice as f64) * terrain * s.discipline
}

/// Applies `amount` (thousand men) of casualties across a side's regiments.
/// Returns losses per country.
fn apply_casualties(w: &mut World, s: &SideStats, amount: f64) -> BTreeMap<CountryId, f64> {
    let mut losses = BTreeMap::new();
    let groups = [
        (&s.front, if s.back.is_empty() { 1.0 } else { 0.85 }),
        (&s.back, 0.15),
    ];
    for (group, share) in groups {
        let total: f64 = group
            .iter()
            .map(|(id, i)| w.armies[id].regiments[*i].strength)
            .sum();
        if total <= 0.0 {
            continue;
        }
        let hit = amount * share;
        for (id, i) in group {
            let a = w.armies.get_mut(id).expect("army");
            let r = &mut a.regiments[*i];
            let loss = (hit * r.strength / total).min(r.strength);
            r.strength -= loss;
            *losses.entry(a.owner).or_insert(0.0) += loss;
        }
    }
    losses
}

pub fn resolve_battles(defs: &Defs, w: &mut World) {
    let m = defs.defines.military.clone();
    let mut finished = Vec::new();
    for bi in 0..w.battles.len() {
        let b = w.battles[bi].clone();
        let stats = [
            side_stats(defs, w, &b.sides[0]),
            side_stats(defs, w, &b.sides[1]),
        ];
        if stats[0].strength < 0.05 || stats[1].strength < 0.05 {
            finished.push((bi, if stats[0].strength < 0.05 { 1 } else { 0 }));
            continue;
        }
        let steps = defs.terrain(defs.province(b.province).terrain).defense;
        let key = (b.province.0 as u64) << 32 | b.war.0 as u64;
        let mut rng = stream(w.seed, System::Battle, key, w.date.ordinal());
        let dice = [roll(&mut rng, 6), roll(&mut rng, 6)];
        let dealt = [
            damage(defs, w, &stats[0], dice[0], steps, true),
            damage(defs, w, &stats[1], dice[1], steps, false),
        ];
        #[allow(clippy::needless_range_loop)]
        for s in 0..2 {
            let t = 1 - s;
            let losses = apply_casualties(w, &stats[t], dealt[s]);
            let total: f64 = losses.values().sum();
            w.battles[bi].casualties[t] += total;
            for (c, l) in losses {
                let we = &mut w.country_mut(c).war_exhaustion;
                *we = (*we + l * defs.defines.war.we_per_k_casualties).min(defs.defines.war.we_max);
            }
            let md =
                dealt[s] / stats[t].strength.max(1.0) * m.morale_damage_k + m.morale_daily_drain;
            for id in &b.sides[t] {
                if let Some(a) = w.armies.get_mut(id) {
                    a.morale = (a.morale - md).max(0.0);
                }
            }
        }
        w.battles[bi].day += 1;
        let after = [
            side_stats(defs, w, &b.sides[0]),
            side_stats(defs, w, &b.sides[1]),
        ];
        let broken = |s: &SideStats| s.morale_weighted <= 0.0 || s.strength < 0.05;
        let loser = if broken(&after[0]) {
            Some(0)
        } else if broken(&after[1]) {
            Some(1)
        } else if w.battles[bi].day >= 30 {
            Some(0) // stalemate: the attacker gives up
        } else {
            None
        };
        if let Some(l) = loser {
            finished.push((bi, l));
        }
    }
    // Finish battles in reverse index order so indices stay valid.
    finished.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (bi, loser) in finished {
        let b = w.battles.remove(bi);
        finish_battle(defs, w, b, loser);
    }
    w.armies
        .retain(|_, a| a.regiments.iter().any(|r| r.strength > 0.01));
    for a in w.armies.values_mut() {
        a.regiments.retain(|r| r.strength > 0.01);
    }
}

fn finish_battle(defs: &Defs, w: &mut World, mut b: Battle, loser: usize) {
    let winner = 1 - loser;
    let win_stats = side_stats(defs, w, &b.sides[winner]);
    let lose_stats = side_stats(defs, w, &b.sides[loser]);
    // Pursuit by cavalry.
    let pursuit =
        defs.defines.military.pursuit_share * win_stats.cavalry * 3.0 * lose_stats.strength;
    if pursuit > 0.0 {
        let all = SideStats {
            front: b.sides[loser]
                .iter()
                .flat_map(|id| {
                    (0..w.armies.get(id).map_or(0, |a| a.regiments.len())).map(move |i| (*id, i))
                })
                .collect(),
            back: Vec::new(),
            ..lose_stats
        };
        let l = apply_casualties(w, &all, pursuit);
        b.casualties[loser] += l.values().sum::<f64>();
    }

    // War score: scaled by the loser side's losses relative to its total army size.
    if let Some(war) = w.wars.iter().find(|x| x.id == b.war).cloned() {
        let loser_side = war.side_of(b.countries[loser][0]).unwrap_or(loser);
        let side_regs: f64 = war
            .side(loser_side)
            .iter()
            .map(|&c| w.armies_of(c).map(|a| a.men()).sum::<f64>())
            .sum::<f64>()
            + b.casualties[loser];
        let value = (2.0 + 30.0 * b.casualties[loser] / side_regs.max(1.0)).clamp(1.0, 15.0);
        let max = defs.defines.war.battle_score_max;
        if let Some(wm) = w.wars.iter_mut().find(|x| x.id == b.war) {
            let sign = if loser_side == 1 { 1.0 } else { -1.0 };
            wm.battle_score = (wm.battle_score + sign * value).clamp(-max, max);
        }
    }

    w.push_log(Event::Battle {
        province: b.province,
        winner: b.countries[winner].clone(),
        loser: b.countries[loser].clone(),
        losses: [b.casualties[winner], b.casualties[loser]],
        won_by_attacker: winner == 0,
    });

    for id in b.sides[loser].clone() {
        retreat(defs, w, id);
    }
}

/// Sends a beaten army to a safe neighboring province, or destroys it.
pub fn retreat(defs: &Defs, w: &mut World, id: ArmyId) {
    let Some(a) = w.armies.get(&id) else { return };
    let owner = a.owner;
    let from = a.location;
    let capital = defs.country(owner).capital;
    let hops = rules::hops_from(defs, capital, 60);
    let safe = |p: ProvinceId| {
        let prov = w.province(p);
        let friendly = prov
            .controller
            .is_some_and(|c| c == owner || w.relations.allied(c, owner));
        let enemy_here = w
            .armies
            .values()
            .any(|x| x.location == p && w.hostile(x.owner, owner));
        rules::passable(defs, w, owner, p) && friendly && !enemy_here
    };
    let target = defs
        .province(from)
        .neighbors
        .iter()
        .map(|&(n, _)| n)
        .filter(|&n| safe(n))
        .min_by_key(|n| (hops[n.index()], n.0))
        .or_else(|| {
            defs.province(from)
                .neighbors
                .iter()
                .map(|&(n, _)| n)
                .filter(|&n| {
                    rules::passable(defs, w, owner, n)
                        && !w
                            .armies
                            .values()
                            .any(|x| x.location == n && w.hostile(x.owner, owner))
                })
                .min_by_key(|n| (hops[n.index()], n.0))
        });
    match target {
        Some(t) => {
            let days = rules::travel_days(defs, from, t);
            let a = w.armies.get_mut(&id).expect("army");
            a.path = vec![t];
            a.progress = 0;
            a.step_days = days;
            a.retreating = true;
        }
        None => {
            w.armies.remove(&id);
            w.push_log(Event::ArmyDestroyed {
                owner,
                province: from,
            });
        }
    }
}

/// Occupation of unfortified provinces and sieges of forts.
pub fn daily_sieges(defs: &Defs, w: &mut World) {
    let m = defs.defines.military.clone();
    let mut present: BTreeMap<ProvinceId, Vec<ArmyId>> = BTreeMap::new();
    for a in w.armies.values() {
        if !a.retreating && a.path.is_empty() {
            present.entry(a.location).or_default().push(a.id);
        }
    }
    for pi in 0..w.provinces.len() {
        let p = ProvinceId(pi as u16);
        let Some(controller) = w.province(p).controller else {
            continue;
        };
        let owner = w.province(p).owner;
        let ids = present.get(&p).cloned().unwrap_or_default();
        let ids: Vec<ArmyId> = ids.into_iter().filter(|id| !w.in_battle(*id)).collect();
        let defended = ids.iter().any(|id| {
            let o = w.armies[id].owner;
            o == controller || (w.relations.allied(o, controller) && !w.hostile(o, controller))
        });
        let besiegers: Vec<&Army> = ids
            .iter()
            .map(|id| &w.armies[id])
            .filter(|a| w.hostile(a.owner, controller))
            .collect();
        if defended || besiegers.is_empty() {
            w.provinces[pi].siege = None;
            continue;
        }
        // Lead besieger: the country with the most men here.
        let mut men: BTreeMap<CountryId, f64> = BTreeMap::new();
        let mut artillery = 0usize;
        for a in &besiegers {
            *men.entry(a.owner).or_insert(0.0) += a.men();
            artillery += a.count(UnitKind::Artillery);
        }
        let (&by, &by_men) = men
            .iter()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .expect("non-empty");
        let total_men: f64 = men.values().sum();
        let fort = w.province(p).fort;
        let siege = w.provinces[pi].siege.get_or_insert(Siege {
            by,
            days: 0,
            progress: 0.0,
        });
        if siege.by != by {
            *siege = Siege {
                by,
                days: 0,
                progress: 0.0,
            };
        }
        let _ = by_men;
        let mut captured = false;
        if fort == 0 {
            siege.days += 1;
            captured = siege.days >= m.occupy_days;
        } else if total_men >= m.siege_men_per_fort_level * fort as f64 {
            siege.days += 1;
            if siege.days.is_multiple_of(m.siege_roll_days) {
                let mut rng = stream(w.seed, System::Siege, pi as u64, w.date.ordinal());
                let bonus = (artillery as u32).min(m.siege_artillery_bonus_max) as i32;
                let r = roll(&mut rng, 12) as i32 + bonus - 2 * fort as i32;
                siege.progress += r.max(0) as f64;
                captured = siege.progress >= m.siege_threshold;
            }
        }
        if captured {
            // Liberation returns the province to its owner.
            let new_controller = match owner {
                Some(o)
                    if o == by
                        || (w
                            .war_between(by, controller)
                            .is_some_and(|war| war.side_of(o) == war.side_of(by))) =>
                {
                    o
                }
                _ => by,
            };
            w.provinces[pi].controller = Some(new_controller);
            w.provinces[pi].siege = None;
            w.push_log(Event::Occupied {
                province: p,
                by: new_controller,
                from: controller,
            });
        }
    }
}

pub fn monthly(defs: &Defs, w: &mut World) {
    let m = defs.defines.military.clone();
    // Attrition: compare each owner's men in a province with the supply limit there.
    let mut groups: BTreeMap<(ProvinceId, CountryId), f64> = BTreeMap::new();
    for a in w.armies.values() {
        *groups.entry((a.location, a.owner)).or_insert(0.0) += a.men();
    }
    let mut attrition: BTreeMap<(ProvinceId, CountryId), f64> = BTreeMap::new();
    for (&(p, c), &men) in &groups {
        let limit = rules::supply_limit(defs, w, c, p).max(1.0);
        if men <= limit {
            continue;
        }
        let over = men / limit - 1.0;
        let hostile = w
            .province(p)
            .controller
            .is_some_and(|ctl| w.hostile(ctl, c));
        let mut share = m.attrition_base + m.attrition_per_25pct_over * (over / 0.25).floor();
        if hostile {
            share *= m.attrition_hostile_mult;
        }
        attrition.insert((p, c), share.min(m.attrition_max));
    }
    let ids: Vec<ArmyId> = w.armies.keys().copied().collect();
    for id in ids {
        let in_battle = w.in_battle(id);
        let a = &w.armies[&id];
        let (loc, owner) = (a.location, a.owner);
        let share = attrition.get(&(loc, owner)).copied().unwrap_or(0.0);
        let friendly = w
            .province(loc)
            .controller
            .is_some_and(|c| c == owner || w.relations.allied(c, owner));
        let max_morale = m.max_morale * w.country(owner).maintenance;
        let mut available = w.country(owner).manpower;
        let a = w.armies.get_mut(&id).expect("army");
        for r in &mut a.regiments {
            r.strength *= 1.0 - share;
        }
        if !in_battle {
            a.morale = (a.morale + m.morale_recovery_per_month).min(max_morale);
            if friendly && !a.retreating {
                for r in &mut a.regiments {
                    let add = (1.0 - r.strength)
                        .min(m.reinforce_share_per_month)
                        .min(available);
                    r.strength += add;
                    available -= add;
                }
            }
        }
        w.country_mut(owner).manpower = available;
    }
    w.armies
        .retain(|_, a| a.regiments.iter().any(|r| r.strength > 0.01));

    // Devastation.
    for pi in 0..w.provinces.len() {
        let prov = &mut w.provinces[pi];
        if prov.siege.is_some() || prov.controller != prov.owner {
            prov.devastation = (prov.devastation + m.devastation_per_month_occupied).min(0.5);
        } else {
            prov.devastation = (prov.devastation - m.devastation_recovery_per_month).max(0.0);
        }
    }
}

/// Moves armies out of provinces they may no longer be in (after peace) to their capital.
pub fn evict_trespassers(defs: &Defs, w: &mut World) {
    let ids: Vec<ArmyId> = w.armies.keys().copied().collect();
    for id in ids {
        let a = &w.armies[&id];
        if rules::passable(defs, w, a.owner, a.location) {
            continue;
        }
        let cap = defs.country(a.owner).capital;
        let dest = if w.province(cap).owner == Some(a.owner) {
            Some(cap)
        } else {
            w.provinces_of(a.owner).next()
        };
        match dest {
            Some(d) => {
                let a = w.armies.get_mut(&id).expect("army");
                a.location = d;
                a.path.clear();
                a.progress = 0;
                a.retreating = false;
            }
            None => {
                w.armies.remove(&id);
            }
        }
    }
}
