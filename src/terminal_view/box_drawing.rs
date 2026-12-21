//! Cell-exact vector drawing of box drawing (U+2500..257F), block elements (U+2580..259F),
//! braille (U+2800..28FF) and powerline separators (U+E0B0..E0B7), so frames and prompts join
//! without gaps at any font size and line height, whatever the mono font covers.

use hobel::{Color, LineCap, Shape};

/// Arm weights of a box-drawing glyph.
const N: u8 = 0;
const L: u8 = 1;
const H: u8 = 2;
const D: u8 = 3;

/// `[left, right, up, down]` weights of U+2500..257F; dashes, arcs and diagonals are `NONE`.
const ARMS: [[u8; 4]; 128] = [
    [L, L, N, N], [H, H, N, N], [N, N, L, L], [N, N, H, H],
    NONE, NONE, NONE, NONE, NONE, NONE, NONE, NONE,
    [N, L, N, L], [N, H, N, L], [N, L, N, H], [N, H, N, H],
    [L, N, N, L], [H, N, N, L], [L, N, N, H], [H, N, N, H],
    [N, L, L, N], [N, H, L, N], [N, L, H, N], [N, H, H, N],
    [L, N, L, N], [H, N, L, N], [L, N, H, N], [H, N, H, N],
    [N, L, L, L], [N, H, L, L], [N, L, H, L], [N, L, L, H],
    [N, L, H, H], [N, H, H, L], [N, H, L, H], [N, H, H, H],
    [L, N, L, L], [H, N, L, L], [L, N, H, L], [L, N, L, H],
    [L, N, H, H], [H, N, H, L], [H, N, L, H], [H, N, H, H],
    [L, L, N, L], [H, L, N, L], [L, H, N, L], [H, H, N, L],
    [L, L, N, H], [H, L, N, H], [L, H, N, H], [H, H, N, H],
    [L, L, L, N], [H, L, L, N], [L, H, L, N], [H, H, L, N],
    [L, L, H, N], [H, L, H, N], [L, H, H, N], [H, H, H, N],
    [L, L, L, L], [H, L, L, L], [L, H, L, L], [H, H, L, L],
    [L, L, H, L], [L, L, L, H], [L, L, H, H], [H, L, H, L],
    [L, H, H, L], [H, L, L, H], [L, H, L, H], [H, H, H, L],
    [H, H, L, H], [H, L, H, H], [L, H, H, H], [H, H, H, H],
    NONE, NONE, NONE, NONE,
    [D, D, N, N], [N, N, D, D], [N, D, N, L], [N, L, N, D],
    [N, D, N, D], [D, N, N, L], [L, N, N, D], [D, N, N, D],
    [N, D, L, N], [N, L, D, N], [N, D, D, N], [D, N, L, N],
    [L, N, D, N], [D, N, D, N], [N, D, L, L], [N, L, D, D],
    [N, D, D, D], [D, N, L, L], [L, N, D, D], [D, N, D, D],
    [D, D, N, L], [L, L, N, D], [D, D, N, D], [D, D, L, N],
    [L, L, D, N], [D, D, D, N], [D, D, L, L], [L, L, D, D],
    [D, D, D, D], NONE, NONE, NONE,
    NONE, NONE, NONE, NONE, [L, N, N, N], [N, N, L, N],
    [N, L, N, N], [N, N, N, L], [H, N, N, N], [N, N, H, N],
    [N, H, N, N], [N, N, N, H], [L, H, N, N], [N, N, L, H],
    [H, L, N, N], [N, N, H, L],
];
const NONE: [u8; 4] = [N; 4];

/// Dash count and axis of the dashed lines: `(char, horizontal, heavy, dashes)`.
const DASHES: [(u32, bool, bool, u8); 12] = [
    (0x2504, true, false, 3),
    (0x2505, true, true, 3),
    (0x2506, false, false, 3),
    (0x2507, false, true, 3),
    (0x2508, true, false, 4),
    (0x2509, true, true, 4),
    (0x250A, false, false, 4),
    (0x250B, false, true, 4),
    (0x254C, true, false, 2),
    (0x254D, true, true, 2),
    (0x254E, false, false, 2),
    (0x254F, false, true, 2),
];

/// Quadrant bits (`1` upper left, `2` upper right, `4` lower left, `8` lower right) of
/// U+2596..259F.
const QUADRANTS: [u8; 10] = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14];

/// Points a drawing that touches the top or bottom of its cell reaches into the next row: rows
/// snap to device pixels on their own, and at a fractional display scale two rows can leave a
/// pixel line between them.
const ROW_OVERLAP: f32 = 1.0;

/// Points per arc segment when flattening rounded corners and half circles.
const ARC_STEPS: usize = 16;

/// Whether [`paint`] draws `ch` itself.
pub fn is_vector_glyph(ch: char) -> bool {
    matches!(ch as u32, 0x2500..=0x259F | 0x2800..=0x28FF | 0xE0B0..=0xE0B7)
}

/// The cell's drawing frame: columns `x0..x1` of the row, rows `0..h`.
struct Frame {
    x0: f32,
    x1: f32,
    h: f32,
    color: Color,
}

impl Frame {
    fn w(&self) -> f32 {
        self.x1 - self.x0
    }

    /// Absolute x of a cell-local x; the cell's own edges stay exactly the neighbours' edges.
    fn x(&self, local: f32) -> f32 {
        if local <= 0.0 {
            self.x0
        } else if local >= self.w() {
            self.x1
        } else {
            self.x0 + local
        }
    }

    fn rect(&self, shape: Shape, xa: f32, ya: f32, xb: f32, yb: f32) -> Shape {
        let (xa, xb) = (self.x(xa), self.x(xb));
        let ya = if ya <= 0.0 { -ROW_OVERLAP } else { ya.min(self.h) };
        let yb = if yb >= self.h { self.h + ROW_OVERLAP } else { yb.max(0.0) };
        if xb > xa && yb > ya {
            shape.rect([xa, ya, xb - xa, yb - ya], self.color)
        } else {
            shape
        }
    }
}

/// Appends the vector drawing of `ch` for the cell spanning columns `x0..x1`, `h` points tall,
/// to `shape`, in `color`. `ch` must satisfy [`is_vector_glyph`].
pub fn paint(shape: Shape, ch: char, x0: f32, x1: f32, h: f32, color: Color) -> Shape {
    let f = Frame { x0, x1, h, color };
    match ch as u32 {
        c @ 0x2500..=0x257F => lines(shape, &f, c),
        c @ 0x2580..=0x259F => blocks(shape, &f, c),
        c @ 0x2800..=0x28FF => braille(shape, &f, c),
        c => powerline(shape, &f, c),
    }
}

/// Axis-aligned bars of one glyph, as `[x0, y0, x1, y1]`; bars that touch on the same axis
/// extent merge, so a straight line is one rectangle however many arms drew it.
#[derive(Default)]
struct Bars(Vec<[f32; 4]>);

impl Bars {
    fn push(&mut self, r: [f32; 4]) {
        for b in &mut self.0 {
            if b[1] == r[1] && b[3] == r[3] && r[0] <= b[2] && b[0] <= r[2] {
                b[0] = b[0].min(r[0]);
                b[2] = b[2].max(r[2]);
                return;
            }
            if b[0] == r[0] && b[2] == r[2] && r[1] <= b[3] && b[1] <= r[3] {
                b[1] = b[1].min(r[1]);
                b[3] = b[3].max(r[3]);
                return;
            }
        }
        self.0.push(r);
    }

    fn paint(self, f: &Frame, mut shape: Shape) -> Shape {
        for [xa, ya, xb, yb] in self.0 {
            shape = f.rect(shape, xa, ya, xb, yb);
        }
        shape
    }
}

/// Light stroke thickness for a cell `h` tall.
fn light_stroke(h: f32) -> f32 {
    (h / 16.0).round().max(1.0)
}

fn lines(shape: Shape, f: &Frame, c: u32) -> Shape {
    let light = light_stroke(f.h);
    let heavy = (light * 2.0).max(light + 1.0);
    if let Some(&(_, horizontal, is_heavy, n)) = DASHES.iter().find(|d| d.0 == c) {
        return dashes(shape, f, horizontal, if is_heavy { heavy } else { light }, n);
    }
    match c {
        0x256D..=0x2570 => return arc(shape, f, c, light),
        0x2571..=0x2573 => return diagonals(shape, f, c, light),
        _ => {}
    }
    let [left, right, up, down] = ARMS[(c - 0x2500) as usize];
    let mut bars = Bars::default();
    let w = f.w();
    let (cx, cy) = ((w / 2.0).round(), (f.h / 2.0).round());
    let d = light;
    let thickness = |a: u8| match a {
        L => light,
        H => heavy,
        _ => 0.0,
    };
    let half_extent = |a: u8, b: u8| {
        let one = |x: u8| match x {
            L => light / 2.0,
            H => heavy / 2.0,
            D => d + light / 2.0,
            _ => 0.0,
        };
        one(a).max(one(b))
    };
    let (hext, vext) = (half_extent(left, right), half_extent(up, down));

    for (arm, toward_start) in [(left, true), (right, false)] {
        match arm {
            L | H => {
                let t = thickness(arm);
                let (xa, xb) = if toward_start { (0.0, cx + vext) } else { (cx - vext, w) };
                bars.push([xa, cy - t / 2.0, xb, cy + t / 2.0]);
            }
            D => {
                for upper in [true, false] {
                    let (side, other) = if upper { (up, down) } else { (down, up) };
                    let reach = meet(side, other, d, light, thickness(side), thickness(other));
                    let y = cy + if upper { -d } else { d };
                    let (xa, xb) = if toward_start { (0.0, cx + reach) } else { (cx - reach, w) };
                    bars.push([xa, y - light / 2.0, xb, y + light / 2.0]);
                }
            }
            _ => {}
        }
    }
    for (arm, toward_start) in [(up, true), (down, false)] {
        match arm {
            L | H => {
                let t = thickness(arm);
                let (ya, yb) = if toward_start { (0.0, cy + hext) } else { (cy - hext, f.h) };
                bars.push([cx - t / 2.0, ya, cx + t / 2.0, yb]);
            }
            D => {
                for lefthand in [true, false] {
                    let (side, other) = if lefthand { (left, right) } else { (right, left) };
                    let reach = meet(side, other, d, light, thickness(side), thickness(other));
                    let x = cx + if lefthand { -d } else { d };
                    let (ya, yb) = if toward_start { (0.0, cy + reach) } else { (cy - reach, f.h) };
                    bars.push([x - light / 2.0, ya, x + light / 2.0, yb]);
                }
            }
            _ => {}
        }
    }
    bars.paint(f, shape)
}

/// How far past the centre a double arm's stroke runs before it meets the perpendicular
/// strokes: `side` is the perpendicular arm on the stroke's own side, `other` the opposite one.
fn meet(side: u8, other: u8, d: f32, light: f32, side_t: f32, other_t: f32) -> f32 {
    match (side, other) {
        (D, _) => -d + light / 2.0,
        (L | H, _) => side_t / 2.0,
        (_, D) => d + light / 2.0,
        (_, L | H) => other_t / 2.0,
        _ => 0.0,
    }
}

fn dashes(mut shape: Shape, f: &Frame, horizontal: bool, t: f32, n: u8) -> Shape {
    let len = if horizontal { f.w() } else { f.h };
    let seg = len / f32::from(n);
    let gap = (seg * 0.4).max(1.0);
    let (cx, cy) = ((f.w() / 2.0).round(), (f.h / 2.0).round());
    for i in 0..n {
        let a = (f32::from(i) * seg + gap / 2.0).round();
        let b = ((f32::from(i) + 1.0) * seg - gap / 2.0).round();
        shape = if horizontal {
            f.rect(shape, a, cy - t / 2.0, b, cy + t / 2.0)
        } else {
            f.rect(shape, cx - t / 2.0, a, cx + t / 2.0, b)
        };
    }
    shape
}

/// Rounded corners U+256D (down right), 256E (down left), 256F (up left), 2570 (up right).
fn arc(mut shape: Shape, f: &Frame, c: u32, t: f32) -> Shape {
    let (w, h) = (f.w(), f.h);
    let (cx, cy) = ((w / 2.0).round(), (h / 2.0).round());
    let r = cx.min(cy);
    let (sx, sy) = match c {
        0x256D => (1.0, 1.0),
        0x256E => (-1.0, 1.0),
        0x256F => (-1.0, -1.0),
        _ => (1.0, -1.0),
    };
    let mut pts = Vec::with_capacity(ARC_STEPS + 1);
    for i in 0..=ARC_STEPS {
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / ARC_STEPS as f32;
        pts.push([f.x(cx + sx * r * (1.0 - a.cos())), cy + sy * r * (1.0 - a.sin())]);
    }
    shape = shape.stroke_with(pts, false, t, LineCap::Butt, f.color);
    let (xa, xb) = if sx > 0.0 { (cx + r, w) } else { (0.0, cx - r) };
    let (ya, yb) = if sy > 0.0 { (cy + r, h) } else { (0.0, cy - r) };
    shape = f.rect(shape, xa, cy - t / 2.0, xb, cy + t / 2.0);
    f.rect(shape, cx - t / 2.0, ya, cx + t / 2.0, yb)
}

/// U+2571 (rising), 2572 (falling) and 2573 (both) diagonals.
fn diagonals(mut shape: Shape, f: &Frame, c: u32, t: f32) -> Shape {
    let (xa, xb) = (f.x0, f.x1);
    if c != 0x2572 {
        shape = shape.line([xa, f.h], [xb, 0.0], t, LineCap::Butt, f.color);
    }
    if c != 0x2571 {
        shape = shape.line([xa, 0.0], [xb, f.h], t, LineCap::Butt, f.color);
    }
    shape
}

fn blocks(mut shape: Shape, f: &Frame, c: u32) -> Shape {
    let (w, h) = (f.w(), f.h);
    let (mx, my) = ((w / 2.0).round(), (h / 2.0).round());
    let eighth_y = |k: u32| (h * k as f32 / 8.0).round();
    let eighth_x = |k: u32| (w * k as f32 / 8.0).round();
    match c {
        0x2580 => f.rect(shape, 0.0, 0.0, w, my),
        0x2581..=0x2587 => f.rect(shape, 0.0, eighth_y(8 - (c - 0x2580)), w, h),
        0x2588 => f.rect(shape, 0.0, 0.0, w, h),
        0x2589..=0x258F => f.rect(shape, 0.0, 0.0, eighth_x(0x2590 - c), h),
        0x2590 => f.rect(shape, mx, 0.0, w, h),
        0x2591..=0x2593 => {
            let alpha = (c - 0x2590) as f32 * 0.25;
            let shaded = Frame { color: f.color.alpha(alpha), ..*f };
            shaded.rect(shape, 0.0, 0.0, w, h)
        }
        0x2594 => f.rect(shape, 0.0, 0.0, w, eighth_y(1)),
        0x2595 => f.rect(shape, eighth_x(7), 0.0, w, h),
        _ => {
            let bits = QUADRANTS[(c - 0x2596) as usize];
            for (bit, xa, ya, xb, yb) in [
                (1, 0.0, 0.0, mx, my),
                (2, mx, 0.0, w, my),
                (4, 0.0, my, mx, h),
                (8, mx, my, w, h),
            ] {
                if bits & bit != 0 {
                    shape = f.rect(shape, xa, ya, xb, yb);
                }
            }
            shape
        }
    }
}

fn braille(mut shape: Shape, f: &Frame, c: u32) -> Shape {
    let bits = c - 0x2800;
    let (w, h) = (f.w(), f.h);
    let dot = (w * 0.26).max(1.0);
    for (bit, col, row) in [
        (0, 0, 0),
        (1, 0, 1),
        (2, 0, 2),
        (3, 1, 0),
        (4, 1, 1),
        (5, 1, 2),
        (6, 0, 3),
        (7, 1, 3),
    ] {
        if bits & (1 << bit) != 0 {
            let cx = w * (0.3 + 0.4 * col as f32);
            let cy = h * (0.125 + 0.25 * row as f32);
            shape = f.rect(shape, cx - dot / 2.0, cy - dot / 2.0, cx + dot / 2.0, cy + dot / 2.0);
        }
    }
    shape
}

/// Powerline separators: U+E0B0/E0B2 solid triangles, E0B1/E0B3 chevrons, E0B4/E0B6 solid half
/// circles and E0B5/E0B7 half-circle outlines; the first of each pair points right, the second
/// left.
fn powerline(shape: Shape, f: &Frame, c: u32) -> Shape {
    let (w, h) = (f.w(), f.h);
    let t = light_stroke(h);
    // Solid shapes reach one point into the neighbouring cell on their flat side, which the
    // neighbouring background fill would otherwise leave as a hairline.
    let bleed = 1.0;
    let right_pointing = matches!(c, 0xE0B0 | 0xE0B1 | 0xE0B4 | 0xE0B5);
    let pt = |x: f32, y: f32| [if right_pointing { f.x0 + x } else { f.x1 - x }, y];
    match c {
        0xE0B0 | 0xE0B2 => {
            let apex = pt(w, h / 2.0);
            let (a, b) = (pt(-bleed, 0.0), pt(-bleed, h));
            shape.fill(vec![a, apex, b], f.color)
        }
        0xE0B1 | 0xE0B3 => {
            shape.stroke_with(
                vec![pt(0.0, 0.0), pt(w - t / 2.0, h / 2.0), pt(0.0, h)],
                false,
                t,
                LineCap::Butt,
                f.color,
            )
        }
        _ => {
            let outline = matches!(c, 0xE0B5 | 0xE0B7);
            let mut pts = Vec::with_capacity(ARC_STEPS * 2 + 3);
            for i in 0..=ARC_STEPS * 2 {
                let a = std::f32::consts::PI * (i as f32 / (ARC_STEPS * 2) as f32 - 0.5);
                pts.push(pt(w * a.cos() - if outline { t / 2.0 } else { 0.0 }, h / 2.0 + h / 2.0 * a.sin()));
            }
            if outline {
                shape.stroke_with(pts, false, t, LineCap::Butt, f.color)
            } else {
                pts.insert(0, pt(-bleed, 0.0));
                pts.push(pt(-bleed, h));
                shape.fill(pts, f.color)
            }
        }
    }
}
