//! Commands are the only way the player and the UI change the world. They are
//! validated when submitted and applied at the start of the next tick.

use crate::defs::UnitKind;
use crate::ids::{ArmyId, CountryId, PendingId, ProvinceId};
use crate::state::PeaceOffer;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    MoveArmy {
        army: ArmyId,
        to: ProvinceId,
    },
    StopArmy {
        army: ArmyId,
    },
    /// Merges all idle own armies in a province into one.
    MergeArmies {
        province: ProvinceId,
    },
    SplitArmy {
        army: ArmyId,
    },
    DisbandArmy {
        army: ArmyId,
    },
    Recruit {
        province: ProvinceId,
        kind: UnitKind,
        count: u32,
    },
    SetTax {
        level: u8,
    },
    SetMaintenance {
        value: f64,
    },
    TakeLoan,
    RepayLoan,
    ProposeAlliance {
        target: CountryId,
    },
    BreakAlliance {
        target: CountryId,
    },
    FabricateClaim {
        province: ProvinceId,
    },
    DeclareWar {
        goal: ProvinceId,
    },
    OfferPeace(PeaceOffer),
    Respond {
        pending: PendingId,
        accept: bool,
    },
}
