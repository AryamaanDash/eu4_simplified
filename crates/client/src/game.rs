//! Client-side game state: owns the `Sim`, advances time, tracks what the player is
//! looking at, and turns sim events into notifications. The sim is only changed
//! through commands.

use crate::map::data::MapData;
use sim::calendar::Date;
use sim::commands::Command;
use sim::ids::{ArmyId, CountryId, ProvinceId};
use sim::Sim;
use std::collections::VecDeque;

/// Game days per real second at speeds 1..=5 (speed 5 runs as fast as possible).
pub const SPEEDS: [f64; 5] = [0.5, 1.0, 2.0, 5.0, f64::INFINITY];
/// Wall-clock budget for simulation per frame (keeps the UI responsive at speed 5).
const STEP_BUDGET_SECS: f64 = 0.008;

pub struct Notice {
    pub date: Date,
    pub text: String,
    /// Involves the player directly.
    pub important: bool,
}

pub struct Game {
    pub sim: Sim,
    pub player: Option<CountryId>,
    pub speed: usize,
    pub paused: bool,
    accumulator: f64,
    pub sel_province: Option<ProvinceId>,
    pub sel_army: Option<ArmyId>,
    /// map raster id -> sim province
    pub by_map_id: Vec<Option<ProvinceId>>,
    pub notices: VecDeque<Notice>,
    last_seq: u64,
    owners: Vec<Option<CountryId>>,
    controllers: Vec<Option<CountryId>>,
    /// Bumped when ownership changes (borders, labels, shading need rebuilding).
    pub owner_version: u64,
    /// Bumped when ownership or occupation changes (palette needs rebuilding).
    pub control_version: u64,
}

impl Game {
    pub fn new(sim: Sim, map: &MapData) -> Self {
        let mut by_map_id = vec![None; map.provinces.len().max(1)];
        for (i, p) in sim.defs.provinces.iter().enumerate() {
            if (p.map_id as usize) >= by_map_id.len() {
                by_map_id.resize(p.map_id as usize + 1, None);
            }
            by_map_id[p.map_id as usize] = Some(ProvinceId(i as u16));
        }
        let last_seq = sim.world.next_log;
        let mut g = Game {
            sim,
            player: None,
            speed: 2,
            paused: true,
            accumulator: 0.0,
            sel_province: None,
            sel_army: None,
            by_map_id,
            notices: VecDeque::new(),
            last_seq,
            owners: Vec::new(),
            controllers: Vec::new(),
            owner_version: 0,
            control_version: 0,
        };
        g.refresh_ownership();
        g
    }

    pub fn set_player(&mut self, c: Option<CountryId>) {
        self.player = c;
        self.sim.world.player = c;
    }

    pub fn tag(&self, c: CountryId) -> &str {
        &self.sim.defs.country(c).tag
    }

    /// Submits a player command; failures become notices.
    pub fn command(&mut self, cmd: Command) -> bool {
        let Some(c) = self.player else { return false };
        match self.sim.submit(c, cmd) {
            Ok(()) => true,
            Err(e) => {
                self.notify(format!("Cannot do that: {e}"), true);
                false
            }
        }
    }

    pub fn notify(&mut self, text: String, important: bool) {
        self.notices.push_back(Notice {
            date: self.sim.date(),
            text,
            important,
        });
        while self.notices.len() > 200 {
            self.notices.pop_front();
        }
    }

    /// Advances the sim according to speed and elapsed time. Returns days stepped.
    pub fn tick(&mut self, dt: f64) -> u32 {
        if self.sim.date() >= Date::END && !self.paused {
            self.paused = true;
            self.notify("The campaign has reached 1912.".into(), true);
        }
        if self.paused {
            self.accumulator = 0.0;
            return 0;
        }
        let rate = SPEEDS[self.speed.min(4)];
        let start = std::time::Instant::now();
        let mut stepped = 0;
        if rate.is_infinite() {
            while start.elapsed().as_secs_f64() < STEP_BUDGET_SECS && self.sim.date() < Date::END {
                self.step_once();
                stepped += 1;
                if self.paused {
                    break;
                }
            }
        } else {
            self.accumulator += dt * rate;
            while self.accumulator >= 1.0 && start.elapsed().as_secs_f64() < STEP_BUDGET_SECS * 2.0
            {
                self.accumulator -= 1.0;
                self.step_once();
                stepped += 1;
            }
            self.accumulator = self.accumulator.min(2.0);
        }
        stepped
    }

    /// One day, including pulling messages and events into notices.
    pub fn step_once(&mut self) {
        self.sim.step();
        self.after_step();
    }

    pub fn after_step(&mut self) {
        for m in std::mem::take(&mut self.sim.messages) {
            self.notify(m, true);
        }
        let player = self.player;
        let new: Vec<_> = self
            .sim
            .world
            .log
            .iter()
            .filter(|e| e.seq >= self.last_seq)
            .cloned()
            .collect();
        for e in new {
            self.last_seq = e.seq + 1;
            if matches!(
                e.event,
                sim::state::Event::LoanTaken { .. } | sim::state::Event::RecruitDone { .. }
            ) {
                let mine = match &e.event {
                    sim::state::Event::LoanTaken { country, .. }
                    | sim::state::Event::RecruitDone { country, .. } => Some(*country) == player,
                    _ => false,
                };
                if !mine {
                    continue;
                }
            }
            let important = player.is_some_and(|p| involves(&e.event, p, &self.sim));
            let text = sim::describe::event(&self.sim.defs, &self.sim.world, &e.event);
            self.notices.push_back(Notice {
                date: e.date,
                text,
                important,
            });
            // Pause on events that need the player's attention.
            if important && matches!(e.event, sim::state::Event::WarDeclared { .. }) {
                self.paused = true;
            }
        }
        while self.notices.len() > 200 {
            self.notices.pop_front();
        }
        if player.is_some_and(|p| self.sim.world.pending.iter().any(|x| x.to == p)) {
            self.paused = true;
        }
        if let Some(a) = self.sel_army {
            if !self.sim.world.armies.contains_key(&a) {
                self.sel_army = None;
            }
        }
        self.refresh_ownership();
    }

    fn refresh_ownership(&mut self) {
        let owners: Vec<_> = self.sim.world.provinces.iter().map(|p| p.owner).collect();
        let controllers: Vec<_> = self
            .sim
            .world
            .provinces
            .iter()
            .map(|p| p.controller)
            .collect();
        if owners != self.owners {
            self.owners = owners;
            self.owner_version += 1;
            self.control_version += 1;
        }
        if controllers != self.controllers {
            self.controllers = controllers;
            self.control_version += 1;
        }
    }

    /// Owner of a map raster province id.
    pub fn owner_of_map_id(&self, map_id: u16) -> Option<CountryId> {
        let p = (*self.by_map_id.get(map_id as usize)?)?;
        self.sim.world.province(p).owner
    }
}

fn involves(e: &sim::state::Event, p: CountryId, sim: &Sim) -> bool {
    use sim::state::Event::*;
    match e {
        WarDeclared {
            attacker, defender, ..
        } => *attacker == p || *defender == p,
        JoinedWar { war, country, .. } => {
            *country == p || sim.world.war(*war).is_some_and(|w| w.side_of(p).is_some())
        }
        RefusedCall { country, .. } => *country == p,
        Battle { winner, loser, .. } => winner.contains(&p) || loser.contains(&p),
        ArmyDestroyed { owner, .. } => *owner == p,
        Occupied { by, from, .. } => *by == p || *from == p,
        Peace { from, to, .. } => *from == p || *to == p,
        AllianceFormed { a, b } | AllianceBroken { a, b } => *a == p || *b == p,
        ClaimFabricated { country, province } => {
            *country == p || sim.world.province(*province).owner == Some(p)
        }
        LoanTaken { country, .. } | Bankruptcy { country } | RecruitDone { country, .. } => {
            *country == p
        }
        CountryAnnexed { country, by } => *country == p || *by == p,
        OfferRejected { from, to } => *from == p || *to == p,
        WarEnded { .. } => false,
    }
}
