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

#[test]
fn waits_then_gives_the_clue() {
    let mut g = granny_with(WITHIN);
    let ship = ShipId(0);
    g.moor(ship);
    assert_eq!(g.ask_clue(ship), IslandResponse::Wait(8));
    pass(&mut g, 8);
    assert_eq!(g.ask_clue(ship), IslandResponse::Respond(WITHIN));
    assert_eq!(g.ask_clue(ship), IslandResponse::NothingMore);
    assert_eq!(g.remaining_wait(ship), None);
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
