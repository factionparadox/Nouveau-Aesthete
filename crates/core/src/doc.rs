// SPDX-License-Identifier: GPL-3.0-or-later
//! The document: a canvas size and a stack of layers, bottom first.

use crate::adjust::Adjustment;
use crate::blend::{blend, BlendMode};
use crate::tiled::{Px, Rect, Surface, TRANSPARENT};
use rayon::prelude::*;

#[derive(Clone)]
pub enum LayerKind {
    /// Pixels.
    Raster(Surface),
    /// Changes the look of everything beneath it, without changing any pixels.
    Adjustment(Adjustment),
}

#[derive(Clone)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub opacity: u8,
    pub blend: BlendMode,
    pub kind: LayerKind,
}

impl Layer {
    pub fn surface(&self) -> Option<&Surface> {
        match &self.kind {
            LayerKind::Raster(s) => Some(s),
            LayerKind::Adjustment(_) => None,
        }
    }
    pub fn surface_mut(&mut self) -> Option<&mut Surface> {
        match &mut self.kind {
            LayerKind::Raster(s) => Some(s),
            LayerKind::Adjustment(_) => None,
        }
    }
    pub fn is_adjustment(&self) -> bool {
        matches!(self.kind, LayerKind::Adjustment(_))
    }
}

/// Cloning a document is cheap: layers share their tiles until one is edited.
#[derive(Clone)]
pub struct Document {
    w: u32,
    h: u32,
    pub layers: Vec<Layer>,
    /// Index into `layers` of the layer being worked on.
    pub active: usize,
    next_id: u64,
}

impl Document {
    /// A new image with one layer, "Background", filled with `fill`.
    pub fn new(w: u32, h: u32, fill: Px) -> Document {
        let mut d = Document {
            w,
            h,
            layers: vec![],
            active: 0,
            next_id: 1,
        };
        let mut s = Surface::new(w, h);
        if fill != TRANSPARENT {
            let row = vec![fill; w as usize];
            for y in 0..h as i32 {
                s.write_row(0, y, &row);
            }
        }
        d.push_layer("Background", LayerKind::Raster(s));
        d
    }

    /// An image whose single layer is this surface.
    pub fn from_surface(s: Surface) -> Document {
        let mut d = Document {
            w: s.width(),
            h: s.height(),
            layers: vec![],
            active: 0,
            next_id: 1,
        };
        d.push_layer("Background", LayerKind::Raster(s));
        d
    }

    /// An image with no layers yet, for file loaders.
    pub fn empty(w: u32, h: u32) -> Document {
        Document {
            w,
            h,
            layers: vec![],
            active: 0,
            next_id: 1,
        }
    }

    pub fn width(&self) -> u32 {
        self.w
    }
    pub fn height(&self) -> u32 {
        self.h
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w as i32, self.h as i32)
    }

    fn new_layer(&mut self, name: &str, kind: LayerKind) -> Layer {
        let id = self.next_id;
        self.next_id += 1;
        Layer {
            id,
            name: name.to_string(),
            visible: true,
            opacity: 255,
            blend: BlendMode::Normal,
            kind,
        }
    }

    /// Add a layer on top of the stack (file loaders, new documents).
    pub fn push_layer(&mut self, name: &str, kind: LayerKind) -> &mut Layer {
        let l = self.new_layer(name, kind);
        self.layers.push(l);
        self.active = self.layers.len() - 1;
        self.layers.last_mut().unwrap()
    }

    fn numbered(&self, stem: &str) -> String {
        let mut n = self.layers.len() + 1;
        loop {
            let name = format!("{stem} {n}");
            if !self.layers.iter().any(|l| l.name == name) {
                return name;
            }
            n += 1;
        }
    }

    /// Add an empty layer just above the active one and make it active.
    pub fn add_layer(&mut self) {
        let name = self.numbered("Layer");
        let l = self.new_layer(&name, LayerKind::Raster(Surface::new(self.w, self.h)));
        self.insert_above_active(l);
    }

    /// Add an adjustment layer just above the active one and make it active.
    pub fn add_adjustment_layer(&mut self, a: Adjustment) {
        let l = self.new_layer(a.name(), LayerKind::Adjustment(a));
        self.insert_above_active(l);
    }

    fn insert_above_active(&mut self, l: Layer) {
        let at = (self.active + 1).min(self.layers.len());
        self.layers.insert(at, l);
        self.active = at;
    }

    pub fn duplicate_active(&mut self) {
        let mut l = self.layers[self.active].clone();
        l.id = self.next_id;
        self.next_id += 1;
        l.name = format!("{} copy", l.name);
        self.insert_above_active(l);
    }

    /// Delete the active layer. The last layer can't be deleted.
    pub fn delete_active(&mut self) -> bool {
        if self.layers.len() <= 1 {
            return false;
        }
        self.layers.remove(self.active);
        self.active = self.active.min(self.layers.len() - 1);
        true
    }

    /// Move the active layer up (+1) or down (-1) the stack.
    pub fn move_active(&mut self, by: i32) -> bool {
        let to = self.active as i32 + by;
        if to < 0 || to >= self.layers.len() as i32 {
            return false;
        }
        self.layers.swap(self.active, to as usize);
        self.active = to as usize;
        true
    }

    /// Merge the active layer into the one beneath it.
    ///
    /// A raster layer is blended down with its blend mode and opacity. An
    /// adjustment layer is applied to the layer beneath for good. Returns
    /// false if there is nothing beneath, or the layer beneath is an
    /// adjustment layer (there are no pixels there to merge into).
    pub fn merge_down(&mut self) -> bool {
        if self.active == 0 || self.layers[self.active - 1].is_adjustment() {
            return false;
        }
        let top = self.layers.remove(self.active);
        self.active -= 1;
        let (w, h) = (self.w as usize, self.h as i32);
        let below = self.layers[self.active].surface_mut().unwrap();
        let mut row = vec![TRANSPARENT; w];
        match &top.kind {
            LayerKind::Raster(s) => {
                let mut src = vec![TRANSPARENT; w];
                for y in 0..h {
                    if !s.has_tiles_in(Rect::new(0, y, w as i32, y + 1)) {
                        continue;
                    }
                    below.read_row(0, y, &mut row);
                    s.read_row(0, y, &mut src);
                    for (d, s) in row.iter_mut().zip(&src) {
                        *d = blend(top.blend, *d, *s, top.opacity);
                    }
                    below.write_row(0, y, &row);
                }
            }
            LayerKind::Adjustment(a) => {
                for y in 0..h {
                    if !below.has_tiles_in(Rect::new(0, y, w as i32, y + 1)) {
                        continue;
                    }
                    below.read_row(0, y, &mut row);
                    adjust_row(a, top.opacity, &mut row);
                    below.write_row(0, y, &row);
                }
            }
        }
        true
    }

    /// Replace all layers with one holding the finished picture.
    pub fn flatten(&mut self) {
        let px = self.composite(self.bounds());
        let s = Surface::from_vec(self.w, self.h, &px);
        self.layers.clear();
        self.push_layer("Background", LayerKind::Raster(s));
    }

    /// Apply an adjustment to the active layer's pixels for good. False on an adjustment layer.
    pub fn apply_adjustment(&mut self, a: &Adjustment) -> bool {
        let (w, h) = (self.w as usize, self.h as i32);
        let Some(s) = self.layers[self.active].surface_mut() else {
            return false;
        };
        let mut row = vec![TRANSPARENT; w];
        for y in 0..h {
            if !s.has_tiles_in(Rect::new(0, y, w as i32, y + 1)) {
                continue;
            }
            s.read_row(0, y, &mut row);
            a.apply(&mut row);
            s.write_row(0, y, &row);
        }
        true
    }

    /// The finished picture for this rectangle, row-major, straight alpha.
    pub fn composite(&self, r: Rect) -> Vec<Px> {
        let r = r.intersect(self.bounds());
        let w = r.w() as usize;
        let mut out = vec![TRANSPARENT; w * r.h() as usize];
        if w == 0 {
            return out;
        }
        out.par_chunks_mut(w).enumerate().for_each(|(i, row)| {
            let y = r.y0 + i as i32;
            let mut src = vec![TRANSPARENT; w];
            for l in self.layers.iter().filter(|l| l.visible && l.opacity > 0) {
                match &l.kind {
                    LayerKind::Raster(s) => {
                        if !s.has_tiles_in(Rect::new(r.x0, y, r.x1, y + 1)) {
                            continue;
                        }
                        s.read_row(r.x0, y, &mut src);
                        for (d, s) in row.iter_mut().zip(&src) {
                            *d = blend(l.blend, *d, *s, l.opacity);
                        }
                    }
                    LayerKind::Adjustment(a) => adjust_row(a, l.opacity, row),
                }
            }
        });
        out
    }

    /// Mirror the whole image left to right.
    pub fn flip_horizontal(&mut self) {
        self.remap(self.w, self.h, |x, y, w, _| (w - 1 - x, y));
    }
    /// Mirror the whole image top to bottom.
    pub fn flip_vertical(&mut self) {
        self.remap(self.w, self.h, |x, y, _, h| (x, h - 1 - y));
    }
    /// Turn the whole image a quarter turn clockwise.
    pub fn rotate_cw(&mut self) {
        self.remap(self.h, self.w, |x, y, _, h| (y, h - 1 - x));
    }
    /// Turn the whole image a quarter turn anticlockwise.
    pub fn rotate_ccw(&mut self) {
        self.remap(self.h, self.w, |x, y, w, _| (w - 1 - y, x));
    }
    /// Turn the whole image upside down.
    pub fn rotate_180(&mut self) {
        self.remap(self.w, self.h, |x, y, w, h| (w - 1 - x, h - 1 - y));
    }

    /// Rebuild every raster layer at size nw×nh, where new pixel (x, y) takes
    /// old pixel `from(x, y, old_w, old_h)`.
    fn remap(&mut self, nw: u32, nh: u32, from: impl Fn(i32, i32, i32, i32) -> (i32, i32) + Sync) {
        let (ow, oh) = (self.w as i32, self.h as i32);
        for l in &mut self.layers {
            if let LayerKind::Raster(s) = &mut l.kind {
                let old = s.to_vec();
                let mut new = vec![TRANSPARENT; (nw * nh) as usize];
                new.par_chunks_mut(nw as usize)
                    .enumerate()
                    .for_each(|(y, row)| {
                        for (x, p) in row.iter_mut().enumerate() {
                            let (sx, sy) = from(x as i32, y as i32, ow, oh);
                            *p = old[(sy * ow + sx) as usize];
                        }
                    });
                *s = Surface::from_vec(nw, nh, &new);
            }
        }
        self.w = nw;
        self.h = nh;
    }

    /// Memory held by pixel tiles, counting tiles shared between layers once each… roughly.
    pub fn tile_count(&self) -> usize {
        self.layers
            .iter()
            .filter_map(|l| l.surface())
            .map(|s| s.tile_count())
            .sum()
    }
}

/// An adjustment layer at this opacity, over one row of the picture so far.
fn adjust_row(a: &Adjustment, opacity: u8, row: &mut [Px]) {
    if opacity == 255 {
        a.apply(row);
        return;
    }
    let before = row.to_vec();
    a.apply(row);
    let o = opacity as u32;
    for (p, b) in row.iter_mut().zip(&before) {
        for c in 0..3 {
            p[c] = ((p[c] as u32 * o + b[c] as u32 * (255 - o) + 127) / 255) as u8;
        }
    }
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Document({}x{}, {} layers)",
            self.w,
            self.h,
            self.layers.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Px = [255, 255, 255, 255];
    const RED: Px = [255, 0, 0, 255];

    fn paint(d: &mut Document, r: Rect, c: Px) {
        let s = d.layers[d.active].surface_mut().unwrap();
        for y in r.y0..r.y1 {
            s.write_row(r.x0, y, &vec![c; r.w() as usize]);
        }
    }

    #[test]
    fn new_document() {
        let d = Document::new(300, 200, WHITE);
        assert_eq!((d.width(), d.height(), d.layers.len()), (300, 200, 1));
        assert_eq!(d.layers[0].name, "Background");
        let px = d.composite(d.bounds());
        assert!(px.iter().all(|p| *p == WHITE));
    }

    #[test]
    fn layers_composite_in_order_with_opacity_blend_and_visibility() {
        let mut d = Document::new(20, 20, WHITE);
        d.add_layer();
        assert_eq!((d.active, d.layers[1].name.as_str()), (1, "Layer 2"));
        paint(&mut d, Rect::new(0, 0, 10, 20), RED);
        let at = |d: &Document, x: i32| d.composite(Rect::new(x, 5, x + 1, 6))[0];
        assert_eq!((at(&d, 3), at(&d, 15)), (RED, WHITE));
        d.layers[1].opacity = 128;
        assert_eq!(at(&d, 3), [255, 127, 127, 255]);
        d.layers[1].opacity = 255;
        d.layers[1].blend = BlendMode::Difference;
        assert_eq!(at(&d, 3), [0, 255, 255, 255]);
        d.layers[1].visible = false;
        assert_eq!(at(&d, 3), WHITE);
    }

    #[test]
    fn composite_of_part_matches_the_whole() {
        let mut d = Document::new(300, 260, [10, 20, 30, 255]);
        d.add_layer();
        paint(&mut d, Rect::new(100, 100, 200, 180), [200, 0, 90, 140]);
        d.add_adjustment_layer(Adjustment::Invert);
        let whole = d.composite(d.bounds());
        let r = Rect::new(90, 95, 210, 190);
        let part = d.composite(r);
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                assert_eq!(
                    part[((y - r.y0) * r.w() + x - r.x0) as usize],
                    whole[(y * 300 + x) as usize]
                );
            }
        }
    }

    #[test]
    fn adjustment_layer_changes_the_picture_but_not_the_pixels() {
        let mut d = Document::new(10, 10, [10, 20, 30, 255]);
        d.add_adjustment_layer(Adjustment::Invert);
        assert_eq!(d.composite(d.bounds())[0], [245, 235, 225, 255]);
        assert_eq!(d.layers[0].surface().unwrap().get(0, 0), [10, 20, 30, 255]);
        // Only what is beneath is affected.
        d.add_layer();
        paint(&mut d, Rect::new(0, 0, 5, 10), RED);
        assert_eq!(d.composite(d.bounds())[0], RED);
        // Half strength, and off.
        d.layers[1].opacity = 128;
        assert_eq!(d.composite(Rect::new(7, 0, 8, 1))[0], [128, 128, 128, 255]);
        d.layers[1].visible = false;
        assert_eq!(d.composite(Rect::new(7, 0, 8, 1))[0], [10, 20, 30, 255]);
    }

    #[test]
    fn merging_and_flattening_keep_the_picture() {
        let mut d = Document::new(40, 40, [90, 120, 30, 255]);
        d.add_layer();
        paint(&mut d, Rect::new(5, 5, 30, 30), [200, 10, 10, 180]);
        d.layers[1].blend = BlendMode::Multiply;
        d.layers[1].opacity = 200;
        d.add_adjustment_layer(Adjustment::BrightnessContrast {
            brightness: 10,
            contrast: 20,
        });
        let before = d.composite(d.bounds());

        let mut m = d.clone();
        m.active = 1;
        assert!(m.merge_down());
        assert_eq!((m.layers.len(), m.active), (2, 0));
        assert_eq!(m.composite(m.bounds()), before);
        m.active = 1;
        assert!(m.merge_down()); // adjustment into pixels
        assert_eq!(m.layers.len(), 1);
        assert_eq!(m.composite(m.bounds()), before);
        assert!(!m.merge_down()); // nothing beneath

        let mut f = d.clone();
        f.flatten();
        assert_eq!(f.layers.len(), 1);
        assert_eq!(f.composite(f.bounds()), before);
        // The original, which shared tiles with both, is untouched.
        assert_eq!(d.composite(d.bounds()), before);
        assert_eq!(d.layers.len(), 3);
    }

    #[test]
    fn cannot_merge_into_an_adjustment_layer() {
        let mut d = Document::new(8, 8, WHITE);
        d.add_adjustment_layer(Adjustment::Invert);
        d.add_layer();
        assert!(!d.merge_down());
        assert_eq!(d.layers.len(), 3);
    }

    #[test]
    fn layer_housekeeping() {
        let mut d = Document::new(8, 8, WHITE);
        assert!(!d.delete_active()); // never the last layer
        d.add_layer();
        d.duplicate_active();
        assert_eq!(
            d.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["Background", "Layer 2", "Layer 2 copy"]
        );
        let ids: std::collections::HashSet<u64> = d.layers.iter().map(|l| l.id).collect();
        assert_eq!(ids.len(), 3);
        assert!(!d.move_active(1));
        assert!(d.move_active(-1));
        assert_eq!((d.active, d.layers[1].name.as_str()), (1, "Layer 2 copy"));
        assert!(d.delete_active());
        assert_eq!((d.layers.len(), d.active), (2, 1));
    }

    #[test]
    fn flips_and_rotations() {
        let mut d = Document::new(3, 2, TRANSPARENT);
        let s = d.layers[0].surface_mut().unwrap();
        // a b c
        // d e f
        let v: Vec<Px> = (1..=6).map(|i| [i, 0, 0, 255]).collect();
        *s = Surface::from_vec(3, 2, &v);
        let ids = |d: &Document| {
            d.layers[0]
                .surface()
                .unwrap()
                .to_vec()
                .iter()
                .map(|p| p[0])
                .collect::<Vec<_>>()
        };
        let mut f = d.clone();
        f.flip_horizontal();
        assert_eq!(ids(&f), [3, 2, 1, 6, 5, 4]);
        let mut f = d.clone();
        f.flip_vertical();
        assert_eq!(ids(&f), [4, 5, 6, 1, 2, 3]);
        let mut f = d.clone();
        f.rotate_cw();
        assert_eq!((f.width(), f.height()), (2, 3));
        assert_eq!(ids(&f), [4, 1, 5, 2, 6, 3]);
        f.rotate_ccw();
        assert_eq!(ids(&f), [1, 2, 3, 4, 5, 6]);
        f.rotate_180();
        assert_eq!(ids(&f), [6, 5, 4, 3, 2, 1]);
    }
}
