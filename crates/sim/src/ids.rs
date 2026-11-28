//! Typed IDs. Every entity is indexed by a small integer so state lives in `Vec`s
//! and iteration order is always deterministic.

macro_rules! id_type {
    ($name:ident, $inner:ty) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub $inner);

        impl $name {
            #[inline]
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id_type!(ProvinceId, u16);
id_type!(CountryId, u16);
id_type!(ArmyId, u32);
