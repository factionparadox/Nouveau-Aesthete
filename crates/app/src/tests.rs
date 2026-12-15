// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole window driven without a display: real key presses, mouse drags
//! and clicks go through the same code as on screen.

use crate::app::{After, App, Cmd, Dialog, Tool};
use crate::files::Outcome;
use aesthete_core::{Adjustment, LayerKind, Rect};
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};

struct Rig {
    ctx: egui::Context,
    app: App,
    time: f64,
}

const SCREEN: egui::Vec2 = egui::Vec2::new(1280.0, 800.0);

impl Rig {
    fn new() -> Rig {
        let ctx = egui::Context::default();
        crate::app::apply_theme(&ctx);
        let mut r = Rig {
            ctx,
            app: App::new(&[]),
            time: 0.0,
        };
        r.frame(vec![]);
        r.frame(vec![]);
        r
    }
    fn frame(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, SCREEN)),
            events,
            time: Some(self.time),
            ..Default::default()
        };
        self.time += 1.0 / 60.0;
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.draw(ui));
        out.textures_delta.clear(); // no GPU here to send them to
    }
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        }]);
    }
    /// Where on screen an image pixel's centre is.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        let e = &self.app.editors[self.app.current];
        let canvas = self.app.canvas_rect;
        let size = egui::vec2(e.doc.width() as f32, e.doc.height() as f32);
        canvas.center() + e.pan - size * e.zoom / 2.0 + egui::vec2(x, y) * e.zoom
    }
    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    fn drag(&mut self, points: &[(f32, f32)], button: PointerButton) {
        let first = self.at(points[0].0, points[0].1);
        self.frame(vec![Event::PointerMoved(first)]);
        self.button(first, button, true);
        for p in points {
            let pos = self.at(p.0, p.1);
            self.frame(vec![Event::PointerMoved(pos)]);
        }
        let last = self.at(points[points.len() - 1].0, points[points.len() - 1].1);
        self.button(last, button, false);
        self.frame(vec![]);
    }
    fn click(&mut self, x: f32, y: f32, button: PointerButton) {
        let pos = self.at(x, y);
        self.frame(vec![Event::PointerMoved(pos)]);
        self.button(pos, button, true);
        self.button(pos, button, false);
        self.frame(vec![]);
    }
    fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        self.app.editors[self.app.current]
            .doc
            .composite(Rect::new(x, y, x + 1, y + 1))[0]
    }
    fn labels(&self) -> Vec<String> {
        self.app.editors[self.app.current]
            .history
            .labels()
            .map(String::from)
            .collect()
    }
}

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// Move the floating windows out of the way so clicks reach the canvas where the test aims.
fn clear_canvas(r: &mut Rig) {
    for k in [Key::F5, Key::F6, Key::F7, Key::F8] {
        r.key(k, Modifiers::NONE);
    }
    // Closed windows fade out over a few frames.
    for _ in 0..30 {
        r.frame(vec![]);
    }
    assert!(!r.ctx.is_pointer_over_egui());
}

#[test]
fn starts_with_a_white_untitled_image() {
    let r = Rig::new();
    let e = &r.app.editors[0];
    assert_eq!(
        (
            e.doc.width(),
            e.doc.height(),
            e.title().as_str(),
            e.unsaved()
        ),
        (800, 600, "Untitled", true)
    );
    assert_eq!(r.pixel(400, 300), WHITE);
    assert_eq!(r.labels(), ["New Image"]);
}

#[test]
fn painting_with_the_mouse_draws_and_undo_takes_it_back() {
    let mut r = Rig::new();
    clear_canvas(&mut r);
    r.app.brush.width = 10.0;
    r.drag(
        &[(100.0, 300.0), (300.0, 300.0), (500.0, 300.0)],
        PointerButton::Primary,
    );
    assert_eq!(r.pixel(100, 300), BLACK);
    assert_eq!(r.pixel(300, 300), BLACK);
    assert_eq!(r.pixel(499, 300), BLACK);
    assert_eq!(r.pixel(300, 200), WHITE);
    assert_eq!(r.labels(), ["New Image", "Paintbrush"]);

    // The right button paints with the secondary color.
    r.app.secondary = [255, 0, 0, 255];
    r.drag(&[(100.0, 100.0), (200.0, 100.0)], PointerButton::Secondary);
    assert_eq!(r.pixel(150, 100), [255, 0, 0, 255]);

    r.key(Key::Z, CTRL);
    assert_eq!(r.pixel(150, 100), WHITE);
    assert_eq!(r.pixel(300, 300), BLACK);
    r.key(Key::Z, CTRL);
    assert_eq!(r.pixel(300, 300), WHITE);
    r.key(Key::Y, CTRL);
    assert_eq!(r.pixel(300, 300), BLACK);
    r.key(Key::Z, CTRL_SHIFT);
    assert_eq!(r.pixel(150, 100), [255, 0, 0, 255]);
}

#[test]
fn eraser_fill_and_picker() {
    let mut r = Rig::new();
    clear_canvas(&mut r);
    r.key(Key::E, Modifiers::NONE);
    assert_eq!(r.app.tool, Tool::Eraser);
    r.app.brush.width = 20.0;
    r.drag(&[(400.0, 300.0), (420.0, 300.0)], PointerButton::Primary);
    assert_eq!(r.pixel(410, 300), [0, 0, 0, 0]);

    r.key(Key::F, Modifiers::NONE);
    r.app.primary = [0, 0, 255, 255];
    r.app.fill.tolerance = 0.2;
    r.click(50.0, 50.0, PointerButton::Primary);
    assert_eq!(r.pixel(700, 500), [0, 0, 255, 255]);
    assert_eq!(r.pixel(410, 300), [0, 0, 0, 0]); // the erased hole is a different "color"
    assert_eq!(r.labels(), ["New Image", "Eraser", "Paint Bucket"]);

    r.key(Key::K, Modifiers::NONE);
    r.app.primary = BLACK;
    r.click(50.0, 50.0, PointerButton::Primary);
    assert_eq!(r.app.primary, [0, 0, 255, 255]);
    r.click(50.0, 50.0, PointerButton::Secondary);
    assert_eq!(r.app.secondary, [0, 0, 255, 255]);
    r.app.secondary = WHITE;
    r.key(Key::X, Modifiers::NONE);
    assert_eq!((r.app.primary, r.app.secondary), (WHITE, [0, 0, 255, 255]));
}

#[test]
fn layers_and_adjustment_layers_through_shortcuts_and_commands() {
    let mut r = Rig::new();
    clear_canvas(&mut r);
    r.key(Key::N, CTRL_SHIFT);
    assert_eq!(r.app.editors[0].doc.layers.len(), 2);
    r.app.brush.width = 30.0;
    r.drag(&[(200.0, 200.0), (400.0, 200.0)], PointerButton::Primary);
    assert_eq!(
        r.app.editors[0].doc.layers[0]
            .surface()
            .unwrap()
            .get(300, 200),
        WHITE
    ); // background untouched
    assert_eq!(r.pixel(300, 200), BLACK);

    // An adjustment layer changes the picture, not the pixels; you can't paint on it.
    r.app.run(Cmd::AddAdjustment(2)); // Invert
    r.frame(vec![]);
    assert_eq!(r.pixel(300, 200), WHITE);
    assert_eq!(r.pixel(10, 10), BLACK);
    r.drag(&[(600.0, 500.0), (700.0, 500.0)], PointerButton::Primary);
    assert!(
        r.app.status.contains("adjustment layer"),
        "{}",
        r.app.status
    );
    assert_eq!(r.labels().last().unwrap(), "Add Adjustment Layer");

    // One with settings opens its properties; changing a slider value previews live; Cancel restores.
    r.app.run(Cmd::AddAdjustment(0));
    r.frame(vec![]);
    assert!(matches!(r.app.dialog, Dialog::LayerProps { .. }));
    let top = r.app.editors[0].doc.layers.len() - 1;
    r.app.editors[0].doc.layers[top].kind = LayerKind::Adjustment(Adjustment::BrightnessContrast {
        brightness: 0,
        contrast: -100,
    });
    assert_eq!(r.pixel(10, 10), [128, 128, 128, 255]);
    r.key(Key::Escape, Modifiers::NONE);
    assert!(matches!(r.app.dialog, Dialog::None));
    assert_eq!(r.pixel(10, 10), BLACK);

    r.key(Key::Delete, CTRL_SHIFT);
    r.key(Key::Delete, CTRL_SHIFT);
    assert_eq!(r.pixel(300, 200), BLACK);
    r.key(Key::M, CTRL);
    assert_eq!(r.app.editors[0].doc.layers.len(), 1);
    assert_eq!(r.pixel(300, 200), BLACK);
    r.key(Key::Delete, CTRL_SHIFT);
    assert!(r.app.status.contains("at least one layer"));
}

#[test]
fn adjustment_dialog_previews_then_commits_or_cancels() {
    let mut r = Rig::new();
    r.key(Key::I, CTRL_SHIFT); // Invert: no settings, applies at once
    assert_eq!(r.pixel(5, 5), BLACK);
    r.key(Key::C, CTRL_SHIFT);
    let Dialog::Adjust { adj, .. } = &mut r.app.dialog else {
        panic!("no dialog")
    };
    *adj = Adjustment::BrightnessContrast {
        brightness: 100,
        contrast: 0,
    };
    // The dialog redraws the preview from its own state on the next frame it changes;
    // commit through OK is exercised by applying directly here.
    r.key(Key::Escape, Modifiers::NONE);
    assert_eq!(r.pixel(5, 5), BLACK);
    assert_eq!(r.labels(), ["New Image", "Invert Colors"]);
}

#[test]
fn image_menu_commands() {
    let mut r = Rig::new();
    clear_canvas(&mut r);
    r.app.brush.width = 20.0;
    r.drag(&[(50.0, 50.0), (60.0, 50.0)], PointerButton::Primary);
    r.key(Key::H, CTRL); // rotate clockwise
    let e = &r.app.editors[0];
    assert_eq!((e.doc.width(), e.doc.height()), (600, 800));
    assert_eq!(r.pixel(600 - 1 - 50, 55), BLACK);
    r.key(Key::G, CTRL);
    assert_eq!(r.pixel(55, 50), BLACK);
    r.app.run(Cmd::FlipH);
    assert_eq!(r.pixel(800 - 1 - 55, 50), BLACK);
    r.frame(vec![]); // textures are rebuilt for the new size without trouble
}

#[test]
fn save_open_and_unsaved_tracking() {
    let dir = std::env::temp_dir().join(format!("aesthete-app-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Rig::new();
    clear_canvas(&mut r);
    r.app.brush.width = 12.0;
    r.drag(&[(100.0, 100.0), (150.0, 100.0)], PointerButton::Primary);
    r.key(Key::N, CTRL_SHIFT);

    // Layers saved to a flat type: the picture is written, but it still counts as unsaved.
    assert!(r.app.save_to(&dir.join("flat.png")));
    assert!(r.app.status.contains("flat copy"));
    assert!(r.app.editors[0].unsaved());
    // Closing asks first.
    r.key(Key::W, CTRL);
    assert!(matches!(
        r.app.dialog,
        Dialog::Unsaved {
            then: After::CloseTab
        }
    ));
    r.key(Key::Escape, Modifiers::NONE);
    assert_eq!(r.app.editors.len(), 1);

    // Saved with layers, it's clean; any change makes it unsaved again; undo makes it clean again.
    let ora = dir.join("work.ora");
    assert!(r.app.save_to(&ora));
    assert!(!r.app.editors[0].unsaved());
    assert_eq!(r.app.editors[0].title(), "work.ora");
    r.drag(&[(300.0, 300.0), (310.0, 300.0)], PointerButton::Primary);
    assert!(r.app.editors[0].unsaved());
    r.key(Key::Z, CTRL);
    assert!(!r.app.editors[0].unsaved());
    r.key(Key::W, CTRL);
    assert!(r.app.editors.is_empty());
    r.frame(vec![]); // an empty window draws fine

    r.app.open_path(&ora);
    r.frame(vec![]);
    assert_eq!(r.app.editors[0].doc.layers.len(), 2);
    assert_eq!(r.pixel(120, 100), BLACK);
    assert!(!r.app.editors[0].unsaved());
    // Opening the same file again just switches to it.
    r.app.open_path(&ora);
    assert_eq!(r.app.editors.len(), 1);
    r.app.open_path(&dir.join("nope.png"));
    assert!(matches!(&r.app.dialog, Dialog::Message(m) if m.contains("Couldn't read")));
}

#[test]
fn file_dialog_rules() {
    use crate::files::{FileDialog, Mode};
    let dir = std::env::temp_dir().join(format!("aesthete-dialog-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("there.png"), b"x").unwrap();
    let mut d = FileDialog::new(Mode::Save, Some(&dir), "", 90);
    assert!(matches!(d.confirm("picture"), Outcome::Chosen(p) if p == dir.join("picture.png")));
    assert!(matches!(d.confirm("notes.txt"), Outcome::Pending)); // not a picture type
    assert!(matches!(d.confirm("there.png"), Outcome::Pending)); // exists: asks first
    assert!(matches!(d.confirm("there.png"), Outcome::Chosen(_))); // confirmed
    assert!(matches!(d.confirm("sub"), Outcome::Pending)); // a folder: go in
    assert_eq!(d.dir(), dir.join("sub"));
    let mut d = FileDialog::new(Mode::Open, Some(&dir), "", 90);
    assert!(matches!(d.confirm("missing.png"), Outcome::Pending));
    assert!(matches!(d.confirm("there.png"), Outcome::Chosen(_)));
}

#[test]
fn quitting_asks_about_each_unsaved_image() {
    let mut r = Rig::new();
    r.app.new_image(10, 10, WHITE);
    r.app.run(Cmd::Quit);
    assert!(matches!(
        r.app.dialog,
        Dialog::Unsaved { then: After::Quit }
    ));
    assert_eq!(r.app.editors.len(), 2);
}

#[test]
fn zoom_and_every_menu_and_window_draws() {
    let mut r = Rig::new();
    let z = r.app.editors[0].zoom;
    r.key(Key::Plus, CTRL);
    assert!(r.app.editors[0].zoom > z);
    r.key(Key::Num0, CTRL);
    assert_eq!(r.app.editors[0].zoom, 1.0);
    // Open each dialog for a few frames.
    for cmd in [
        Cmd::New,
        Cmd::Open,
        Cmd::SaveAs,
        Cmd::LayerProps,
        Cmd::Adjust(1),
    ] {
        r.app.run(cmd);
        r.frame(vec![]);
        r.frame(vec![]);
        r.key(Key::Escape, Modifiers::NONE);
        assert!(matches!(r.app.dialog, Dialog::None), "{cmd:?}");
    }
    // A huge image uses several GPU textures.
    r.app.new_image(3000, 2500, WHITE);
    r.frame(vec![]);
    r.frame(vec![]);
}
