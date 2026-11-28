//! Data loading and validation (CSV/TOML → sim definitions and the 1750 start state).
//!
//! Implemented in M1: serde with `deny_unknown_fields`, referential-integrity checks,
//! and `file:line: message` errors surfaced by `sim-cli validate`.
