//! Island "Fedeltà" (loyalty) by `gurhartsinghgill`, group Rust Do It.
//!
//! The more often a Ship comes back, the better it is treated: each visit
//! buys one tier of the clue (see [`policy`]), the first one heavily weakened
//! and slow, the third one at full strength and quick. A Ship that leaves
//! before its wait is over keeps the rounds already waited, and a wait, once
//! announced, never changes while the Ship stays.
//!
//! Rules of the house:
//! - two berths;
//! - one clue per visit: after a delivery the Ship must leave and come back
//!   (asking again in the same visit is [`IslandResponse::Refused`], "not now");
//! - [`Island::ask_history`] discloses rivals' visits only to Ships that
//!   already hold the full-strength clue (others get an empty map);
//! - every visit brings a strictly stronger clue: a tier whose clue would
//!   repeat the last one (a saturating weakening) is skipped;
//! - no hull repairs.
//!
//! All state lives in `BTreeMap`/`BTreeSet`, and the only randomness comes
//! from [`IslandInit::seed`], so the same calls always give the same answers.

pub mod policy;
pub mod weaken;

use std::collections::{BTreeMap, BTreeSet};

use ap_2026_common_code::islandtrait::island::{Island, IslandInit, IslandResponse, MoorResponse};
use ap_2026_common_code::islandtrait::types::{Clue, Params, Round, Seed, ShipId};

use policy::{Schedule, TIERS};

/// Display name of this Island, with the group name.
pub const NAME: &str = "Rust Do It · Fedeltà";

/// Number of Ships that can be moored at the same time.
pub const BERTHS: usize = 2;

/// What the Island remembers about one Ship.
#[derive(Debug, Clone, Default)]
struct ShipState {
    /// Index of the next tier to deliver; `TIERS` once the original was given.
    next_tier: usize,
    /// Rounds still to wait for the next tier, once announced.
    pending: Option<u32>,
    /// Whether a clue was already delivered during the current visit.
    served_this_visit: bool,
    /// Rounds in which the Ship moored here, ascending.
    visits: Vec<Round>,
    /// Last clue delivered, so a later visit never repeats it.
    last: Option<Clue>,
}

impl ShipState {
    fn has_full(&self) -> bool {
        self.next_tier >= TIERS
    }
}

/// The "Fedeltà" Island. See the crate documentation for its policy.
#[derive(Debug, Clone)]
pub struct LoyaltyIsland {
    clue: Clue,
    seed: Seed,
    params: Params,
    round: Round,
    moored: BTreeSet<ShipId>,
    ships: BTreeMap<ShipId, ShipState>,
}

impl LoyaltyIsland {
    fn schedule(&self, ship: ShipId) -> Schedule {
        Schedule::new(&self.params, self.seed, ship)
    }

    /// Wait announced for the next tier of `ship`.
    fn price(&self, ship: ShipId, state: &ShipState) -> u32 {
        let schedule = self.schedule(ship);
        if weaken::weaken(self.clue, 1).is_none() {
            // Cannot be weakened: one delivery, at the price of all tiers.
            return schedule.total_wait();
        }
        schedule.tier(state.next_tier).map_or(0, |t| t.wait)
    }

    /// Clue to deliver now to `ship`, the tier it belongs to, and whether it is the original.
    ///
    /// When a tier's clue would equal the one already delivered (a weakening
    /// that saturates, e.g. `Beyond` with a small radius), the next tier is
    /// given instead, so every visit brings a strictly stronger clue.
    fn clue_for(&self, ship: ShipId, state: &ShipState) -> (Clue, usize, bool) {
        let schedule = self.schedule(ship);
        let mut tier = state.next_tier;
        loop {
            let by = schedule.tier(tier).map_or(0, |t| t.weaken_by);
            let clue = weaken::weaken(self.clue, by).unwrap_or(self.clue);
            let original = clue == self.clue;
            if original || state.last != Some(clue) || tier + 1 >= TIERS {
                return (clue, tier, original);
            }
            tier += 1;
        }
    }
}

impl Island for LoyaltyIsland {
    fn new(init: IslandInit) -> Self {
        Self {
            clue: init.clue,
            seed: init.seed,
            params: init.params,
            round: 1,
            moored: BTreeSet::new(),
            ships: BTreeMap::new(),
        }
    }

    fn moor(&mut self, ship: ShipId) {
        if !self.moored.insert(ship) {
            return; // already moored: nothing changes
        }
        let round = self.round;
        let state = self.ships.entry(ship).or_default();
        state.served_this_visit = false;
        // Ascending without duplicates, as `ask_history` promises.
        if state.visits.last() != Some(&round) {
            state.visits.push(round);
        }
    }

    fn can_moor(&self, ship: ShipId) -> MoorResponse {
        if self.moored.contains(&ship) {
            MoorResponse::Refused
        } else if self.moored.len() >= BERTHS {
            MoorResponse::NoBerth
        } else {
            MoorResponse::Accepted
        }
    }

    fn is_moored(&self, ship: ShipId) -> bool {
        self.moored.contains(&ship)
    }

    fn leave_berth(&mut self, ship: ShipId) {
        // Waiting progress (`pending`) is kept for the next visit.
        self.moored.remove(&ship);
    }

    fn ask_clue(&mut self, ship: ShipId) -> IslandResponse {
        if !self.moored.contains(&ship) {
            return IslandResponse::Refused;
        }
        let state = self.ships.get(&ship).cloned().unwrap_or_default();
        if state.has_full() {
            return IslandResponse::NothingMore;
        }
        if state.served_this_visit {
            return IslandResponse::Refused;
        }
        let left = state.pending.unwrap_or_else(|| self.price(ship, &state));
        let mut next = state;
        if left > 0 {
            next.pending = Some(left);
            self.ships.insert(ship, next);
            return IslandResponse::Wait(left);
        }
        let (clue, tier, original) = self.clue_for(ship, &next);
        next.pending = None;
        next.served_this_visit = true;
        next.last = Some(clue);
        next.next_tier = if original { TIERS } else { tier + 1 };
        self.ships.insert(ship, next);
        IslandResponse::Respond(clue)
    }

    fn remaining_wait(&self, ship: ShipId) -> Option<u32> {
        let state = self.ships.get(&ship)?;
        if state.has_full() {
            None
        } else {
            state.pending
        }
    }

    fn has_more_to_offer(&self, ship: ShipId) -> bool {
        !self.ships.get(&ship).is_some_and(ShipState::has_full)
    }

    fn round_advance(&mut self, round: Round) {
        self.round = round;
        for ship in &self.moored {
            if let Some(n) = self.ships.get_mut(ship).and_then(|s| s.pending.as_mut()) {
                *n = n.saturating_sub(1);
            }
        }
    }

    fn ask_history(&self, requester: ShipId) -> Option<BTreeMap<ShipId, Vec<Round>>> {
        if !self.ships.get(&requester).is_some_and(ShipState::has_full) {
            return Some(BTreeMap::new());
        }
        Some(
            self.ships
                .iter()
                .filter(|(id, s)| **id != requester && !s.visits.is_empty())
                .map(|(id, s)| (*id, s.visits.clone()))
                .collect(),
        )
    }
}
