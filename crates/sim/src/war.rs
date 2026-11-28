//! Wars: declaration, calls to arms, war score, peace evaluation and application.

use crate::ai::{self, AiLog};
use crate::defs::Defs;
use crate::ids::{CountryId, PendingId, ProvinceId, WarId};
use crate::military;
use crate::rules;
use crate::state::{pair, CasusBelli, Event, PeaceOffer, Pending, PendingKind, War, World};

pub fn can_declare(
    defs: &Defs,
    w: &World,
    attacker: CountryId,
    goal: ProvinceId,
) -> Result<CountryId, String> {
    let target = w.province(goal).owner.ok_or("that province has no owner")?;
    if target == attacker {
        return Err("you already own that province".into());
    }
    for c in [attacker, target] {
        if !w.country(c).active || !w.country(c).alive {
            return Err(format!(
                "{} cannot take part in wars in this scenario",
                defs.country(c).name
            ));
        }
    }
    if w.relations.allied(attacker, target) {
        return Err("you are allied; break the alliance first".into());
    }
    if let Some(until) = w.relations.truce(attacker, target) {
        if until > w.date {
            return Err(format!("truce until {}", until.long()));
        }
    }
    if w.hostile(attacker, target) {
        return Err("already at war".into());
    }
    Ok(target)
}

pub fn has_claim(w: &World, c: CountryId, p: ProvinceId) -> bool {
    w.claims.get(&(c, p)).is_some_and(|&until| until > w.date)
}

pub fn declare_war(
    defs: &Defs,
    w: &mut World,
    log: &mut AiLog,
    attacker: CountryId,
    goal: ProvinceId,
) -> Result<WarId, String> {
    let target = can_declare(defs, w, attacker, goal)?;
    let cb = if has_claim(w, attacker, goal) {
        CasusBelli::Claim
    } else {
        CasusBelli::NoCb
    };
    if cb == CasusBelli::NoCb {
        let date = w.date;
        let c = w.country_mut(attacker);
        c.stability = (c.stability - defs.defines.war.no_cb_stability_cost).max(-3);
        c.stability_recovery = date.add_years(3);
    }
    let id = WarId(w.next_war);
    w.next_war += 1;
    let name = format!(
        "{}–{} War",
        defs.country(attacker).name,
        defs.country(target).name
    );
    w.wars.push(War {
        id,
        name,
        attackers: vec![attacker],
        defenders: vec![target],
        goal,
        cb,
        started: w.date,
        battle_score: 0.0,
        goal_score: 0.0,
    });
    *w.relations.memory_mut(target, attacker) -= 50.0;
    w.push_log(Event::WarDeclared {
        war: id,
        attacker,
        defender: target,
        cb,
        goal,
    });

    // Calls to arms: defenders first (alliances are defensive first and foremost).
    for (leader, attacker_side) in [(target, false), (attacker, true)] {
        let enemy = if attacker_side { target } else { attacker };
        for ally in w.relations.allies(leader) {
            if !w.country(ally).active
                || !w.country(ally).alive
                || w.war(id).is_some_and(|x| x.side_of(ally).is_some())
            {
                continue;
            }
            if w.relations.allied(ally, enemy) {
                continue; // allied to both: stays out
            }
            if w.player == Some(ally) {
                let pid = PendingId(w.next_pending);
                w.next_pending += 1;
                w.pending.push(Pending {
                    id: pid,
                    from: leader,
                    to: ally,
                    kind: PendingKind::CallToArms { war: id },
                    expires: w.date.add_days(30),
                });
            } else if ai::accepts_call(defs, w, log, ally, id, attacker_side) {
                join_war(w, id, ally, attacker_side);
            } else {
                refuse_call(w, id, ally, leader);
            }
        }
    }
    Ok(id)
}

pub fn join_war(w: &mut World, war: WarId, c: CountryId, attacker_side: bool) {
    let Some(wr) = w.wars.iter_mut().find(|x| x.id == war) else {
        return;
    };
    if wr.side_of(c).is_some() {
        return;
    }
    if attacker_side {
        wr.attackers.push(c);
    } else {
        wr.defenders.push(c);
    }
    w.push_log(Event::JoinedWar {
        war,
        country: c,
        attacker_side,
    });
}

pub fn refuse_call(w: &mut World, war: WarId, c: CountryId, leader: CountryId) {
    w.relations.alliances.remove(&pair(c, leader));
    *w.relations.memory_mut(leader, c) -= 30.0;
    w.push_log(Event::RefusedCall { war, country: c });
    w.push_log(Event::AllianceBroken { a: c, b: leader });
}

/// Total population owned by a side (used to value provinces in war score).
pub fn side_value(w: &World, side: &[CountryId]) -> f64 {
    side.iter()
        .flat_map(|&c| w.provinces_of(c))
        .map(|p| w.province(p).pop_k)
        .sum::<f64>()
        .max(1.0)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WarScore {
    /// Attacker point of view, -100..=100.
    pub total: f64,
    pub occupation: f64,
    pub battles: f64,
    pub goal: f64,
}

pub fn war_score(w: &World, war: &War) -> WarScore {
    let occ = |by: &[CountryId], of: &[CountryId]| -> f64 {
        let held: f64 = of
            .iter()
            .flat_map(|&c| w.provinces_of(c))
            .filter(|&p| {
                w.province(p)
                    .controller
                    .is_some_and(|ctl| by.contains(&ctl))
            })
            .map(|p| w.province(p).pop_k)
            .sum();
        100.0 * held / side_value(w, of)
    };
    let occupation = occ(&war.attackers, &war.defenders) - occ(&war.defenders, &war.attackers);
    let total = (occupation + war.battle_score + war.goal_score).clamp(-100.0, 100.0);
    WarScore {
        total,
        occupation,
        battles: war.battle_score,
        goal: war.goal_score,
    }
}

/// Monthly: war goal ticking and tidy-up of wars with an empty side.
pub fn monthly(defs: &Defs, w: &mut World) {
    let wd = defs.defines.war.clone();
    for i in 0..w.wars.len() {
        let goal = w.wars[i].goal;
        let held = w
            .province(goal)
            .controller
            .is_some_and(|c| w.wars[i].attackers.contains(&c));
        let war = &mut w.wars[i];
        if held {
            war.goal_score = (war.goal_score + wd.goal_score_per_month).min(wd.goal_score_max);
        } else {
            war.goal_score = (war.goal_score - wd.goal_score_per_month).max(0.0);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Acceptance {
    /// What the receiver gains (+) or gives up (-), in war score points.
    pub deal_value: f64,
    /// War score from the receiver's point of view.
    pub war_score: f64,
    pub war_exhaustion: f64,
    pub hopelessness: f64,
    pub stubbornness: f64,
    /// >= 0 means the receiver accepts.
    pub total: f64,
}

impl Acceptance {
    pub fn accepts(&self) -> bool {
        self.total >= 0.0
    }
    pub fn terms(&self) -> Vec<(&'static str, f64)> {
        vec![
            ("terms", self.deal_value),
            ("war score", -self.war_score),
            ("war exhaustion", self.war_exhaustion),
            ("hopelessness", self.hopelessness),
            ("stubbornness", -self.stubbornness),
        ]
    }
}

pub fn validate_offer(defs: &Defs, w: &World, o: &PeaceOffer) -> Result<(), String> {
    let war = w.war(o.war).ok_or("that war is over")?;
    let (sf, st) = (war.side_of(o.from), war.side_of(o.to));
    match (sf, st) {
        (Some(a), Some(b)) if a != b => {}
        _ => return Err("both countries must be on opposite sides of the war".into()),
    }
    if !war.is_leader(o.from) && !war.is_leader(o.to) {
        return Err("one side of a peace deal must be a war leader".into());
    }
    let giver = o.giver();
    for &p in &o.provinces {
        if w.province(p).owner != Some(giver) {
            return Err(format!(
                "{} does not own {}",
                defs.country(giver).name,
                defs.province(p).name
            ));
        }
    }
    if o.gold < 0.0 {
        return Err("gold must be positive".into());
    }
    Ok(())
}

/// War score cost of an offer's provinces (relative to the giver's own size) and gold.
pub fn offer_cost(defs: &Defs, w: &World, o: &PeaceOffer) -> f64 {
    if w.war(o.war).is_none() {
        return 0.0;
    }
    let giver = o.giver();
    let value = side_value(w, &[giver]);
    let provinces: f64 = o
        .provinces
        .iter()
        .map(|&p| 100.0 * w.province(p).pop_k / value)
        .sum();
    let income = (w.country(giver).ledger.tax * 12.0).max(1.0);
    provinces + o.gold / income * defs.defines.war.gold_score_per_year_of_income
}

/// War score between one country and the opposing side, from that country's point of
/// view: how much of *its own* land the enemy holds, how much enemy land its side holds,
/// plus the side's battle and war-goal score. Peace deals are judged on this, so a
/// small war leader that is fully occupied can be forced to terms.
pub fn individual_score(w: &World, war: &War, c: CountryId) -> f64 {
    let Some(side) = war.side_of(c) else {
        return 0.0;
    };
    let enemies = war.side(1 - side);
    let friends = war.side(side);
    let held = |owners: &[CountryId], by: &[CountryId]| -> f64 {
        owners
            .iter()
            .flat_map(|&o| w.provinces_of(o))
            .filter(|&p| {
                w.province(p)
                    .controller
                    .is_some_and(|ctl| by.contains(&ctl))
            })
            .map(|p| w.province(p).pop_k)
            .sum()
    };
    let against_me = 100.0 * held(&[c], enemies) / side_value(w, &[c]);
    let by_us = 100.0 * held(enemies, friends) / side_value(w, enemies);
    let sign = if side == 0 { 1.0 } else { -1.0 };
    (by_us - against_me + sign * (war.battle_score + war.goal_score)).clamp(-100.0, 100.0)
}

pub fn evaluate(defs: &Defs, w: &World, o: &PeaceOffer) -> Acceptance {
    let Some(war) = w.war(o.war) else {
        return Acceptance::default();
    };
    let wd = &defs.defines.war;
    let receiver = o.to;
    let side = war.side_of(receiver).unwrap_or(1);
    let ws_r = individual_score(w, war, receiver);
    let cost = offer_cost(defs, w, o);
    let deal_value = if o.concede { cost } else { -cost };
    let mine: f64 = war
        .side(side)
        .iter()
        .map(|&c| rules::military_power(defs, w, c))
        .sum();
    let theirs: f64 = war
        .side(1 - side)
        .iter()
        .map(|&c| rules::military_power(defs, w, c))
        .sum();
    let ratio = mine / theirs.max(1.0);
    let hopelessness = if ratio < 0.25 {
        20.0
    } else if ratio < 0.5 {
        10.0
    } else {
        0.0
    };
    let capital = defs.country(receiver).capital;
    let capital_held = w.province(capital).controller == Some(receiver);
    let stubbornness = wd.stubbornness
        + if capital_held {
            wd.capital_stubbornness
        } else {
            0.0
        };
    let war_exhaustion = wd.we_acceptance_mult * w.country(receiver).war_exhaustion;
    let total = deal_value - (ws_r - war_exhaustion - hopelessness + stubbornness);
    Acceptance {
        deal_value,
        war_score: ws_r,
        war_exhaustion,
        hopelessness,
        stubbornness,
        total,
    }
}

/// Applies an accepted peace offer.
pub fn apply_peace(defs: &Defs, w: &mut World, o: &PeaceOffer) {
    let Some(war) = w.war(o.war).cloned() else {
        return;
    };
    let giver = o.giver();
    let taker = o.taker();
    let date = w.date;
    let cb_mult = match war.cb {
        CasusBelli::Claim => defs.defines.diplomacy.ae_claim_mult,
        CasusBelli::NoCb => defs.defines.diplomacy.ae_no_cb_mult,
    };
    for &p in &o.provinces {
        let prov = &mut w.provinces[p.index()];
        prov.owner = Some(taker);
        prov.controller = Some(taker);
        prov.siege = None;
        prov.conquered = Some(date);
        w.claims.retain(|&(c, q), _| !(q == p && c == taker));
        add_aggressive_expansion(defs, w, taker, p, cb_mult);
        *w.relations.memory_mut(giver, taker) -= 15.0;
    }
    if o.gold > 0.0 {
        w.country_mut(giver).treasury -= o.gold;
        w.country_mut(taker).treasury += o.gold;
    }
    w.push_log(Event::Peace {
        war: war.id,
        from: o.from,
        to: o.to,
        provinces: o.provinces.clone(),
        gold: o.gold,
        white: o.is_white(),
    });

    let truce_until = date.add_years(defs.defines.war.truce_years);
    let leaders_deal = war.is_leader(o.from) && war.is_leader(o.to);
    if leaders_deal {
        for &a in &war.attackers {
            for &d in &war.defenders {
                w.relations.truces.insert(pair(a, d), truce_until);
            }
        }
        end_war(w, war.id);
    } else {
        // Separate peace: the non-leader leaves the war.
        let leaving = if war.is_leader(o.from) { o.to } else { o.from };
        let side = war.side_of(leaving).unwrap_or(0);
        for &enemy in war.side(1 - side) {
            w.relations.truces.insert(pair(leaving, enemy), truce_until);
        }
        leave_war(w, war.id, leaving);
    }
    check_deaths(w);
    military::evict_trespassers(defs, w);
}

/// Adds aggressive expansion towards `taker` for countries near province `p`.
pub fn add_aggressive_expansion(
    defs: &Defs,
    w: &mut World,
    taker: CountryId,
    p: ProvinceId,
    cb_mult: f64,
) {
    let hops = rules::hops_from(defs, p, 3);
    let base = w.province(p).pop_k * defs.defines.diplomacy.ae_per_pop_k * cb_mult;
    let mut nearest: Vec<u32> = vec![u32::MAX; w.countries.len()];
    for (i, prov) in w.provinces.iter().enumerate() {
        if let Some(o) = prov.owner {
            nearest[o.index()] = nearest[o.index()].min(hops[i]);
        }
    }
    for (i, &h) in nearest.iter().enumerate() {
        let k = CountryId(i as u16);
        if k == taker || !w.country(k).active || !w.country(k).alive {
            continue;
        }
        let prox = match h {
            0 | 1 => 1.0,
            2 => 0.6,
            3 => 0.3,
            _ => 0.0,
        };
        if prox > 0.0 {
            *w.relations.ae_mut(k, taker) += base * prox;
        }
    }
}

fn end_war(w: &mut World, id: WarId) {
    w.wars.retain(|x| x.id != id);
    w.battles.retain(|b| b.war != id);
    w.pending.retain(|p| {
        !matches!(&p.kind, PendingKind::CallToArms { war } if *war == id)
            && !matches!(&p.kind, PendingKind::Peace(o) if o.war == id)
    });
    // Return occupied provinces to their owners unless another war still holds them.
    for i in 0..w.provinces.len() {
        let (owner, controller) = (w.provinces[i].owner, w.provinces[i].controller);
        if let (Some(o), Some(c)) = (owner, controller) {
            if o != c && !w.hostile(o, c) {
                w.provinces[i].controller = Some(o);
                w.provinces[i].siege = None;
            }
        }
        if w.provinces[i]
            .siege
            .as_ref()
            .is_some_and(|s| controller.is_none_or(|c| !w.hostile(s.by, c)))
        {
            w.provinces[i].siege = None;
        }
    }
    w.push_log(Event::WarEnded { war: id });
}

fn leave_war(w: &mut World, id: WarId, c: CountryId) {
    if let Some(war) = w.wars.iter_mut().find(|x| x.id == id) {
        war.attackers.retain(|&x| x != c);
        war.defenders.retain(|&x| x != c);
    }
    for b in &mut w.battles {
        b.countries[0].retain(|&x| x != c);
        b.countries[1].retain(|&x| x != c);
    }
    let ids: Vec<_> = w
        .armies
        .values()
        .filter(|a| a.owner == c)
        .map(|a| a.id)
        .collect();
    for b in &mut w.battles {
        for s in &mut b.sides {
            s.retain(|id| !ids.contains(id));
        }
    }
    // Hand back provinces the leaving country occupied, and its own provinces.
    for i in 0..w.provinces.len() {
        let (owner, controller) = (w.provinces[i].owner, w.provinces[i].controller);
        if let (Some(o), Some(ctl)) = (owner, controller) {
            if (ctl == c || o == c) && o != ctl && !w.hostile(o, ctl) {
                w.provinces[i].controller = Some(o);
                w.provinces[i].siege = None;
            }
        }
    }
    let empty = w
        .war(id)
        .is_none_or(|x| x.attackers.is_empty() || x.defenders.is_empty());
    if empty {
        end_war(w, id);
    }
}

/// Countries with no provinces left are removed from the game.
pub fn check_deaths(w: &mut World) {
    for i in 0..w.countries.len() {
        let c = CountryId(i as u16);
        if !w.country(c).alive || w.provinces_of(c).next().is_some() {
            continue;
        }
        w.country_mut(c).alive = false;
        w.armies.retain(|_, a| a.owner != c);
        w.relations.alliances.retain(|&(a, b)| a != c && b != c);
        let wars: Vec<WarId> = w.wars_of(c).map(|x| x.id).collect();
        for id in wars {
            leave_war(w, id, c);
        }
        w.recruits.retain(|r| r.country != c);
        w.pending.retain(|p| p.from != c && p.to != c);
        let by = w.log.iter().rev().find_map(|e| match &e.event {
            Event::Peace { from, to, .. } if *from == c || *to == c => {
                Some(if *from == c { *to } else { *from })
            }
            _ => None,
        });
        if let Some(by) = by {
            w.push_log(Event::CountryAnnexed { country: c, by });
        }
    }
}
