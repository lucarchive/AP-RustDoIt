//! Contract tests for the "Fedeltà" Island against the shared `Island` trait.

use rustdoit_gurhartsinghgill_island1::{BERTHS, LoyaltyIsland as Isl};

/// A Ship that leaves keeps the rounds already waited (WG #103).
const KEEPS_PROGRESS: bool = true;
/// Every new delivery is strictly stronger than the previous one.
const STRICTLY_STRONGER: bool = true;
const OFFERS_REPAIR: bool = false;
const OFFERS_HISTORY: bool = true;
/// Upper bound on rounds spent moored before holding the original.
const MAX_MOORED_WAIT: u32 = 18;

// Model-based contract tests: the Island is driven like the Chart would drive
// it (moor only after `Accepted`), with random Ships, including invalid ids,
// and every answer is checked against a model of what the trait promises.

use std::collections::{BTreeMap, BTreeSet};

use ap_2026_common_code::clues::{Axis, Bound, Clue};
use ap_2026_common_code::geometry::Cell;
use ap_2026_common_code::islandtrait::island::{
    Island, IslandInit, IslandResponse, MoorResponse, RepairHullResponse,
};
use ap_2026_common_code::islandtrait::types::{Params, ShipId};
use proptest::prelude::*;

#[derive(Debug, Clone, Copy)]
enum Op {
    CanMoor(u8),
    Moor(u8),
    Leave(u8),
    Ask(u8),
    Repair(u8),
    History(u8),
    Advance,
}

/// Ships 0..=5 are valid; 6, 7 and 255 test out-of-range ids.
fn arb_ship() -> impl Strategy<Value = u8> {
    prop_oneof![8 => 0u8..6, 1 => Just(6u8), 1 => Just(7u8), 1 => Just(255u8)]
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        2 => arb_ship().prop_map(Op::CanMoor),
        3 => arb_ship().prop_map(Op::Moor),
        2 => arb_ship().prop_map(Op::Leave),
        4 => arb_ship().prop_map(Op::Ask),
        1 => arb_ship().prop_map(Op::Repair),
        1 => arb_ship().prop_map(Op::History),
        3 => Just(Op::Advance),
    ]
}

fn arb_cell() -> impl Strategy<Value = Cell> {
    (-12i32..=12, -12i32..=12).prop_map(|(q, r)| Cell { q, r })
}

/// A treasure cell and a true clue about it, of every kind.
fn arb_world() -> impl Strategy<Value = (Cell, Clue)> {
    (arb_cell(), arb_cell(), 0u32..10, 0usize..4, 0u8..3).prop_filter_map(
        "clue must hold on the treasure",
        |(t, c, k, kind, ax)| {
            let axis = [Axis::Q, Axis::R, Axis::S][usize::from(ax)];
            let coord = match axis {
                Axis::Q => t.q,
                Axis::R => t.r,
                Axis::S => t.s(),
            };
            let d = t.distance(c);
            let k = i32::try_from(k).unwrap_or(0);
            let clue = match kind {
                0 => Clue::Within {
                    centre: c,
                    radius: d + 2,
                },
                1 if d > 0 => Clue::Beyond {
                    centre: c,
                    radius: d - 1,
                },
                2 => Clue::HalfPlane {
                    axis,
                    bound: if k % 2 == 0 {
                        Bound::AtLeast(coord - k)
                    } else {
                        Bound::AtMost(coord + k)
                    },
                },
                3 => Clue::Nearer { a: t, b: c },
                _ => return None,
            };
            clue.holds(t).then_some((t, clue))
        },
    )
}

fn arb_params() -> impl Strategy<Value = Params> {
    prop_oneof![
        Just(Params::default()),
        (0u32..200).prop_map(|r| Params::default().with_archipelago_radius(r)),
        Just(Params::default().with_archipelago_radius(u32::MAX)),
    ]
}

#[derive(Default)]
struct Model {
    moored: BTreeSet<u8>,
    visited: BTreeSet<u8>,
    full: BTreeSet<u8>,
    last: BTreeMap<u8, Clue>,
    /// Last announced wait and the rounds advanced since, while moored.
    waits: BTreeMap<u8, (u32, u32)>,
}

/// Runs `ops` and checks every answer; returns the trace for replay checks.
#[allow(clippy::too_many_lines)]
fn check(
    treasure: Cell,
    clue: Clue,
    seed: u64,
    params: Params,
    ops: &[Op],
) -> Result<Vec<String>, TestCaseError> {
    let mut isl = <Isl as Island>::new(IslandInit { clue, seed, params });
    let mut m = Model::default();
    let mut round = 1;
    let mut trace = Vec::new();
    for &op in ops {
        let out = match op {
            Op::CanMoor(s) => {
                let a = isl.can_moor(ShipId(s));
                prop_assert_eq!(a, isl.can_moor(ShipId(s)), "can_moor must be pure");
                if m.moored.contains(&s) {
                    prop_assert_ne!(a, MoorResponse::Accepted, "already moored");
                } else if m.moored.len() >= BERTHS {
                    prop_assert_eq!(a, MoorResponse::NoBerth, "berths are full");
                }
                format!("{a:?}")
            }
            Op::Moor(s) => {
                if isl.can_moor(ShipId(s)) == MoorResponse::Accepted {
                    isl.moor(ShipId(s));
                    m.moored.insert(s);
                    m.visited.insert(s);
                }
                String::new()
            }
            Op::Leave(s) => {
                isl.leave_berth(ShipId(s));
                if m.moored.remove(&s) && !KEEPS_PROGRESS {
                    m.waits.remove(&s);
                }
                String::new()
            }
            Op::Ask(s) => {
                let r = isl.ask_clue(ShipId(s));
                if !m.moored.contains(&s) {
                    prop_assert_eq!(&r, &IslandResponse::Refused, "not moored");
                }
                if m.full.contains(&s) && m.moored.contains(&s) {
                    prop_assert_eq!(
                        &r,
                        &IslandResponse::NothingMore,
                        "already holds the original"
                    );
                }
                match r {
                    IslandResponse::Respond(c) => {
                        prop_assert_eq!(
                            std::mem::discriminant(&c),
                            std::mem::discriminant(&clue),
                            "same kind"
                        );
                        prop_assert!(c.holds(treasure), "{:?} lies about {:?}", c, treasure);
                        prop_assert!(
                            c == clue || c.is_weaker_than(clue) == Ok(true),
                            "{:?} not implied by {:?}",
                            c,
                            clue
                        );
                        if let Some(prev) = m.last.get(&s) {
                            prop_assert!(
                                c.is_weaker_than(*prev) != Ok(true),
                                "{:?} weaker than earlier {:?}",
                                c,
                                prev
                            );
                            if STRICTLY_STRONGER && *prev != clue {
                                prop_assert_ne!(c, *prev, "a new visit must bring a stronger clue");
                            }
                        }
                        if let Some((n, k)) = m.waits.remove(&s) {
                            prop_assert!(k >= n, "delivered after {} of {} rounds", k, n);
                        } else {
                            prop_assert!(false, "delivered without any announced wait");
                        }
                        m.last.insert(s, c);
                        if c == clue {
                            m.full.insert(s);
                        }
                    }
                    IslandResponse::Wait(n) => {
                        prop_assert!(n > 0);
                        prop_assert_eq!(isl.remaining_wait(ShipId(s)), Some(n));
                        if let Some(&(n0, k)) = m.waits.get(&s) {
                            prop_assert_eq!(n, n0 - k, "announced wait changed");
                        } else {
                            m.waits.insert(s, (n, 0));
                        }
                    }
                    IslandResponse::NothingMore => prop_assert!(m.full.contains(&s)),
                    _ => {}
                }
                format!("{r:?}")
            }
            Op::Repair(s) => {
                let r = isl.repair_hull(ShipId(s));
                prop_assert_eq!(r.is_some(), OFFERS_REPAIR);
                if !m.moored.contains(&s) && OFFERS_REPAIR {
                    prop_assert_eq!(r, Some(RepairHullResponse::Refused));
                }
                if let Some(RepairHullResponse::Accepted(n) | RepairHullResponse::Wait(n)) = r {
                    prop_assert!(n > 0);
                }
                format!("{r:?}")
            }
            Op::History(s) => {
                let h = isl.ask_history(ShipId(s));
                prop_assert_eq!(h.is_some(), OFFERS_HISTORY);
                for (id, rounds) in h.iter().flatten() {
                    prop_assert_ne!(id.0, s, "requester must not appear");
                    prop_assert!(m.visited.contains(&id.0), "never moored");
                    prop_assert!(
                        !rounds.is_empty() && rounds.windows(2).all(|w| w[0] < w[1]),
                        "rounds ascending"
                    );
                    prop_assert!(rounds.iter().all(|r| (1..=round).contains(r)));
                }
                format!("{h:?}")
            }
            Op::Advance => {
                round += 1;
                isl.round_advance(round);
                for s in &m.moored {
                    if let Some((_, k)) = m.waits.get_mut(s) {
                        *k += 1;
                    }
                }
                String::new()
            }
        };
        // Invariants after every step.
        for s in [0u8, 1, 2, 3, 4, 5, 6, 7, 255] {
            prop_assert_eq!(
                isl.is_moored(ShipId(s)),
                m.moored.contains(&s),
                "is_moored({})",
                s
            );
            prop_assert_eq!(
                isl.has_more_to_offer(ShipId(s)),
                !m.full.contains(&s),
                "has_more_to_offer({})",
                s
            );
            if m.full.contains(&s) {
                prop_assert_eq!(isl.remaining_wait(ShipId(s)), None);
            }
        }
        trace.push(out);
    }
    Ok(trace)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Every answer respects the trait contract and the house rules.
    #[test]
    fn contract_holds((treasure, clue) in arb_world(), seed: u64, params in arb_params(),
                      ops in prop::collection::vec(arb_op(), 0..300)) {
        let a = check(treasure, clue, seed, params, &ops)?;
        let b = check(treasure, clue, seed, params, &ops)?;
        prop_assert_eq!(a, b, "same seed and calls must give the same answers");
    }

    /// With rivals coming and going at random, a patient Ship that keeps
    /// returning gets the original, waiting moored at most `MAX_MOORED_WAIT` rounds.
    #[test]
    fn patient_ship_always_gets_the_original((_treasure, clue) in arb_world(), seed: u64,
                                             params in arb_params(), me in 0u8..6,
                                             noise in prop::collection::vec(arb_op(), 0..400)) {
        let mut isl = <Isl as Island>::new(IslandInit { clue, seed, params });
        let mut round = 1;
        let mut moored_rounds = 0;
        let mut got = None;
        let mut noise = noise.into_iter().filter(|op| !matches!(op, Op::Moor(s) | Op::Leave(s) | Op::Ask(s) if *s == me));
        for _ in 0..2000 {
            // Rivals act...
            if let Some(op) = noise.next() {
                match op {
                    Op::Moor(s) if isl.can_moor(ShipId(s)) == MoorResponse::Accepted => isl.moor(ShipId(s)),
                    Op::Leave(s) => isl.leave_berth(ShipId(s)),
                    Op::Ask(s) => { let _ = isl.ask_clue(ShipId(s)); }
                    _ => {}
                }
            } else {
                // ...then leave for good, so a berth is eventually free.
                for s in [0u8, 1, 2, 3, 4, 5, 6, 7, 255] { if s != me { isl.leave_berth(ShipId(s)); } }
            }
            // ...and so do we.
            if isl.is_moored(ShipId(me)) {
                match isl.ask_clue(ShipId(me)) {
                    IslandResponse::Respond(c) => { got = Some(c); if c == clue { break; } isl.leave_berth(ShipId(me)); }
                    IslandResponse::NothingMore => break,
                    IslandResponse::Wait(_) => {}
                    _ => isl.leave_berth(ShipId(me)),
                }
            } else if isl.can_moor(ShipId(me)) == MoorResponse::Accepted {
                isl.moor(ShipId(me));
            }
            round += 1;
            if isl.is_moored(ShipId(me)) { moored_rounds += 1; }
            isl.round_advance(round);
        }
        prop_assert_eq!(got, Some(clue));
        prop_assert!(!isl.has_more_to_offer(ShipId(me)));
        prop_assert!(moored_rounds <= MAX_MOORED_WAIT, "{} rounds moored", moored_rounds);
    }
}
