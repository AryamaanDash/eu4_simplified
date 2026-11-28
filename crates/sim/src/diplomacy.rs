//! Alliances, claims, opinion memory, aggressive expansion decay, truces and pending
//! player decisions.

use crate::ai::{self, AiLog};
use crate::defs::Defs;
use crate::ids::{CountryId, PendingId, ProvinceId};
use crate::state::{pair, Event, Fabrication, Pending, PendingKind, World};
use crate::war;

pub fn can_ally(defs: &Defs, w: &World, a: CountryId, b: CountryId) -> Result<(), String> {
    if a == b {
        return Err("cannot ally with yourself".into());
    }
    for c in [a, b] {
        if !w.country(c).active || !w.country(c).alive {
            return Err(format!(
                "{} is not part of this scenario",
                defs.country(c).name
            ));
        }
    }
    if w.relations.allied(a, b) {
        return Err("already allied".into());
    }
    if w.hostile(a, b) {
        return Err("you are at war".into());
    }
    let max = defs.defines.diplomacy.max_alliances;
    if w.relations.allies(a).len() >= max || w.relations.allies(b).len() >= max {
        return Err(format!("alliance limit is {max}"));
    }
    Ok(())
}

pub fn propose_alliance(
    defs: &Defs,
    w: &mut World,
    log: &mut AiLog,
    from: CountryId,
    to: CountryId,
) -> Result<(), String> {
    can_ally(defs, w, from, to)?;
    if w.player == Some(to) {
        if w.pending
            .iter()
            .any(|p| p.from == from && p.to == to && p.kind == PendingKind::AllianceProposal)
        {
            return Ok(());
        }
        let id = PendingId(w.next_pending);
        w.next_pending += 1;
        w.pending.push(Pending {
            id,
            from,
            to,
            kind: PendingKind::AllianceProposal,
            expires: w.date.add_days(30),
        });
        return Ok(());
    }
    if ai::accepts_alliance(defs, w, log, to, from) {
        form_alliance(w, from, to);
    } else {
        w.push_log(Event::OfferRejected { from, to });
    }
    Ok(())
}

pub fn form_alliance(w: &mut World, a: CountryId, b: CountryId) {
    w.relations.alliances.insert(pair(a, b));
    w.push_log(Event::AllianceFormed { a, b });
}

pub fn break_alliance(w: &mut World, a: CountryId, b: CountryId) -> Result<(), String> {
    if !w.relations.alliances.remove(&pair(a, b)) {
        return Err("not allied".into());
    }
    *w.relations.memory_mut(b, a) -= 25.0;
    w.push_log(Event::AllianceBroken { a, b });
    Ok(())
}

pub fn can_fabricate(defs: &Defs, w: &World, c: CountryId, p: ProvinceId) -> Result<(), String> {
    let owner = w.province(p).owner.ok_or("unowned province")?;
    if owner == c {
        return Err("you own that province".into());
    }
    if !w.country(owner).active {
        return Err("that country is not part of this scenario".into());
    }
    let borders = defs
        .province(p)
        .neighbors
        .iter()
        .any(|&(n, _)| w.province(n).owner == Some(c));
    if !borders {
        return Err("claims can only be fabricated on provinces bordering yours".into());
    }
    if war::has_claim(w, c, p) {
        return Err("you already have a claim".into());
    }
    if w.fabrications
        .iter()
        .any(|f| f.country == c && f.province == p)
    {
        return Err("already fabricating".into());
    }
    if w.country(c).treasury < defs.defines.war.claim_cost {
        return Err(format!("needs {:.0} crowns", defs.defines.war.claim_cost));
    }
    Ok(())
}

pub fn fabricate(defs: &Defs, w: &mut World, c: CountryId, p: ProvinceId) -> Result<(), String> {
    can_fabricate(defs, w, c, p)?;
    w.country_mut(c).treasury -= defs.defines.war.claim_cost;
    let done = w.date.add_days(defs.defines.war.claim_days);
    w.fabrications.push(Fabrication {
        country: c,
        province: p,
        done,
    });
    Ok(())
}

pub fn daily(defs: &Defs, w: &mut World) {
    let today = w.date;
    let (done, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut w.fabrications)
        .into_iter()
        .partition(|f| f.done <= today);
    w.fabrications = rest;
    for f in done {
        w.claims.insert(
            (f.country, f.province),
            today.add_years(defs.defines.war.claim_years),
        );
        if let Some(owner) = w.province(f.province).owner {
            *w.relations.memory_mut(owner, f.country) -= 10.0;
        }
        w.push_log(Event::ClaimFabricated {
            country: f.country,
            province: f.province,
        });
    }
}

pub fn monthly(defs: &Defs, w: &mut World) {
    let d = &defs.defines.diplomacy;
    let today = w.date;
    for m in &mut w.relations.memory {
        if *m > 0.0 {
            *m = (*m - d.memory_decay_per_month).max(0.0);
        } else if *m < 0.0 {
            *m = (*m + d.memory_decay_per_month).min(0.0);
        }
    }
    for ae in &mut w.relations.ae {
        *ae = (*ae - d.ae_decay_per_month).max(0.0);
    }
    w.relations.truces.retain(|_, until| *until > today);
    w.claims.retain(|_, until| *until > today);
}

/// Expires pending decisions the player ignored.
pub fn expire_pending(w: &mut World) {
    let today = w.date;
    let (expired, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut w.pending)
        .into_iter()
        .partition(|p| p.expires <= today);
    w.pending = keep;
    for p in expired {
        if let PendingKind::CallToArms { war } = p.kind {
            if w.war(war).is_some() {
                war::refuse_call(w, war, p.to, p.from);
            }
        }
    }
}
