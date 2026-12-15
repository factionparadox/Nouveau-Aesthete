# Nouveau Aesthete

Art program for Linux: a paint.net-style image editor, written in Rust.

It keeps the paint.net way of working (floating Tools, History, Layers and Colors panels, unlimited history, the same shortcuts) and adds things paint.net doesn't have, starting with adjustment layers. It draws its own interface, so there is no GTK, no libadwaita and no Qt, and it looks the same on every desktop.

Version 0.1.0 is the first milestone. It is usable, but early.

## What works now

- Layers with 14 blend modes and opacity. Add, delete, duplicate, reorder, merge down, flatten.
- **Adjustment layers**: Brightness / Contrast, Hue / Saturation, Invert, Black and White, Sepia. They change how everything beneath looks without changing any pixels, and can be edited, faded or switched off later. The same adjustments can also be applied to a layer for good from the Adjustments menu, with a live preview.
- Unlimited history. Click any step in the History panel to go back to it.
- Paintbrush (width, hardness, antialiasing), Eraser, Paint Bucket (tolerance, contiguous or global), Color Picker, Pan, Zoom. The left button uses the primary color and the right button the secondary.
- Flip and rotate the image.
- Several images open at once, in tabs.
- Opens PNG, JPEG, WebP, BMP, GIF, TIFF and TGA. Saves PNG, JPEG, WebP (lossless), BMP, GIF, TIFF and TGA.
- Saves layered work as **OpenRaster (.ora)**, an open format Krita and GIMP also read. Other programs show adjustment layers as empty layers.
- Images of any size: the picture is held in tiles, so undo steps and empty areas cost little memory.

## Not yet

Selections, text, shapes, gradients, clone stamp, the rest of paint.net's adjustments and effects, the plugin-pack effects (BoltBait, pyrochild, MadJik), tablet pressure, opening `.pdn` files, icons on the tools.

## Build and install

Arch, from a checkout of this repository:

    makepkg -si

Anywhere with Rust installed:

    cargo build --release
    ./target/release/nouveau-aesthete

It uses Vulkan where there is a driver and OpenGL otherwise. To force OpenGL: `WGPU_BACKEND=gl nouveau-aesthete`.

## Shortcuts

| | |
|---|---|
| B, E, F, K, H, Z | Paintbrush, Eraser, Paint Bucket, Color Picker, Pan, Zoom |
| X | Swap primary and secondary colors |
| [ and ] | Brush narrower and wider |
| Scroll, Ctrl+scroll | Move around, zoom at the pointer |
| Middle-drag | Pan |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S, Ctrl+W | New, open, save, save as, close |
| Ctrl+Shift+N, Ctrl+Shift+Del, Ctrl+Shift+D, Ctrl+M | Add, delete, duplicate layer, merge down |
| F4 | Layer properties |
| Ctrl+Shift+C, U, I, G, E | Brightness / Contrast, Hue / Saturation, Invert, Black and White, Sepia |
| Ctrl+H, Ctrl+G, Ctrl+J | Rotate clockwise, counter-clockwise, 180° |
| Ctrl++, Ctrl+-, Ctrl+B, Ctrl+0 | Zoom in, out, to window, actual size |
| F5 to F8 | Show or hide Tools, History, Layers, Colors |

## How it's built

- `crates/core` is the engine, with no interface code: tiled copy-on-write images, blending, adjustments, history, tools and file formats. `cargo test` runs its tests.
- `crates/app` is the window, built on egui and wgpu. Its tests drive the real interface with simulated keys and mouse, without a display.

## Clean-room

Nouveau Aesthete is written from scratch from how raster editors publicly behave and from standard published maths (the W3C compositing and blending formulas). No code from paint.net or from its plugins is used, and none was decompiled or consulted. "paint.net" is a trademark of its owner; this project is not affiliated with it.

## Licence

GPL-3.0-or-later. See `LICENSE`.
