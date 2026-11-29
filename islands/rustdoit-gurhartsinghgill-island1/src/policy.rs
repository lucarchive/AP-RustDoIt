//! The "Fedeltà" (loyalty) pricing policy, independent of the `Island` trait.
//!
//! A Ship earns the clue in three tiers, one per visit:
//!
//! | visit | clue                       | wait (rounds moored) |
//! |-------|----------------------------|----------------------|
//! | 1st   | weakened by `R / 3` steps  | `3 + jitter(0..=2)`  |
//! | 2nd   | weakened by `R / 6` steps  | `2 + jitter(0..=1)`  |
//! | 3rd   | original, full strength    | `1`                  |
//!
//! where `R` is `Params::archipelago_radius` (each weakening is at least the
//! next tier's plus one, so every tier is strictly stronger than the last).
//! The jitter is drawn per Ship from the Island seed, so two Ships do not
//! necessarily wait the same, but the same seed always gives the same waits.
//!
//! A clue that cannot be weakened without the map (see [`crate::weaken`])
//! is given at full strength on the first visit, after the sum of all three
//! waits: the total price stays the same.

use ap_2026_common_code::islandtrait::types::{Params, Seed, ShipId};

/// Number of tiers a Ship climbs to reach the full-strength clue.
pub const TIERS: usize = 3;

/// Domain tag for the per-Ship jitter: ASCII "LOYALTY\0" as a big-endian `u64`.
const JITTER_TAG: u64 = u64::from_be_bytes(*b"LOYALTY\0");

/// `SplitMix64` finaliser: a fixed, portable 64-bit mixer.
const fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// What one tier costs and gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tier {
    /// Weakening steps applied to the original clue (0 = full strength).
    pub weaken_by: u32,
    /// Rounds the Ship must stay moored before this tier is delivered.
    pub wait: u32,
}

/// The three tiers offered to one Ship.
///
/// Guarantees: `weaken_by` strictly decreases and the last tier has
/// `weaken_by == 0`; every `wait` is between 1 and 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schedule {
    tiers: [Tier; TIERS],
}

impl Schedule {
    /// Builds the schedule for `ship` from the Island seed and the game parameters.
    ///
    /// Deterministic: the same `(params, seed, ship)` always gives the same schedule.
    /// Never panics.
    #[must_use]
    pub fn new(params: &Params, seed: Seed, ship: ShipId) -> Self {
        let r = params.archipelago_radius;
        let second = (r / 6).max(1);
        let first = (r / 3).max(second + 1);
        let mix = splitmix64(seed ^ JITTER_TAG ^ u64::from(ship.0));
        // Both jitters fit in u32: they are taken modulo 3 and 2.
        let j0 = u32::try_from(mix % 3).unwrap_or(0);
        let j1 = u32::try_from((mix >> 32) % 2).unwrap_or(0);
        Self {
            tiers: [
                Tier {
                    weaken_by: first,
                    wait: 3 + j0,
                },
                Tier {
                    weaken_by: second,
                    wait: 2 + j1,
                },
                Tier {
                    weaken_by: 0,
                    wait: 1,
                },
            ],
        }
    }

    /// The tier with index `tier`, or `None` once all tiers are delivered.
    #[must_use]
    pub fn tier(&self, tier: usize) -> Option<Tier> {
        self.tiers.get(tier).copied()
    }

    /// Total wait over all tiers: the price of a clue that cannot be weakened.
    #[must_use]
    pub fn total_wait(&self) -> u32 {
        self.tiers.iter().map(|t| t.wait).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::{Schedule, TIERS};
    use ap_2026_common_code::islandtrait::types::{Params, ShipId};
    use proptest::prelude::*;

    #[test]
    fn default_radius_schedule() {
        let s = Schedule::new(&Params::default(), 0, ShipId(0));
        assert_eq!(s.tier(0).map(|t| t.weaken_by), Some(4));
        assert_eq!(s.tier(1).map(|t| t.weaken_by), Some(2));
        assert_eq!(s.tier(2).map(|t| t.weaken_by), Some(0));
        assert_eq!(s.tier(TIERS), None);
    }

    proptest! {
        #[test]
        fn tiers_get_stronger_and_cheaper(radius in 0u32..10_000, seed: u64, ship in 0u8..6) {
            let params = Params::default().with_archipelago_radius(radius);
            let s = Schedule::new(&params, seed, ShipId(ship));
            prop_assert_eq!(s, Schedule::new(&params, seed, ShipId(ship)));
            let t: Vec<_> = (0..TIERS).filter_map(|i| s.tier(i)).collect();
            prop_assert_eq!(t.len(), TIERS);
            prop_assert!(t[0].weaken_by > t[1].weaken_by && t[1].weaken_by > t[2].weaken_by);
            prop_assert_eq!(t[2].weaken_by, 0);
            prop_assert!(t.iter().all(|x| (1..=5).contains(&x.wait)));
            prop_assert!(t[0].wait >= t[1].wait && t[1].wait >= t[2].wait);
        }
    }
}
