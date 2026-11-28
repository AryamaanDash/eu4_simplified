//! Deterministic simulation core. No rendering, UI, file IO or threads: the same
//! definitions, seed and commands always produce the same world, bit for bit.

pub mod ai;
pub mod calendar;
pub mod commands;
pub mod defs;
pub mod describe;
pub mod diplomacy;
pub mod economy;
pub mod hash;
pub mod ids;
pub mod invariants;
pub mod military;
pub mod rng;
pub mod rules;
pub mod save;
pub mod state;
pub mod war;

use ai::AiLog;
use calendar::Date;
use commands::Command;
use defs::Defs;
use ids::CountryId;
use state::{Event, PendingKind, World};
use std::sync::Arc;

pub struct Sim {
    pub defs: Arc<Defs>,
    pub world: World,
    pub ai_log: AiLog,
    queue: Vec<(CountryId, Command)>,
    /// Player-facing results of applied commands (drained by the UI).
    pub messages: Vec<String>,
    /// Every applied command, for replays and bug reports.
    pub replay: Vec<(Date, CountryId, Command)>,
}

impl Sim {
    pub fn new(defs: Arc<Defs>, world: World) -> Self {
        Sim {
            defs,
            world,
            ai_log: AiLog::new(60),
            queue: Vec::new(),
            messages: Vec::new(),
            replay: Vec::new(),
        }
    }

    pub fn date(&self) -> Date {
        self.world.date
    }

    /// Checksum of the whole world state.
    pub fn hash(&self) -> u64 {
        hash::fnv1a(&postcard::to_allocvec(&self.world).expect("world serializes"))
    }

    pub fn save(&self) -> Result<Vec<u8>, String> {
        save::encode(&self.world, self.defs.hash())
    }

    pub fn load(defs: Arc<Defs>, bytes: &[u8]) -> Result<(Self, bool), String> {
        let loaded = save::decode(bytes, defs.hash())?;
        Ok((Sim::new(defs, loaded.world), loaded.defs_match))
    }

    /// Validates a command without queueing it (for enabling UI buttons).
    pub fn validate(&self, c: CountryId, cmd: &Command) -> Result<(), String> {
        let (d, w) = (&*self.defs, &self.world);
        let own_army = |id: ids::ArmyId| -> Result<&state::Army, String> {
            let a = w.armies.get(&id).ok_or("no such army")?;
            if a.owner != c {
                return Err("not your army".into());
            }
            Ok(a)
        };
        match cmd {
            Command::MoveArmy { army, to } => {
                let a = own_army(*army)?;
                if a.retreating {
                    return Err("the army is retreating".into());
                }
                if w.in_battle(*army) {
                    return Err("the army is in battle".into());
                }
                rules::find_path(d, w, c, a.location, *to)
                    .ok_or("no route (neutral or blocked territory)")?;
            }
            Command::StopArmy { army } | Command::DisbandArmy { army } => {
                own_army(*army)?;
                if w.in_battle(*army) {
                    return Err("the army is in battle".into());
                }
            }
            Command::SplitArmy { army } => {
                let a = own_army(*army)?;
                if a.regiments.len() < 2 || w.in_battle(*army) || a.retreating {
                    return Err("cannot split this army now".into());
                }
            }
            Command::MergeArmies { .. } => {}
            Command::Recruit {
                province,
                kind,
                count,
            } => {
                let prov = w.province(*province);
                if prov.owner != Some(c) || prov.controller != Some(c) {
                    return Err("you must own and control the province".into());
                }
                let cost = d.unit(*kind).cost * *count as f64;
                if w.country(c).treasury < cost {
                    return Err(format!("needs {cost:.0} crowns"));
                }
                if w.country(c).manpower < *count as f64 {
                    return Err(format!("needs {count}k manpower"));
                }
            }
            Command::SetTax { level } => {
                if *level > 2 {
                    return Err("tax level is 0..=2".into());
                }
            }
            Command::SetMaintenance { value } => {
                if !(0.5..=1.0).contains(value) {
                    return Err("maintenance is 50%..100%".into());
                }
            }
            Command::TakeLoan => {
                if w.country(c).bankrupt_until.is_some_and(|x| x > w.date) {
                    return Err("bankrupt: nobody will lend".into());
                }
            }
            Command::RepayLoan => {
                let country = w.country(c);
                let min = country
                    .loans
                    .iter()
                    .map(|l| l.amount)
                    .fold(f64::INFINITY, f64::min);
                if country.loans.is_empty() || country.treasury < min {
                    return Err("no loan you can afford to repay".into());
                }
            }
            Command::ProposeAlliance { target } => diplomacy::can_ally(d, w, c, *target)?,
            Command::BreakAlliance { target } => {
                if !w.relations.allied(c, *target) {
                    return Err("not allied".into());
                }
            }
            Command::FabricateClaim { province } => diplomacy::can_fabricate(d, w, c, *province)?,
            Command::DeclareWar { goal } => {
                war::can_declare(d, w, c, *goal)?;
            }
            Command::OfferPeace(o) => {
                if o.from != c {
                    return Err("offers must come from you".into());
                }
                war::validate_offer(d, w, o)?;
            }
            Command::Respond { pending, accept: _ } => {
                let p = w
                    .pending
                    .iter()
                    .find(|p| p.id == *pending)
                    .ok_or("that request has expired")?;
                if p.to != c {
                    return Err("not addressed to you".into());
                }
            }
        }
        Ok(())
    }

    pub fn submit(&mut self, c: CountryId, cmd: Command) -> Result<(), String> {
        self.validate(c, &cmd)?;
        self.queue.push((c, cmd));
        Ok(())
    }

    fn apply(&mut self, c: CountryId, cmd: Command) -> Result<String, String> {
        self.validate(c, &cmd)?;
        let defs = self.defs.clone();
        let d = &*defs;
        let w = &mut self.world;
        let log = &mut self.ai_log;
        let msg = match cmd {
            Command::MoveArmy { army, to } => {
                military::order_move(d, w, army, to);
                String::new()
            }
            Command::StopArmy { army } => {
                if let Some(a) = w.armies.get_mut(&army) {
                    a.path.clear();
                    a.progress = 0;
                }
                String::new()
            }
            Command::MergeArmies { province } => {
                let ids: Vec<_> = w
                    .armies_of(c)
                    .filter(|a| a.location == province && !a.retreating && !a.is_moving())
                    .map(|a| a.id)
                    .filter(|id| !w.in_battle(*id))
                    .collect();
                if let Some((first, rest)) = ids.split_first() {
                    let mut regs = Vec::new();
                    for id in rest {
                        regs.extend(w.armies.remove(id).expect("army").regiments);
                    }
                    w.armies
                        .get_mut(first)
                        .expect("army")
                        .regiments
                        .extend(regs);
                }
                String::new()
            }
            Command::SplitArmy { army } => {
                let a = w.armies.get_mut(&army).expect("validated");
                let half = a.regiments.len() / 2;
                let moved: Vec<_> = a.regiments.drain(half..).collect();
                let (owner, loc, morale, name) = (
                    a.owner,
                    a.location,
                    a.morale,
                    format!("{} (detached)", a.name),
                );
                let id = military::spawn_army(d, w, owner, loc, name, [0, 0, 0]);
                let b = w.armies.get_mut(&id).expect("new army");
                b.regiments = moved;
                b.morale = morale;
                String::new()
            }
            Command::DisbandArmy { army } => {
                w.armies.remove(&army);
                String::new()
            }
            Command::Recruit {
                province,
                kind,
                count,
            } => {
                ai::recruit(d, w, c, province, kind, count)?;
                format!(
                    "Recruiting {count} {} regiment(s) in {}",
                    kind.key(),
                    d.province(province).name
                )
            }
            Command::SetTax { level } => {
                w.country_mut(c).tax_level = level;
                String::new()
            }
            Command::SetMaintenance { value } => {
                w.country_mut(c).maintenance = value;
                String::new()
            }
            Command::TakeLoan => {
                format!("Took a loan of {:.0} crowns", economy::take_loan(d, w, c))
            }
            Command::RepayLoan => {
                if economy::repay_loan(w, c) {
                    "Loan repaid".into()
                } else {
                    return Err("could not repay".into());
                }
            }
            Command::ProposeAlliance { target } => {
                diplomacy::propose_alliance(d, w, log, c, target)?;
                if w.relations.allied(c, target) {
                    format!("{} accepted the alliance", d.country(target).name)
                } else {
                    format!("{} declined the alliance", d.country(target).name)
                }
            }
            Command::BreakAlliance { target } => {
                diplomacy::break_alliance(w, c, target)?;
                format!("Alliance with {} ended", d.country(target).name)
            }
            Command::FabricateClaim { province } => {
                diplomacy::fabricate(d, w, c, province)?;
                format!(
                    "Fabricating a claim on {} (180 days)",
                    d.province(province).name
                )
            }
            Command::DeclareWar { goal } => {
                war::declare_war(d, w, log, c, goal)?;
                format!("War declared for {}", d.province(goal).name)
            }
            Command::OfferPeace(o) => {
                let acc = war::evaluate(d, w, &o);
                if acc.accepts() {
                    war::apply_peace(d, w, &o);
                    format!("{} accepted the peace", d.country(o.to).name)
                } else {
                    w.push_log(Event::OfferRejected { from: c, to: o.to });
                    format!(
                        "{} rejected the peace offer (acceptance {:.0})",
                        d.country(o.to).name,
                        acc.total
                    )
                }
            }
            Command::Respond { pending, accept } => {
                let idx = w
                    .pending
                    .iter()
                    .position(|p| p.id == pending)
                    .expect("validated");
                let p = w.pending.remove(idx);
                match (p.kind, accept) {
                    (PendingKind::AllianceProposal, true) => {
                        diplomacy::can_ally(d, w, p.from, p.to)?;
                        diplomacy::form_alliance(w, p.from, p.to);
                    }
                    (PendingKind::AllianceProposal, false) => {
                        *w.relations.memory_mut(p.from, p.to) -= 10.0;
                    }
                    (PendingKind::CallToArms { war }, true) => {
                        let side = w
                            .war(war)
                            .and_then(|x| x.side_of(p.from))
                            .ok_or("that war is over")?;
                        war::join_war(w, war, c, side == 0);
                    }
                    (PendingKind::CallToArms { war }, false) => war::refuse_call(w, war, c, p.from),
                    (PendingKind::Peace(o), true) => {
                        war::validate_offer(d, w, &o)?;
                        war::apply_peace(d, w, &o);
                    }
                    (PendingKind::Peace(o), false) => {
                        w.push_log(Event::OfferRejected {
                            from: o.from,
                            to: o.to,
                        });
                    }
                }
                String::new()
            }
        };
        Ok(msg)
    }

    /// Advances the world by one day.
    pub fn step(&mut self) {
        let queue = std::mem::take(&mut self.queue);
        for (c, cmd) in queue {
            self.replay.push((self.world.date, c, cmd.clone()));
            match self.apply(c, cmd) {
                Ok(m) if !m.is_empty() => self.messages.push(m),
                Ok(_) => {}
                Err(e) => self.messages.push(format!("Order failed: {e}")),
            }
        }
        let defs = self.defs.clone();
        let d = &*defs;
        let w = &mut self.world;
        military::daily_movement(d, w);
        military::start_battles(d, w);
        military::resolve_battles(d, w);
        military::daily_sieges(d, w);
        military::daily_recruitment(d, w);
        diplomacy::daily(d, w);
        diplomacy::expire_pending(w);
        if w.date.is_month_start() {
            economy::monthly(d, w);
            military::monthly(d, w);
            war::monthly(d, w);
            diplomacy::monthly(d, w);
            ai::monthly(d, w, &mut self.ai_log);
            war::check_deaths(w);
            debug_assert!(
                invariants::check(d, w).is_empty(),
                "{:?}",
                invariants::check(d, w)
            );
        }
        if w.date.is_quarter_start() {
            ai::quarterly(d, w, &mut self.ai_log);
        }
        ai::daily(d, w, &mut self.ai_log);
        w.date = w.date.next_day();
    }

    pub fn run_days(&mut self, days: u32) {
        for _ in 0..days {
            self.step();
        }
    }
}

#[cfg(test)]
mod tests;
