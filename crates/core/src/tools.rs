// SPDX-License-Identifier: GPL-3.0-or-later
//! Painting tools. They work on a `Surface` and report the rectangle they
//! changed, so the screen redraws only that.

use crate::blend::{blend, BlendMode};
use crate::tiled::{Mask, Px, Rect, Surface, TRANSPARENT};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSettings {
    /// Diameter in pixels.
    pub width: f32,
    /// 0.0 (soft all the way through) ..= 1.0 (hard edge).
    pub hardness: f32,
    pub antialias: bool,
}

impl Default for BrushSettings {
    fn default() -> Self {
        BrushSettings {
            width: 2.0,
            hardness: 0.75,
            antialias: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeKind {
    /// Lay colour down.
    Paint,
    /// Remove what is there.
    Erase,
}

/// One press-drag-release of the brush or eraser.
///
/// The stroke remembers how strongly it has covered each pixel and always
/// renders from the layer as it was when the stroke began. Going over the
/// same spot twice in one stroke therefore doesn't darken it: a translucent
/// colour stays evenly translucent however the stroke loops.
pub struct Stroke {
    kind: StrokeKind,
    color: Px,
    brush: BrushSettings,
    base: Surface,
    cover: Mask,
    last: Option<(f32, f32)>,
    /// Distance left over since the last dab, so spacing is even along the path.
    carry: f32,
}

impl Stroke {
    pub fn begin(layer: &Surface, kind: StrokeKind, color: Px, brush: BrushSettings) -> Stroke {
        Stroke {
            kind,
            color,
            brush,
            base: layer.clone(),
            cover: Mask::new(layer.width(), layer.height()),
            last: None,
            carry: 0.0,
        }
    }

    /// Continue the stroke to this point (image coordinates; pixel centres are at .5).
    pub fn to(&mut self, layer: &mut Surface, x: f32, y: f32) -> Rect {
        let Some((lx, ly)) = self.last else {
            self.last = Some((x, y));
            return self.dab(layer, x, y);
        };
        let (dx, dy) = (x - lx, y - ly);
        let dist = (dx * dx + dy * dy).sqrt();
        let step = (self.brush.width * 0.15).max(0.5);
        let mut dirty = Rect::empty();
        let mut at = step - self.carry;
        while at <= dist {
            let t = at / dist;
            dirty = dirty.union(self.dab(layer, lx + dx * t, ly + dy * t));
            at += step;
        }
        self.carry = dist - (at - step);
        self.last = Some((x, y));
        dirty
    }

    fn dab(&mut self, layer: &mut Surface, cx: f32, cy: f32) -> Rect {
        let r = (self.brush.width / 2.0).max(0.5);
        let reach = r + 1.0;
        let area = Rect::new(
            (cx - reach).floor() as i32,
            (cy - reach).floor() as i32,
            (cx + reach).ceil() as i32,
            (cy + reach).ceil() as i32,
        )
        .intersect(layer.bounds());
        if area.is_empty() {
            return area;
        }
        // Full strength out to r·hardness, then fading to nothing at r. A hard
        // brush still fades over its last pixel when antialiasing is on.
        let hard = self.brush.hardness.clamp(0.0, 1.0);
        let inner = if self.brush.antialias {
            (r * hard).min(r - 1.0).max(0.0)
        } else {
            r * hard
        };
        let fade = (r - inner).max(1e-3);
        let w = area.w() as usize;
        let mut cov = vec![0u8; w];
        let mut base = vec![TRANSPARENT; w];
        let mut out = vec![TRANSPARENT; w];
        for y in area.y0..area.y1 {
            self.cover.read_row(area.x0, y, &mut cov);
            let mut changed = false;
            for (i, c) in cov.iter_mut().enumerate() {
                let (px, py) = (area.x0 as f32 + i as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let d = (px * px + py * py).sqrt();
                let mut a = ((r - d) / fade).clamp(0.0, 1.0);
                if !self.brush.antialias && hard >= 1.0 {
                    a = if d <= r { 1.0 } else { 0.0 };
                } else if hard < 1.0 {
                    a = a * a * (3.0 - 2.0 * a); // ease the soft edge
                }
                let v = (a * 255.0 + 0.5) as u8;
                if v > *c {
                    *c = v;
                    changed = true;
                }
            }
            if !changed {
                continue;
            }
            self.cover.write_row(area.x0, y, &cov);
            self.base.read_row(area.x0, y, &mut base);
            for i in 0..w {
                out[i] = match self.kind {
                    StrokeKind::Paint => blend(BlendMode::Normal, base[i], self.color, cov[i]),
                    StrokeKind::Erase => {
                        let keep = 255 - (cov[i] as u32 * self.color[3] as u32 + 127) / 255;
                        let a = (base[i][3] as u32 * keep + 127) / 255;
                        if a == 0 {
                            TRANSPARENT
                        } else {
                            [base[i][0], base[i][1], base[i][2], a as u8]
                        }
                    }
                };
            }
            layer.write_row(area.x0, y, &out);
        }
        area
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FillSettings {
    /// 0.0 (exact colour only) ..= 1.0 (everything).
    pub tolerance: f32,
    /// true: only the connected area. false: every matching pixel in the layer.
    pub contiguous: bool,
}

impl Default for FillSettings {
    fn default() -> Self {
        FillSettings {
            tolerance: 0.5,
            contiguous: true,
        }
    }
}

/// How different two colours are, 0.0 (same) ..= 1.0 (opposite). Colour
/// matters less the more transparent the pixels are; fully transparent
/// pixels all count as the same colour.
fn distance(a: Px, b: Px) -> f32 {
    let (aa, ba) = (a[3] as f32, b[3] as f32);
    let mut sum = (aa - ba) * (aa - ba);
    for c in 0..3 {
        let d = (a[c] as f32 * aa - b[c] as f32 * ba) / 255.0;
        sum += d * d;
    }
    (sum / (4.0 * 255.0 * 255.0)).sqrt()
}

/// The pixels a fill or magic wand clicked at (x, y) would select.
pub fn fill_region(layer: &Surface, x: i32, y: i32, s: FillSettings) -> (Mask, Rect) {
    let (w, h) = (layer.width() as i32, layer.height() as i32);
    let mut mask = Mask::new(w as u32, h as u32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return (mask, Rect::empty());
    }
    let target = layer.get(x, y);
    // Squared so that mid tolerances are useful: 50% accepts a moderate difference.
    let limit = s.tolerance.clamp(0.0, 1.0);
    let limit = limit * limit;
    let matches = |p: Px| distance(p, target) <= limit;
    let mut row = vec![TRANSPARENT; w as usize];
    let mut dirty = Rect::empty();

    if !s.contiguous {
        let mut m = vec![0u8; w as usize];
        for yy in 0..h {
            layer.read_row(0, yy, &mut row);
            let mut any = false;
            for (i, p) in row.iter().enumerate() {
                m[i] = if matches(*p) { 255 } else { 0 };
                if m[i] != 0 {
                    any = true;
                    dirty = dirty.union(Rect::new(i as i32, yy, i as i32 + 1, yy + 1));
                }
            }
            if any {
                mask.write_row(0, yy, &m);
            }
        }
        return (mask, dirty);
    }

    // Scanline flood fill: fill a run, then queue the runs touching it above and below.
    let mut stack = vec![(x, y)];
    let mut done = vec![false; (w * h) as usize];
    while let Some((sx, sy)) = stack.pop() {
        if done[(sy * w + sx) as usize] {
            continue;
        }
        layer.read_row(0, sy, &mut row);
        if !matches(row[sx as usize]) {
            continue;
        }
        let (mut l, mut r) = (sx, sx);
        while l > 0 && !done[(sy * w + l - 1) as usize] && matches(row[(l - 1) as usize]) {
            l -= 1;
        }
        while r + 1 < w && !done[(sy * w + r + 1) as usize] && matches(row[(r + 1) as usize]) {
            r += 1;
        }
        for i in l..=r {
            done[(sy * w + i) as usize] = true;
        }
        mask.write_row(l, sy, &vec![255u8; (r - l + 1) as usize]);
        dirty = dirty.union(Rect::new(l, sy, r + 1, sy + 1));
        for ny in [sy - 1, sy + 1] {
            if ny < 0 || ny >= h {
                continue;
            }
            layer.read_row(0, ny, &mut row);
            let mut i = l;
            while i <= r {
                if !done[(ny * w + i) as usize] && matches(row[i as usize]) {
                    stack.push((i, ny));
                    // Skip the rest of this run; it is filled when popped.
                    while i <= r && matches(row[i as usize]) {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
    (mask, dirty)
}

/// Paint bucket: fill the area matching the clicked pixel with `color`.
pub fn bucket_fill(layer: &mut Surface, x: i32, y: i32, color: Px, s: FillSettings) -> Rect {
    let (mask, dirty) = fill_region(layer, x, y, s);
    if dirty.is_empty() {
        return dirty;
    }
    let w = dirty.w() as usize;
    let (mut m, mut row) = (vec![0u8; w], vec![TRANSPARENT; w]);
    for yy in dirty.y0..dirty.y1 {
        mask.read_row(dirty.x0, yy, &mut m);
        layer.read_row(dirty.x0, yy, &mut row);
        for i in 0..w {
            if m[i] != 0 {
                row[i] = blend(BlendMode::Normal, row[i], color, 255);
            }
        }
        layer.write_row(dirty.x0, yy, &row);
    }
    dirty
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Px = [0, 0, 0, 255];
    const WHITE: Px = [255, 255, 255, 255];

    fn white(w: u32, h: u32) -> Surface {
        Surface::from_vec(w, h, &vec![WHITE; (w * h) as usize])
    }

    #[test]
    fn hard_brush_paints_a_disc_and_reports_what_changed() {
        let mut s = white(100, 100);
        let brush = BrushSettings {
            width: 20.0,
            hardness: 1.0,
            antialias: false,
        };
        let mut st = Stroke::begin(&s, StrokeKind::Paint, BLACK, brush);
        let dirty = st.to(&mut s, 50.0, 50.0);
        assert_eq!(s.get(50, 50), BLACK);
        assert_eq!(s.get(58, 50), BLACK);
        assert_eq!(s.get(62, 50), WHITE);
        assert_eq!(s.get(58, 58), WHITE); // outside the circle's corner
        assert!(dirty.contains(41, 41) && dirty.contains(59, 59) && !dirty.contains(70, 50));
        let painted = s.to_vec().iter().filter(|p| **p == BLACK).count() as f32;
        assert!((painted - 314.0).abs() < 20.0, "{painted}");
    }

    #[test]
    fn a_stroke_is_continuous_between_points() {
        let mut s = white(200, 50);
        let mut st = Stroke::begin(
            &s,
            StrokeKind::Paint,
            BLACK,
            BrushSettings {
                width: 6.0,
                hardness: 1.0,
                antialias: true,
            },
        );
        st.to(&mut s, 10.0, 25.0);
        let dirty = st.to(&mut s, 190.0, 25.0);
        for x in 10..190 {
            assert_eq!(s.get(x, 25), BLACK, "gap at {x}");
        }
        assert!(dirty.x0 <= 12 && dirty.x1 >= 188);
        assert_eq!(s.get(100, 10), WHITE);
    }

    #[test]
    fn antialiased_edge_is_partly_covered() {
        let mut s = white(40, 40);
        let mut st = Stroke::begin(
            &s,
            StrokeKind::Paint,
            BLACK,
            BrushSettings {
                width: 10.0,
                hardness: 1.0,
                antialias: true,
            },
        );
        st.to(&mut s, 20.0, 20.0);
        let greys = s.to_vec().iter().filter(|p| p[0] > 0 && p[0] < 255).count();
        assert!(greys > 8, "{greys}");
        assert_eq!(s.get(20, 20), BLACK);
    }

    #[test]
    fn translucent_stroke_does_not_build_up_over_itself() {
        let mut s = white(100, 100);
        let half = [0, 0, 0, 128];
        let mut st = Stroke::begin(
            &s,
            StrokeKind::Paint,
            half,
            BrushSettings {
                width: 20.0,
                hardness: 1.0,
                antialias: false,
            },
        );
        for _ in 0..5 {
            st.to(&mut s, 30.0, 50.0);
            st.to(&mut s, 70.0, 50.0);
        }
        assert_eq!(s.get(50, 50), [127, 127, 127, 255]);
        // A second stroke does build on the first.
        let mut st = Stroke::begin(
            &s,
            StrokeKind::Paint,
            half,
            BrushSettings {
                width: 20.0,
                hardness: 1.0,
                antialias: false,
            },
        );
        st.to(&mut s, 50.0, 50.0);
        assert_eq!(s.get(50, 50)[0], 63);
    }

    #[test]
    fn eraser_removes_and_leaves_no_colour_behind() {
        let mut s = white(60, 60);
        let mut st = Stroke::begin(
            &s,
            StrokeKind::Erase,
            [0, 0, 0, 255],
            BrushSettings {
                width: 10.0,
                hardness: 1.0,
                antialias: false,
            },
        );
        st.to(&mut s, 30.0, 30.0);
        assert_eq!(s.get(30, 30), TRANSPARENT);
        assert_eq!(s.get(45, 30), WHITE);
        let mut st = Stroke::begin(
            &s,
            StrokeKind::Erase,
            [0, 0, 0, 128],
            BrushSettings {
                width: 10.0,
                hardness: 1.0,
                antialias: false,
            },
        );
        st.to(&mut s, 45.0, 30.0);
        assert_eq!(s.get(45, 30), [255, 255, 255, 127]);
    }

    #[test]
    fn soft_brush_fades_from_the_middle() {
        let mut s = white(80, 80);
        let mut st = Stroke::begin(
            &s,
            StrokeKind::Paint,
            BLACK,
            BrushSettings {
                width: 40.0,
                hardness: 0.0,
                antialias: true,
            },
        );
        st.to(&mut s, 40.0, 40.0);
        let (a, b, c) = (s.get(40, 40)[0], s.get(50, 40)[0], s.get(57, 40)[0]);
        assert!(a < b && b < c && c < 255, "{a} {b} {c}");
    }

    #[test]
    fn strokes_off_the_canvas_are_harmless() {
        let mut s = white(20, 20);
        let mut st = Stroke::begin(&s, StrokeKind::Paint, BLACK, BrushSettings::default());
        assert!(st.to(&mut s, -500.0, -500.0).is_empty());
        st.to(&mut s, 5000.0, 9000.0);
        st.to(&mut s, 10.0, 10.0);
    }

    /// A white image with a closed black box outline from (10,10) to (29,29).
    fn boxed() -> Surface {
        let mut s = white(40, 40);
        for i in 10..30 {
            for (x, y) in [(i, 10), (i, 29), (10, i), (29, i)] {
                s.set(x, y, BLACK);
            }
        }
        s
    }

    #[test]
    fn contiguous_fill_stays_inside_the_outline() {
        let mut s = boxed();
        let red = [255, 0, 0, 255];
        let dirty = bucket_fill(
            &mut s,
            20,
            20,
            red,
            FillSettings {
                tolerance: 0.1,
                contiguous: true,
            },
        );
        assert_eq!(dirty, Rect::new(11, 11, 29, 29));
        assert_eq!(s.get(11, 11), red);
        assert_eq!(s.get(28, 28), red);
        assert_eq!(s.get(10, 10), BLACK);
        assert_eq!(s.get(5, 5), WHITE);
        assert_eq!(s.to_vec().iter().filter(|p| **p == red).count(), 18 * 18);
    }

    #[test]
    fn global_fill_takes_every_matching_pixel() {
        let mut s = boxed();
        let red = [255, 0, 0, 255];
        bucket_fill(
            &mut s,
            20,
            20,
            red,
            FillSettings {
                tolerance: 0.1,
                contiguous: false,
            },
        );
        assert_eq!(s.get(5, 5), red);
        assert_eq!(s.get(10, 10), BLACK);
        assert_eq!(s.to_vec().iter().filter(|p| **p == WHITE).count(), 0);
    }

    #[test]
    fn tolerance_decides_what_counts_as_the_same_colour() {
        let mut v = vec![WHITE; 30 * 10];
        for y in 0..10 {
            for x in 10..20 {
                v[y * 30 + x] = [235, 235, 235, 255]; // nearly white
            }
            for x in 20..30 {
                v[y * 30 + x] = BLACK;
            }
        }
        let s = Surface::from_vec(30, 10, &v);
        let count = |tol: f32| {
            let (m, _) = fill_region(
                &s,
                0,
                0,
                FillSettings {
                    tolerance: tol,
                    contiguous: true,
                },
            );
            m.to_vec().iter().filter(|v| **v != 0).count()
        };
        assert_eq!(count(0.0), 100);
        assert_eq!(count(0.4), 200);
        assert_eq!(count(1.0), 300);
    }

    #[test]
    fn fill_winds_through_a_maze() {
        // A spiral corridor: every white pixel is reachable only the long way round.
        let mut s = white(21, 21);
        for i in 0..5 {
            let (a, b) = (2 * i + 1, 19 - 2 * i);
            if a >= b {
                break;
            }
            for t in a..=b {
                s.set(t, a, BLACK);
                s.set(b, t, BLACK);
                s.set(t, b, BLACK);
                if t > a + 2 {
                    s.set(a, t, BLACK);
                }
            }
        }
        let whites = s.to_vec().iter().filter(|p| **p == WHITE).count();
        let (m, _) = fill_region(
            &s,
            0,
            0,
            FillSettings {
                tolerance: 0.0,
                contiguous: true,
            },
        );
        let filled = m.to_vec().iter().filter(|v| **v != 0).count();
        // Everything the flood reaches is white, and it gets a long way in.
        assert!(filled > 21 * 4 && filled <= whites, "{filled} of {whites}");
        for (i, v) in m.to_vec().iter().enumerate() {
            if *v != 0 {
                assert_eq!(s.get(i as i32 % 21, i as i32 / 21), WHITE);
            }
        }
    }

    #[test]
    fn filling_transparent_areas_ignores_hidden_colour() {
        let mut s = Surface::new(10, 10);
        s.set(5, 5, [255, 0, 0, 255]);
        let (m, _) = fill_region(
            &s,
            0,
            0,
            FillSettings {
                tolerance: 0.0,
                contiguous: true,
            },
        );
        assert_eq!(m.to_vec().iter().filter(|v| **v != 0).count(), 99);
        assert!(fill_region(&s, -1, 3, FillSettings::default()).1.is_empty());
    }
}
