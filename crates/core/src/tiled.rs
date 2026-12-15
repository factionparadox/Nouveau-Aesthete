// SPDX-License-Identifier: GPL-3.0-or-later
//! Images stored as shared, copy-on-write tiles.
//!
//! A snapshot of an image costs one pointer per tile, and editing a snapshot
//! copies only the tiles that change. That is what makes unlimited history
//! cheap: every history step is a whole document, sharing almost everything
//! with its neighbours. Tiles that were never drawn on take no memory.

use std::sync::Arc;

/// Straight (not premultiplied) RGBA, 8 bits a channel.
pub type Px = [u8; 4];
pub const TRANSPARENT: Px = [0, 0, 0, 0];
pub const TILE: i32 = 128;
const N: usize = (TILE * TILE) as usize;

/// Half-open pixel rectangle: x0 <= x < x1, y0 <= y < y1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Rect {
    pub fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Rect { x0, y0, x1, y1 }
    }
    pub fn empty() -> Self {
        Rect::default()
    }
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
    pub fn w(&self) -> i32 {
        (self.x1 - self.x0).max(0)
    }
    pub fn h(&self) -> i32 {
        (self.y1 - self.y0).max(0)
    }
    pub fn intersect(&self, o: Rect) -> Rect {
        let r = Rect::new(
            self.x0.max(o.x0),
            self.y0.max(o.y0),
            self.x1.min(o.x1),
            self.y1.min(o.y1),
        );
        if r.is_empty() {
            Rect::empty()
        } else {
            r
        }
    }
    pub fn union(&self, o: Rect) -> Rect {
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return *self;
        }
        Rect::new(
            self.x0.min(o.x0),
            self.y0.min(o.y0),
            self.x1.max(o.x1),
            self.y1.max(o.y1),
        )
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

/// A w×h grid of `T`, stored in shared tiles. Missing tiles read as `T::default()`.
#[derive(Clone)]
pub struct Tiled<T: Copy + Default + PartialEq + Send + Sync> {
    w: i32,
    h: i32,
    tw: i32,
    tiles: Vec<Option<Arc<[T]>>>,
}

pub type Surface = Tiled<Px>;
pub type Mask = Tiled<u8>;

impl<T: Copy + Default + PartialEq + Send + Sync> Tiled<T> {
    pub fn new(w: u32, h: u32) -> Self {
        let (w, h) = (w as i32, h as i32);
        let tw = (w + TILE - 1) / TILE;
        let th = (h + TILE - 1) / TILE;
        Tiled {
            w,
            h,
            tw,
            tiles: vec![None; (tw * th) as usize],
        }
    }
    pub fn width(&self) -> u32 {
        self.w as u32
    }
    pub fn height(&self) -> u32 {
        self.h as u32
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }
    pub fn get(&self, x: i32, y: i32) -> T {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return T::default();
        }
        match &self.tiles[((y / TILE) * self.tw + x / TILE) as usize] {
            Some(t) => t[((y % TILE) * TILE + x % TILE) as usize],
            None => T::default(),
        }
    }
    fn tile_mut(&mut self, tx: i32, ty: i32) -> &mut [T] {
        let slot = &mut self.tiles[(ty * self.tw + tx) as usize];
        if slot.is_none() {
            *slot = Some(Arc::from(vec![T::default(); N]));
        }
        let arc = slot.as_mut().unwrap();
        if Arc::get_mut(arc).is_none() {
            *arc = Arc::from(arc.to_vec()); // shared with a snapshot: copy this tile only
        }
        Arc::get_mut(arc).unwrap()
    }
    pub fn set(&mut self, x: i32, y: i32, v: T) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        self.tile_mut(x / TILE, y / TILE)[((y % TILE) * TILE + x % TILE) as usize] = v;
    }
    /// Copy the part of row `y` from `x0` into `out` (out.len() pixels). Outside reads as default.
    pub fn read_row(&self, x0: i32, y: i32, out: &mut [T]) {
        let x1 = x0 + out.len() as i32;
        if y < 0 || y >= self.h {
            out.fill(T::default());
            return;
        }
        let mut x = x0;
        while x < x1 {
            if x < 0 || x >= self.w {
                let end = if x < 0 { x1.min(0) } else { x1 };
                out[(x - x0) as usize..(end - x0) as usize].fill(T::default());
                x = end;
                continue;
            }
            let end = ((x / TILE + 1) * TILE).min(x1).min(self.w);
            let dst = &mut out[(x - x0) as usize..(end - x0) as usize];
            match &self.tiles[((y / TILE) * self.tw + x / TILE) as usize] {
                Some(t) => {
                    let o = ((y % TILE) * TILE + x % TILE) as usize;
                    dst.copy_from_slice(&t[o..o + dst.len()]);
                }
                None => dst.fill(T::default()),
            }
            x = end;
        }
    }
    /// Write `src` into row `y` starting at `x0`, clipped to the image.
    pub fn write_row(&mut self, x0: i32, y: i32, src: &[T]) {
        if y < 0 || y >= self.h {
            return;
        }
        let x1 = (x0 + src.len() as i32).min(self.w);
        let mut x = x0.max(0);
        while x < x1 {
            let end = ((x / TILE + 1) * TILE).min(x1);
            let s = &src[(x - x0) as usize..(end - x0) as usize];
            let o = ((y % TILE) * TILE + x % TILE) as usize;
            // Don't create a tile just to hold defaults.
            let exists = self.tiles[((y / TILE) * self.tw + x / TILE) as usize].is_some();
            if exists || s.iter().any(|v| *v != T::default()) {
                self.tile_mut(x / TILE, y / TILE)[o..o + s.len()].copy_from_slice(s);
            }
            x = end;
        }
    }
    /// Whether any tile overlapping this rectangle holds data.
    pub fn has_tiles_in(&self, r: Rect) -> bool {
        let r = r.intersect(self.bounds());
        if r.is_empty() {
            return false;
        }
        for ty in r.y0 / TILE..=(r.y1 - 1) / TILE {
            for tx in r.x0 / TILE..=(r.x1 - 1) / TILE {
                if self.tiles[(ty * self.tw + tx) as usize].is_some() {
                    return true;
                }
            }
        }
        false
    }
    /// The whole image as one flat row-major vector.
    pub fn to_vec(&self) -> Vec<T> {
        let mut v = vec![T::default(); (self.w * self.h) as usize];
        if self.w > 0 {
            for (y, row) in v.chunks_mut(self.w as usize).enumerate() {
                self.read_row(0, y as i32, row);
            }
        }
        v
    }
    pub fn from_vec(w: u32, h: u32, data: &[T]) -> Self {
        assert_eq!(data.len(), (w * h) as usize);
        let mut s = Self::new(w, h);
        if w > 0 {
            for (y, row) in data.chunks(w as usize).enumerate() {
                s.write_row(0, y as i32, row);
            }
        }
        s
    }
    /// How many tiles hold data (for tests and memory reporting).
    pub fn tile_count(&self) -> usize {
        self.tiles.iter().filter(|t| t.is_some()).count()
    }
    /// How many tiles are the very same memory as in `other`.
    pub fn shared_tiles(&self, other: &Self) -> usize {
        self.tiles
            .iter()
            .zip(&other.tiles)
            .filter(|(a, b)| matches!((a, b), (Some(a), Some(b)) if Arc::ptr_eq(a, b)))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_image_uses_no_tiles_and_reads_transparent() {
        let s = Surface::new(1000, 700);
        assert_eq!(s.tile_count(), 0);
        assert_eq!(s.get(999, 699), TRANSPARENT);
        assert_eq!(s.get(-1, 5), TRANSPARENT);
        assert_eq!(s.get(1000, 5), TRANSPARENT);
    }

    #[test]
    fn rows_round_trip_across_tile_edges_and_clip() {
        let mut s = Surface::new(300, 200);
        let row: Vec<Px> = (0..320)
            .map(|i| [i as u8, (i >> 8) as u8, 7, 255])
            .collect();
        s.write_row(-10, 130, &row);
        let mut back = vec![[9; 4]; 320];
        s.read_row(-10, 130, &mut back);
        assert_eq!(&back[..10], &[TRANSPARENT; 10]);
        assert_eq!(&back[10..310], &row[10..310]);
        assert_eq!(&back[310..], &[TRANSPARENT; 10]);
        assert_eq!(s.get(0, 130), row[10]);
        assert_eq!(s.get(299, 130), row[309]);
    }

    #[test]
    fn snapshots_share_tiles_until_edited() {
        let mut a = Surface::new(512, 512);
        for y in 0..512 {
            a.write_row(0, y, &vec![[1, 2, 3, 255]; 512]);
        }
        let snap = a.clone();
        assert_eq!(a.shared_tiles(&snap), 16);
        a.set(5, 5, [9, 9, 9, 255]);
        assert_eq!(a.shared_tiles(&snap), 15);
        assert_eq!(snap.get(5, 5), [1, 2, 3, 255]);
        assert_eq!(a.get(5, 5), [9, 9, 9, 255]);
    }

    #[test]
    fn writing_transparent_does_not_allocate() {
        let mut s = Surface::new(256, 256);
        s.write_row(0, 0, &[TRANSPARENT; 256]);
        assert_eq!(s.tile_count(), 0);
    }

    #[test]
    fn vec_round_trip() {
        let data: Vec<Px> = (0..150 * 131)
            .map(|i| [(i % 251) as u8, (i % 13) as u8, 0, 255])
            .collect();
        let s = Surface::from_vec(150, 131, &data);
        assert_eq!(s.to_vec(), data);
    }
}
