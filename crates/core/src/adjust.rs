// SPDX-License-Identifier: GPL-3.0-or-later
//! Colour adjustments. Each one is a pure function of a pixel, so the same
//! adjustment can be applied to a layer for good, or sit in the layer stack
//! as an adjustment layer that can be changed or switched off later.

use crate::tiled::Px;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Adjustment {
    /// brightness and contrast, each -100..=100
    BrightnessContrast {
        brightness: i32,
        contrast: i32,
    },
    /// hue shift in degrees -180..=180; saturation 0..=200 (100 leaves it alone); lightness -100..=100
    HueSaturation {
        hue: i32,
        saturation: i32,
        lightness: i32,
    },
    Invert,
    BlackAndWhite,
    Sepia,
}

impl Adjustment {
    /// One of each, with settings that change nothing, for menus.
    pub const KINDS: [Adjustment; 5] = [
        Adjustment::BrightnessContrast {
            brightness: 0,
            contrast: 0,
        },
        Adjustment::HueSaturation {
            hue: 0,
            saturation: 100,
            lightness: 0,
        },
        Adjustment::Invert,
        Adjustment::BlackAndWhite,
        Adjustment::Sepia,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            Adjustment::BrightnessContrast { .. } => "Brightness / Contrast",
            Adjustment::HueSaturation { .. } => "Hue / Saturation",
            Adjustment::Invert => "Invert Colors",
            Adjustment::BlackAndWhite => "Black and White",
            Adjustment::Sepia => "Sepia",
        }
    }

    pub fn has_settings(&self) -> bool {
        matches!(
            self,
            Adjustment::BrightnessContrast { .. } | Adjustment::HueSaturation { .. }
        )
    }

    /// Text form used in files, e.g. "brightness-contrast:10,-20".
    pub fn to_text(&self) -> String {
        match *self {
            Adjustment::BrightnessContrast {
                brightness,
                contrast,
            } => {
                format!("brightness-contrast:{brightness},{contrast}")
            }
            Adjustment::HueSaturation {
                hue,
                saturation,
                lightness,
            } => {
                format!("hue-saturation:{hue},{saturation},{lightness}")
            }
            Adjustment::Invert => "invert".into(),
            Adjustment::BlackAndWhite => "black-and-white".into(),
            Adjustment::Sepia => "sepia".into(),
        }
    }

    pub fn from_text(s: &str) -> Option<Adjustment> {
        let (kind, rest) = s.split_once(':').unwrap_or((s, ""));
        let n: Vec<i32> = rest
            .split(',')
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        match (kind, n.as_slice()) {
            ("brightness-contrast", [b, c]) => Some(Adjustment::BrightnessContrast {
                brightness: (*b).clamp(-100, 100),
                contrast: (*c).clamp(-100, 100),
            }),
            ("hue-saturation", [h, s, l]) => Some(Adjustment::HueSaturation {
                hue: (*h).clamp(-180, 180),
                saturation: (*s).clamp(0, 200),
                lightness: (*l).clamp(-100, 100),
            }),
            ("invert", []) => Some(Adjustment::Invert),
            ("black-and-white", []) => Some(Adjustment::BlackAndWhite),
            ("sepia", []) => Some(Adjustment::Sepia),
            _ => None,
        }
    }

    /// Whether this would leave every pixel as it is.
    pub fn is_identity(&self) -> bool {
        matches!(
            self,
            Adjustment::BrightnessContrast {
                brightness: 0,
                contrast: 0
            } | Adjustment::HueSaturation {
                hue: 0,
                saturation: 100,
                lightness: 0
            }
        )
    }

    /// Adjust the colours of these pixels in place. Alpha is never changed.
    pub fn apply(&self, px: &mut [Px]) {
        match *self {
            Adjustment::BrightnessContrast {
                brightness,
                contrast,
            } => {
                // Contrast pivots on mid grey; the factor runs from 0 (flat grey) through 1 upwards.
                let c = contrast as f32 * 2.55;
                let k = (259.0 * (c + 255.0)) / (255.0 * (259.0 - c));
                let b = brightness as f32 * 2.55;
                let mut lut = [0u8; 256];
                for (i, v) in lut.iter_mut().enumerate() {
                    *v = (k * (i as f32 + b - 127.5) + 127.5)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                for p in px {
                    *p = [
                        lut[p[0] as usize],
                        lut[p[1] as usize],
                        lut[p[2] as usize],
                        p[3],
                    ];
                }
            }
            Adjustment::HueSaturation {
                hue,
                saturation,
                lightness,
            } => {
                let (dh, ks, dl) = (
                    hue as f32 / 360.0,
                    saturation as f32 / 100.0,
                    lightness as f32 / 100.0,
                );
                for p in px {
                    if p[3] == 0 {
                        continue;
                    }
                    let (h, s, l) = rgb_to_hsl(p[0], p[1], p[2]);
                    let (r, g, b) = hsl_to_rgb((h + dh).rem_euclid(1.0), (s * ks).min(1.0), l);
                    // Lightness moves towards white or black, as a tint rather than a clip.
                    let f = |v: f32| {
                        let v = if dl >= 0.0 {
                            v + (1.0 - v) * dl
                        } else {
                            v * (1.0 + dl)
                        };
                        (v * 255.0).round().clamp(0.0, 255.0) as u8
                    };
                    *p = [f(r), f(g), f(b), p[3]];
                }
            }
            Adjustment::Invert => {
                for p in px {
                    *p = [255 - p[0], 255 - p[1], 255 - p[2], p[3]];
                }
            }
            Adjustment::BlackAndWhite => {
                for p in px {
                    let y = luma(*p);
                    *p = [y, y, y, p[3]];
                }
            }
            Adjustment::Sepia => {
                for p in px {
                    let y = luma(*p) as f32;
                    // A warm brown ramp through the same brightness.
                    let r = (y * 1.07 + 10.0).min(255.0);
                    let g = (y * 0.94 + 4.0).min(255.0);
                    let b = (y * 0.72).min(255.0);
                    *p = [r as u8, g as u8, b as u8, p[3]];
                }
            }
        }
    }
}

/// Rec. 601 brightness of a pixel.
#[inline]
pub fn luma(p: Px) -> u8 {
    ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114 + 500) / 1000) as u8
}

pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s.min(1.0), l)
}

pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h * 6.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    (r + m, g + m, b + m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_colours() -> Vec<Px> {
        let mut v = vec![];
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    v.push([r as u8, g as u8, b as u8, 200]);
                }
            }
        }
        v
    }

    #[test]
    fn neutral_settings_change_nothing() {
        for a in Adjustment::KINDS.iter().filter(|a| a.has_settings()) {
            assert!(a.is_identity());
            let mut px = all_colours();
            a.apply(&mut px);
            for (p, q) in px.iter().zip(all_colours()) {
                for c in 0..3 {
                    assert!(
                        (p[c] as i32 - q[c] as i32).abs() <= 1,
                        "{a:?} {q:?} -> {p:?}"
                    );
                }
                assert_eq!(p[3], q[3]);
            }
        }
    }

    #[test]
    fn alpha_is_never_touched() {
        for a in Adjustment::KINDS {
            let mut px = vec![[10, 200, 90, 37], [0, 0, 0, 0]];
            a.apply(&mut px);
            assert_eq!((px[0][3], px[1][3]), (37, 0), "{a:?}");
        }
    }

    #[test]
    fn brightness_and_contrast_directions() {
        let mut px = vec![[100, 100, 100, 255], [200, 200, 200, 255]];
        Adjustment::BrightnessContrast {
            brightness: 20,
            contrast: 0,
        }
        .apply(&mut px);
        assert_eq!(px[0][0], 151);
        let mut px = vec![[100, 100, 100, 255], [200, 200, 200, 255]];
        Adjustment::BrightnessContrast {
            brightness: 0,
            contrast: 50,
        }
        .apply(&mut px);
        assert!(px[0][0] < 100 && px[1][0] > 200, "{px:?}");
        let mut px = vec![[0, 0, 0, 255], [255, 255, 255, 255]];
        Adjustment::BrightnessContrast {
            brightness: 0,
            contrast: -100,
        }
        .apply(&mut px);
        assert_eq!((px[0][0], px[1][0]), (128, 128));
    }

    #[test]
    fn hue_saturation() {
        let mut px = vec![[255, 0, 0, 255]];
        Adjustment::HueSaturation {
            hue: 120,
            saturation: 100,
            lightness: 0,
        }
        .apply(&mut px);
        assert_eq!(px[0], [0, 255, 0, 255]);
        let mut px = vec![[255, 0, 0, 255]];
        Adjustment::HueSaturation {
            hue: 0,
            saturation: 0,
            lightness: 0,
        }
        .apply(&mut px);
        assert_eq!(px[0], [128, 128, 128, 255]);
        let mut px = vec![[40, 90, 200, 255]];
        Adjustment::HueSaturation {
            hue: 0,
            saturation: 100,
            lightness: 100,
        }
        .apply(&mut px);
        assert_eq!(px[0], [255, 255, 255, 255]);
        let mut px = vec![[40, 90, 200, 255]];
        Adjustment::HueSaturation {
            hue: 0,
            saturation: 100,
            lightness: -100,
        }
        .apply(&mut px);
        assert_eq!(px[0], [0, 0, 0, 255]);
    }

    #[test]
    fn invert_twice_is_the_original() {
        let mut px = all_colours();
        Adjustment::Invert.apply(&mut px);
        assert_eq!(px[0], [255, 255, 255, 200]);
        Adjustment::Invert.apply(&mut px);
        assert_eq!(px, all_colours());
    }

    #[test]
    fn black_and_white_and_sepia() {
        let mut px = vec![[255, 255, 255, 255], [0, 0, 255, 255]];
        Adjustment::BlackAndWhite.apply(&mut px);
        assert_eq!(px, vec![[255, 255, 255, 255], [29, 29, 29, 255]]);
        let mut px = vec![[128, 128, 128, 255]];
        Adjustment::Sepia.apply(&mut px);
        assert!(px[0][0] > px[0][1] && px[0][1] > px[0][2], "{px:?}");
    }

    #[test]
    fn text_round_trip() {
        for a in [
            Adjustment::BrightnessContrast {
                brightness: -30,
                contrast: 55,
            },
            Adjustment::HueSaturation {
                hue: -170,
                saturation: 140,
                lightness: 12,
            },
            Adjustment::Invert,
            Adjustment::BlackAndWhite,
            Adjustment::Sepia,
        ] {
            assert_eq!(Adjustment::from_text(&a.to_text()), Some(a));
        }
        assert_eq!(Adjustment::from_text("nonsense"), None);
        assert_eq!(Adjustment::from_text("brightness-contrast:1"), None);
    }
}
