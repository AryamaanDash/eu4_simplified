//! Integration tests on the real 1750 data: determinism, save/load and a player flow.

use sim::calendar::Date;
use sim::commands::Command;
use sim::state::PeaceOffer;
use sim::{invariants, Sim};
use std::sync::Arc;

fn new_sim(seed: u64) -> Sim {
    let root = data::find_root();
    let s = data::load(&root, seed).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    Sim::new(Arc::new(s.defs), s.world)
}

fn run_until(sim: &mut Sim, date: Date) -> Vec<u64> {
    let mut hashes = Vec::new();
    while sim.date() < date {
        sim.step();
        if sim.date().is_month_start() {
            hashes.push(sim.hash());
        }
    }
    hashes
}

#[test]
fn same_seed_same_monthly_hashes() {
    let end = Date::new(1765, 1, 1).unwrap();
    let a = run_until(&mut new_sim(42), end);
    let b = run_until(&mut new_sim(42), end);
    assert_eq!(a, b);
    let c = run_until(&mut new_sim(43), end);
    assert_ne!(a.last(), c.last(), "different seeds should diverge");
}

#[test]
fn save_load_continue_equals_uninterrupted() {
    let mid = Date::new(1760, 1, 1).unwrap();
    let end = Date::new(1770, 1, 1).unwrap();
    let mut straight = new_sim(5);
    run_until(&mut straight, end);

    let mut first = new_sim(5);
    run_until(&mut first, mid);
    let bytes = first.save().expect("save");
    let (mut resumed, defs_match) = Sim::load(first.defs.clone(), &bytes).expect("load");
    assert!(defs_match);
    run_until(&mut resumed, end);
    assert_eq!(resumed.hash(), straight.hash());
}

#[test]
fn thirty_years_without_invariant_violations() {
    let mut sim = new_sim(9);
    let end = Date::new(1780, 1, 1).unwrap();
    while sim.date() < end {
        sim.step();
        if sim.date().is_month_start() {
            let v = invariants::check(&sim.defs, &sim.world);
            assert!(v.is_empty(), "{}: {v:?}", sim.date());
        }
    }
}

#[test]
fn player_can_declare_war_fight_and_make_peace() {
    let mut sim = new_sim(1);
    let pru = sim.defs.country_by_tag("PRU").unwrap();
    let sax = sim.defs.country_by_tag("SAX").unwrap();
    sim.world.player = Some(pru);
    // The data starts with a PRU-SAX truce; wait it out.
    run_until(&mut sim, Date::new(1752, 1, 2).unwrap());
    let dresden = sim.defs.province_by_map_id(120).unwrap();
    // No claim yet: declaring without a casus belli costs stability but is allowed.
    sim.submit(pru, Command::DeclareWar { goal: dresden })
        .expect("declare");
    sim.step();
    let war = sim.world.war_between(pru, sax).expect("at war").id;
    assert!(
        sim.world.country(pru).stability < 0,
        "no-CB war costs stability"
    );

    // March the Brandenburg army to Dresden.
    let army = sim
        .world
        .armies_of(pru)
        .max_by(|a, b| a.men().partial_cmp(&b.men()).unwrap())
        .unwrap()
        .id;
    sim.submit(pru, Command::MoveArmy { army, to: dresden })
        .expect("move");
    let later = sim.date().add_days(240);
    run_until(&mut sim, later);

    // A white peace offer gets a full acceptance breakdown either way.
    let offer = PeaceOffer {
        war,
        from: pru,
        to: sax,
        concede: false,
        provinces: vec![],
        gold: 0.0,
    };
    let acc = sim::war::evaluate(&sim.defs, &sim.world, &offer);
    assert_eq!(acc.terms().len(), 5);
    if let Some(w) = sim.world.war(war) {
        let leader = w.defender_leader();
        let offer = PeaceOffer {
            war,
            from: pru,
            to: leader,
            concede: false,
            provinces: vec![],
            gold: 0.0,
        };
        sim.submit(pru, Command::OfferPeace(offer))
            .expect("valid offer");
        sim.step();
        assert!(!sim.messages.is_empty(), "the player is told the result");
    }
}

/// M1 acceptance flow, scripted through the same commands the UI sends: as Prussia,
/// fabricate a claim on a Saxon border province, declare war, march every army at
/// the nearest enemy-held Saxon province, and demand what we occupy. At least one of
/// five seeds must end with Saxony ceding territory to Prussia.
#[test]
fn scripted_prussia_can_take_a_saxon_province() {
    let mut successes = Vec::new();
    for seed in 1..=5u64 {
        let mut sim = new_sim(seed);
        let defs = sim.defs.clone();
        let pru = defs.country_by_tag("PRU").unwrap();
        let sax = defs.country_by_tag("SAX").unwrap();
        sim.world.player = Some(pru);
        // A Saxon province that borders Prussia.
        let target = sim
            .world
            .provinces_of(sax)
            .find(|&p| {
                defs.province(p)
                    .neighbors
                    .iter()
                    .any(|&(n, _)| sim.world.province(n).owner == Some(pru))
            })
            .expect("Saxony borders Prussia");
        sim.submit(pru, Command::FabricateClaim { province: target })
            .expect("fabricate");
        run_until(&mut sim, Date::new(1752, 1, 2).unwrap()); // claim done, truce over
        if let Err(e) = sim.submit(pru, Command::DeclareWar { goal: target }) {
            eprintln!(
                "seed {seed}: cannot declare war on {}: {e}",
                defs.province(target).name
            );
            continue;
        }
        sim.step(); // commands apply on the next tick
        let start_provinces = sim.world.provinces_of(pru).count();
        let end = Date::new(1755, 1, 1).unwrap();
        let mut ceded = false;
        while sim.date() < end && !ceded {
            let Some(war) = sim.world.war_between(pru, sax).cloned() else {
                break;
            };
            // Every 10 days: the two largest armies converge on the same Saxon province
            // (the one nearest the main army that we do not hold); garrisons stay home.
            if sim.date().ordinal() % 10 == 0 {
                let mut armies: Vec<_> = sim
                    .world
                    .armies_of(pru)
                    .filter(|a| !a.retreating)
                    .map(|a| (a.men(), a.id, a.location))
                    .collect();
                armies.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
                if let Some(&(_, _, main_loc)) = armies.first() {
                    let dist = sim::rules::days_to_all(&defs, &sim.world, pru, main_loc);
                    let goal = sim
                        .world
                        .provinces_of(sax)
                        .filter(|&p| {
                            sim.world.province(p).controller != Some(pru)
                                && dist[p.index()] != u32::MAX
                        })
                        .min_by_key(|&p| dist[p.index()]);
                    if let Some(g) = goal {
                        for &(_, id, _) in armies.iter().take(2) {
                            let _ = sim.submit(pru, Command::MoveArmy { army: id, to: g });
                        }
                    }
                }
            }
            // Monthly: spend the treasury on infantry at the capital; demand occupied land.
            if sim.date().is_month_start() {
                let cap = defs.country(pru).capital;
                let can = (sim.world.country(pru).treasury / 12.0)
                    .floor()
                    .min(sim.world.country(pru).manpower.floor()) as u32;
                if can > 0 {
                    let _ = sim.submit(
                        pru,
                        Command::Recruit {
                            province: cap,
                            kind: sim::defs::UnitKind::Infantry,
                            count: can.min(10),
                        },
                    );
                }
                let leader = war.defender_leader();
                let occupied: Vec<_> = sim
                    .world
                    .provinces_of(leader)
                    .filter(|&p| sim.world.province(p).controller == Some(pru))
                    .collect();
                for n in (1..=occupied.len()).rev() {
                    let offer = PeaceOffer {
                        war: war.id,
                        from: pru,
                        to: leader,
                        concede: false,
                        provinces: occupied[..n].to_vec(),
                        gold: 0.0,
                    };
                    if sim::war::evaluate(&defs, &sim.world, &offer).accepts() {
                        sim.submit(pru, Command::OfferPeace(offer))
                            .expect("valid offer");
                        break;
                    }
                }
            }
            // Accept nothing the AI proposes; decline pending requests.
            let pending: Vec<_> = sim
                .world
                .pending
                .iter()
                .filter(|p| p.to == pru)
                .map(|p| p.id)
                .collect();
            for id in pending {
                let _ = sim.submit(
                    pru,
                    Command::Respond {
                        pending: id,
                        accept: false,
                    },
                );
            }
            sim.step();
            ceded = sim.world.provinces_of(pru).count() > start_provinces;
        }
        if ceded {
            successes.push((seed, sim.date()));
        } else {
            let ws = sim
                .world
                .war_between(pru, sax)
                .map(|w| sim::war::war_score(&sim.world, w).total);
            let war = sim.world.war_between(pru, sax).cloned();
            eprintln!(
                "seed {seed}: no cession by {}; war score {ws:?}; sides {:?}; PRU regs {}, SAX regs {}",
                sim.date(),
                war.map(|w| (w.attackers.iter().map(|c| defs.country(*c).tag.clone()).collect::<Vec<_>>(), w.defenders.iter().map(|c| defs.country(*c).tag.clone()).collect::<Vec<_>>())),
                sim.world.regiments_of(pru),
                sim.world.regiments_of(sax)
            );
        }
    }
    assert!(
        !successes.is_empty(),
        "scripted Prussia never took a Saxon province in 5 seeds"
    );
    eprintln!("Prussia took Saxon land in seeds/dates: {successes:?}");
}
