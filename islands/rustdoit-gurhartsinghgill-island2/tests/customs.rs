//! Behaviour of the "Dogana" Island through the shared `Island` trait only.

use std::collections::BTreeMap;

use ap_2026_common_code::clues::{Axis, Bound, Clue};
use ap_2026_common_code::geometry::Cell;
use ap_2026_common_code::islandtrait::island::{
    Island, IslandInit, IslandResponse, MoorResponse, RepairHullResponse,
};
use ap_2026_common_code::islandtrait::types::{Params, ShipId};
use proptest::prelude::*;
use rustdoit_gurhartsinghgill_island2::{CustomsIsland, MAX_LEVEL, REPAIR_EVERY};

const TREASURE: Cell = Cell { q: 2, r: -1 };

fn island(clue: Clue) -> CustomsIsland {
    CustomsIsland::new(IslandInit {
        clue,
        seed: 0,
        params: Params::default(),
    })
}

fn within() -> Clue {
    Clue::Within {
        centre: Cell { q: 0, r: 0 },
        radius: 3,
    }
}

/// Asks until the Island answers something other than `Wait`, advancing rounds.
fn ask_until_answer(
    isl: &mut CustomsIsland,
    ship: ShipId,
    round: &mut u32,
) -> (IslandResponse, u32) {
    let mut spent = 0;
    loop {
        match isl.ask_clue(ship) {
            IslandResponse::Wait(n) => {
                assert!(n > 0);
                *round += 1;
                spent += 1;
                isl.round_advance(*round);
            }
            other => return (other, spent),
        }
    }
}

#[test]
fn first_arrival_gets_the_original_in_one_round() {
    let mut isl = island(within());
    let mut round = 1;
    isl.moor(ShipId(0));
    assert_eq!(isl.ask_clue(ShipId(0)), IslandResponse::Wait(1));
    let (resp, spent) = ask_until_answer(&mut isl, ShipId(0), &mut round);
    assert_eq!((resp, spent), (IslandResponse::Respond(within()), 1));
    assert_eq!(isl.ask_clue(ShipId(0)), IslandResponse::NothingMore);
    assert!(!isl.has_more_to_offer(ShipId(0)));
}

#[test]
fn late_arrival_pays_more_and_climbs_to_the_original() {
    let mut isl = island(within());
    let mut round = 1;
    // Ship 0 is served in full, Ship 1 stays moored: Ship 2 sees a crowd of 2.
    isl.moor(ShipId(0));
    ask_until_answer(&mut isl, ShipId(0), &mut round);
    isl.leave_berth(ShipId(0));
    isl.moor(ShipId(1));
    isl.moor(ShipId(2));
    assert_eq!(isl.ask_clue(ShipId(2)), IslandResponse::Wait(3));
    let mut radii = Vec::new();
    loop {
        match ask_until_answer(&mut isl, ShipId(2), &mut round).0 {
            IslandResponse::Respond(Clue::Within { radius, .. }) => radii.push(radius),
            IslandResponse::NothingMore => break,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(radii, [7, 5, 3]); // step 2 (R=12): +4, +2, original
}

#[test]
fn leaving_loses_the_place_in_the_queue() {
    let mut isl = island(within());
    isl.moor(ShipId(1));
    isl.moor(ShipId(2));
    assert_eq!(isl.ask_clue(ShipId(2)), IslandResponse::Wait(2));
    isl.round_advance(2);
    assert_eq!(isl.remaining_wait(ShipId(2)), Some(1));
    isl.leave_berth(ShipId(2));
    assert_eq!(isl.remaining_wait(ShipId(2)), None);
}

#[test]
fn full_holders_cannot_take_the_last_berth() {
    let mut isl = island(within());
    let mut round = 1;
    isl.moor(ShipId(0));
    ask_until_answer(&mut isl, ShipId(0), &mut round);
    isl.leave_berth(ShipId(0));
    isl.moor(ShipId(3));
    assert_eq!(isl.can_moor(ShipId(0)), MoorResponse::Refused);
    assert_eq!(isl.can_moor(ShipId(4)), MoorResponse::Accepted);
    isl.leave_berth(ShipId(3));
    assert_eq!(isl.can_moor(ShipId(0)), MoorResponse::Accepted);
}

#[test]
fn berths_and_preconditions() {
    let mut isl = island(within());
    assert_eq!(isl.ask_clue(ShipId(0)), IslandResponse::Refused);
    assert_eq!(
        isl.repair_hull(ShipId(0)),
        Some(RepairHullResponse::Refused)
    );
    isl.leave_berth(ShipId(0));
    isl.moor(ShipId(0));
    isl.moor(ShipId(1));
    assert_eq!(isl.can_moor(ShipId(2)), MoorResponse::NoBerth);
    assert_eq!(isl.can_moor(ShipId(1)), MoorResponse::Refused);
    assert_eq!(isl.ask_clue(ShipId(250)), IslandResponse::Refused);
    assert_eq!(isl.ask_history(ShipId(0)), None);
}

#[test]
fn repair_one_point_every_few_rounds() {
    let mut isl = island(within());
    isl.moor(ShipId(5));
    let got: Vec<_> = (0..2 * REPAIR_EVERY)
        .filter_map(|_| isl.repair_hull(ShipId(5)))
        .collect();
    let accepted = got
        .iter()
        .filter(|r| **r == RepairHullResponse::Accepted(1))
        .count();
    assert_eq!(accepted, 2);
    assert!(got.iter().all(|r| match r {
        RepairHullResponse::Accepted(1) => true,
        RepairHullResponse::Wait(n) => *n > 0,
        _ => false,
    }));
    // Leaving resets the count.
    isl.repair_hull(ShipId(5));
    isl.leave_berth(ShipId(5));
    isl.moor(ShipId(5));
    assert_eq!(
        isl.repair_hull(ShipId(5)),
        Some(RepairHullResponse::Wait(REPAIR_EVERY - 1))
    );
}

#[test]
fn moored_full_holder_counts_once_in_the_crowd() {
    let mut isl = island(within());
    let mut round = 1;
    // Ship 0 gets the original and stays moored.
    isl.moor(ShipId(0));
    ask_until_answer(&mut isl, ShipId(0), &mut round);
    // Ship 1 sees one rival (Ship 0), not two: wait 2, not 3.
    isl.moor(ShipId(1));
    assert_eq!(isl.ask_clue(ShipId(1)), IslandResponse::Wait(2));
}

#[test]
fn crowd_is_capped() {
    let mut isl = island(within());
    let mut round = 1;
    for s in 0u8..5 {
        isl.moor(ShipId(s));
        while ask_until_answer(&mut isl, ShipId(s), &mut round).0 != IslandResponse::NothingMore {}
        isl.leave_berth(ShipId(s));
    }
    isl.moor(ShipId(5));
    assert_eq!(isl.ask_clue(ShipId(5)), IslandResponse::Wait(MAX_LEVEL + 1));
}

#[test]
fn level_reached_survives_leaving() {
    let mut isl = island(within());
    let mut round = 1;
    isl.moor(ShipId(0));
    ask_until_answer(&mut isl, ShipId(0), &mut round);
    isl.leave_berth(ShipId(0));
    isl.moor(ShipId(1));
    isl.moor(ShipId(2));
    let IslandResponse::Respond(Clue::Within { radius: r1, .. }) =
        ask_until_answer(&mut isl, ShipId(2), &mut round).0
    else {
        panic!()
    };
    isl.leave_berth(ShipId(2));
    isl.moor(ShipId(2));
    let IslandResponse::Respond(Clue::Within { radius: r2, .. }) =
        ask_until_answer(&mut isl, ShipId(2), &mut round).0
    else {
        panic!()
    };
    assert!(r2 < r1, "{r2} must be stronger than {r1}");
}

#[test]
fn nearer_is_never_weakened() {
    let clue = Clue::Nearer {
        a: TREASURE,
        b: Cell { q: -5, r: 1 },
    };
    let mut isl = island(clue);
    let mut round = 1;
    isl.moor(ShipId(3));
    isl.moor(ShipId(4));
    assert_eq!(
        ask_until_answer(&mut isl, ShipId(3), &mut round).0,
        IslandResponse::Respond(clue)
    );
}

#[test]
fn huge_radius_does_not_panic() {
    let params = Params::default().with_archipelago_radius(u32::MAX);
    let clue = Clue::HalfPlane {
        axis: Axis::Q,
        bound: Bound::AtLeast(i32::MIN + 1),
    };
    let mut isl = CustomsIsland::new(IslandInit {
        clue,
        seed: 0,
        params,
    });
    let mut round = 1;
    isl.moor(ShipId(0));
    isl.moor(ShipId(1));
    while ask_until_answer(&mut isl, ShipId(1), &mut round).0 != IslandResponse::NothingMore {}
    for _ in 0..10 {
        let _ = isl.repair_hull(ShipId(1));
    }
}

#[derive(Debug, Clone)]
enum Op {
    CanMoor(u8),
    Moor(u8),
    Leave(u8),
    Ask(u8),
    Repair(u8),
    Advance,
}

fn arb_op() -> impl Strategy<Value = Op> {
    let s = 0u8..6;
    prop_oneof![
        s.clone().prop_map(Op::CanMoor),
        s.clone().prop_map(Op::Moor),
        s.clone().prop_map(Op::Leave),
        s.clone().prop_map(Op::Ask),
        s.clone().prop_map(Op::Repair),
        Just(Op::Advance),
    ]
}

fn arb_clue() -> impl Strategy<Value = Clue> {
    let axis = prop_oneof![Just(Axis::Q), Just(Axis::R), Just(Axis::S)];
    prop_oneof![
        (0u32..8).prop_map(|r| Clue::Within {
            centre: TREASURE,
            radius: r
        }),
        (0u32..3).prop_map(|r| Clue::Beyond {
            centre: Cell { q: -3, r: 0 },
            radius: r
        }),
        axis.prop_map(|axis| {
            let v = match axis {
                Axis::Q => TREASURE.q,
                Axis::R => TREASURE.r,
                Axis::S => TREASURE.s(),
            };
            Clue::HalfPlane {
                axis,
                bound: Bound::AtMost(v),
            }
        }),
        Just(Clue::Nearer {
            a: TREASURE,
            b: Cell { q: -5, r: 1 }
        }),
    ]
}

fn run(clue: Clue, ops: &[Op]) -> Vec<String> {
    let mut isl = island(clue);
    let mut round = 1;
    let mut trace = Vec::new();
    for op in ops {
        trace.push(match *op {
            Op::CanMoor(s) => {
                let a = isl.can_moor(ShipId(s));
                assert_eq!(a, isl.can_moor(ShipId(s)), "can_moor must be pure");
                format!("{a:?}")
            }
            Op::Moor(s) => {
                if isl.can_moor(ShipId(s)) == MoorResponse::Accepted {
                    isl.moor(ShipId(s));
                }
                String::new()
            }
            Op::Leave(s) => {
                isl.leave_berth(ShipId(s));
                String::new()
            }
            Op::Ask(s) => {
                let r = isl.ask_clue(ShipId(s));
                if let IslandResponse::Respond(c) = r {
                    assert_eq!(std::mem::discriminant(&c), std::mem::discriminant(&clue));
                    assert!(c.holds(TREASURE));
                    assert!(
                        c == clue || c.is_weaker_than(clue) == Ok(true),
                        "{c:?} vs {clue:?}"
                    );
                }
                if let IslandResponse::Wait(n) = r {
                    assert!((1..=MAX_LEVEL + 1).contains(&n));
                    assert_eq!(isl.remaining_wait(ShipId(s)), Some(n));
                }
                format!("{r:?}")
            }
            Op::Repair(s) => format!("{:?}", isl.repair_hull(ShipId(s))),
            Op::Advance => {
                round += 1;
                isl.round_advance(round);
                String::new()
            }
        });
    }
    trace
}

proptest! {
    /// Clues are true, same kind and implied by the original; replay is identical.
    #[test]
    fn random_sequences(clue in arb_clue(), ops in prop::collection::vec(arb_op(), 0..200)) {
        prop_assert!(clue.holds(TREASURE));
        prop_assert_eq!(run(clue, &ops), run(clue, &ops));
    }

    /// Whatever the crowd, a Ship that stays and asks gets the original in bounded time.
    #[test]
    fn patient_ship_gets_full_strength(clue in arb_clue(), crowd in 0u8..=5, ship in 0u8..6) {
        let mut isl = island(clue);
        let mut round = 1;
        // Serve `crowd` other Ships in full first, keeping the last one moored.
        let others: Vec<_> = (0u8..6).filter(|s| *s != ship).take(usize::from(crowd)).collect();
        for (i, s) in others.iter().enumerate() {
            isl.moor(ShipId(*s));
            while ask_until_answer(&mut isl, ShipId(*s), &mut round).0 != IslandResponse::NothingMore {}
            if i + 1 < others.len() { isl.leave_berth(ShipId(*s)); }
        }
        prop_assume!(isl.can_moor(ShipId(ship)) == MoorResponse::Accepted);
        isl.moor(ShipId(ship));
        let mut total = 0;
        let mut last = BTreeMap::new();
        loop {
            let (resp, spent) = ask_until_answer(&mut isl, ShipId(ship), &mut round);
            total += spent;
            match resp {
                IslandResponse::Respond(c) => { last.insert(0, c); }
                IslandResponse::NothingMore => break,
                other => prop_assert!(false, "unexpected {:?}", other),
            }
        }
        prop_assert_eq!(last.get(&0), Some(&clue));
        prop_assert!(total <= (MAX_LEVEL + 1) * (MAX_LEVEL + 1));
    }
}
