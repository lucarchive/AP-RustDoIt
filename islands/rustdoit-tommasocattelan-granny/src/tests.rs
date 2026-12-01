use super::*;
use ap_2026_common_code::clues::{Axis, Bound};
use ap_2026_common_code::geometry::Cell;
use ap_2026_common_code::islandtrait::types::Params;

const WITHIN: Clue = Clue::Within {
    centre: Cell { q: 0, r: 0 },
    radius: 3,
};

/// One Clue of each kind.
fn all_kinds() -> [Clue; 4] {
    [
        WITHIN,
        Clue::Beyond {
            centre: Cell { q: 2, r: -1 },
            radius: 4,
        },
        Clue::HalfPlane {
            axis: Axis::S,
            bound: Bound::AtMost(-1),
        },
        Clue::Nearer {
            a: Cell { q: 1, r: 1 },
            b: Cell { q: -3, r: 2 },
        },
    ]
}

fn granny_with(clue: Clue) -> Granny {
    Granny::new(IslandInit {
        clue,
        seed: 0,
        params: Params::default(),
    })
}

fn pass(island: &mut Granny, rounds: u32) {
    for r in 0..rounds {
        island.round_advance(r + 2);
    }
}

/// Every cell of a sea of radius 12.
fn sea() -> Vec<Cell> {
    let mut cells = Vec::new();
    for q in -12..=12 {
        for r in -12..=12 {
            if (q + r) >= -12 && (q + r) <= 12 {
                cells.push(Cell { q, r });
            }
        }
    }
    cells
}

#[test]
fn early_taste_then_full_clue() {
    let mut g = granny_with(WITHIN);
    let ship = ShipId(0);
    g.moor(ship);
    let taste = Clue::Within {
        centre: Cell { q: 0, r: 0 },
        radius: 11,
    };
    assert_eq!(g.ask_clue(ship), IslandResponse::Respond(taste));
    assert!(g.has_more_to_offer(ship));
    pass(&mut g, 8);
    assert_eq!(g.ask_clue(ship), IslandResponse::Respond(WITHIN));
    assert_eq!(g.ask_clue(ship), IslandResponse::NothingMore);
    assert_eq!(g.remaining_wait(ship), None);
}

#[test]
fn taste_is_always_true_and_same_kind() {
    for clue in all_kinds() {
        for steps in [1, 4, 8, 1000, u32::MAX] {
            let Some(weaker) = taste(clue, steps) else {
                continue;
            };
            assert_eq!(
                std::mem::discriminant(&weaker),
                std::mem::discriminant(&clue)
            );
            // every cell allowed by the real Clue is still allowed
            for cell in sea() {
                assert!(!clue.holds(cell) || weaker.holds(cell));
            }
        }
    }
}

#[test]
fn nearer_is_never_loosened() {
    let nearer = all_kinds()[3];
    let mut g = granny_with(nearer);
    g.moor(ShipId(1));
    assert_eq!(g.ask_clue(ShipId(1)), IslandResponse::Wait(8));
    pass(&mut g, 8);
    assert_eq!(g.ask_clue(ShipId(1)), IslandResponse::Respond(nearer));
}

#[test]
fn every_kind_ends_with_the_real_clue() {
    for clue in all_kinds() {
        let mut g = granny_with(clue);
        g.moor(ShipId(0));
        pass(&mut g, 8);
        assert_eq!(g.ask_clue(ShipId(0)), IslandResponse::Respond(clue));
    }
}

#[test]
fn each_real_visit_halves_the_wait() {
    let mut g = granny_with(WITHIN);
    let ship = ShipId(2);
    for expected in [8, 4, 2, 1, 1] {
        assert_eq!(g.remaining_wait(ship), Some(expected));
        g.moor(ship);
        pass(&mut g, 1);
        g.leave_berth(ship);
    }
}

#[test]
fn quick_moor_and_leave_does_not_count() {
    let mut g = granny_with(WITHIN);
    let ship = ShipId(3);
    for _ in 0..5 {
        g.moor(ship);
        g.leave_berth(ship);
    }
    assert_eq!(g.remaining_wait(ship), Some(8));
}

#[test]
fn double_moor_keeps_the_countdown() {
    let mut g = granny_with(WITHIN);
    g.moor(ShipId(4));
    pass(&mut g, 2);
    g.moor(ShipId(4));
    assert_eq!(g.remaining_wait(ShipId(4)), Some(6));
}

#[test]
fn unknown_ship_does_not_panic() {
    let mut g = granny_with(WITHIN);
    assert_eq!(g.ask_clue(ShipId(200)), IslandResponse::Refused);
    g.leave_berth(ShipId(200));
    assert!(!g.is_moored(ShipId(200)));
}

#[test]
fn tiny_game_still_has_a_price() {
    let params = Params::default().with_round_cap(1);
    let mut g = Granny::new(IslandInit {
        clue: all_kinds()[3],
        seed: 0,
        params,
    });
    g.moor(ShipId(0));
    assert_eq!(g.ask_clue(ShipId(0)), IslandResponse::Wait(1));
}

#[test]
fn patch_once_per_visit() {
    let mut g = granny_with(WITHIN);
    let ship = ShipId(5);
    assert_eq!(g.repair_hull(ship), Some(RepairHullResponse::Refused));
    g.moor(ship);
    assert_eq!(g.repair_hull(ship), Some(RepairHullResponse::Accepted(1)));
    assert_eq!(g.repair_hull(ship), Some(RepairHullResponse::Refused));
    g.leave_berth(ship);
    g.moor(ship);
    assert_eq!(g.repair_hull(ship), Some(RepairHullResponse::Accepted(1)));
}

/// Small fixed-seed generator, so the test is the same every run.
fn next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *state >> 33
}

#[test]
fn random_games_keep_the_rules() {
    for clue in all_kinds() {
        let mut g = granny_with(clue);
        let mut state = 42;
        for round in 2..400 {
            let ship = ShipId(u8::try_from(next(&mut state) % 8).unwrap_or(0));
            let before = g.remaining_wait(ship);
            let was_moored = g.is_moored(ship);
            match next(&mut state) % 4 {
                0 => g.moor(ship),
                1 => g.leave_berth(ship),
                2 => {
                    let _ = g.ask_clue(ship);
                }
                _ => g.round_advance(round),
            }
            // a promise never gets worse while the Ship stays
            if was_moored
                && g.is_moored(ship)
                && let (Some(b), Some(a)) = (before, g.remaining_wait(ship))
            {
                assert!(a <= b);
            }
        }
        // whoever stays long enough gets the real Clue
        for id in 0..6 {
            let ship = ShipId(id);
            if !g.has_more_to_offer(ship) {
                continue;
            }
            g.moor(ship);
            pass(&mut g, 8);
            assert_eq!(g.ask_clue(ship), IslandResponse::Respond(clue));
        }
    }
}
