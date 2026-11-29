//! Behaviour of the "Fedeltà" Island through the shared `Island` trait only.

use ap_2026_common_code::clues::{Axis, Bound, Clue};
use ap_2026_common_code::geometry::Cell;
use ap_2026_common_code::islandtrait::island::{Island, IslandInit, IslandResponse, MoorResponse};
use ap_2026_common_code::islandtrait::types::{Params, ShipId};
use proptest::prelude::*;
use rustdoit_gurhartsinghgill_island1::{BERTHS, LoyaltyIsland};

const TREASURE: Cell = Cell { q: 2, r: -1 };

fn island(clue: Clue, seed: u64) -> LoyaltyIsland {
    LoyaltyIsland::new(IslandInit {
        clue,
        seed,
        params: Params::default(),
    })
}

fn within() -> Clue {
    Clue::Within {
        centre: Cell { q: 0, r: 0 },
        radius: 3,
    }
}

/// Moors, asks until served, then leaves. Returns the clue and the rounds spent.
fn visit(isl: &mut LoyaltyIsland, ship: ShipId, round: &mut u32) -> (IslandResponse, u32) {
    isl.moor(ship);
    let mut spent = 0;
    loop {
        match isl.ask_clue(ship) {
            IslandResponse::Wait(n) => {
                assert!(n > 0);
                *round += 1;
                spent += 1;
                isl.round_advance(*round);
            }
            other => {
                isl.leave_berth(ship);
                return (other, spent);
            }
        }
    }
}

#[test]
fn full_strength_by_third_visit_and_then_nothing_more() {
    let mut isl = island(within(), 7);
    let ship = ShipId(1);
    let mut round = 1;
    let mut radii = Vec::new();
    for _ in 0..3 {
        assert!(isl.has_more_to_offer(ship));
        match visit(&mut isl, ship, &mut round).0 {
            IslandResponse::Respond(Clue::Within { radius, .. }) => radii.push(radius),
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(radii, [7, 5, 3]); // R=12: weakened by 4, then 2, then original
    assert!(!isl.has_more_to_offer(ship));
    assert_eq!(
        visit(&mut isl, ship, &mut round).0,
        IslandResponse::NothingMore
    );
    assert_eq!(isl.remaining_wait(ship), None);
}

#[test]
fn one_clue_per_visit() {
    let mut isl = island(within(), 0);
    let ship = ShipId(0);
    let mut round = 1;
    isl.moor(ship);
    while let IslandResponse::Wait(_) = isl.ask_clue(ship) {
        round += 1;
        isl.round_advance(round);
    }
    assert_eq!(isl.ask_clue(ship), IslandResponse::Refused);
}

#[test]
fn announced_wait_does_not_change_and_progress_is_kept() {
    let mut isl = island(within(), 3);
    let ship = ShipId(2);
    isl.moor(ship);
    let IslandResponse::Wait(n) = isl.ask_clue(ship) else {
        panic!("first ask must wait")
    };
    assert_eq!(isl.ask_clue(ship), IslandResponse::Wait(n));
    isl.round_advance(2);
    assert_eq!(isl.remaining_wait(ship), Some(n - 1));
    isl.leave_berth(ship);
    isl.round_advance(3); // away: the clock stops for this ship
    isl.moor(ship);
    assert_eq!(isl.ask_clue(ship), IslandResponse::Wait(n - 1));
}

#[test]
fn nearer_is_given_whole_after_the_full_price() {
    let clue = Clue::Nearer {
        a: Cell { q: 2, r: 0 },
        b: Cell { q: -4, r: 0 },
    };
    let mut isl = island(clue, 11);
    let mut round = 1;
    let (resp, spent) = visit(&mut isl, ShipId(3), &mut round);
    assert_eq!(resp, IslandResponse::Respond(clue));
    assert!(spent >= 6, "spent {spent}");
    assert!(!isl.has_more_to_offer(ShipId(3)));
}

#[test]
fn berths_and_preconditions() {
    let mut isl = island(within(), 0);
    assert_eq!(isl.ask_clue(ShipId(0)), IslandResponse::Refused); // not moored
    isl.leave_berth(ShipId(0)); // not moored: no-op
    for i in 0..BERTHS {
        let s = ShipId(u8::try_from(i).unwrap());
        assert_eq!(isl.can_moor(s), MoorResponse::Accepted);
        isl.moor(s);
        assert!(isl.is_moored(s));
    }
    assert_eq!(isl.can_moor(ShipId(5)), MoorResponse::NoBerth);
    assert_eq!(isl.can_moor(ShipId(0)), MoorResponse::Refused);
    isl.leave_berth(ShipId(0));
    assert_eq!(isl.can_moor(ShipId(5)), MoorResponse::Accepted);
    // Out-of-range ids never panic.
    assert_eq!(isl.ask_clue(ShipId(200)), IslandResponse::Refused);
}

#[test]
fn history_only_for_full_strength_holders() {
    let mut isl = island(within(), 0);
    let mut round = 1;
    visit(&mut isl, ShipId(4), &mut round);
    assert_eq!(
        isl.ask_history(ShipId(1)),
        Some(std::collections::BTreeMap::new())
    );
    for _ in 0..3 {
        visit(&mut isl, ShipId(1), &mut round);
    }
    let h = isl.ask_history(ShipId(1)).unwrap();
    assert!(!h.contains_key(&ShipId(1)));
    assert_eq!(h.get(&ShipId(4)).map(Vec::len), Some(1));
}

#[test]
fn history_has_no_duplicate_rounds() {
    let mut isl = island(within(), 0);
    let mut round = 1;
    for _ in 0..3 {
        visit(&mut isl, ShipId(1), &mut round);
    }
    // Ship 2 moors, leaves and moors again in the same round.
    isl.moor(ShipId(2));
    isl.leave_berth(ShipId(2));
    isl.moor(ShipId(2));
    let h = isl.ask_history(ShipId(1)).unwrap();
    assert_eq!(h.get(&ShipId(2)), Some(&vec![round]));
}

#[test]
fn saturating_beyond_still_improves_every_visit() {
    // Radius 1: weakening by 4 or by 2 both give radius 0.
    let clue = Clue::Beyond {
        centre: Cell { q: -3, r: 0 },
        radius: 1,
    };
    let mut isl = island(clue, 5);
    let mut round = 1;
    let first = visit(&mut isl, ShipId(0), &mut round).0;
    assert_eq!(
        first,
        IslandResponse::Respond(Clue::Beyond {
            centre: Cell { q: -3, r: 0 },
            radius: 0
        })
    );
    // Second visit skips the identical tier and gives the original.
    assert_eq!(
        visit(&mut isl, ShipId(0), &mut round).0,
        IslandResponse::Respond(clue)
    );
    assert!(!isl.has_more_to_offer(ShipId(0)));
}

#[test]
fn huge_radius_and_extreme_clues_do_not_panic() {
    let params = Params::default().with_archipelago_radius(u32::MAX);
    let clue = Clue::Within {
        centre: Cell { q: 0, r: 0 },
        radius: u32::MAX - 3,
    };
    let mut isl = LoyaltyIsland::new(IslandInit {
        clue,
        seed: u64::MAX,
        params,
    });
    let mut round = 1;
    for _ in 0..3 {
        visit(&mut isl, ShipId(0), &mut round);
    }
    assert!(!isl.has_more_to_offer(ShipId(0)));
}

#[test]
fn rivals_do_not_change_my_price() {
    // Loyalty depends only on my own visits: the same waits with or without rivals.
    let mut alone = island(within(), 9);
    let mut crowded = island(within(), 9);
    crowded.moor(ShipId(4));
    let _ = crowded.ask_clue(ShipId(4));
    alone.moor(ShipId(0));
    crowded.moor(ShipId(0));
    assert_eq!(alone.ask_clue(ShipId(0)), crowded.ask_clue(ShipId(0)));
}

#[test]
fn waits_differ_between_ships_but_not_between_runs() {
    let waits = |seed| -> Vec<IslandResponse> {
        let mut isl = island(within(), seed);
        (0u8..2)
            .map(|s| {
                isl.moor(ShipId(s));
                isl.ask_clue(ShipId(s))
            })
            .collect()
    };
    assert_eq!(waits(1), waits(1));
    let all: std::collections::BTreeSet<String> =
        (0..50).flat_map(waits).map(|r| format!("{r:?}")).collect();
    assert!(all.len() > 1, "jitter must vary with seed and ship");
}

#[derive(Debug, Clone)]
enum Op {
    CanMoor(u8),
    Moor(u8),
    Leave(u8),
    Ask(u8),
    Advance,
}

fn arb_op() -> impl Strategy<Value = Op> {
    let s = 0u8..6;
    prop_oneof![
        s.clone().prop_map(Op::CanMoor),
        s.clone().prop_map(Op::Moor),
        s.clone().prop_map(Op::Leave),
        s.clone().prop_map(Op::Ask),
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
                bound: Bound::AtLeast(v),
            }
        }),
        Just(Clue::Nearer {
            a: TREASURE,
            b: Cell { q: -5, r: 1 }
        }),
    ]
}

/// Runs `ops` against an Island; follows the Chart's preconditions for `moor`.
fn run(clue: Clue, seed: u64, ops: &[Op]) -> Vec<String> {
    let mut isl = island(clue, seed);
    let mut round = 1;
    let mut trace = Vec::new();
    for op in ops {
        let out = match *op {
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
                    assert!(c.holds(TREASURE), "{c:?} must stay true");
                    assert!(
                        c == clue || c.is_weaker_than(clue) == Ok(true),
                        "{c:?} vs {clue:?}"
                    );
                }
                if let IslandResponse::Wait(n) = r {
                    assert!(n > 0);
                    assert_eq!(isl.remaining_wait(ShipId(s)), Some(n));
                }
                format!("{r:?}")
            }
            Op::Advance => {
                round += 1;
                isl.round_advance(round);
                String::new()
            }
        };
        trace.push(out);
    }
    trace
}

proptest! {
    /// Clues are true, same kind and implied by the original; replay is identical.
    #[test]
    fn random_sequences(clue in arb_clue(), seed: u64, ops in prop::collection::vec(arb_op(), 0..200)) {
        prop_assert!(clue.holds(TREASURE));
        prop_assert_eq!(run(clue, seed, &ops), run(clue, seed, &ops));
    }

    /// A patient, returning Ship always gets the original within a bounded time.
    #[test]
    fn patient_ship_gets_full_strength(clue in arb_clue(), seed: u64, ship in 0u8..6) {
        let mut isl = island(clue, seed);
        let mut round = 1;
        let mut total = 0;
        let mut last = None;
        for _ in 0..3 {
            let (resp, spent) = visit(&mut isl, ShipId(ship), &mut round);
            total += spent;
            if let IslandResponse::Respond(c) = resp { last = Some(c); }
            if !isl.has_more_to_offer(ShipId(ship)) { break; }
        }
        prop_assert_eq!(last, Some(clue));
        prop_assert!(total <= 15);
    }
}
