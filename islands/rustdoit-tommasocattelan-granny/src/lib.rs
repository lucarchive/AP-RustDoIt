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
//! - In a hurry? Ask early and she gives you a taste: the Clue, a bit
//!   vaguer for every round you skipped. Wait to the end for the real one.
//! - Once per visit she patches your hull, one point. She knits.
//!
//! Leaving early is fine, she isn't the type to hold grudges.
//! Six berths, one per Ship.

use std::collections::{BTreeMap, BTreeSet};

use ap_2026_common_code::clues::Bound;
use ap_2026_common_code::islandtrait::island::{
    Island, IslandInit, IslandResponse, MoorResponse, RepairHullResponse,
};
use ap_2026_common_code::islandtrait::types::{Clue, Round, ShipId};

/// One berth for each Ship in the game (always 6), so nobody is left out.
const BERTHS: usize = 6;

/// One Ship's current visit.
struct Stay {
    /// Rounds still to wait for the full Clue.
    left: u32,
    /// Whether this visit was already counted.
    counted: bool,
    /// Whether the hull was already patched in this visit.
    patched: bool,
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

/// The Clue made looser by `steps`, same kind. `None` for Nearer.
fn taste(clue: Clue, steps: u32) -> Option<Clue> {
    let shift = i32::try_from(steps).unwrap_or(i32::MAX);
    match clue {
        Clue::Within { centre, radius } => Some(Clue::Within {
            centre,
            radius: radius.saturating_add(steps),
        }),
        Clue::Beyond { centre, radius } => Some(Clue::Beyond {
            centre,
            radius: radius.saturating_sub(steps),
        }),
        Clue::HalfPlane { axis, bound } => {
            let bound = match bound {
                Bound::AtLeast(n) => Bound::AtLeast(n.saturating_sub(shift)),
                Bound::AtMost(n) => Bound::AtMost(n.saturating_add(shift)),
            };
            Some(Clue::HalfPlane { axis, bound })
        }
        // Nearer needs the map to be loosened, and we don't have it
        _ => None,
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
            patched: false,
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
        if left == 0 {
            self.served.insert(ship);
            return IslandResponse::Respond(self.clue);
        }
        // too early: a loosened Clue if possible, otherwise just wait
        match taste(self.clue, left) {
            Some(weaker) => IslandResponse::Respond(weaker),
            None => IslandResponse::Wait(left),
        }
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

    fn repair_hull(&mut self, ship: ShipId) -> Option<RepairHullResponse> {
        // one point per visit, only while moored
        let response = match self.moored.get_mut(&ship) {
            Some(stay) if !stay.patched => {
                stay.patched = true;
                RepairHullResponse::Accepted(1)
            }
            _ => RepairHullResponse::Refused,
        };
        Some(response)
    }
}

#[cfg(test)]
mod tests;
