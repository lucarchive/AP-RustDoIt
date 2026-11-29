//! Island "Dogana" (customs) by `gurhartsinghgill`, group Rust Do It.
//!
//! The price depends on the crowd. When a Ship first asks, the Island counts
//! its *crowd*: the other Ships moored here plus the Ships already served at
//! full strength, capped at [`MAX_LEVEL`]. That number fixes both how weak the
//! first clue is and how long each wait lasts:
//!
//! - the first delivery is weakened by `crowd × step` (`step = max(1, R / 6)`),
//!   each later one by one `step` less, down to the original;
//! - each delivery costs `1 + crowd` rounds moored (at most `1 + MAX_LEVEL`),
//!   counted from when it is announced; the announced wait never changes.
//!
//! So the first Ship to arrive pays one round and gets the original, and a
//! late one pays more, but every Ship that waits gets the original within
//! `(MAX_LEVEL + 1)²` rounds. A Ship may queue again in the same visit.
//!
//! Other rules of the house:
//! - two berths; leaving loses the place in the queue (the current wait);
//! - against berth monopoly (WG #100), a Ship that already holds the
//!   original is refused if it would take the last free berth;
//! - hull repair (WG #129): one point every [`REPAIR_EVERY`] calls while
//!   moored, `Wait` in between; leaving resets the count;
//! - no history service.
//!
//! All state lives in `BTreeMap`/`BTreeSet`; the policy uses no randomness.

use std::collections::{BTreeMap, BTreeSet};

use ap_2026_common_code::islandtrait::island::{
    Island, IslandInit, IslandResponse, MoorResponse, RepairHullResponse,
};
use ap_2026_common_code::islandtrait::types::{Clue, Params, Round, ShipId};
use rustdoit_gurhartsinghgill_island1::weaken::weaken;

/// Display name of this Island, with the group name.
pub const NAME: &str = "Rust Do It · Dogana";

/// Number of Ships that can be moored at the same time.
pub const BERTHS: usize = 2;

/// Highest crowd level that is charged: caps both weakening and waits.
pub const MAX_LEVEL: u32 = 3;

/// A moored Ship gets one hull point every `REPAIR_EVERY` repair calls.
pub const REPAIR_EVERY: u32 = 3;

/// What the Island remembers about one Ship.
#[derive(Debug, Clone, Default)]
struct ShipState {
    /// Weakening steps of the next delivery, fixed at the first request.
    level: Option<u32>,
    /// Rounds still to wait for the next delivery, once announced.
    pending: Option<u32>,
    /// Whether the Ship already holds the original clue.
    full: bool,
    /// Repair calls since the last repaired point, in this visit.
    repair_calls: u32,
}

/// The "Dogana" Island. See the crate documentation for its policy.
#[derive(Debug, Clone)]
pub struct CustomsIsland {
    clue: Clue,
    step: u32,
    moored: BTreeSet<ShipId>,
    ships: BTreeMap<ShipId, ShipState>,
}

impl CustomsIsland {
    /// Crowd seen by `ship`: other moored Ships plus full-strength holders, capped.
    ///
    /// A full-strength holder that is also moored counts once, not twice.
    fn crowd(&self, ship: ShipId) -> u32 {
        let others = self.moored.iter().filter(|s| **s != ship).count();
        let served = self
            .ships
            .iter()
            .filter(|(s, st)| **s != ship && st.full && !self.moored.contains(*s))
            .count();
        u32::try_from(others + served)
            .unwrap_or(u32::MAX)
            .min(MAX_LEVEL)
    }

    fn full_holder(&self, ship: ShipId) -> bool {
        self.ships.get(&ship).is_some_and(|s| s.full)
    }

    fn step_for(params: &Params) -> u32 {
        (params.archipelago_radius / 6).max(1)
    }
}

impl Island for CustomsIsland {
    fn new(init: IslandInit) -> Self {
        Self {
            clue: init.clue,
            step: Self::step_for(&init.params),
            moored: BTreeSet::new(),
            ships: BTreeMap::new(),
        }
    }

    fn moor(&mut self, ship: ShipId) {
        if self.moored.insert(ship) {
            self.ships.entry(ship).or_default();
        }
    }

    fn can_moor(&self, ship: ShipId) -> MoorResponse {
        if self.moored.contains(&ship) {
            return MoorResponse::Refused;
        }
        if self.moored.len() >= BERTHS {
            return MoorResponse::NoBerth;
        }
        if self.full_holder(ship) && self.moored.len() + 1 >= BERTHS {
            return MoorResponse::Refused; // keep the last berth for clue seekers
        }
        MoorResponse::Accepted
    }

    fn is_moored(&self, ship: ShipId) -> bool {
        self.moored.contains(&ship)
    }

    fn leave_berth(&mut self, ship: ShipId) {
        if self.moored.remove(&ship)
            && let Some(state) = self.ships.get_mut(&ship)
        {
            state.pending = None;
            state.repair_calls = 0;
        }
    }

    fn ask_clue(&mut self, ship: ShipId) -> IslandResponse {
        if !self.moored.contains(&ship) {
            return IslandResponse::Refused;
        }
        let crowd = self.crowd(ship);
        let Some(state) = self.ships.get_mut(&ship) else {
            return IslandResponse::Refused; // unreachable: `moor` creates the entry
        };
        if state.full {
            return IslandResponse::NothingMore;
        }
        let level = *state.level.get_or_insert(crowd);
        let left = *state.pending.get_or_insert(1 + crowd);
        if left > 0 {
            return IslandResponse::Wait(left);
        }
        let clue = weaken(self.clue, level.saturating_mul(self.step)).unwrap_or(self.clue);
        state.pending = None;
        if clue == self.clue {
            state.full = true;
        } else {
            state.level = Some(level.saturating_sub(1));
        }
        IslandResponse::Respond(clue)
    }

    fn remaining_wait(&self, ship: ShipId) -> Option<u32> {
        let state = self.ships.get(&ship)?;
        if state.full { None } else { state.pending }
    }

    fn has_more_to_offer(&self, ship: ShipId) -> bool {
        !self.full_holder(ship)
    }

    fn round_advance(&mut self, _round: Round) {
        for ship in &self.moored {
            if let Some(n) = self.ships.get_mut(ship).and_then(|s| s.pending.as_mut()) {
                *n = n.saturating_sub(1);
            }
        }
    }

    fn repair_hull(&mut self, ship: ShipId) -> Option<RepairHullResponse> {
        if !self.moored.contains(&ship) {
            return Some(RepairHullResponse::Refused);
        }
        let state = self.ships.entry(ship).or_default();
        state.repair_calls += 1;
        if state.repair_calls >= REPAIR_EVERY {
            state.repair_calls = 0;
            Some(RepairHullResponse::Accepted(1))
        } else {
            Some(RepairHullResponse::Wait(REPAIR_EVERY - state.repair_calls))
        }
    }
}
