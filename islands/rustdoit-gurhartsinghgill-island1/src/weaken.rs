//! Map-free weakening of a [`Clue`].
//!
//! The shared `Clue::weaken` needs a `&impl Map`, but [`IslandInit`] does not
//! carry the map, so an Island cannot call it. This module weakens the clue
//! kinds that can be relaxed without knowing the map.
//!
//! [`IslandInit`]: ap_2026_common_code::islandtrait::island::IslandInit

use ap_2026_common_code::clues::{Bound, Clue};

/// Returns a clue of the same kind as `clue`, relaxed by `amount` steps,
/// or `None` when this kind cannot be weakened without the map.
///
/// Guarantees, whenever it returns `Some(weaker)`:
/// - `weaker` has the same kind (and the same centre or axis) as `clue`;
/// - every cell where `clue` holds, `weaker` also holds;
/// - with `amount == 0`, `weaker == clue`.
///
/// `Nearer` (and any kind added later, the enum is `non_exhaustive`) gives
/// `None`: moving one of its points does not, in general, keep the old region
/// inside the new one on a hex grid, so the Island hands out the original
/// instead (see [`crate::policy`]).
///
/// Never panics: every arithmetic step saturates.
#[must_use]
pub fn weaken(clue: Clue, amount: u32) -> Option<Clue> {
    if amount == 0 {
        return Some(clue);
    }
    match clue {
        Clue::Within { centre, radius } => Some(Clue::Within {
            centre,
            radius: radius.saturating_add(amount),
        }),
        Clue::Beyond { centre, radius } => Some(Clue::Beyond {
            centre,
            radius: radius.saturating_sub(amount),
        }),
        Clue::HalfPlane { axis, bound } => {
            let a = i32::try_from(amount).unwrap_or(i32::MAX);
            let bound = match bound {
                Bound::AtLeast(n) => Bound::AtLeast(n.saturating_sub(a)),
                Bound::AtMost(n) => Bound::AtMost(n.saturating_add(a)),
            };
            Some(Clue::HalfPlane { axis, bound })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::weaken;
    use ap_2026_common_code::clues::{Axis, Bound, Clue};
    use ap_2026_common_code::geometry::Cell;
    use proptest::prelude::*;

    fn arb_clue() -> impl Strategy<Value = Clue> {
        let c = || (-20i32..=20, -20i32..=20).prop_map(|(q, r)| Cell { q, r });
        let axis = prop_oneof![Just(Axis::Q), Just(Axis::R), Just(Axis::S)];
        let bound = prop_oneof![
            (-20i32..=20).prop_map(Bound::AtLeast),
            (-20i32..=20).prop_map(Bound::AtMost)
        ];
        prop_oneof![
            (c(), 0u32..15).prop_map(|(centre, radius)| Clue::Within { centre, radius }),
            (c(), 0u32..15).prop_map(|(centre, radius)| Clue::Beyond { centre, radius }),
            (axis, bound).prop_map(|(axis, bound)| Clue::HalfPlane { axis, bound }),
        ]
    }

    #[test]
    fn nearer_is_not_weakened() {
        let a = Cell { q: 0, r: 0 };
        let b = Cell { q: 3, r: 0 };
        assert_eq!(weaken(Clue::Nearer { a, b }, 2), None);
        assert_eq!(
            weaken(Clue::Nearer { a, b }, 0),
            Some(Clue::Nearer { a, b })
        );
    }

    #[test]
    fn extreme_amounts_saturate() {
        let centre = Cell { q: 0, r: 0 };
        assert_eq!(
            weaken(
                Clue::Within {
                    centre,
                    radius: u32::MAX - 1
                },
                u32::MAX
            ),
            Some(Clue::Within {
                centre,
                radius: u32::MAX
            })
        );
        assert_eq!(
            weaken(Clue::Beyond { centre, radius: 3 }, u32::MAX),
            Some(Clue::Beyond { centre, radius: 0 })
        );
        let hp = Clue::HalfPlane {
            axis: Axis::R,
            bound: Bound::AtLeast(i32::MIN + 1),
        };
        assert_eq!(
            weaken(hp, u32::MAX),
            Some(Clue::HalfPlane {
                axis: Axis::R,
                bound: Bound::AtLeast(i32::MIN)
            })
        );
    }

    proptest! {
        /// The weakened clue is implied by the original on every cell.
        #[test]
        fn original_implies_weakened(clue in arb_clue(), amount in 0u32..30) {
            let weaker = weaken(clue, amount).expect("these kinds always weaken");
            prop_assert_eq!(std::mem::discriminant(&weaker), std::mem::discriminant(&clue));
            for cell in (Cell { q: 0, r: 0 }).disc(30) {
                if clue.holds(cell) {
                    prop_assert!(weaker.holds(cell), "{clue:?} -> {weaker:?} lost {cell:?}");
                }
            }
        }
    }
}
