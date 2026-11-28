//! Unit tests on small synthetic worlds.

use crate::calendar::Date;
use crate::commands::Command;
use crate::defs::*;
use crate::ids::{CountryId, ProvinceId};
use crate::state::*;
use crate::{military, war, Sim};
use std::collections::BTreeMap;
use std::sync::Arc;

const A: CountryId = CountryId(0);
const B: CountryId = CountryId(1);

fn defines() -> Defines {
    // Parse the real tuning file so tests track the shipped values.
    let text = include_str!("../../../data/rules/defines.toml");
    toml_lite::parse(text)
}

/// A minimal TOML reader for the flat `[section] key = number | [array]` defines file,
/// so the sim crate does not need a TOML dependency just for tests.
mod toml_lite {
    use super::*;
    pub fn parse(text: &str) -> Defines {
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        let mut section = String::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = s.to_string();
            } else if let Some((k, v)) = line.split_once('=') {
                map.insert(format!("{section}.{}", k.trim()), v.trim().to_string());
            }
        }
        let f = |k: &str| {
            map.get(k)
                .unwrap_or_else(|| panic!("missing {k}"))
                .parse::<f64>()
                .unwrap_or_else(|_| panic!("{k}"))
        };
        let u = |k: &str| f(k) as u32;
        let rates: Vec<f64> = map["economy.tax_rates"]
            .trim_matches(|c| c == '[' || c == ']')
            .split(',')
            .map(|s| s.trim().parse().unwrap())
            .collect();
        Defines {
            economy: EconomyDefines {
                tax_rates: [rates[0], rates[1], rates[2]],
                stability_tax_per_point: f("economy.stability_tax_per_point"),
                war_exhaustion_tax_per_point: f("economy.war_exhaustion_tax_per_point"),
                admin_cost_share: f("economy.admin_cost_share"),
                loan_months_of_income: f("economy.loan_months_of_income"),
                loan_min_size: f("economy.loan_min_size"),
                loan_base_interest: f("economy.loan_base_interest"),
                loan_interest_per_loan: f("economy.loan_interest_per_loan"),
                bankruptcy_interest_share: f("economy.bankruptcy_interest_share"),
                bankruptcy_years: f("economy.bankruptcy_years") as i16,
                occupied_income_share: f("economy.occupied_income_share"),
            },
            manpower: ManpowerDefines {
                per_pop_k: f("manpower.per_pop_k"),
                regen_months: f("manpower.regen_months"),
                force_limit_base: f("manpower.force_limit_base"),
                force_limit_per_pop_k: f("manpower.force_limit_per_pop_k"),
                over_limit_upkeep_mult: f("manpower.over_limit_upkeep_mult"),
            },
            military: MilitaryDefines {
                march_km_per_day: f("military.march_km_per_day"),
                combat_width: u("military.combat_width") as usize,
                base_lethality: f("military.base_lethality"),
                morale_damage_k: f("military.morale_damage_k"),
                morale_daily_drain: f("military.morale_daily_drain"),
                max_morale: f("military.max_morale"),
                morale_recovery_per_month: f("military.morale_recovery_per_month"),
                pursuit_share: f("military.pursuit_share"),
                artillery_back_row: f("military.artillery_back_row"),
                occupy_days: u("military.occupy_days"),
                siege_threshold: f("military.siege_threshold"),
                siege_men_per_fort_level: f("military.siege_men_per_fort_level"),
                siege_artillery_bonus_max: u("military.siege_artillery_bonus_max"),
                siege_roll_days: u("military.siege_roll_days"),
                supply_base: f("military.supply_base"),
                supply_per_pop_k: f("military.supply_per_pop_k"),
                supply_friendly_mult: f("military.supply_friendly_mult"),
                attrition_base: f("military.attrition_base"),
                attrition_per_25pct_over: f("military.attrition_per_25pct_over"),
                attrition_max: f("military.attrition_max"),
                attrition_hostile_mult: f("military.attrition_hostile_mult"),
                reinforce_share_per_month: f("military.reinforce_share_per_month"),
                devastation_per_month_occupied: f("military.devastation_per_month_occupied"),
                devastation_recovery_per_month: f("military.devastation_recovery_per_month"),
            },
            war: WarDefines {
                battle_score_max: f("war.battle_score_max"),
                goal_score_per_month: f("war.goal_score_per_month"),
                goal_score_max: f("war.goal_score_max"),
                truce_years: f("war.truce_years") as i16,
                we_per_k_casualties: f("war.we_per_k_casualties"),
                we_per_month_at_war: f("war.we_per_month_at_war"),
                we_per_month_occupied_share: f("war.we_per_month_occupied_share"),
                we_decay_per_month: f("war.we_decay_per_month"),
                we_max: f("war.we_max"),
                stubbornness: f("war.stubbornness"),
                capital_stubbornness: f("war.capital_stubbornness"),
                we_acceptance_mult: f("war.we_acceptance_mult"),
                gold_score_per_year_of_income: f("war.gold_score_per_year_of_income"),
                no_cb_stability_cost: f("war.no_cb_stability_cost") as i8,
                claim_cost: f("war.claim_cost"),
                claim_days: f("war.claim_days") as i64,
                claim_years: f("war.claim_years") as i16,
            },
            diplomacy: DiplomacyDefines {
                alliance_opinion: f("diplomacy.alliance_opinion"),
                rival_opinion: f("diplomacy.rival_opinion"),
                neighbor_opinion: f("diplomacy.neighbor_opinion"),
                truce_opinion: f("diplomacy.truce_opinion"),
                memory_decay_per_month: f("diplomacy.memory_decay_per_month"),
                ae_per_pop_k: f("diplomacy.ae_per_pop_k"),
                ae_no_cb_mult: f("diplomacy.ae_no_cb_mult"),
                ae_claim_mult: f("diplomacy.ae_claim_mult"),
                ae_decay_per_month: f("diplomacy.ae_decay_per_month"),
                max_alliances: u("diplomacy.max_alliances") as usize,
            },
        }
    }
}

/// A line of `n` provinces, 100 km apart: A owns the left half, B the right half.
fn line_world(n: usize, terrain: Terrain) -> (Arc<Defs>, World) {
    let mut provinces = Vec::new();
    for i in 0..n {
        let mut neighbors = Vec::new();
        if i > 0 {
            neighbors.push((ProvinceId(i as u16 - 1), 100.0));
        }
        if i + 1 < n {
            neighbors.push((ProvinceId(i as u16 + 1), 100.0));
        }
        provinces.push(ProvinceDef {
            map_id: i as u16 + 1,
            name: format!("P{i}"),
            terrain,
            neighbors,
            lonlat: [10.0 + i as f64 * 1.3, 50.0],
        });
    }
    let country = |tag: &str, cap: u16| CountryDef {
        tag: tag.into(),
        name: tag.into(),
        color: [0, 0, 0],
        playable: true,
        capital: ProvinceId(cap),
        tax_efficiency: 1.0,
        army_mult: 1.0,
        discipline: 1.0,
        aggression: 0.0,
        risk: 0.0,
    };
    let defs = Defs {
        defines: defines(),
        terrain: [
            TerrainDef {
                r#move: 1.0,
                supply: 1.0,
                defense: 0,
            },
            TerrainDef {
                r#move: 1.25,
                supply: 0.8,
                defense: 1,
            },
            TerrainDef {
                r#move: 1.4,
                supply: 0.8,
                defense: 1,
            },
            TerrainDef {
                r#move: 1.5,
                supply: 0.6,
                defense: 1,
            },
            TerrainDef {
                r#move: 1.8,
                supply: 0.5,
                defense: 2,
            },
        ],
        goods: [
            GoodDef { value: 0.15 },
            GoodDef { value: 0.16 },
            GoodDef { value: 0.19 },
            GoodDef { value: 0.19 },
        ],
        units: [
            UnitDef {
                cost: 12.0,
                upkeep: 1.2,
                power: 1.0,
                days: 60,
            },
            UnitDef {
                cost: 30.0,
                upkeep: 2.4,
                power: 1.6,
                days: 90,
            },
            UnitDef {
                cost: 35.0,
                upkeep: 2.4,
                power: 1.4,
                days: 90,
            },
        ],
        provinces,
        countries: vec![country("AAA", 0), country("BBB", n as u16 - 1)],
    };
    let half = n / 2;
    let world = World {
        date: Date::START,
        seed: 7,
        player: None,
        provinces: (0..n)
            .map(|i| {
                let owner = Some(if i < half { A } else { B });
                Province {
                    owner,
                    controller: owner,
                    pop_k: 100.0,
                    good: Good::Grain,
                    fort: 0,
                    devastation: 0.0,
                    siege: None,
                    conquered: None,
                }
            })
            .collect(),
        countries: (0..2)
            .map(|_| Country {
                alive: true,
                active: true,
                treasury: 100.0,
                loans: Vec::new(),
                manpower: 20.0,
                stability: 0,
                war_exhaustion: 0.0,
                tax_level: 1,
                maintenance: 1.0,
                bankrupt_until: None,
                stability_recovery: Date::START,
                ledger: Ledger::default(),
            })
            .collect(),
        armies: BTreeMap::new(),
        next_army: 0,
        battles: Vec::new(),
        wars: Vec::new(),
        next_war: 0,
        relations: Relations::new(2),
        claims: BTreeMap::new(),
        fabrications: Vec::new(),
        recruits: Vec::new(),
        pending: Vec::new(),
        next_pending: 0,
        log: Vec::new(),
        next_log: 0,
    };
    (Arc::new(defs), world)
}

fn at_war(defs: &Defs, w: &mut World, goal: u16) {
    let mut log = crate::ai::AiLog::new(0);
    war::declare_war(defs, w, &mut log, A, ProvinceId(goal)).expect("war");
}

#[test]
fn bigger_army_wins_and_loser_retreats() {
    let (defs, mut w) = line_world(4, Terrain::Plains);
    at_war(&defs, &mut w, 2);
    military::spawn_army(&defs, &mut w, A, ProvinceId(2), "big".into(), [20, 4, 2]);
    military::spawn_army(&defs, &mut w, B, ProvinceId(2), "small".into(), [8, 2, 0]);
    let mut sim = Sim::new(defs, w);
    sim.run_days(20);
    let battle = sim.world.log.iter().find_map(|e| match &e.event {
        Event::Battle { winner, losses, .. } => Some((winner.clone(), *losses)),
        _ => None,
    });
    let (winner, losses) = battle.expect("a battle happened");
    assert_eq!(winner, vec![A]);
    assert!(losses[0] > 0.0 && losses[1] > losses[0], "{losses:?}");
    // The loser is no longer in the battle province.
    assert!(sim
        .world
        .armies
        .values()
        .filter(|a| a.owner == B)
        .all(|a| a.location != ProvinceId(2)));
}

#[test]
fn mountains_favor_the_defender() {
    let losses_in = |terrain| {
        let (defs, mut w) = line_world(4, terrain);
        at_war(&defs, &mut w, 2);
        // B defends (arrived first), A attacks the next day.
        military::spawn_army(&defs, &mut w, B, ProvinceId(2), "def".into(), [15, 0, 0]);
        let id = military::spawn_army(&defs, &mut w, A, ProvinceId(1), "att".into(), [15, 0, 0]);
        military::order_move(&defs, &mut w, id, ProvinceId(2));
        let mut sim = Sim::new(defs, w);
        sim.run_days(60);
        sim.world
            .log
            .iter()
            .find_map(|e| match &e.event {
                // losses = [winner, loser]; measure attacker losses / defender losses.
                Event::Battle {
                    winner,
                    losses,
                    won_by_attacker,
                    ..
                } => Some(
                    if *won_by_attacker {
                        losses[0] / losses[1]
                    } else {
                        losses[1] / losses[0]
                    } * if winner[0] == B { 1.0 } else { -1.0 },
                ),
                _ => None,
            })
            .expect("battle")
    };
    // Positive = defender (B) won; magnitude = attacker losses / defender losses.
    let plains = losses_in(Terrain::Plains);
    let mountains = losses_in(Terrain::Mountains);
    assert!(mountains > plains, "plains {plains}, mountains {mountains}");
}

#[test]
fn unfortified_province_is_occupied_after_occupy_days() {
    let (defs, mut w) = line_world(4, Terrain::Plains);
    at_war(&defs, &mut w, 2);
    military::spawn_army(&defs, &mut w, A, ProvinceId(2), "army".into(), [5, 0, 0]);
    let mut sim = Sim::new(defs.clone(), w);
    let days = defs.defines.military.occupy_days;
    sim.run_days(days - 1);
    assert_eq!(sim.world.province(ProvinceId(2)).controller, Some(B));
    sim.run_days(2);
    assert_eq!(sim.world.province(ProvinceId(2)).controller, Some(A));
}

#[test]
fn forts_need_enough_men_and_take_time() {
    let (defs, mut w) = line_world(4, Terrain::Plains);
    w.provinces[2].fort = 2;
    at_war(&defs, &mut w, 2);
    military::spawn_army(&defs, &mut w, A, ProvinceId(2), "tiny".into(), [3, 0, 0]);
    let mut sim = Sim::new(defs.clone(), w.clone());
    sim.run_days(400);
    assert_eq!(
        sim.world.province(ProvinceId(2)).controller,
        Some(B),
        "3k men cannot besiege a level-2 fort"
    );

    let (defs, mut w) = line_world(4, Terrain::Plains);
    w.provinces[2].fort = 2;
    at_war(&defs, &mut w, 2);
    military::spawn_army(&defs, &mut w, A, ProvinceId(2), "siege".into(), [10, 0, 4]);
    let mut sim = Sim::new(defs, w);
    sim.run_days(60);
    assert_eq!(
        sim.world.province(ProvinceId(2)).controller,
        Some(B),
        "forts do not fall in two months"
    );
    sim.run_days(600);
    assert_eq!(
        sim.world.province(ProvinceId(2)).controller,
        Some(A),
        "a proper siege succeeds eventually"
    );
}

#[test]
fn deficit_takes_a_loan_and_crushing_interest_means_bankruptcy() {
    let (defs, mut w) = line_world(4, Terrain::Plains);
    w.countries[0].treasury = -10.0;
    let mut sim = Sim::new(defs.clone(), w);
    sim.step(); // 1 January: monthly economy
    assert!(sim.world.country(A).treasury >= 0.0);
    assert_eq!(sim.world.country(A).loans.len(), 1);

    let (defs, mut w) = line_world(4, Terrain::Plains);
    w.countries[0].treasury = -10.0;
    w.countries[0].loans = (0..20)
        .map(|_| Loan {
            amount: 500.0,
            rate: 0.1,
        })
        .collect();
    let mut sim = Sim::new(defs, w);
    sim.step();
    let c = sim.world.country(A);
    assert!(c.loans.is_empty() && c.bankrupt_until.is_some() && c.stability == -3);
}

#[test]
fn losing_side_accepts_white_peace_and_winner_refuses_it() {
    let (defs, mut w) = line_world(4, Terrain::Plains);
    at_war(&defs, &mut w, 2);
    let id = w.wars[0].id;
    // A occupies all of B.
    w.provinces[2].controller = Some(A);
    w.provinces[3].controller = Some(A);
    let white_to_b = PeaceOffer {
        war: id,
        from: A,
        to: B,
        concede: false,
        provinces: vec![],
        gold: 0.0,
    };
    assert!(
        war::evaluate(&defs, &w, &white_to_b).accepts(),
        "the loser takes a free way out"
    );
    let white_to_a = PeaceOffer {
        war: id,
        from: B,
        to: A,
        concede: false,
        provinces: vec![],
        gold: 0.0,
    };
    assert!(
        !war::evaluate(&defs, &w, &white_to_a).accepts(),
        "the winner wants more"
    );
    let demand = PeaceOffer {
        war: id,
        from: A,
        to: B,
        concede: false,
        provinces: vec![ProvinceId(2)],
        gold: 0.0,
    };
    assert!(
        war::evaluate(&defs, &w, &demand).accepts(),
        "the occupied goal can be taken"
    );
    war::apply_peace(&defs, &mut w, &demand);
    assert_eq!(w.province(ProvinceId(2)).owner, Some(A));
    assert_eq!(
        w.province(ProvinceId(3)).controller,
        Some(B),
        "occupation ends with the war"
    );
    assert!(w.wars.is_empty() && w.relations.truce(A, B).is_some());
}

#[test]
fn commands_are_validated() {
    let (defs, mut w) = line_world(4, Terrain::Plains);
    let army = military::spawn_army(&defs, &mut w, A, ProvinceId(0), "army".into(), [2, 0, 0]);
    let mut sim = Sim::new(defs, w);
    assert!(
        sim.submit(
            B,
            Command::MoveArmy {
                army,
                to: ProvinceId(1)
            }
        )
        .is_err(),
        "not your army"
    );
    assert!(
        sim.submit(
            A,
            Command::MoveArmy {
                army,
                to: ProvinceId(3)
            }
        )
        .is_err(),
        "enemy land at peace is blocked"
    );
    assert!(sim
        .submit(
            A,
            Command::MoveArmy {
                army,
                to: ProvinceId(1)
            }
        )
        .is_ok());
    sim.run_days(10);
    assert_eq!(sim.world.armies[&army].location, ProvinceId(1));
    assert!(sim
        .submit(
            A,
            Command::Recruit {
                province: ProvinceId(3),
                kind: UnitKind::Infantry,
                count: 1
            }
        )
        .is_err());
}

#[test]
fn same_inputs_same_hash_and_save_roundtrip() {
    let run = || {
        let (defs, mut w) = line_world(6, Terrain::Hills);
        at_war(&defs, &mut w, 3);
        military::spawn_army(&defs, &mut w, A, ProvinceId(2), "a".into(), [12, 3, 1]);
        military::spawn_army(&defs, &mut w, B, ProvinceId(3), "b".into(), [12, 3, 1]);
        let mut sim = Sim::new(defs, w);
        sim.run_days(200);
        sim
    };
    let (s1, s2) = (run(), run());
    assert_eq!(s1.hash(), s2.hash());
    let bytes = s1.save().expect("save");
    let (loaded, matches) = Sim::load(s1.defs.clone(), &bytes).expect("load");
    assert!(matches);
    assert_eq!(loaded.hash(), s1.hash());
}
