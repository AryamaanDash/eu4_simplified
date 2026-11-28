//! Immutable definitions loaded from data files. The `data` crate builds these; the sim
//! never mutates them. Saves store a hash of the definitions to detect mismatches.

use crate::ids::{CountryId, ProvinceId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Terrain {
    Plains,
    Forest,
    Hills,
    Marsh,
    Mountains,
}

impl Terrain {
    pub const ALL: [Terrain; 5] = [
        Terrain::Plains,
        Terrain::Forest,
        Terrain::Hills,
        Terrain::Marsh,
        Terrain::Mountains,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Terrain::Plains => "plains",
            Terrain::Forest => "forest",
            Terrain::Hills => "hills",
            Terrain::Marsh => "marsh",
            Terrain::Mountains => "mountains",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Good {
    Grain,
    Livestock,
    Textiles,
    Iron,
}

impl Good {
    pub const ALL: [Good; 4] = [Good::Grain, Good::Livestock, Good::Textiles, Good::Iron];
    pub fn key(self) -> &'static str {
        match self {
            Good::Grain => "grain",
            Good::Livestock => "livestock",
            Good::Textiles => "textiles",
            Good::Iron => "iron",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UnitKind {
    Infantry,
    Cavalry,
    Artillery,
}

impl UnitKind {
    pub const ALL: [UnitKind; 3] = [UnitKind::Infantry, UnitKind::Cavalry, UnitKind::Artillery];
    pub fn key(self) -> &'static str {
        match self {
            UnitKind::Infantry => "infantry",
            UnitKind::Cavalry => "cavalry",
            UnitKind::Artillery => "artillery",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainDef {
    pub r#move: f64,
    pub supply: f64,
    pub defense: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoodDef {
    pub value: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitDef {
    pub cost: f64,
    pub upkeep: f64,
    pub power: f64,
    pub days: u32,
}

/// Tunable constants (`data/rules/defines.toml`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defines {
    pub economy: EconomyDefines,
    pub manpower: ManpowerDefines,
    pub military: MilitaryDefines,
    pub war: WarDefines,
    pub diplomacy: DiplomacyDefines,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EconomyDefines {
    pub tax_rates: [f64; 3],
    pub stability_tax_per_point: f64,
    pub war_exhaustion_tax_per_point: f64,
    pub admin_cost_share: f64,
    pub loan_months_of_income: f64,
    pub loan_min_size: f64,
    pub loan_base_interest: f64,
    pub loan_interest_per_loan: f64,
    pub bankruptcy_interest_share: f64,
    pub bankruptcy_years: i16,
    pub occupied_income_share: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManpowerDefines {
    pub per_pop_k: f64,
    pub regen_months: f64,
    pub force_limit_base: f64,
    pub force_limit_per_pop_k: f64,
    pub over_limit_upkeep_mult: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MilitaryDefines {
    pub march_km_per_day: f64,
    pub combat_width: usize,
    pub base_lethality: f64,
    pub morale_damage_k: f64,
    pub morale_daily_drain: f64,
    pub max_morale: f64,
    pub morale_recovery_per_month: f64,
    pub pursuit_share: f64,
    pub artillery_back_row: f64,
    pub occupy_days: u32,
    pub siege_threshold: f64,
    pub siege_men_per_fort_level: f64,
    pub siege_artillery_bonus_max: u32,
    pub siege_roll_days: u32,
    pub supply_base: f64,
    pub supply_per_pop_k: f64,
    pub supply_friendly_mult: f64,
    pub attrition_base: f64,
    pub attrition_per_25pct_over: f64,
    pub attrition_max: f64,
    pub attrition_hostile_mult: f64,
    pub reinforce_share_per_month: f64,
    pub devastation_per_month_occupied: f64,
    pub devastation_recovery_per_month: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarDefines {
    pub battle_score_max: f64,
    pub goal_score_per_month: f64,
    pub goal_score_max: f64,
    pub truce_years: i16,
    pub we_per_k_casualties: f64,
    pub we_per_month_at_war: f64,
    pub we_per_month_occupied_share: f64,
    pub we_decay_per_month: f64,
    pub we_max: f64,
    pub stubbornness: f64,
    pub capital_stubbornness: f64,
    pub we_acceptance_mult: f64,
    pub gold_score_per_year_of_income: f64,
    pub no_cb_stability_cost: i8,
    pub claim_cost: f64,
    pub claim_days: i64,
    pub claim_years: i16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiplomacyDefines {
    pub alliance_opinion: f64,
    pub rival_opinion: f64,
    pub neighbor_opinion: f64,
    pub truce_opinion: f64,
    pub memory_decay_per_month: f64,
    pub ae_per_pop_k: f64,
    pub ae_no_cb_mult: f64,
    pub ae_claim_mult: f64,
    pub ae_decay_per_month: f64,
    pub max_alliances: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProvinceDef {
    /// Id in the map raster / map build files.
    pub map_id: u16,
    pub name: String,
    pub terrain: Terrain,
    /// Neighbor and centroid distance in km.
    pub neighbors: Vec<(ProvinceId, f64)>,
    /// Centroid in degrees (lon, lat).
    pub lonlat: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CountryDef {
    pub tag: String,
    pub name: String,
    pub color: [u8; 3],
    /// Active (simulated and playable) in this scenario.
    pub playable: bool,
    pub capital: ProvinceId,
    pub tax_efficiency: f64,
    pub army_mult: f64,
    /// Drill and officer quality: multiplies combat damage dealt.
    pub discipline: f64,
    /// AI personality, 0..1.
    pub aggression: f64,
    pub risk: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Defs {
    pub defines: Defines,
    pub terrain: [TerrainDef; 5],
    pub goods: [GoodDef; 4],
    pub units: [UnitDef; 3],
    pub provinces: Vec<ProvinceDef>,
    pub countries: Vec<CountryDef>,
}

impl Defs {
    pub fn terrain(&self, t: Terrain) -> &TerrainDef {
        &self.terrain[t as usize]
    }
    pub fn good(&self, g: Good) -> &GoodDef {
        &self.goods[g as usize]
    }
    pub fn unit(&self, k: UnitKind) -> &UnitDef {
        &self.units[k as usize]
    }
    pub fn province(&self, p: ProvinceId) -> &ProvinceDef {
        &self.provinces[p.index()]
    }
    pub fn country(&self, c: CountryId) -> &CountryDef {
        &self.countries[c.index()]
    }
    pub fn country_by_tag(&self, tag: &str) -> Option<CountryId> {
        self.countries
            .iter()
            .position(|c| c.tag == tag)
            .map(|i| CountryId(i as u16))
    }
    pub fn province_by_map_id(&self, map_id: u16) -> Option<ProvinceId> {
        self.provinces
            .iter()
            .position(|p| p.map_id == map_id)
            .map(|i| ProvinceId(i as u16))
    }
    pub fn distance_km(&self, a: ProvinceId, b: ProvinceId) -> f64 {
        haversine_km(self.province(a).lonlat, self.province(b).lonlat)
    }
    /// Stable hash of the definitions (stored in saves).
    pub fn hash(&self) -> u64 {
        crate::hash::fnv1a(&postcard::to_allocvec(self).unwrap_or_default())
    }
}

pub fn haversine_km(a: [f64; 2], b: [f64; 2]) -> f64 {
    let (lon1, lat1) = (a[0].to_radians(), a[1].to_radians());
    let (lon2, lat2) = (b[0].to_radians(), b[1].to_radians());
    let h = ((lat2 - lat1) / 2.0).sin().powi(2)
        + lat1.cos() * lat2.cos() * ((lon2 - lon1) / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().asin()
}
