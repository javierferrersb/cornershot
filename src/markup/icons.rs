//! The icons, as short texts: M and L go to a point, C is a curve, Z closes, O is a circle
//! (center, radius) and R a round box (left, top, right, bottom, radius). The grid is 24 x 24.

use super::mark::*;

pub const SKETCH: &str = "M3.5 16.5 C7 10.5 12 4 13.4 5.8 C14.8 7.8 6.8 16.8 8.8 18.2 C10.8 19.4 16 8.8 17.8 10.2 C19.4 11.6 14.6 17 16.4 18 C17.6 18.6 19.2 17.6 20.5 16";
pub const SHAPES: &str =
    "M15.3 9 C15 6.2 12.7 4 9.8 4 C6.6 4 4 6.6 4 9.8 C4 12.7 6.2 15 9 15.3 R9 9 20.5 20.5 2.6";
pub const TEXT: &str = "R2.8 5.8 21.2 18.2 2.8 M9 15.4 L12 8.4 L15 15.4 M10 13.2 L14 13.2";
pub const MARKER: &str =
    "M8.2 13.8 L16 5 C16.8 4.1 20 6.8 19.2 7.8 L11.4 16.6 L7.4 17.4 Z M4 20.8 L20 20.8";
pub const SIGN: &str = "M2.6 13.4 L5.4 16.2 M5.4 13.4 L2.6 16.2 M7.6 16.4 C12.4 14 15.4 7.6 13.4 5 C11.4 3.4 10 8 11 12.4 C12 16.6 13.6 16.8 14.8 13.8 C15.8 11.6 16.6 12.4 16.4 14.6 C16.4 17 18 13.4 19 13.6 C20 14 19.4 16.2 21.6 15.6 M2.6 19.6 L21.6 19.6";
pub const ROTATE: &str =
    "R3.6 9.4 15 20.8 2.4 M12.6 5 C17 4.6 19.8 7 19.8 11.6 M15.4 2.2 L12.4 5 L15.4 7.8";
pub const CROP: &str = "M7 2.6 L7 17 L21.4 17 M2.6 7 L17 7 L17 21.4";
pub const TRASH: &str = "M4 6.4 L20 6.4 M9 6.4 L9 4.4 C9 3.8 9.4 3.4 10 3.4 L14 3.4 C14.6 3.4 15 3.8 15 4.4 L15 6.4 M5.8 6.4 L6.8 19 C6.9 20 7.5 20.6 8.5 20.6 L15.5 20.6 C16.5 20.6 17.1 20 17.2 19 L18.2 6.4 M9.8 10 L10.1 17 M14.2 10 L13.9 17";
pub const SHARE: &str = "M8.4 9.6 L7 9.6 C6 9.6 5.4 10.2 5.4 11.2 L5.4 19 C5.4 20 6 20.6 7 20.6 L17 20.6 C18 20.6 18.6 20 18.6 19 L18.6 11.2 C18.6 10.2 18 9.6 17 9.6 L15.6 9.6 M12 14.6 L12 3 M8.6 6.2 L12 2.8 L15.4 6.2";
pub const LIVE_TEXT: &str = "M3.6 8 L3.6 6 C3.6 4.4 4.4 3.6 6 3.6 L8 3.6 M16 3.6 L18 3.6 C19.6 3.6 20.4 4.4 20.4 6 L20.4 8 M20.4 16 L20.4 18 C20.4 19.6 19.6 20.4 18 20.4 L16 20.4 M8 20.4 L6 20.4 C4.4 20.4 3.6 19.6 3.6 18 L3.6 16 M7.6 8.8 L16.4 8.8 M7.6 12 L16.4 12 M7.6 15.2 L13 15.2";
pub const CROSS: &str = "M8.4 8.4 L15.6 15.6 M15.6 8.4 L8.4 15.6";
pub const CHEVRON: &str = "M8.4 10.4 L12 14 L15.6 10.4";
pub const FIND: &str = "O10.6 10.6 6.2 M15.2 15.2 L20 20";
pub const PIPETTE: &str = "M13.2 8.4 L5.2 16.4 L4.4 19.6 L7.6 18.8 L15.6 10.8 M11.4 6.6 L17.4 12.6 M14 9.2 L17.2 5.4 C18.6 3.8 20.6 5.6 19.2 7.2 L15.6 10.8";
pub const COPY: &str = "R4 8.4 14.4 20.6 2 M9 8.2 L9 5.4 C9 4.2 9.8 3.4 11 3.4 L17.6 3.4 C18.8 3.4 19.6 4.2 19.6 5.4 L19.6 13.6 C19.6 14.8 18.8 15.6 17.6 15.6 L14.6 15.6";
/// Shows the drawing tools in the design "Cupertino".
pub const MARKUP: &str = "O12 12 9 M8.6 16.8 L12 7 L15.4 16.8 M9.8 13.6 L14.2 13.6";
pub const MORE: &str = "O12 12 9 O7.9 12 0.5 O12 12 0.5 O16.1 12 0.5";
pub const UNDO: &str =
    "M8 5 L4 9 L8 13 M4 9 L13.5 9 C16.5 9 19 11.5 19 14.5 C19 17.5 16.5 20 13.5 20 L9 20";
pub const REDO: &str =
    "M16 5 L20 9 L16 13 M20 9 L10.5 9 C7.5 9 5 11.5 5 14.5 C5 17.5 7.5 20 10.5 20 L15 20";
pub const REVERT: &str = "M5 8 C6.6 5.6 9 4 12 4 C16.4 4 20 7.6 20 12 C20 16.4 16.4 20 12 20 C7.6 20 4 16.4 4 12 M4.6 3.8 L5 8 L9.2 7.6 M12 8 L12 12.4 L15 14.2";
pub const FILL: &str = "R4.4 4.4 19.6 19.6 3 M4.6 13 L13 4.6 M5.4 18.6 L18.6 5.4 M11 19.4 L19.4 11";
pub const LINES: &str =
    "M4 6 L20 6 M4 12 L9 12 M12 12 L20 12 M4 18 L6 18 M9 18 L11 18 M14 18 L16 18 M19 18 L20 18";
pub const TYPE: &str = "M3.4 18.6 L8.6 5.4 L13.8 18.6 M5.4 14 L11.8 14 M20.4 11.4 L20.4 18.6 M20.4 15 C20.4 9.8 15.6 10 15.6 15 C15.6 20 20.4 20.2 20.4 15";
pub const CUT: &str = "O7.4 17.6 2.6 O16.6 17.6 2.6 M8.8 15.4 L16 4 M15.2 15.4 L8 4";
pub const TWICE: &str = "R8.6 8.6 20 20 2 M15.4 8.4 L15.4 6 C15.4 4.8 14.6 4 13.4 4 L6 4 C4.8 4 4 4.8 4 6 L4 13.4 C4 14.6 4.8 15.4 6 15.4 L8.4 15.4 M14.3 11.8 L14.3 16.8 M11.8 14.3 L16.8 14.3";
pub const FRONT: &str = "M5 4 L19 4 M12 20 L12 8.4 M7.4 13 L12 8.4 L16.6 13";
pub const BACK: &str = "M5 20 L19 20 M12 4 L12 15.6 M7.4 11 L12 15.6 L16.6 11";
pub const AREA: &str = "M4 8 L4 5.5 C4 4.7 4.7 4 5.5 4 L8 4 M16 4 L18.5 4 C19.3 4 20 4.7 20 5.5 L20 8 M20 16 L20 18.5 C20 19.3 19.3 20 18.5 20 L16 20 M8 20 L5.5 20 C4.7 20 4 19.3 4 18.5 L4 16";
pub const WINDOW: &str = "R3.5 5 20.5 19 2 M3.5 9 L20.5 9";
pub const SCREEN: &str = "R3 4.5 21 16.5 1.6 M8.5 20 L15.5 20 M12 16.5 L12 20";
pub const TIMER: &str = "O12 13 7.5 M12 9 L12 13 L14.6 14.8 M10 3 L14 3";
pub const TICK: &str = "M6 12.8 L10 17 L18 7.6";
pub const NEXT: &str = "M9.6 6.8 L14.8 12 L9.6 17.2";
/// The same three with room for a dot at the lower right corner.
pub const FILM_AREA: &str = "M4 8 L4 5.5 C4 4.7 4.7 4 5.5 4 L8 4 M16 4 L18.5 4 C19.3 4 20 4.7 20 5.5 L20 8 M8 20 L5.5 20 C4.7 20 4 19.3 4 18.5 L4 16";
pub const FILM_WINDOW: &str = "M12.2 19 L5.5 19 C4.4 19 3.5 18.1 3.5 17 L3.5 7 C3.5 5.9 4.4 5 5.5 5 L18.5 5 C19.6 5 20.5 5.9 20.5 7 L20.5 11.6 M3.5 9 L20.5 9";
pub const FILM_SCREEN: &str = "M12.2 16.5 L4.6 16.5 C3.7 16.5 3 15.8 3 14.9 L3 6.1 C3 5.2 3.7 4.5 4.6 4.5 L19.4 4.5 C20.3 4.5 21 5.2 21 6.1 L21 11.6 M8.5 20 L12.6 20 M12 16.5 L12 20";
pub const PAUSE: &str = "M9 7.4 L9 16.6 M15 7.4 L15 16.6";
pub const PLAY: &str = "M9.4 7.4 L17 12 L9.4 16.6 Z";

pub const LINE: &str = "M5 19 L19 5";
pub const ARROW: &str = "M5 19 L18.6 5.4 M10.6 5 L19 5 L19 13.4";
pub const RECT: &str = "M4 5 L20 5 L20 19 L4 19 Z";
pub const ROUND: &str = "R4 5 20 19 4";
pub const OVAL: &str = "O12 12 8.4";
pub const BUBBLE: &str = "M7 4.6 L17 4.6 C19 4.6 20.4 6 20.4 8 L20.4 12.6 C20.4 14.6 19 16 17 16 L12 16 L7.6 20.2 L7.6 16 L7 16 C5 16 3.6 14.6 3.6 12.6 L3.6 8 C3.6 6 5 4.6 7 4.6 Z";
pub const STAR: &str =
    "M12 3 L14.5 9 L21 9.5 L16.1 13.7 L17.6 20 L12 16.6 L6.4 20 L7.9 13.7 L3 9.5 L9.5 9 Z";
pub const POLYGON: &str = "M12 3 L19.8 7.5 L19.8 16.5 L12 21 L4.2 16.5 L4.2 7.5 Z";
pub const HIGHLIGHT: &str = "R7.6 7.6 16.4 16.4 0.6 M3.6 3.6 L5.4 3.6 M8 3.6 L10 3.6 M14 3.6 L16 3.6 M18.6 3.6 L20.4 3.6 M3.6 20.4 L5.4 20.4 M8 20.4 L10 20.4 M14 20.4 L16 20.4 M18.6 20.4 L20.4 20.4 M3.6 8 L3.6 10 M3.6 14 L3.6 16 M20.4 8 L20.4 10 M20.4 14 L20.4 16";
pub const LOUPE: &str =
    "O13.6 12 7.4 M4.6 14.4 L6.6 9.6 L8 12.8 M10.2 16.2 L13.6 7.6 L17 16.2 M11.4 13.4 L15.8 13.4";
pub const BOLD: &str = "M8 5.4 L8 18.6 L13 18.6 C15.4 18.6 16.6 17 16.6 15.1 C16.6 13.2 15.2 11.8 13 11.8 L8 11.8 M8 5.4 L12.6 5.4 C14.6 5.4 15.8 6.8 15.8 8.6 C15.8 10.4 14.6 11.8 12.6 11.8 M8.8 5.8 L8.8 18.2";
pub const ITALIC: &str = "M10.4 5.6 L16 5.6 M8 18.4 L13.6 18.4 M13.4 5.6 L10.6 18.4";
pub const UNDERLINE: &str = "M8 5 L8 12 C8 17 16 17 16 12 L16 5 M7 19.6 L17 19.6";
pub const LEFT: &str = "M5 7 L19 7 M5 11 L14 11 M5 15 L19 15 M5 19 L12 19";
pub const MIDDLE: &str = "M5 7 L19 7 M7.6 11 L16.4 11 M5 15 L19 15 M8.6 19 L15.4 19";
pub const RIGHT: &str = "M5 7 L19 7 M10 11 L19 11 M5 15 L19 15 M12 19 L19 19";

/// The curves of an icon.
pub fn path(icon: &str) -> Vec<Seg> {
    let mut out = Vec::new();
    // A letter starts a new command, with or without a space before it.
    let mut rest = icon;
    while let Some(c) = rest.chars().next() {
        rest = &rest[1..];
        let end = rest
            .find(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let n: Vec<f32> = rest[..end]
            .split_whitespace()
            .filter_map(|n| n.parse().ok())
            .collect();
        rest = &rest[end..];
        let round = |b: Bx, r: f32| {
            let mut m = Mark::new(
                Kind::Round,
                b.mid(),
                1.0,
                &Style::default(),
                &Font::default(),
            );
            (m.bx, m.amount) = (b, r);
            m.outline()
        };
        match (c, &n[..]) {
            ('M', [x, y]) => out.push(Seg::M(p(*x, *y))),
            ('L', [x, y]) => out.push(Seg::L(p(*x, *y))),
            ('C', [a, b, c, d, e, f]) => out.push(Seg::C(p(*a, *b), p(*c, *d), p(*e, *f))),
            ('O', [x, y, r]) => out.extend(round(Bx::around(p(*x, *y), r * 2.0, r * 2.0), *r)),
            ('R', [l, t, r, b, k]) => out.extend(round(Bx::new(*l, *t, *r, *b), *k)),
            ('Z', []) => out.push(Seg::Z),
            _ => debug_assert!(false, "bad icon: {icon}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_are_correct_and_in_their_grid() {
        for i in [
            SKETCH,
            SHAPES,
            TEXT,
            MARKER,
            SIGN,
            ROTATE,
            CROP,
            MARKUP,
            TRASH,
            SHARE,
            LIVE_TEXT,
            MORE,
            UNDO,
            REDO,
            REVERT,
            FILL,
            LINES,
            TYPE,
            CUT,
            TWICE,
            FRONT,
            BACK,
            AREA,
            WINDOW,
            SCREEN,
            TIMER,
            CROSS,
            NEXT,
            FILM_AREA,
            FILM_WINDOW,
            FILM_SCREEN,
            PAUSE,
            PLAY,
            CHEVRON,
            FIND,
            PIPETTE,
            COPY,
            TICK,
            LINE,
            ARROW,
            RECT,
            ROUND,
            OVAL,
            BUBBLE,
            STAR,
            POLYGON,
            HIGHLIGHT,
            LOUPE,
            BOLD,
            ITALIC,
            UNDERLINE,
            LEFT,
            MIDDLE,
            RIGHT,
        ] {
            let s = path(i);
            assert!(matches!(s[0], Seg::M(_)));
            let grid = Bx::new(2.0, 2.0, 22.1, 22.1);
            assert!(flat(&s).concat().iter().all(|q| grid.has(*q)), "{i}");
        }
    }
}
