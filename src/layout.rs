//! Each slot is [left, top, right, bottom] on a 2 × 2 grid. The middle
//! coordinate follows the user's divider. Outer edges stay fixed.
use crate::model::{TabId, MAX_PANES};
use serde::{Deserialize, Serialize};

type Slot = [u8; 4];
const WHOLE: Slot = [0, 0, 2, 2];
const LEFT: Slot = [0, 0, 1, 2];
const RIGHT: Slot = [1, 0, 2, 2];
const TOP: Slot = [0, 0, 2, 1];
const BOTTOM: Slot = [0, 1, 2, 2];
const TL: Slot = [0, 0, 1, 1];
const TR: Slot = [1, 0, 2, 1];
const BR: Slot = [1, 1, 2, 2];
const BL: Slot = [0, 1, 1, 2];

/// How the panes of a split lie: beside each other or on top of each other. The
/// name is the side of the window that the one long pane of three takes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Left, Shape::Right, Shape::Top, Shape::Bottom];

    /// The same direction for this many panes. Two have only two shapes, and four
    /// have one.
    pub fn of(self, count: usize) -> Self {
        match (self, count) {
            (shape, 3) => shape,
            (Shape::Left | Shape::Right, 2) => Shape::Left,
            (Shape::Top | Shape::Bottom, 2) => Shape::Top,
            _ => Shape::Left,
        }
    }
}

pub fn slots(shape: Shape, count: usize) -> &'static [Slot] {
    match (count, shape) {
        (1, _) => &[WHOLE],
        (2, Shape::Left | Shape::Right) => &[LEFT, RIGHT],
        (2, _) => &[TOP, BOTTOM],
        (3, Shape::Left) => &[LEFT, TR, BR],
        (3, Shape::Right) => &[TL, BL, RIGHT],
        (3, Shape::Top) => &[TOP, BL, BR],
        (3, Shape::Bottom) => &[TL, TR, BOTTOM],
        (MAX_PANES, _) => &[TL, TR, BR, BL],
        _ => &[],
    }
}

/// Where the panes of three go when a fourth joins. The long one is cut in half,
/// the new one (3) takes what it gives up, and the others stay where they are.
pub fn order(shape: Shape) -> [usize; MAX_PANES] {
    match shape {
        Shape::Left => [0, 1, 2, 3],
        Shape::Right => [0, 2, 3, 1],
        Shape::Top => [0, 3, 2, 1],
        Shape::Bottom => [0, 1, 3, 2],
    }
}

/// The panes of a split with one more tab.
pub fn join(shape: Shape, panes: &[TabId], id: TabId) -> Vec<TabId> {
    let mut all = panes.to_vec();
    all.push(id);
    if all.len() < MAX_PANES {
        return all;
    }
    order(shape).map(|i| all[i]).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_each_quadrant_exactly_once() {
        for shape in Shape::ALL {
            for count in 1..=4 {
                let mut cells = [0; 4];
                for &[x, y, r, b] in slots(shape, count) {
                    for i in x..r {
                        for j in y..b {
                            cells[usize::from(j * 2 + i)] += 1;
                        }
                    }
                }
                assert_eq!(cells, [1; 4], "{shape:?} {count}");
                assert_eq!(slots(shape, count).len(), count);
                assert_eq!(slots(shape, count), slots(shape.of(count), count));
            }
        }
        assert_eq!(slots(Shape::Left, 2), [LEFT, RIGHT]);
        assert_eq!(slots(Shape::Top, 2), [TOP, BOTTOM]);
        assert_eq!(slots(Shape::Right, 3)[2], RIGHT);
        assert!(slots(Shape::Left, 5).is_empty());
    }

    #[test]
    fn a_fourth_pane_halves_the_long_one_and_moves_no_other() {
        for shape in Shape::ALL {
            let three = slots(shape, 3);
            let four = join(shape, &[0, 1, 2], 3);
            let at = |id| slots(shape, 4)[four.iter().position(|&p| p == id).unwrap()];
            let long = (0..3)
                .filter(|&i| at(i as TabId) != three[i])
                .collect::<Vec<_>>();
            assert_eq!(long.len(), 1, "{shape:?}");
            let [x, y, r, b] = three[long[0]];
            assert_eq!((r - x) * (b - y), 2, "only the long pane gives way");
            let [nx, ny, nr, nb] = at(3);
            assert!(nx >= x && ny >= y && nr <= r && nb <= b, "{shape:?}");
        }
    }
}
