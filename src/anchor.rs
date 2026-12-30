//! Where a card goes that floe draws over a page, and how it gets there.
//!
//! The page only says where its field is, and may lie about it. So that is a
//! hint: it moves the card within the part of the page that can be seen, and
//! never out of it. Everything is measured from the top left corner.
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn moved(self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    fn toward(self, to: Self, by: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * by;
        Self {
            x: mix(self.x, to.x),
            y: mix(self.y, to.y),
            w: mix(self.w, to.w),
            h: mix(self.h, to.h),
        }
    }
}

/// Between the field and the card.
const GAP: f64 = 6.;
/// Between the card and the edge of what can be seen of the page.
const EDGE: f64 = 8.;
/// Fields and buttons are lower than this. Anything else is not what was meant.
const TALL: f64 = 120.;
/// Far more than any page scrolls, and still exact in every sum below.
const FAR: f64 = 1e7;

/// What the page said about its field, at this zoom. `None` if it cannot be one.
pub fn field([x, y, w, h]: [f64; 4], zoom: f64) -> Option<Rect> {
    let numbers = [x, y, w, h, zoom];
    if !numbers.iter().all(|n| n.is_finite() && n.abs() <= FAR) || zoom <= 0. {
        return None;
    }
    let shape = w >= 1. && (1. ..=TALL).contains(&h);
    shape.then(|| Rect::new(x * zoom, y * zoom, w * zoom, h * zoom))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
}

/// The card under the field, or over it where there is no room below. It keeps
/// the `side` it has, so that it does not jump while the page scrolls. It is
/// always whole and inside `room`, wherever the field is said to be.
pub fn place(field: Rect, room: [f64; 2], size: [f64; 2], side: Option<Side>) -> (Rect, Side) {
    let [w, h] = [0, 1].map(|i| size[i].min(room[i]).max(0.));
    let within = |at: f64, room: f64, own: f64| {
        let edge = EDGE.min((room - own) / 2.).max(0.);
        at.min(room - own - edge).max(edge)
    };
    let below = field.bottom() + GAP;
    let above = field.y - GAP - h;
    let side = side.unwrap_or(if below + h + EDGE > room[1] && above >= EDGE {
        Side::Above
    } else {
        Side::Below
    });
    let y = match side {
        Side::Below => below,
        Side::Above => above,
    };
    let card = Rect::new(within(field.x, room[0], w), within(y, room[1], h), w, h);
    (card, side)
}

/// cubic-bezier(0.65, 0, 0.35, 1), as in curve.js.
pub fn ease(x: f64) -> f64 {
    if x <= 0. || x >= 1. {
        return x.clamp(0., 1.);
    }
    let along = |a: f64, b: f64, t: f64| {
        ((1. - 3. * b + 3. * a) * t + (3. * b - 6. * a)) * t * t + 3. * a * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..40 {
        let t = (low + high) / 2.;
        if along(0.65, 0.35, t) > x {
            high = t;
        } else {
            low = t;
        }
    }
    along(0., 1., (low + high) / 2.)
}

/// The same as `floeCurve.MS.page` and `.hide`.
pub const OPEN: Duration = Duration::from_millis(300);
pub const SHUT: Duration = Duration::from_millis(200);
/// Without movement there is only a short fade.
pub const FADE: Duration = Duration::from_millis(120);

/// What can be seen of the card at one moment of its way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub card: Rect,
    pub round: f64,
    pub alpha: f64,
    /// The words wait until there is a shape to read them on.
    pub words: f64,
}

const FIELD_ROUND: f64 = 6.;
pub const ROUND: f64 = 13.;

/// `at` runs from 0, the outline of the field, to 1, the card in its place. A
/// change of mind only turns `at` around, so nothing ever jumps.
pub fn pose(at: f64, field: Rect, card: Rect, still: bool) -> Pose {
    let at = at.clamp(0., 1.);
    if still {
        return Pose {
            card,
            round: ROUND,
            alpha: at,
            words: 1.,
        };
    }
    let seed = Rect {
        w: field.w.min(card.w),
        ..field
    };
    let by = ease(at);
    Pose {
        card: seed.toward(card, by),
        round: FIELD_ROUND + (ROUND - FIELD_ROUND) * by,
        alpha: ease(at / 0.4),
        words: ease((at - 0.4) / 0.6),
    }
}

/// A page can choose the moment its card appears, and move it by moving the
/// field. So a card that has only just come to lie under the pointer takes no
/// click that was meant for the page.
#[derive(Debug, Clone, Copy)]
pub struct Guard {
    since: Instant,
    at: Rect,
}

const SETTLED: Duration = Duration::from_millis(500);
const SLACK: f64 = 4.;

impl Guard {
    pub fn new(now: Instant, at: Rect) -> Self {
        Self { since: now, at }
    }

    pub fn moved(&mut self, now: Instant, to: Rect) {
        if (to.x - self.at.x).abs() > SLACK || (to.y - self.at.y).abs() > SLACK {
            *self = Self::new(now, to);
        }
    }

    pub fn allows(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= SETTLED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: [f64; 2] = [1200., 700.];
    const CARD: [f64; 2] = [330., 56.];

    fn inside(card: Rect, room: [f64; 2]) -> bool {
        card.x >= 0.
            && card.y >= 0.
            && card.x + card.w <= room[0] + 1e-9
            && card.bottom() <= room[1] + 1e-9
    }

    #[test]
    fn the_card_hangs_just_under_its_field() {
        let field = Rect::new(446., 300., 308., 32.);
        let (card, side) = place(field, ROOM, CARD, None);
        assert_eq!(side, Side::Below);
        assert_eq!(card, Rect::new(446., 338., 330., 56.));
    }

    #[test]
    fn it_goes_above_where_there_is_no_room_below() {
        let field = Rect::new(446., 650., 308., 32.);
        let (card, side) = place(field, ROOM, CARD, None);
        assert_eq!((card.bottom(), side), (644., Side::Above));
        // It stays on its side while the page scrolls, and stops at the edge.
        let (card, side) = place(field.moved(0., -400.), ROOM, CARD, Some(side));
        assert_eq!((card.bottom(), side), (244., Side::Above));
        let (card, _) = place(field.moved(0., -900.), ROOM, CARD, Some(side));
        assert_eq!(card.y, 8.);
    }

    #[test]
    fn it_follows_the_field_and_stops_at_every_edge() {
        let field = Rect::new(400., 300., 200., 30.);
        let at = |dx, dy| place(field.moved(dx, dy), ROOM, CARD, Some(Side::Below)).0;
        assert_eq!(at(25., -40.), at(0., 0.).moved(25., -40.));
        assert_eq!(at(0., -5000.).y, 8.);
        assert_eq!(at(0., 5000.).bottom(), 692.);
        assert_eq!(at(-5000., 0.).x, 8.);
        assert_eq!(at(5000., 0.).x + 330., 1192.);
    }

    #[test]
    fn no_hint_puts_the_card_outside_the_page() {
        let far = [-1e7, -900., -1., 0., 3., 350., 699., 1e7];
        for room in [ROOM, [420., 300.], [200., 40.], [1., 1.], [0., 0.]] {
            for x in far {
                for y in far {
                    for (w, h) in [(1., 1.), (308., 32.), (1e7, 120.)] {
                        let hint = field([x, y, w, h], 3.);
                        let Some(from) = hint else { continue };
                        for side in [None, Some(Side::Below), Some(Side::Above)] {
                            let (card, _) = place(from, room, CARD, side);
                            assert!(inside(card, room), "{room:?} {from:?} {card:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nonsense_from_a_page_is_no_field() {
        for wrong in [
            [f64::NAN, 0., 10., 10.],
            [0., f64::INFINITY, 10., 10.],
            [0., 0., f64::NEG_INFINITY, 10.],
            [1e300, 0., 10., 10.],
            [0., 0., 0., 10.],
            [0., 0., 10., -10.],
            [0., 0., 900., 600.],
        ] {
            assert_eq!(field(wrong, 1.), None, "{wrong:?}");
        }
        assert_eq!(field([0., 0., 10., 10.], 0.), None);
        assert_eq!(field([0., 0., 10., 10.], f64::NAN), None);
        // A zoomed page counts in its own pixels.
        assert_eq!(
            field([10., 20., 100., 30.], 1.5),
            Some(Rect::new(15., 30., 150., 45.))
        );
    }

    #[test]
    fn it_grows_out_of_the_field_on_one_curve() {
        assert!((ease(0.5) - 0.5).abs() < 1e-9);
        // The browser's own numbers for cubic-bezier(0.65, 0, 0.35, 1).
        assert!((ease(0.25) + ease(0.75) - 1.).abs() < 1e-9);
        assert!(ease(0.1) < 0.02 && ease(0.9) > 0.98);
        let from = Rect::new(446., 300., 308., 32.);
        let to = place(from, ROOM, CARD, None).0;
        let first = pose(0., from, to, false);
        assert_eq!((first.card, first.alpha, first.words), (from, 0., 0.));
        let last = pose(1., from, to, false);
        assert_eq!((last.card, last.alpha, last.words), (to, 1., 1.));
        assert_eq!(last.round, ROUND);
        // Never a jump: at its steepest the curve goes 2.86 times as fast as time.
        let mut was = first;
        for i in 1..=36 {
            let now = pose(f64::from(i) / 36., from, to, false);
            assert!(now.card.y >= was.card.y && now.card.y - was.card.y < 2.9 * 38. / 36.);
            assert!(now.alpha - was.alpha < 2.9 / 14.4 && now.words - was.words < 2.9 / 21.6);
            was = now;
        }
        // A wide field does not make the card start wider than it is.
        let wide = Rect::new(0., 0., 1100., 40.);
        assert_eq!(pose(0., wide, to, false).card.w, to.w);
    }

    #[test]
    fn without_motion_it_only_fades() {
        let from = Rect::new(446., 300., 308., 32.);
        let to = place(from, ROOM, CARD, None).0;
        for at in [0., 0.3, 1.] {
            let now = pose(at, from, to, true);
            assert_eq!((now.card, now.alpha, now.words), (to, at, 1.));
        }
    }

    #[test]
    fn a_card_that_just_arrived_takes_no_click() {
        let start = Instant::now();
        let at = Rect::new(10., 10., 330., 56.);
        let ms = |n| start + Duration::from_millis(n);
        let mut guard = Guard::new(start, at);
        assert!(!guard.allows(start) && !guard.allows(ms(499)));
        assert!(guard.allows(ms(500)));
        // A page that shifts it under the pointer has to wait again.
        guard.moved(ms(600), at.moved(1., 2.));
        assert!(guard.allows(ms(600)));
        guard.moved(ms(700), at.moved(0., 30.));
        assert!(!guard.allows(ms(1100)));
        assert!(guard.allows(ms(1200)));
        // Small steps add up.
        for i in 1..=5 {
            guard.moved(ms(1300), at.moved(0., 30. + f64::from(i)));
        }
        assert!(!guard.allows(ms(1301)));
    }
}
