//! Typed IDs. Every entity is indexed by a small integer so state lives in `Vec`s or
//! `BTreeMap`s and iteration order is always deterministic.

use serde::{Deserialize, Serialize};

macro_rules! id_type {
    ($name:ident, $inner:ty) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        pub struct $name(pub $inner);

        impl $name {
            #[inline]
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

// Dense index into `Defs::provinces` (not the map raster id; see `ProvinceDef::map_id`).
id_type!(ProvinceId, u16);
id_type!(CountryId, u16);
id_type!(ArmyId, u32);
id_type!(WarId, u32);
id_type!(PendingId, u32);
