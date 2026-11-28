//! Monthly economy: taxes, upkeep, interest, loans, bankruptcy, manpower, stability,
//! war exhaustion.

use crate::defs::Defs;
use crate::ids::CountryId;
use crate::rules;
use crate::state::{Event, Ledger, Loan, World};

pub fn monthly(defs: &Defs, w: &mut World) {
    for i in 0..w.countries.len() {
        let c = CountryId(i as u16);
        if !w.country(c).active || !w.country(c).alive {
            continue;
        }
        let tax = rules::tax_income(defs, w, c);
        let ledger = Ledger {
            tax,
            army_upkeep: rules::army_upkeep(defs, w, c),
            admin: tax * defs.defines.economy.admin_cost_share,
            interest: rules::interest(w, c),
            other: 0.0,
        };
        let balance = ledger.balance();
        let max_mp = rules::max_manpower(defs, w, c);
        let regen = max_mp / defs.defines.manpower.regen_months;
        let at_war = w.at_war(c);
        let occupied_share = occupied_share(w, c);
        let date = w.date;

        let country = w.country_mut(c);
        country.ledger = ledger;
        country.treasury += balance;
        country.manpower = (country.manpower + regen).min(max_mp);

        // War exhaustion.
        let wd = &defs.defines.war;
        if at_war {
            country.war_exhaustion +=
                wd.we_per_month_at_war + wd.we_per_month_occupied_share * occupied_share;
        } else {
            country.war_exhaustion -= wd.we_decay_per_month;
        }
        country.war_exhaustion = country.war_exhaustion.clamp(0.0, wd.we_max);

        // Stability slowly recovers towards zero.
        if country.stability < 0 && date >= country.stability_recovery {
            country.stability += 1;
            country.stability_recovery = date.add_years(3);
        }
        if country.bankrupt_until.is_some_and(|d| d <= date) {
            country.bankrupt_until = None;
        }

        if w.country(c).treasury < 0.0 {
            cover_deficit(defs, w, c);
        }
    }
}

/// Share of a country's population controlled by enemies.
pub fn occupied_share(w: &World, c: CountryId) -> f64 {
    let mut total = 0.0;
    let mut occupied = 0.0;
    for p in w.provinces_of(c) {
        let prov = w.province(p);
        total += prov.pop_k;
        if prov.controller != Some(c) {
            occupied += prov.pop_k;
        }
    }
    if total > 0.0 {
        occupied / total
    } else {
        0.0
    }
}

/// Takes a loan when the treasury is negative, or goes bankrupt when interest is
/// already crushing (or during bankruptcy, disbands regiments).
fn cover_deficit(defs: &Defs, w: &mut World, c: CountryId) {
    let e = &defs.defines.economy;
    let income = w.country(c).ledger.tax.max(1.0);
    let bankrupt = w.country(c).bankrupt_until.is_some_and(|d| d > w.date);
    if bankrupt {
        // Unpaid troops desert: lose 10% of regiments.
        let ids: Vec<_> = w.armies_of(c).map(|a| a.id).collect();
        for id in ids {
            if let Some(a) = w.armies.get_mut(&id) {
                let n = a.regiments.len();
                let drop = (n / 10).max(usize::from(n > 0));
                a.regiments.truncate(n - drop);
            }
        }
        w.armies.retain(|_, a| !a.regiments.is_empty());
        w.country_mut(c).treasury = 0.0;
        return;
    }
    let interest_share = (rules::interest(w, c)) / income;
    if interest_share > e.bankruptcy_interest_share {
        let date = w.date;
        let country = w.country_mut(c);
        country.loans.clear();
        country.treasury = 0.0;
        country.stability = -3;
        country.stability_recovery = date.add_years(3);
        country.bankrupt_until = Some(date.add_years(e.bankruptcy_years));
        country.war_exhaustion = (country.war_exhaustion + 5.0).min(defs.defines.war.we_max);
        w.push_log(Event::Bankruptcy { country: c });
        return;
    }
    while w.country(c).treasury < 0.0 {
        take_loan(defs, w, c);
    }
}

pub fn take_loan(defs: &Defs, w: &mut World, c: CountryId) -> f64 {
    let (amount, rate) = rules::next_loan(defs, w, c);
    let country = w.country_mut(c);
    country.loans.push(Loan { amount, rate });
    country.treasury += amount;
    w.push_log(Event::LoanTaken { country: c, amount });
    amount
}

/// Repays the most expensive loan if the treasury allows.
pub fn repay_loan(w: &mut World, c: CountryId) -> bool {
    let country = w.country_mut(c);
    let Some(idx) = (0..country.loans.len()).max_by(|&a, &b| {
        country.loans[a]
            .rate
            .partial_cmp(&country.loans[b].rate)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.cmp(&a))
    }) else {
        return false;
    };
    if country.treasury < country.loans[idx].amount {
        return false;
    }
    country.treasury -= country.loans[idx].amount;
    country.loans.remove(idx);
    true
}
