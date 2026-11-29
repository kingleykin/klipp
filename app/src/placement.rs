//! Where the popup goes: just below the text caret (or the mouse pointer), kept
//! inside the usable area of the screen it is on. All values are logical points
//! with the origin at the top-left of the main screen.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// Gap between the anchor and the popup, and between the popup and screen edges.
const GAP: f64 = 6.0;
const MARGIN: f64 = 8.0;

/// Top-left corner for a popup of `size` anchored at `anchor` (a caret rectangle,
/// or a zero-height rectangle at the pointer). The popup goes below the anchor,
/// or above it when there is not enough room below, and is clamped to `screen`.
pub fn place(anchor: Area, size: (f64, f64), screen: Area) -> (f64, f64) {
    let (width, height) = size;
    let below = anchor.y + anchor.height + GAP;
    let above = anchor.y - GAP - height;
    let bottom_limit = screen.y + screen.height - MARGIN;

    let y = if below + height <= bottom_limit || above < screen.y + MARGIN {
        below
    } else {
        above
    };
    let x = clamp(
        anchor.x,
        screen.x + MARGIN,
        screen.x + screen.width - width - MARGIN,
    );
    let y = clamp(y, screen.y + MARGIN, screen.y + screen.height - height - MARGIN);
    (x.round(), y.round())
}

/// Like `f64::clamp`, but tolerates `lo > hi` (popup larger than the screen) by
/// pinning to `lo`.
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if hi < lo { lo } else { v.clamp(lo, hi) }
}

/// The screen containing `(x, y)`, else the first one.
pub fn screen_for(screens: &[Area], x: f64, y: f64) -> Option<Area> {
    screens
        .iter()
        .find(|s| s.contains(x, y))
        .or(screens.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area {
        x: 0.0,
        y: 25.0,
        width: 1440.0,
        height: 875.0,
    };
    const SIZE: (f64, f64) = (380.0, 480.0);

    fn caret(x: f64, y: f64) -> Area {
        Area {
            x,
            y,
            width: 1.0,
            height: 16.0,
        }
    }

    #[test]
    fn goes_below_the_caret() {
        assert_eq!(place(caret(200.0, 100.0), SIZE, SCREEN), (200.0, 122.0));
    }

    #[test]
    fn flips_above_near_the_bottom() {
        let (_, y) = place(caret(200.0, 800.0), SIZE, SCREEN);
        assert_eq!(y, 800.0 - 6.0 - 480.0);
    }

    #[test]
    fn stays_on_screen_at_the_right_edge() {
        let (x, _) = place(caret(1430.0, 100.0), SIZE, SCREEN);
        assert_eq!(x, 1440.0 - 380.0 - 8.0);
    }

    #[test]
    fn handles_a_second_screen_left_of_the_main_one() {
        let left = Area {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let screen = screen_for(&[SCREEN, left], -100.0, 500.0).unwrap();
        assert_eq!(screen, left);
        let (x, y) = place(caret(-100.0, 500.0), SIZE, screen);
        assert_eq!((x, y), (-1920.0 + 1920.0 - 380.0 - 8.0, 522.0));
    }

    #[test]
    fn tiny_screen_pins_to_the_top_left() {
        let tiny = Area {
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 300.0,
        };
        assert_eq!(place(caret(100.0, 100.0), SIZE, tiny), (8.0, 8.0));
    }
}
