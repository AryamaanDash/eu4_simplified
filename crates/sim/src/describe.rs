//! Human-readable descriptions of events (used by the UI log and the headless runner).

use crate::defs::Defs;
use crate::ids::CountryId;
use crate::state::{CasusBelli, Event, World};

fn names(defs: &Defs, cs: &[CountryId]) -> String {
    cs.iter()
        .map(|&c| defs.country(c).name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn event(defs: &Defs, w: &World, e: &Event) -> String {
    let c = |id: CountryId| defs.country(id).name.clone();
    let p = |id: crate::ids::ProvinceId| defs.province(id).name.clone();
    let war_name = |id| {
        w.war(id)
            .map(|x| format!("the {}", x.name))
            .unwrap_or_else(|| "the war".into())
    };
    match e {
        Event::WarDeclared {
            attacker,
            defender,
            cb,
            goal,
            ..
        } => format!(
            "{} declared war on {} for {}{}",
            c(*attacker),
            c(*defender),
            p(*goal),
            if *cb == CasusBelli::NoCb {
                " without a casus belli"
            } else {
                ""
            },
        ),
        Event::JoinedWar {
            war,
            country,
            attacker_side,
        } => format!(
            "{} joined {} on the {} side",
            c(*country),
            war_name(*war),
            if *attacker_side {
                "attacking"
            } else {
                "defending"
            }
        ),
        Event::RefusedCall { country, .. } => format!(
            "{} refused a call to arms and broke the alliance",
            c(*country)
        ),
        Event::Battle {
            province,
            winner,
            loser,
            losses,
            ..
        } => format!(
            "Battle of {}: {} defeated {} (losses {:.1}k vs {:.1}k)",
            p(*province),
            names(defs, winner),
            names(defs, loser),
            losses[0],
            losses[1]
        ),
        Event::ArmyDestroyed { owner, province } => {
            format!("An army of {} was destroyed at {}", c(*owner), p(*province))
        }
        Event::Occupied { province, by, from } => {
            format!("{} took {} from {}", c(*by), p(*province), c(*from))
        }
        Event::Peace {
            from,
            to,
            provinces,
            gold,
            white,
            ..
        } => {
            if *white {
                format!("White peace between {} and {}", c(*from), c(*to))
            } else {
                let ps: Vec<String> = provinces.iter().map(|&x| p(x)).collect();
                let mut s = format!("Peace between {} and {}", c(*from), c(*to));
                if !ps.is_empty() {
                    s.push_str(&format!(": ceded {}", ps.join(", ")));
                }
                if *gold > 0.0 {
                    s.push_str(&format!("; {gold:.0} crowns paid"));
                }
                s
            }
        }
        Event::WarEnded { .. } => "A war ended".into(),
        Event::AllianceFormed { a, b } => format!("{} and {} formed an alliance", c(*a), c(*b)),
        Event::AllianceBroken { a, b } => format!("The alliance of {} and {} ended", c(*a), c(*b)),
        Event::ClaimFabricated { country, province } => {
            format!("{} fabricated a claim on {}", c(*country), p(*province))
        }
        Event::LoanTaken { country, amount } => {
            format!("{} borrowed {amount:.0} crowns", c(*country))
        }
        Event::Bankruptcy { country } => format!("{} declared bankruptcy", c(*country)),
        Event::RecruitDone {
            country,
            province,
            count,
        } => format!(
            "{} raised {count} regiment(s) in {}",
            c(*country),
            p(*province)
        ),
        Event::CountryAnnexed { country, by } => {
            format!("{} was annexed by {}", c(*country), c(*by))
        }
        Event::OfferRejected { from, to } => {
            format!("{} rejected an offer from {}", c(*to), c(*from))
        }
    }
}
