// SPDX-License-Identifier: GPL-3.0-or-later
//! Unlimited history. Each step is a whole document; steps share every tile
//! that didn't change, so a brush stroke costs only the tiles it touched.

use crate::doc::Document;

pub struct History {
    steps: Vec<(String, Document)>,
    current: usize,
}

impl History {
    /// Start a history at this document, labelled e.g. "New Image" or "Open Image".
    pub fn new(label: &str, doc: Document) -> History {
        History {
            steps: vec![(label.to_string(), doc)],
            current: 0,
        }
    }

    /// Record the document as it is after doing `label`. Anything undone is dropped.
    pub fn commit(&mut self, label: &str, doc: &Document) {
        self.steps.truncate(self.current + 1);
        self.steps.push((label.to_string(), doc.clone()));
        self.current += 1;
    }

    pub fn can_undo(&self) -> bool {
        self.current > 0
    }
    pub fn can_redo(&self) -> bool {
        self.current + 1 < self.steps.len()
    }
    pub fn undo(&mut self) -> Option<Document> {
        self.can_undo().then(|| self.jump(self.current - 1))
    }
    pub fn redo(&mut self) -> Option<Document> {
        self.can_redo().then(|| self.jump(self.current + 1))
    }
    /// Go to any step, as when clicking it in the History window.
    pub fn jump(&mut self, to: usize) -> Document {
        self.current = to.min(self.steps.len() - 1);
        self.steps[self.current].1.clone()
    }
    pub fn current(&self) -> usize {
        self.current
    }
    pub fn len(&self) -> usize {
        self.steps.len()
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.steps.iter().map(|s| s.0.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiled::Rect;

    #[test]
    fn undo_redo_jump_and_branching() {
        let mut d = Document::new(64, 64, [255, 255, 255, 255]);
        let mut h = History::new("New Image", d.clone());
        assert!(!h.can_undo() && !h.can_redo());
        d.add_layer();
        h.commit("Add New Layer", &d);
        d.layers[1].surface_mut().unwrap().set(3, 3, [1, 2, 3, 255]);
        h.commit("Paintbrush", &d);
        assert_eq!(
            h.labels().collect::<Vec<_>>(),
            ["New Image", "Add New Layer", "Paintbrush"]
        );

        let d1 = h.undo().unwrap();
        assert_eq!(d1.layers[1].surface().unwrap().get(3, 3), [0, 0, 0, 0]);
        let d0 = h.undo().unwrap();
        assert_eq!(d0.layers.len(), 1);
        assert!(h.undo().is_none());
        let d2 = h.jump(2);
        assert_eq!(d2.layers[1].surface().unwrap().get(3, 3), [1, 2, 3, 255]);
        assert!(h.redo().is_none());

        // Doing something new after undoing drops what was undone.
        let mut d = h.jump(1);
        d.layers[1].opacity = 100;
        h.commit("Layer Properties", &d);
        assert_eq!(
            h.labels().collect::<Vec<_>>(),
            ["New Image", "Add New Layer", "Layer Properties"]
        );
        assert!(!h.can_redo());
    }

    #[test]
    fn a_small_edit_to_a_big_image_shares_almost_everything() {
        let mut d = Document::new(2048, 2048, [255, 255, 255, 255]);
        let mut h = History::new("New Image", d.clone());
        d.layers[0]
            .surface_mut()
            .unwrap()
            .set(10, 10, [0, 0, 0, 255]);
        h.commit("Pencil", &d);
        let before = h.jump(0);
        let after = h.jump(1);
        let (a, b) = (
            before.layers[0].surface().unwrap(),
            after.layers[0].surface().unwrap(),
        );
        assert_eq!(a.tile_count(), 256);
        assert_eq!(a.shared_tiles(b), 255);
        assert_eq!(
            before.composite(Rect::new(10, 10, 11, 11))[0],
            [255, 255, 255, 255]
        );
        assert_eq!(
            after.composite(Rect::new(10, 10, 11, 11))[0],
            [0, 0, 0, 255]
        );
    }
}
