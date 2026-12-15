// SPDX-License-Identifier: GPL-3.0-or-later
//! Layer blend modes, composited with straight alpha as in the W3C
//! Compositing and Blending specification:
//!
//!   co = (1-ab)·as·Cs + (1-as)·ab·Cb + as·ab·B(Cb, Cs)      ao = as + ab - as·ab

use crate::tiled::Px;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Additive,
    ColorBurn,
    ColorDodge,
    Reflect,
    Glow,
    Overlay,
    Difference,
    Negation,
    Lighten,
    Darken,
    Screen,
    Xor,
}

impl BlendMode {
    pub const ALL: [BlendMode; 14] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Additive,
        BlendMode::ColorBurn,
        BlendMode::ColorDodge,
        BlendMode::Reflect,
        BlendMode::Glow,
        BlendMode::Overlay,
        BlendMode::Difference,
        BlendMode::Negation,
        BlendMode::Lighten,
        BlendMode::Darken,
        BlendMode::Screen,
        BlendMode::Xor,
    ];
    pub fn name(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Additive => "Additive",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::Reflect => "Reflect",
            BlendMode::Glow => "Glow",
            BlendMode::Overlay => "Overlay",
            BlendMode::Difference => "Difference",
            BlendMode::Negation => "Negation",
            BlendMode::Lighten => "Lighten",
            BlendMode::Darken => "Darken",
            BlendMode::Screen => "Screen",
            BlendMode::Xor => "Xor",
        }
    }
    /// Stable identifier used in files.
    pub fn id(self) -> &'static str {
        match self {
            BlendMode::Normal => "normal",
            BlendMode::Multiply => "multiply",
            BlendMode::Additive => "additive",
            BlendMode::ColorBurn => "color-burn",
            BlendMode::ColorDodge => "color-dodge",
            BlendMode::Reflect => "reflect",
            BlendMode::Glow => "glow",
            BlendMode::Overlay => "overlay",
            BlendMode::Difference => "difference",
            BlendMode::Negation => "negation",
            BlendMode::Lighten => "lighten",
            BlendMode::Darken => "darken",
            BlendMode::Screen => "screen",
            BlendMode::Xor => "xor",
        }
    }
    pub fn from_id(s: &str) -> Option<BlendMode> {
        BlendMode::ALL.into_iter().find(|m| m.id() == s)
    }

    /// B(Cb, Cs): backdrop and source channel, each 0..=255, result 0..=255.
    #[inline]
    fn mix(self, b: u32, s: u32) -> u32 {
        match self {
            BlendMode::Normal => s,
            BlendMode::Multiply => (b * s + 127) / 255,
            BlendMode::Additive => (b + s).min(255),
            BlendMode::ColorBurn => {
                if s == 0 {
                    0
                } else {
                    255 - (((255 - b) * 255) / s).min(255)
                }
            }
            BlendMode::ColorDodge => {
                if s == 255 {
                    255
                } else {
                    ((b * 255) / (255 - s)).min(255)
                }
            }
            BlendMode::Reflect => {
                if s == 255 {
                    255
                } else {
                    ((b * b) / (255 - s)).min(255)
                }
            }
            BlendMode::Glow => {
                if b == 255 {
                    255
                } else {
                    ((s * s) / (255 - b)).min(255)
                }
            }
            BlendMode::Overlay => {
                if b < 128 {
                    (2 * b * s + 127) / 255
                } else {
                    255 - (2 * (255 - b) * (255 - s) + 127) / 255
                }
            }
            BlendMode::Difference => b.abs_diff(s),
            BlendMode::Negation => 255 - (255i32 - b as i32 - s as i32).unsigned_abs(),
            BlendMode::Lighten => b.max(s),
            BlendMode::Darken => b.min(s),
            BlendMode::Screen => b + s - (b * s + 127) / 255,
            BlendMode::Xor => b ^ s,
        }
    }
}

/// Composite `src` (at `opacity` 0..=255) over `dst` with this blend mode.
#[inline]
pub fn blend(mode: BlendMode, dst: Px, src: Px, opacity: u8) -> Px {
    let sa = (src[3] as u32 * opacity as u32 + 127) / 255;
    if sa == 0 {
        return dst;
    }
    let da = dst[3] as u32;
    if da == 0 {
        return [src[0], src[1], src[2], sa as u8];
    }
    if mode == BlendMode::Normal && sa == 255 {
        return [src[0], src[1], src[2], 255];
    }
    // Weights out of 255*255.
    let both = sa * da;
    let only_s = sa * (255 - da);
    let only_d = da * (255 - sa);
    let ao = both + only_s + only_d; // = (sa + da - sa*da/255) * 255
    let mut out = [0u8; 4];
    for c in 0..3 {
        let (b, s) = (dst[c] as u32, src[c] as u32);
        let v = only_s * s + only_d * b + both * mode.mix(b, s);
        out[c] = ((v + ao / 2) / ao) as u8;
    }
    out[3] = ((ao + 127) / 255) as u8;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_normal_replaces() {
        assert_eq!(
            blend(
                BlendMode::Normal,
                [10, 20, 30, 255],
                [200, 100, 50, 255],
                255
            ),
            [200, 100, 50, 255]
        );
    }

    #[test]
    fn transparent_source_changes_nothing() {
        for m in BlendMode::ALL {
            assert_eq!(
                blend(m, [10, 20, 30, 200], [200, 100, 50, 0], 255),
                [10, 20, 30, 200]
            );
            assert_eq!(
                blend(m, [10, 20, 30, 200], [200, 100, 50, 255], 0),
                [10, 20, 30, 200]
            );
        }
    }

    #[test]
    fn onto_transparent_gives_source_in_every_mode() {
        for m in BlendMode::ALL {
            assert_eq!(
                blend(m, [0, 0, 0, 0], [200, 100, 50, 255], 128),
                [200, 100, 50, 128],
                "{m:?}"
            );
        }
    }

    #[test]
    fn half_opacity_normal_is_the_midpoint() {
        assert_eq!(
            blend(BlendMode::Normal, [0, 0, 0, 255], [255, 255, 255, 255], 128),
            [128, 128, 128, 255]
        );
        // Half-covering half-covered: alpha 0.5 + 0.5 - 0.25
        let p = blend(BlendMode::Normal, [0, 0, 0, 128], [255, 255, 255, 128], 255);
        assert_eq!(p[3], 192);
        assert!((p[0] as i32 - 170).abs() <= 1, "{p:?}"); // 0.5 / 0.75 of white
    }

    #[test]
    fn opaque_mode_formulas() {
        let b = [100, 200, 50, 255];
        let s = [200, 100, 255, 255];
        let f = |m| blend(m, b, s, 255);
        assert_eq!(f(BlendMode::Multiply), [78, 78, 50, 255]);
        assert_eq!(f(BlendMode::Additive), [255, 255, 255, 255]);
        assert_eq!(f(BlendMode::Screen), [222, 222, 255, 255]);
        assert_eq!(f(BlendMode::Difference), [100, 100, 205, 255]);
        assert_eq!(f(BlendMode::Lighten), [200, 200, 255, 255]);
        assert_eq!(f(BlendMode::Darken), [100, 100, 50, 255]);
        assert_eq!(f(BlendMode::Xor), [100 ^ 200, 200 ^ 100, 50 ^ 255, 255]);
        assert_eq!(f(BlendMode::Negation), [255 - 45, 255 - 45, 255 - 50, 255]);
        assert_eq!(f(BlendMode::ColorDodge), [255, 255, 255, 255]);
        assert_eq!(
            blend(BlendMode::ColorBurn, b, [0, 255, 128, 255], 255),
            [0, 200, 0, 255]
        );
        assert_eq!(
            blend(
                BlendMode::Overlay,
                [64, 192, 128, 255],
                [128, 128, 128, 255],
                255
            ),
            [64, 192, 128, 255]
        );
    }

    #[test]
    fn ids_round_trip() {
        for m in BlendMode::ALL {
            assert_eq!(BlendMode::from_id(m.id()), Some(m));
        }
    }
}
