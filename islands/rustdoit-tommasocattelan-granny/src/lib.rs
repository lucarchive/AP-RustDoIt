//! # Granny - Tommaso Cattelan
//!
//! On a small island lives an old lady who has seen every pirate in the sea.
//! She knows where the treasure is, but she won't just blurt it out: first
//! you sit down, have some biscuits, and listen to a few stories.
//!
//! The good news is that she never forgets a face. Every time you come back
//! she is happier to see you, and the stories get shorter.
//!
//! - First visit: wait `round_cap / 25` rounds (8 by default).
//! - Every new visit halves the wait: 8, 4, 2, 1. A visit counts only if
//!   you stayed at least one round (no "hi, bye" visits).
//! - When the wait is over, asking gives the full Clue.
//!
//! Leaving early is fine, she isn't the type to hold grudges.
//! Six berths, one per Ship.
 
use std::collections::{BTreeMap, BTreeSet};
 
use ap_2026_common_code::islandtrait::island::{Island, IslandInit, IslandResponse, MoorResponse};
use ap_2026_common_code::islandtrait::types::{Clue, Round, ShipId};
 
/// One berth for each Ship in the game (always 6), so nobody is left out.
const BERTHS: usize = 6;
 
/// One Ship's current visit.
struct Stay {
    /// Rounds still to wait for the full Clue.
    left: u32,
    /// Whether this visit was already counted.
    counted: bool,
}
 
/// The Granny Island.
pub struct Granny {
    /// The Clue from the Chart.
    clue: Clue,
    /// Wait on the first visit.
    first_wait: u32,
    /// Visits per Ship (only the ones that lasted at least a round).
    visits: BTreeMap<ShipId, u32>,
    /// Moored Ships.
    moored: BTreeMap<ShipId, Stay>,
    /// Ships that already have the full Clue.
    served: BTreeSet<ShipId>,
}
 
impl Granny {
    /// Wait for the next visit: halved for each past visit, at least 1.
    fn next_wait(&self, ship: ShipId) -> u32 {
        let past = self.visits.get(&ship).copied().unwrap_or(0);
        self.first_wait.checked_shr(past).unwrap_or(0).max(1)
    }
}
 
impl Island for Granny {
    fn new(init: IslandInit) -> Self {
        Self {
            clue: init.clue,
            first_wait: (init.params.round_cap / 25).max(1),
            visits: BTreeMap::new(),
            moored: BTreeMap::new(),
            served: BTreeSet::new(),
        }
    }
 
    fn moor(&mut self, ship: ShipId) {
        // already here: keep the current visit
        if self.moored.contains_key(&ship) {
            return;
        }
        let stay = Stay {
            left: self.next_wait(ship),
            counted: false,
        };
        self.moored.insert(ship, stay);
    }
 
    fn can_moor(&self, ship: ShipId) -> MoorResponse {
        if self.moored.len() >= BERTHS && !self.moored.contains_key(&ship) {
            return MoorResponse::NoBerth;
        }
        MoorResponse::Accepted
    }
 
    fn is_moored(&self, ship: ShipId) -> bool {
        self.moored.contains_key(&ship)
    }
 
    fn leave_berth(&mut self, ship: ShipId) {
        self.moored.remove(&ship);
    }
 
    fn ask_clue(&mut self, ship: ShipId) -> IslandResponse {
        if self.served.contains(&ship) {
            return IslandResponse::NothingMore;
        }
        let Some(left) = self.moored.get(&ship).map(|stay| stay.left) else {
            return IslandResponse::Refused;
        };
        if left > 0 {
            return IslandResponse::Wait(left);
        }
        self.served.insert(ship);
        IslandResponse::Respond(self.clue)
    }
 
    fn remaining_wait(&self, ship: ShipId) -> Option<u32> {
        if self.served.contains(&ship) {
            return None;
        }
        // not moored: price of the next visit
        let wait = match self.moored.get(&ship) {
            Some(stay) => stay.left,
            None => self.next_wait(ship),
        };
        Some(wait)
    }
 
    fn has_more_to_offer(&self, ship: ShipId) -> bool {
        !self.served.contains(&ship)
    }
 
    fn round_advance(&mut self, _round: Round) {
        for (ship, stay) in &mut self.moored {
            stay.left = stay.left.saturating_sub(1);
            // stayed a full round: now the visit counts
            if !stay.counted {
                stay.counted = true;
                let count = self.visits.entry(*ship).or_insert(0);
                *count = count.saturating_add(1);
            }
        }
    }
}
 
#[cfg(test)]
mod tests;
 