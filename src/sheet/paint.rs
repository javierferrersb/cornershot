//! Draws the parts of a page.

use super::pages::*;
use crate::gfx::*;
use crate::markup::{Bx, icons, parts::*};
use crate::theme::{Colors, part};
use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::Result;

pub struct Look {
    pub hover: Option<Act>,
    pub down: bool,
    pub focus: Option<Act>,
}

pub fn page(pen: &Pen, page: &Laid, k: f32, c: &Colors, look: &Look) -> Result<()> {
    for p in &page.parts {
        let hot = p.act.is_some() && p.act == look.hover;
        one(pen, p, k, c, hot, hot && look.down)?;
        if p.act.is_some() && p.act == look.focus {
            let b = p.at;
            let (l, t) = ((b.l - 2.0) * k, (b.t - 2.0) * k);
            let (w, h) = ((b.w() + 4.0) * k, (b.h() + 4.0) * k);
            pen.frame(l, t, w, h, (ROUND + 2.0) * k, 2.0 * k, c.accent)?;
        }
    }
    Ok(())
}

fn fill(pen: &Pen, b: &Bx, r: f32, k: f32, c: Rgba) -> Result<()> {
    pen.fill(b.l * k, b.t * k, b.w() * k, b.h() * k, r * k, c)
}
fn edge(pen: &Pen, b: &Bx, r: f32, k: f32, c: Rgba) -> Result<()> {
    let w = k.round().max(1.0);
    let (l, t) = ((b.l * k).round() + w / 2.0, (b.t * k).round() + w / 2.0);
    pen.frame(l, t, b.w() * k - w, b.h() * k - w, r * k, w, c)
}

fn one(pen: &Pen, p: &Part, k: f32, c: &Colors, hot: bool, down: bool) -> Result<()> {
    let b = &p.at;
    // Cards and chosen names are lighter than the window, in both looks.
    let paper = if c.dark {
        [1.0, 1.0, 1.0, 0.055]
    } else {
        [1.0, 1.0, 1.0, 0.75]
    };
    let hover = part(c.hover, if down { 1.6 } else { 1.0 });
    match &p.show {
        Show::Logo => logo(pen, b, k, c),
        Show::Hint(s) => hint(pen, s, b, k, c),
        Show::Cross => {
            plate(pen, b, k, c, hot, down, false)?;
            let at = b.mid() - crate::markup::p(14.0, 14.0);
            icon(pen, icons::CROSS, at, 28.0, k, c.ink, 1.1)
        }
        Show::Card => {
            fill(pen, b, 8.0, k, paper)?;
            edge(pen, b, 8.0, k, part(c.line, 0.8))
        }
        Show::Rule => {
            let y = (b.t * k).round() + 0.5;
            pen.line((b.l * k, y), (b.r * k, y), 1.0, c.line)
        }
        Show::Icon(s) => icon_in(pen, s, b, k, c.dim),
        Show::Text {
            s,
            size,
            bold,
            middle,
            ink,
        } => {
            let ink = match ink {
                Ink::Strong => c.ink,
                Ink::Dim => c.dim,
                Ink::Alarm if c.dark => [1.0, 0.56, 0.50, 1.0],
                Ink::Alarm => [0.75, 0.10, 0.09, 1.0],
            };
            let l = block(pen.dwrite, s, b.w() * k, size * k, *bold)?;
            if *middle {
                unsafe { l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)? };
            }
            let y = b.t * k + (b.h() * k - block_height(&l)?) / 2.0;
            let how = D2D1_DRAW_TEXT_OPTIONS_NONE;
            unsafe {
                pen.ctx
                    .DrawTextLayout(v2(b.l * k, y), &l, &pen.ink(ink)?, how)
            };
            Ok(())
        }
        Show::Caps { keys, live } => {
            if *live {
                fill(pen, b, ROUND, k, part(c.accent, 0.12))?;
                pen.frame(
                    (b.l + 0.75) * k,
                    (b.t + 0.75) * k,
                    (b.w() - 1.5) * k,
                    (b.h() - 1.5) * k,
                    ROUND * k,
                    1.5 * k,
                    c.accent,
                )?;
            } else if hot {
                fill(pen, b, ROUND, k, hover)?;
            }
            let inside = if p.act.is_some() { b.r - 7.0 } else { b.r };
            if keys.is_empty() {
                let (x, w) = (b.l * k, b.w() * k);
                let (y, h) = (b.t * k, b.h() * k);
                return pen.text("Press the keys", x, y, w, h, 12.0 * k, true, c.dim);
            }
            caps(pen, keys, inside, b.mid().y, k, c)
        }
        Show::Button { name, main: true } => main_button(pen, b, k, c, name, "", hot, down),
        Show::Button { name, .. } => {
            fill(pen, b, ROUND, k, c.button)?;
            if hot {
                fill(pen, b, ROUND, k, hover)?;
            }
            name_in(pen, name, b, k, c.ink)
        }
        Show::Tab { name, on } => {
            plate(pen, b, k, c, hot, down, *on)?;
            name_in(pen, name, b, k, if *on { c.ink } else { c.dim })
        }
        Show::Track => fill(pen, b, ROUND, k, c.button),
        Show::Pick { name, on } => {
            let i = Bx::new(b.l + 2.0, b.t + 2.0, b.r - 2.0, b.b - 2.0);
            if *on {
                fill(pen, &i, ROUND - 1.0, k, c.accent)?;
            } else if hot {
                fill(pen, &i, ROUND - 1.0, k, hover)?;
            }
            name_in(pen, name, b, k, if *on { c.on } else { c.ink })
        }
        Show::Switch(on) => {
            let r = b.h() / 2.0;
            let back = if *on { c.accent } else { c.chosen };
            fill(pen, b, r, k, back)?;
            if !on {
                edge(pen, b, r, k, c.ring)?;
            }
            let x = if *on { b.r - r } else { b.l + r };
            let dot = if *on { c.on } else { c.dim };
            let size = if hot { 7.0 } else { 6.2 };
            pen.disc(x * k, b.mid().y * k, size * k, dot)
        }
        Show::Link => {
            if hot {
                fill(pen, b, 8.0, k, hover)?;
            }
            let r = b.r - 14.0;
            let y = b.mid().y;
            let at = Bx::new(r - 16.0, y - 8.0, r, y + 8.0);
            let corner = crate::markup::p(at.l, at.t);
            icon(pen, icons::ARROW, corner, 16.0, k, c.dim, 1.3)
        }
    }
}

fn name_in(pen: &Pen, s: &str, b: &Bx, k: f32, c: Rgba) -> Result<()> {
    let (x, y, w, h) = (b.l * k, b.t * k, b.w() * k, b.h() * k);
    pen.text(s, x, y, w, h, 12.5 * k, true, c)
}

/// Keys of a keyboard. The last one ends at `r`.
fn caps(pen: &Pen, keys: &[String], r: f32, y: f32, k: f32, c: &Colors) -> Result<()> {
    let mut r = r;
    for s in keys.iter().rev() {
        r -= cap_width(pen, s, k)?;
        cap(pen, s, r, y, k, c)?;
        r -= 5.0;
    }
    Ok(())
}

fn cap_width(pen: &Pen, s: &str, k: f32) -> Result<f32> {
    Ok((pen.text_width(s, 12.0 * k)? / k + 14.0).max(25.0))
}

/// One key that starts at `l`. Gives its end.
fn cap(pen: &Pen, s: &str, l: f32, y: f32, k: f32, c: &Colors) -> Result<f32> {
    let r = l + cap_width(pen, s, k)?;
    let b = Bx::new(l, y - 12.0, r, y + 12.0);
    // The lower edge is a little stronger, as on a real key.
    fill(
        pen,
        &Bx::new(l, b.t, r, b.b + 1.0),
        5.0,
        k,
        part(c.ring, if c.dark { 0.45 } else { 1.0 }),
    )?;
    let top = if c.dark {
        [0.24, 0.245, 0.27, 1.0]
    } else {
        [1.0; 4]
    };
    let i = Bx::new(l + 0.8, b.t + 0.8, r - 0.8, b.b - 0.6);
    fill(pen, &i, 4.4, k, top)?;
    pen.text(
        s,
        l * k,
        b.t * k,
        (r - l) * k,
        b.h() * k,
        12.0 * k,
        true,
        c.ink,
    )?;
    Ok(r)
}

fn hint(pen: &Pen, s: &str, b: &Bx, k: f32, c: &Colors) -> Result<()> {
    let (mut x, y) = (b.l, b.mid().y);
    for (i, s) in s.split(['[', ']']).enumerate() {
        if i % 2 == 1 {
            x = cap(pen, s, x + 2.0, y, k, c)? + 2.0;
            continue;
        }
        let l = block(pen.dwrite, s, 1000.0 * k, 12.5 * k, false)?;
        let at = v2(x * k, y * k - block_height(&l)? / 2.0);
        let how = D2D1_DRAW_TEXT_OPTIONS_NONE;
        unsafe { pen.ctx.DrawTextLayout(at, &l, &pen.ink(c.dim)?, how) };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { l.GetMetrics(&mut m)? };
        x += m.widthIncludingTrailingWhitespace / k;
    }
    Ok(())
}

/// The sign of the app: the corners of a picture, on the accent color.
fn logo(pen: &Pen, b: &Bx, k: f32, c: &Colors) -> Result<()> {
    let side = b.w();
    fill(pen, b, side * 0.24, k, c.accent)?;
    let size = side * 0.66;
    let gap = (side - size) / 2.0;
    let at = crate::markup::p(b.l + gap, b.t + gap);
    icon(pen, icons::AREA, at, size, k, c.on, side * 0.055)?;
    let m = b.mid();
    pen.disc(m.x * k, m.y * k, side * 0.09 * k, c.on)
}
