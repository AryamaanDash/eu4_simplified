//! Consistency checks run by tests and debug builds (monthly).

use crate::defs::Defs;
use crate::state::World;

pub fn check(defs: &Defs, w: &World) -> Vec<String> {
    let mut v = Vec::new();
    for (i, c) in w.countries.iter().enumerate() {
        let tag = &defs.countries[i].tag;
        for (name, x) in [
            ("treasury", c.treasury),
            ("manpower", c.manpower),
            ("war exhaustion", c.war_exhaustion),
        ] {
            if !x.is_finite() {
                v.push(format!("{tag}: {name} is not finite"));
            }
        }
        if c.manpower < -1e-6 {
            v.push(format!("{tag}: negative manpower {}", c.manpower));
        }
        if !(-3..=3).contains(&c.stability) {
            v.push(format!("{tag}: stability {} out of range", c.stability));
        }
    }
    for a in w.armies.values() {
        if a.location.index() >= defs.provinces.len() {
            v.push(format!("army {:?} at invalid province", a.id));
        }
        if !w.country(a.owner).alive {
            v.push(format!("army {:?} belongs to a dead country", a.id));
        }
        if a.regiments.is_empty() {
            v.push(format!("army {:?} has no regiments", a.id));
        }
        for r in &a.regiments {
            if !(0.0..=1.0 + 1e-9).contains(&r.strength) || !r.strength.is_finite() {
                v.push(format!("army {:?} regiment strength {}", a.id, r.strength));
            }
        }
        if !a.morale.is_finite() || a.morale < 0.0 {
            v.push(format!("army {:?} morale {}", a.id, a.morale));
        }
    }
    for b in &w.battles {
        if w.war(b.war).is_none() {
            v.push("battle for a finished war".into());
        }
        for s in &b.sides {
            for id in s {
                if !w.armies.contains_key(id) {
                    v.push(format!("battle references missing army {id:?}"));
                }
            }
        }
    }
    for war in &w.wars {
        if war.attackers.is_empty() || war.defenders.is_empty() {
            v.push(format!("war {:?} has an empty side", war.id));
        }
        for c in war.attackers.iter().chain(&war.defenders) {
            if !w.country(*c).alive {
                v.push(format!(
                    "war {:?} includes dead {}",
                    war.id,
                    defs.country(*c).tag
                ));
            }
        }
    }
    for (i, p) in w.provinces.iter().enumerate() {
        if p.owner.is_some() != p.controller.is_some() {
            v.push(format!(
                "{}: owner/controller mismatch",
                defs.provinces[i].name
            ));
        }
        if !(0.0..=1.0).contains(&p.devastation) {
            v.push(format!(
                "{}: devastation {}",
                defs.provinces[i].name, p.devastation
            ));
        }
    }
    v
}
