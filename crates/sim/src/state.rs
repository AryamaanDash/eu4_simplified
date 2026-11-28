//! Mutable world state. Everything here is saved, hashed and must evolve
//! deterministically: no `HashMap` iteration, no wall-clock time, no thread order.

use crate::calendar::Date;
use crate::defs::{Good, UnitKind};
use crate::ids::{ArmyId, CountryId, PendingId, ProvinceId, WarId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct World {
    pub date: Date,
    pub seed: u64,
    pub player: Option<CountryId>,
    pub provinces: Vec<Province>,
    pub countries: Vec<Country>,
    pub armies: BTreeMap<ArmyId, Army>,
    pub next_army: u32,
    pub battles: Vec<Battle>,
    pub wars: Vec<War>,
    pub next_war: u32,
    pub relations: Relations,
    /// (claimant, province) -> expiry date.
    pub claims: BTreeMap<(CountryId, ProvinceId), Date>,
    pub fabrications: Vec<Fabrication>,
    pub recruits: Vec<RecruitOrder>,
    /// Decisions waiting for the player.
    pub pending: Vec<Pending>,
    pub next_pending: u32,
    /// Recent events, newest last (capped).
    pub log: Vec<LogEntry>,
    /// Sequence number of the next log entry (lets the UI find new events).
    pub next_log: u64,
}

pub const LOG_CAP: usize = 400;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Province {
    pub owner: Option<CountryId>,
    pub controller: Option<CountryId>,
    pub pop_k: f64,
    pub good: Good,
    pub fort: u8,
    pub devastation: f64,
    /// Occupation or siege in progress.
    pub siege: Option<Siege>,
    /// When the current owner took it by treaty (reduced taxes for a while).
    pub conquered: Option<Date>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Siege {
    pub by: CountryId,
    pub days: u32,
    pub progress: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    pub tax: f64,
    pub army_upkeep: f64,
    pub admin: f64,
    pub interest: f64,
    pub other: f64,
}

impl Ledger {
    pub fn balance(&self) -> f64 {
        self.tax - self.army_upkeep - self.admin - self.interest - self.other
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loan {
    pub amount: f64,
    /// Yearly interest rate.
    pub rate: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Country {
    pub alive: bool,
    /// Simulated in this scenario (inactive countries are inert scenery).
    pub active: bool,
    pub treasury: f64,
    pub loans: Vec<Loan>,
    pub manpower: f64,
    pub stability: i8,
    pub war_exhaustion: f64,
    /// 0 = low, 1 = normal, 2 = high.
    pub tax_level: u8,
    /// Army maintenance, 0.5..=1.0.
    pub maintenance: f64,
    pub bankrupt_until: Option<Date>,
    pub stability_recovery: Date,
    /// Last month's accounts.
    pub ledger: Ledger,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Regiment {
    pub kind: UnitKind,
    /// 0..=1 of a full 1,000-man regiment.
    pub strength: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Army {
    pub id: ArmyId,
    pub owner: CountryId,
    pub name: String,
    pub location: ProvinceId,
    pub regiments: Vec<Regiment>,
    pub morale: f64,
    /// Remaining route; the first entry is the province being marched to.
    pub path: Vec<ProvinceId>,
    /// Days marched toward `path[0]` and the days the step takes.
    pub progress: u32,
    pub step_days: u32,
    /// Retreating armies cannot be engaged or ordered until they arrive.
    pub retreating: bool,
    /// Tick-ordinal day the army arrived where it is (decides who attacks).
    pub arrived: i64,
}

impl Army {
    pub fn men(&self) -> f64 {
        self.regiments.iter().map(|r| r.strength).sum()
    }
    pub fn count(&self, kind: UnitKind) -> usize {
        self.regiments.iter().filter(|r| r.kind == kind).count()
    }
    pub fn is_moving(&self) -> bool {
        !self.path.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Battle {
    pub province: ProvinceId,
    pub war: WarId,
    /// Side 0 attacks (terrain penalties apply to it).
    pub sides: [Vec<ArmyId>; 2],
    pub countries: [Vec<CountryId>; 2],
    pub day: u32,
    pub casualties: [f64; 2],
    pub started: Date,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CasusBelli {
    Claim,
    NoCb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct War {
    pub id: WarId,
    pub name: String,
    pub attackers: Vec<CountryId>,
    pub defenders: Vec<CountryId>,
    pub goal: ProvinceId,
    pub cb: CasusBelli,
    pub started: Date,
    /// From the attackers' point of view.
    pub battle_score: f64,
    pub goal_score: f64,
}

impl War {
    pub fn attacker_leader(&self) -> CountryId {
        self.attackers[0]
    }
    pub fn defender_leader(&self) -> CountryId {
        self.defenders[0]
    }
    pub fn side_of(&self, c: CountryId) -> Option<usize> {
        if self.attackers.contains(&c) {
            Some(0)
        } else if self.defenders.contains(&c) {
            Some(1)
        } else {
            None
        }
    }
    pub fn side(&self, s: usize) -> &[CountryId] {
        if s == 0 {
            &self.attackers
        } else {
            &self.defenders
        }
    }
    pub fn is_leader(&self, c: CountryId) -> bool {
        self.attacker_leader() == c || self.defender_leader() == c
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Relations {
    /// Unordered pairs stored as (low, high).
    pub alliances: BTreeSet<(CountryId, CountryId)>,
    /// Directed: (a, b) means a treats b as a rival.
    pub rivals: BTreeSet<(CountryId, CountryId)>,
    /// Unordered pairs -> expiry.
    pub truces: BTreeMap<(CountryId, CountryId), Date>,
    /// Dense n*n matrices indexed [a * n + b]: a's remembered opinion of b, and
    /// aggressive expansion b has caused in a's eyes.
    pub memory: Vec<f64>,
    pub ae: Vec<f64>,
    pub n: usize,
}

pub fn pair(a: CountryId, b: CountryId) -> (CountryId, CountryId) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

impl Relations {
    pub fn new(n: usize) -> Self {
        Relations {
            memory: vec![0.0; n * n],
            ae: vec![0.0; n * n],
            n,
            ..Default::default()
        }
    }
    pub fn allied(&self, a: CountryId, b: CountryId) -> bool {
        self.alliances.contains(&pair(a, b))
    }
    pub fn allies(&self, a: CountryId) -> Vec<CountryId> {
        self.alliances
            .iter()
            .filter_map(|&(x, y)| {
                if x == a {
                    Some(y)
                } else if y == a {
                    Some(x)
                } else {
                    None
                }
            })
            .collect()
    }
    pub fn truce(&self, a: CountryId, b: CountryId) -> Option<Date> {
        self.truces.get(&pair(a, b)).copied()
    }
    pub fn memory(&self, a: CountryId, b: CountryId) -> f64 {
        self.memory[a.index() * self.n + b.index()]
    }
    pub fn memory_mut(&mut self, a: CountryId, b: CountryId) -> &mut f64 {
        &mut self.memory[a.index() * self.n + b.index()]
    }
    pub fn ae(&self, a: CountryId, b: CountryId) -> f64 {
        self.ae[a.index() * self.n + b.index()]
    }
    pub fn ae_mut(&mut self, a: CountryId, b: CountryId) -> &mut f64 {
        &mut self.ae[a.index() * self.n + b.index()]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fabrication {
    pub country: CountryId,
    pub province: ProvinceId,
    pub done: Date,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecruitOrder {
    pub country: CountryId,
    pub province: ProvinceId,
    pub kind: UnitKind,
    pub count: u32,
    pub done: Date,
}

/// A peace proposal. `Demand`: `to` gives `provinces` and `gold` to `from`.
/// `Concede`: `from` gives them to `to`. An empty demand is a white peace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PeaceOffer {
    pub war: WarId,
    pub from: CountryId,
    pub to: CountryId,
    pub concede: bool,
    pub provinces: Vec<ProvinceId>,
    pub gold: f64,
}

impl PeaceOffer {
    pub fn is_white(&self) -> bool {
        self.provinces.is_empty() && self.gold <= 0.0
    }
    /// The country that gives things up under this offer.
    pub fn giver(&self) -> CountryId {
        if self.concede {
            self.from
        } else {
            self.to
        }
    }
    pub fn taker(&self) -> CountryId {
        if self.concede {
            self.to
        } else {
            self.from
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PendingKind {
    AllianceProposal,
    CallToArms { war: WarId },
    Peace(PeaceOffer),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub id: PendingId,
    pub from: CountryId,
    pub to: CountryId,
    pub kind: PendingKind,
    pub expires: Date,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    WarDeclared {
        war: WarId,
        attacker: CountryId,
        defender: CountryId,
        cb: CasusBelli,
        goal: ProvinceId,
    },
    JoinedWar {
        war: WarId,
        country: CountryId,
        attacker_side: bool,
    },
    RefusedCall {
        war: WarId,
        country: CountryId,
    },
    Battle {
        province: ProvinceId,
        winner: Vec<CountryId>,
        loser: Vec<CountryId>,
        losses: [f64; 2],
        won_by_attacker: bool,
    },
    ArmyDestroyed {
        owner: CountryId,
        province: ProvinceId,
    },
    Occupied {
        province: ProvinceId,
        by: CountryId,
        from: CountryId,
    },
    Peace {
        war: WarId,
        from: CountryId,
        to: CountryId,
        provinces: Vec<ProvinceId>,
        gold: f64,
        white: bool,
    },
    WarEnded {
        war: WarId,
    },
    AllianceFormed {
        a: CountryId,
        b: CountryId,
    },
    AllianceBroken {
        a: CountryId,
        b: CountryId,
    },
    ClaimFabricated {
        country: CountryId,
        province: ProvinceId,
    },
    LoanTaken {
        country: CountryId,
        amount: f64,
    },
    Bankruptcy {
        country: CountryId,
    },
    RecruitDone {
        country: CountryId,
        province: ProvinceId,
        count: u32,
    },
    CountryAnnexed {
        country: CountryId,
        by: CountryId,
    },
    OfferRejected {
        from: CountryId,
        to: CountryId,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    pub date: Date,
    pub event: Event,
}

impl World {
    pub fn push_log(&mut self, event: Event) {
        self.log.push(LogEntry {
            seq: self.next_log,
            date: self.date,
            event,
        });
        self.next_log += 1;
        if self.log.len() > LOG_CAP {
            let excess = self.log.len() - LOG_CAP;
            self.log.drain(..excess);
        }
    }

    pub fn province(&self, p: ProvinceId) -> &Province {
        &self.provinces[p.index()]
    }
    pub fn country(&self, c: CountryId) -> &Country {
        &self.countries[c.index()]
    }
    pub fn country_mut(&mut self, c: CountryId) -> &mut Country {
        &mut self.countries[c.index()]
    }

    pub fn war(&self, id: WarId) -> Option<&War> {
        self.wars.iter().find(|w| w.id == id)
    }

    /// Wars a country takes part in.
    pub fn wars_of(&self, c: CountryId) -> impl Iterator<Item = &War> {
        self.wars.iter().filter(move |w| w.side_of(c).is_some())
    }

    pub fn at_war(&self, c: CountryId) -> bool {
        self.wars_of(c).next().is_some()
    }

    /// The war in which `a` and `b` are on opposite sides, if any.
    pub fn war_between(&self, a: CountryId, b: CountryId) -> Option<&War> {
        self.wars
            .iter()
            .find(|w| matches!((w.side_of(a), w.side_of(b)), (Some(x), Some(y)) if x != y))
    }

    pub fn hostile(&self, a: CountryId, b: CountryId) -> bool {
        self.war_between(a, b).is_some()
    }

    pub fn provinces_of(&self, c: CountryId) -> impl Iterator<Item = ProvinceId> + '_ {
        self.provinces
            .iter()
            .enumerate()
            .filter(move |(_, p)| p.owner == Some(c))
            .map(|(i, _)| ProvinceId(i as u16))
    }

    pub fn armies_of(&self, c: CountryId) -> impl Iterator<Item = &Army> {
        self.armies.values().filter(move |a| a.owner == c)
    }

    pub fn regiments_of(&self, c: CountryId) -> usize {
        self.armies_of(c).map(|a| a.regiments.len()).sum()
    }

    pub fn in_battle(&self, army: ArmyId) -> bool {
        self.battles
            .iter()
            .any(|b| b.sides[0].contains(&army) || b.sides[1].contains(&army))
    }
}
