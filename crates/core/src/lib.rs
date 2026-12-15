// SPDX-License-Identifier: GPL-3.0-or-later
//! Nouveau Aesthete's image engine.
//!
//! Written from scratch from the published behaviour of raster editors and
//! standard compositing maths (W3C Compositing and Blending). No code from
//! paint.net or its plugins is used or was consulted.

pub mod adjust;
pub mod blend;
pub mod doc;
pub mod history;
pub mod io;
pub mod tiled;
pub mod tools;

pub use adjust::Adjustment;
pub use blend::BlendMode;
pub use doc::{Document, Layer, LayerKind};
pub use history::History;
pub use tiled::{Mask, Px, Rect, Surface, TILE};
