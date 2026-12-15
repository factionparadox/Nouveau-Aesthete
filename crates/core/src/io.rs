// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening and saving.
//!
//! Flat pictures (PNG, JPEG, WebP, BMP, GIF, TIFF, TGA) go through the
//! `image` crate. Layered work is saved as OpenRaster (.ora), an open format
//! that Krita, GIMP and MyPaint also read: a zip holding one PNG per layer
//! and a `stack.xml` describing them. Adjustment layers are an extension;
//! other programs see them as empty layers and leave the rest intact.

use crate::adjust::Adjustment;
use crate::blend::BlendMode;
use crate::doc::{Document, LayerKind};
use crate::tiled::{Px, Surface};
use std::io::{Cursor, Read, Write};
use std::path::Path;

/// File types that keep layers.
pub const LAYERED: &[&str] = &["ora"];
/// File types that hold one flat picture.
pub const FLAT: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "tga",
];

fn ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn can_open(path: &Path) -> bool {
    let e = ext(path);
    LAYERED.contains(&e.as_str()) || FLAT.contains(&e.as_str())
}

/// Whether saving to this path keeps layers.
pub fn keeps_layers(path: &Path) -> bool {
    LAYERED.contains(&ext(path).as_str())
}

pub fn open(path: &Path) -> Result<Document, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    if ext(path) == "ora" || bytes.starts_with(b"PK\x03\x04") {
        return read_ora(&bytes).map_err(|e| {
            format!(
                "{} isn't an OpenRaster file this can read: {e}",
                path.display()
            )
        });
    }
    // Go by what the file contains; fall back to its name for types with no signature (TGA).
    let img = image::load_from_memory(&bytes)
        .or_else(|e| match image::ImageFormat::from_extension(ext(path)) {
            Some(f) => image::load_from_memory_with_format(&bytes, f),
            None => Err(e),
        })
        .map_err(|e| format!("Couldn't open {}: {e}", path.display()))?;
    Ok(Document::from_surface(from_rgba(&img.to_rgba8())))
}

/// Save to `path`, choosing the format by its extension. JPEG `quality` is 1..=100.
pub fn save(doc: &Document, path: &Path, quality: u8) -> Result<(), String> {
    let e = ext(path);
    let bytes = match e.as_str() {
        "ora" => write_ora(doc)?,
        _ if FLAT.contains(&e.as_str()) => encode_flat(doc, &e, quality)?,
        "" => {
            return Err("Give the file a type, such as .png, .jpg or .ora (keeps layers).".into())
        }
        other => {
            return Err(format!(
                "Saving as .{other} isn't supported. Try .png, .jpg, .webp or .ora (keeps layers)."
            ))
        }
    };
    // Write beside the target, then rename, so a failed save never destroys the old file.
    let tmp = path.with_extension(format!("{e}.saving"));
    std::fs::write(&tmp, bytes).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't write {}: {e}", path.display())
    })
}

fn from_rgba(img: &image::RgbaImage) -> Surface {
    let px: Vec<Px> = img
        .pixels()
        .map(|p| if p.0[3] == 0 { [0; 4] } else { p.0 })
        .collect();
    Surface::from_vec(img.width(), img.height(), &px)
}

fn to_rgba(w: u32, h: u32, px: &[Px]) -> image::RgbaImage {
    image::RgbaImage::from_raw(w, h, px.iter().flatten().copied().collect()).expect("size matches")
}

fn png(w: u32, h: u32, px: &[Px]) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    to_rgba(w, h, px)
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn encode_flat(doc: &Document, e: &str, quality: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (doc.width(), doc.height());
    let px = doc.composite(doc.bounds());
    let mut out = Cursor::new(Vec::new());
    let err = |e: image::ImageError| e.to_string();
    match e {
        "jpg" | "jpeg" => {
            // JPEG has no transparency: put the picture on white.
            let rgb: Vec<u8> = px
                .iter()
                .flat_map(|p| {
                    let a = p[3] as u32;
                    [0, 1, 2].map(|c| ((p[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
                })
                .collect();
            let img = image::RgbImage::from_raw(w, h, rgb).expect("size matches");
            let enc =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
            img.write_with_encoder(enc).map_err(err)?;
        }
        "bmp" => to_rgba(w, h, &px)
            .write_to(&mut out, image::ImageFormat::Bmp)
            .map_err(err)?,
        "webp" => to_rgba(w, h, &px)
            .write_to(&mut out, image::ImageFormat::WebP)
            .map_err(err)?,
        "gif" => to_rgba(w, h, &px)
            .write_to(&mut out, image::ImageFormat::Gif)
            .map_err(err)?,
        "tif" | "tiff" => to_rgba(w, h, &px)
            .write_to(&mut out, image::ImageFormat::Tiff)
            .map_err(err)?,
        "tga" => to_rgba(w, h, &px)
            .write_to(&mut out, image::ImageFormat::Tga)
            .map_err(err)?,
        _ => return png(w, h, &px),
    }
    Ok(out.into_inner())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// OpenRaster's names for the blend modes it has; ours for the rest.
fn ora_op(m: BlendMode) -> String {
    match m {
        BlendMode::Normal => "svg:src-over".into(),
        BlendMode::Multiply => "svg:multiply".into(),
        BlendMode::Additive => "svg:plus".into(),
        BlendMode::ColorBurn => "svg:color-burn".into(),
        BlendMode::ColorDodge => "svg:color-dodge".into(),
        BlendMode::Overlay => "svg:overlay".into(),
        BlendMode::Difference => "svg:difference".into(),
        BlendMode::Lighten => "svg:lighten".into(),
        BlendMode::Darken => "svg:darken".into(),
        BlendMode::Screen => "svg:screen".into(),
        other => format!("aesthete:{}", other.id()),
    }
}

fn op_from_ora(s: &str) -> BlendMode {
    match s {
        "svg:multiply" => BlendMode::Multiply,
        "svg:plus" => BlendMode::Additive,
        "svg:color-burn" => BlendMode::ColorBurn,
        "svg:color-dodge" => BlendMode::ColorDodge,
        "svg:overlay" => BlendMode::Overlay,
        "svg:difference" => BlendMode::Difference,
        "svg:lighten" => BlendMode::Lighten,
        "svg:darken" => BlendMode::Darken,
        "svg:screen" => BlendMode::Screen,
        other => other
            .strip_prefix("aesthete:")
            .and_then(BlendMode::from_id)
            .unwrap_or(BlendMode::Normal),
    }
}

pub fn write_ora(doc: &Document) -> Result<Vec<u8>, String> {
    use zip::write::SimpleFileOptions;
    let err = |e: zip::result::ZipError| e.to_string();
    let io = |e: std::io::Error| e.to_string();
    let (w, h) = (doc.width(), doc.height());
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let packed = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    // The format requires this first, uncompressed.
    z.start_file("mimetype", stored).map_err(err)?;
    z.write_all(b"image/openraster").map_err(io)?;

    let mut xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<image version=\"0.0.3\" w=\"{w}\" h=\"{h}\">\n <stack>\n");
    // stack.xml lists the top layer first.
    for (i, l) in doc.layers.iter().enumerate().rev() {
        let src = format!("data/layer{i:03}.png");
        let mut extra = String::new();
        let data = match &l.kind {
            LayerKind::Raster(s) => png(w, h, &s.to_vec())?,
            LayerKind::Adjustment(a) => {
                extra = format!(" aesthete-adjustment=\"{}\"", xml_escape(&a.to_text()));
                png(1, 1, &[[0; 4]])?
            }
        };
        z.start_file(&src, stored).map_err(err)?; // PNG is already compressed
        z.write_all(&data).map_err(io)?;
        xml += &format!(
            "  <layer name=\"{}\" src=\"{src}\" x=\"0\" y=\"0\" opacity=\"{:.4}\" visibility=\"{}\" composite-op=\"{}\"{}{extra}/>\n",
            xml_escape(&l.name),
            l.opacity as f32 / 255.0,
            if l.visible { "visible" } else { "hidden" },
            ora_op(l.blend),
            if i == doc.active { " selected=\"true\"" } else { "" },
        );
    }
    xml += " </stack>\n</image>\n";
    z.start_file("stack.xml", packed).map_err(err)?;
    z.write_all(xml.as_bytes()).map_err(io)?;

    // Required: the finished picture, and a thumbnail no larger than 256.
    let flat = doc.composite(doc.bounds());
    z.start_file("mergedimage.png", stored).map_err(err)?;
    z.write_all(&png(w, h, &flat)?).map_err(io)?;
    let scale = (256.0 / w.max(h) as f32).min(1.0);
    let (tw, th) = (
        ((w as f32 * scale) as u32).max(1),
        ((h as f32 * scale) as u32).max(1),
    );
    let thumb = image::imageops::thumbnail(&to_rgba(w, h, &flat), tw, th);
    let mut t = Cursor::new(Vec::new());
    thumb
        .write_to(&mut t, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    z.start_file("Thumbnails/thumbnail.png", stored)
        .map_err(err)?;
    z.write_all(&t.into_inner()).map_err(io)?;
    Ok(z.finish().map_err(err)?.into_inner())
}

pub fn read_ora(bytes: &[u8]) -> Result<Document, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut read = |name: &str| -> Result<Vec<u8>, String> {
        let mut f = z.by_name(name).map_err(|_| format!("{name} is missing"))?;
        let mut v = Vec::new();
        f.read_to_end(&mut v).map_err(|e| e.to_string())?;
        Ok(v)
    };
    let xml =
        String::from_utf8(read("stack.xml")?).map_err(|_| "stack.xml isn't text".to_string())?;
    let tree = roxmltree::Document::parse(&xml).map_err(|e| format!("stack.xml: {e}"))?;
    let root = tree.root_element();
    let num = |n: roxmltree::Node, a: &str| n.attribute(a).and_then(|v| v.parse::<i64>().ok());
    let (w, h) = (num(root, "w").unwrap_or(0), num(root, "h").unwrap_or(0));
    if !(1..=65535).contains(&w) || !(1..=65535).contains(&h) {
        return Err("the image size is missing or unreasonable".into());
    }
    let (w, h) = (w as u32, h as u32);
    let mut doc = Document::empty(w, h);
    let mut active = None;
    // Groups are flattened into one stack; the file lists the top layer first.
    let layers: Vec<_> = root
        .descendants()
        .filter(|n| n.has_tag_name("layer"))
        .collect();
    for n in layers.into_iter().rev() {
        let name = n.attribute("name").unwrap_or("Layer");
        let kind = match n
            .attribute("aesthete-adjustment")
            .and_then(Adjustment::from_text)
        {
            Some(a) => LayerKind::Adjustment(a),
            None => {
                let src = n.attribute("src").ok_or("a layer has no picture")?;
                let img = image::load_from_memory(&read(src)?)
                    .map_err(|e| format!("{src}: {e}"))?
                    .to_rgba8();
                // Layers may be smaller than the canvas and placed at an offset.
                let (ox, oy) = (
                    num(n, "x").unwrap_or(0) as i32,
                    num(n, "y").unwrap_or(0) as i32,
                );
                let mut s = Surface::new(w, h);
                for (y, row) in img.rows().enumerate() {
                    let row: Vec<Px> = row
                        .map(|p| if p.0[3] == 0 { [0; 4] } else { p.0 })
                        .collect();
                    let (mut x0, mut row) = (ox, row.as_slice());
                    if x0 < 0 {
                        row = row.get((-x0) as usize..).unwrap_or(&[]);
                        x0 = 0;
                    }
                    s.write_row(x0, oy + y as i32, row);
                }
                LayerKind::Raster(s)
            }
        };
        let l = doc.push_layer(name, kind);
        l.opacity = (n
            .attribute("opacity")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0)
            * 255.0)
            .round() as u8;
        l.visible = n.attribute("visibility") != Some("hidden");
        l.blend = op_from_ora(n.attribute("composite-op").unwrap_or(""));
        if n.attribute("selected") == Some("true") {
            active = Some(doc.layers.len() - 1);
        }
    }
    if doc.layers.is_empty() {
        return Err("it has no layers".into());
    }
    doc.active = active.unwrap_or(doc.layers.len() - 1);
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiled::Rect;

    fn sample() -> Document {
        let mut d = Document::new(70, 50, [255, 255, 255, 255]);
        d.add_layer();
        d.layers[1].name = "Ink & <wash> \"1\"".into();
        d.layers[1].opacity = 180;
        d.layers[1].blend = BlendMode::Multiply;
        let s = d.layers[1].surface_mut().unwrap();
        for y in 10..30 {
            s.write_row(5, y, &vec![[200, 40, 90, 150]; 40]);
        }
        d.add_adjustment_layer(Adjustment::HueSaturation {
            hue: 40,
            saturation: 130,
            lightness: -5,
        });
        d.layers[2].opacity = 200;
        d.add_layer();
        d.layers[3].blend = BlendMode::Glow; // not a standard OpenRaster mode
        d.layers[3].visible = false;
        d.layers[3].surface_mut().unwrap().set(1, 1, [1, 2, 3, 255]);
        d.active = 1;
        d
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("aesthete-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    #[test]
    fn ora_keeps_everything() {
        let d = sample();
        let p = tmp("everything.ora");
        save(&d, &p, 90).unwrap();
        let back = open(&p).unwrap();
        assert_eq!(
            (back.width(), back.height(), back.layers.len(), back.active),
            (70, 50, 4, 1)
        );
        for (a, b) in d.layers.iter().zip(&back.layers) {
            assert_eq!(
                (&a.name, a.opacity, a.blend, a.visible),
                (&b.name, b.opacity, b.blend, b.visible)
            );
            match (&a.kind, &b.kind) {
                (LayerKind::Raster(x), LayerKind::Raster(y)) => assert_eq!(x.to_vec(), y.to_vec()),
                (LayerKind::Adjustment(x), LayerKind::Adjustment(y)) => assert_eq!(x, y),
                _ => panic!("layer kind changed"),
            }
        }
        assert_eq!(back.composite(back.bounds()), d.composite(d.bounds()));
    }

    #[test]
    fn ora_is_a_standard_file_other_programs_can_read() {
        let bytes = write_ora(&sample()).unwrap();
        // mimetype must be the first entry, stored uncompressed, at a fixed place.
        assert_eq!(&bytes[30..38], b"mimetype");
        assert_eq!(&bytes[38..54], b"image/openraster");
        let mut z = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        for name in [
            "stack.xml",
            "mergedimage.png",
            "Thumbnails/thumbnail.png",
            "data/layer000.png",
        ] {
            assert!(z.by_name(name).is_ok(), "{name}");
        }
        let mut merged = Vec::new();
        z.by_name("mergedimage.png")
            .unwrap()
            .read_to_end(&mut merged)
            .unwrap();
        let img = image::load_from_memory(&merged).unwrap().to_rgba8();
        let d = sample();
        assert_eq!(from_rgba(&img).to_vec(), d.composite(d.bounds()));
    }

    #[test]
    fn reads_ora_from_other_programs() {
        // Smaller offset layers, a group, no extensions: as Krita or GIMP would write.
        use zip::write::SimpleFileOptions;
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = SimpleFileOptions::default();
        z.start_file("mimetype", o).unwrap();
        z.write_all(b"image/openraster").unwrap();
        z.start_file("stack.xml", o).unwrap();
        z.write_all(br#"<image w="20" h="10"><stack><stack name="group"><layer name="dot" src="data/a.png" x="18" y="-1" opacity="0.5"/></stack><layer name="bg" src="data/b.png"/></stack></image>"#).unwrap();
        z.start_file("data/a.png", o).unwrap();
        z.write_all(&png(4, 4, &[[255, 0, 0, 255]; 16]).unwrap())
            .unwrap();
        z.start_file("data/b.png", o).unwrap();
        z.write_all(&png(20, 10, &[[0, 0, 255, 255]; 200]).unwrap())
            .unwrap();
        let d = read_ora(&z.finish().unwrap().into_inner()).unwrap();
        assert_eq!(
            d.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["bg", "dot"]
        );
        assert_eq!(d.layers[1].opacity, 128);
        let dot = d.layers[1].surface().unwrap();
        assert_eq!(dot.get(18, 0), [255, 0, 0, 255]);
        assert_eq!(dot.get(19, 2), [255, 0, 0, 255]);
        assert_eq!(dot.get(17, 0), [0, 0, 0, 0]);
        assert_eq!(dot.get(18, 3), [0, 0, 0, 0]);
    }

    #[test]
    fn flat_formats() {
        let d = sample();
        let want = d.composite(d.bounds());
        for e in ["png", "webp", "bmp", "tiff", "tga"] {
            let p = tmp(&format!("flat.{e}"));
            save(&d, &p, 90).unwrap();
            let back = open(&p).unwrap();
            assert_eq!(back.layers.len(), 1, "{e}");
            assert_eq!(
                back.composite(back.bounds()),
                want,
                "{e} should be lossless"
            );
        }
        let p = tmp("flat.jpg");
        save(&d, &p, 95).unwrap();
        let back = open(&p).unwrap();
        // Lossy, so close rather than equal, away from edges.
        let (got, exact) = (
            back.composite(Rect::new(60, 40, 61, 41))[0],
            d.composite(Rect::new(60, 40, 61, 41))[0],
        );
        assert!(
            (0..3).all(|c| (got[c] as i32 - exact[c] as i32).abs() <= 4) && got[3] == 255,
            "{got:?} {exact:?}"
        );
    }

    #[test]
    fn transparency_is_put_on_white_for_jpeg() {
        let d = Document::new(16, 16, [0, 0, 0, 0]);
        let p = tmp("clear.jpg");
        save(&d, &p, 90).unwrap();
        let px = open(&p).unwrap().composite(Rect::new(8, 8, 9, 9))[0];
        assert!(px[0] > 250 && px[1] > 250 && px[2] > 250, "{px:?}");
    }

    #[test]
    fn helpful_errors_and_no_damage_on_failure() {
        let d = sample();
        assert!(save(&d, &tmp("noext"), 90).unwrap_err().contains(".ora"));
        assert!(save(&d, &tmp("x.xcf"), 90)
            .unwrap_err()
            .contains("isn't supported"));
        let p = tmp("junk.png");
        std::fs::write(&p, b"this is not a picture").unwrap();
        assert!(open(&p).unwrap_err().contains("Couldn't open"));
        assert!(open(&tmp("missing.png"))
            .unwrap_err()
            .contains("Couldn't read"));
        let p = tmp("junk.ora");
        std::fs::write(&p, b"PK\x03\x04 nope").unwrap();
        assert!(open(&p).unwrap_err().contains("OpenRaster"));
        assert!(can_open(Path::new("a.JPG")) && !can_open(Path::new("a.txt")));
        assert!(keeps_layers(Path::new("a.ora")) && !keeps_layers(Path::new("a.png")));
    }
}
