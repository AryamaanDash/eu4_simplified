//! Stream-split RNG. Each draw site gets its own generator keyed by
//! (campaign seed, system, entity, tick), so adding a random call in one system
//! never changes the outcomes of another. This keeps replays and AI debugging stable.

use rand_chacha::ChaCha8Rng;
use rand_core::{Rng, SeedableRng};

/// Identifies the system drawing random numbers. Never reorder: values are part of
/// the save/replay contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum System {
    Battle = 1,
    Siege = 2,
    Events = 3,
    Ai = 4,
    Diplomacy = 5,
    Unrest = 6,
}

fn mix(mut x: u64) -> u64 {
    // splitmix64 finalizer
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

/// Returns a generator for one (system, entity, tick) stream.
pub fn stream(seed: u64, system: System, entity: u64, tick: i64) -> ChaCha8Rng {
    let mut key = [0u8; 32];
    let parts = [
        mix(seed),
        mix(seed ^ (system as u64).rotate_left(17)),
        mix(entity ^ 0x5bd1e995),
        mix(tick as u64 ^ 0x27d4eb2f165667c5),
    ];
    for (i, p) in parts.iter().enumerate() {
        key[i * 8..i * 8 + 8].copy_from_slice(&p.to_le_bytes());
    }
    ChaCha8Rng::from_seed(key)
}

/// A fair die roll in 1..=sides.
pub fn roll(rng: &mut impl Rng, sides: u32) -> u32 {
    // Rejection sampling avoids modulo bias.
    let zone = u32::MAX - (u32::MAX % sides);
    loop {
        let v = rng.next_u32();
        if v < zone {
            return v % sides + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_are_reproducible() {
        let draw = || {
            let mut r = stream(42, System::Battle, 7, 100);
            (0..8).map(|_| r.next_u32()).collect::<Vec<_>>()
        };
        assert_eq!(draw(), draw());
    }

    #[test]
    fn streams_are_independent() {
        let mut a = stream(42, System::Battle, 7, 100);
        let mut b = stream(42, System::Siege, 7, 100);
        let mut c = stream(42, System::Battle, 8, 100);
        let mut d = stream(42, System::Battle, 7, 101);
        let x = a.next_u64();
        assert_ne!(x, b.next_u64());
        assert_ne!(x, c.next_u64());
        assert_ne!(x, d.next_u64());
    }

    #[test]
    fn known_value_pins_cross_platform_determinism() {
        // If this changes, saves and replays from older builds diverge.
        // ChaCha is integer-only, so this must match on every platform (checked in CI).
        assert_eq!(
            stream(1, System::Battle, 0, 0).next_u64(),
            4638340190531681569
        );
    }

    #[test]
    fn roll_is_in_range_and_covers_all_faces() {
        let mut r = stream(3, System::Battle, 0, 0);
        let mut seen = [0u32; 7];
        for _ in 0..6000 {
            seen[roll(&mut r, 6) as usize] += 1;
        }
        assert_eq!(seen[0], 0);
        assert!(seen[1..].iter().all(|&n| n > 800), "{seen:?}");
    }
}
