//! Each slot is [left, top, right, bottom] on a 2 × 2 grid. The middle
//! coordinate follows the user's divider. Outer edges stay fixed.
use crate::model::MAX_PANES;

type Slot = [u8; 4];
const WHOLE: Slot = [0, 0, 2, 2];
const LEFT: Slot = [0, 0, 1, 2];
const RIGHT: Slot = [1, 0, 2, 2];
const TL: Slot = [0, 0, 1, 1];
const TR: Slot = [1, 0, 2, 1];
const BR: Slot = [1, 1, 2, 2];
const BL: Slot = [0, 1, 1, 2];

pub fn slots(count: usize) -> &'static [Slot] {
    match count {
        1 => &[WHOLE],
        2 => &[LEFT, RIGHT],
        3 => &[LEFT, TR, BR],
        MAX_PANES => &[TL, TR, BR, BL],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_each_quadrant_exactly_once() {
        for count in 1..=4 {
            let mut cells = [0; 4];
            let areas = slots(count)
                .iter()
                .map(|&[x, y, r, b]| {
                    for i in x..r {
                        for j in y..b {
                            cells[usize::from(j * 2 + i)] += 1;
                        }
                    }
                    (r - x) * (b - y)
                })
                .collect::<Vec<_>>();
            assert_eq!(cells, [1; 4]);
            assert_eq!(
                areas,
                [vec![4], vec![2, 2], vec![2, 1, 1], vec![1; 4]][count - 1]
            );
        }
        assert_eq!(slots(3)[0], LEFT);
        assert_eq!(slots(2), [LEFT, RIGHT]);
        assert!(slots(5).is_empty());
    }
}
