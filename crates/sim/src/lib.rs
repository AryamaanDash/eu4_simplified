//! Deterministic simulation core. No rendering, UI, or file IO dependencies.
//!
//! M0: foundations only (IDs, calendar, RNG streams). Systems arrive in M1.

pub mod calendar;
pub mod ids;
pub mod rng;
