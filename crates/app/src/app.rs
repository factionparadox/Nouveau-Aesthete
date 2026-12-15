// SPDX-License-Identifier: GPL-3.0-or-later
//! The window: menus, the floating Tools / History / Layers / Colors panels,
//! the canvas, and the dialogs.

use crate::files::{FileDialog, Mode, Outcome};
use aesthete_core::tools::{bucket_fill, BrushSettings, FillSettings, Stroke, StrokeKind};
use aesthete_core::{io, Adjustment, BlendMode, Document, History, LayerKind, Px, Rect};
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, PointerButton, Pos2, Vec2};
use std::path::{Path, PathBuf};

/// The picture is uploaded to the GPU in squares this size, so images larger
/// than the biggest texture the GPU allows still work.
const CHUNK: i32 = 1024;
const BLACK: Px = [0, 0, 0, 255];
const WHITE: Px = [255, 255, 255, 255];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pan,
    Zoom,
    Brush,
    Eraser,
    Fill,
    Picker,
}

impl Tool {
    const ALL: [Tool; 6] = [
        Tool::Brush,
        Tool::Eraser,
        Tool::Fill,
        Tool::Picker,
        Tool::Pan,
        Tool::Zoom,
    ];
    fn name(self) -> &'static str {
        match self {
            Tool::Pan => "Pan",
            Tool::Zoom => "Zoom",
            Tool::Brush => "Paintbrush",
            Tool::Eraser => "Eraser",
            Tool::Fill => "Paint Bucket",
            Tool::Picker => "Color Picker",
        }
    }
    fn key(self) -> Key {
        match self {
            Tool::Pan => Key::H,
            Tool::Zoom => Key::Z,
            Tool::Brush => Key::B,
            Tool::Eraser => Key::E,
            Tool::Fill => Key::F,
            Tool::Picker => Key::K,
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Tool::Pan => "Drag to move around the image.",
            Tool::Zoom => "Click to zoom in, right-click to zoom out.",
            Tool::Brush => {
                "Left button paints with the primary color, right button with the secondary."
            }
            Tool::Eraser => "Drag to erase to transparency.",
            Tool::Fill => "Click to fill an area. Tolerance sets how similar colors must be.",
            Tool::Picker => "Click to pick up a color: left for primary, right for secondary.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    New,
    Open,
    Save,
    SaveAs,
    Close,
    Quit,
    Undo,
    Redo,
    AddLayer,
    DeleteLayer,
    DuplicateLayer,
    LayerUp,
    LayerDown,
    MergeDown,
    Flatten,
    LayerProps,
    /// Add an adjustment layer of this kind (index into `Adjustment::KINDS`).
    AddAdjustment(usize),
    /// Apply this kind of adjustment to the active layer for good.
    Adjust(usize),
    FlipH,
    FlipV,
    RotCw,
    RotCcw,
    Rot180,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    ZoomActual,
    SwapColors,
    ResetColors,
}

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};

/// Keyboard shortcuts, following paint.net's. More specific ones come first.
const SHORTCUTS: &[(Modifiers, Key, Cmd)] = &[
    (CTRL_SHIFT, Key::S, Cmd::SaveAs),
    (CTRL_SHIFT, Key::Z, Cmd::Redo),
    (CTRL_SHIFT, Key::N, Cmd::AddLayer),
    (CTRL_SHIFT, Key::Delete, Cmd::DeleteLayer),
    (CTRL_SHIFT, Key::D, Cmd::DuplicateLayer),
    (CTRL_SHIFT, Key::F, Cmd::Flatten),
    (CTRL_SHIFT, Key::C, Cmd::Adjust(0)),
    (CTRL_SHIFT, Key::U, Cmd::Adjust(1)),
    (CTRL_SHIFT, Key::I, Cmd::Adjust(2)),
    (CTRL_SHIFT, Key::G, Cmd::Adjust(3)),
    (CTRL_SHIFT, Key::E, Cmd::Adjust(4)),
    (CTRL, Key::N, Cmd::New),
    (CTRL, Key::O, Cmd::Open),
    (CTRL, Key::S, Cmd::Save),
    (CTRL, Key::W, Cmd::Close),
    (CTRL, Key::Q, Cmd::Quit),
    (CTRL, Key::Z, Cmd::Undo),
    (CTRL, Key::Y, Cmd::Redo),
    (CTRL, Key::M, Cmd::MergeDown),
    (CTRL, Key::H, Cmd::RotCw),
    (CTRL, Key::G, Cmd::RotCcw),
    (CTRL, Key::J, Cmd::Rot180),
    (CTRL, Key::Plus, Cmd::ZoomIn),
    (CTRL, Key::Equals, Cmd::ZoomIn),
    (CTRL, Key::Minus, Cmd::ZoomOut),
    (CTRL, Key::B, Cmd::ZoomFit),
    (CTRL, Key::Num0, Cmd::ZoomActual),
    (Modifiers::NONE, Key::F4, Cmd::LayerProps),
];

fn shortcut_text(cmd: Cmd) -> String {
    SHORTCUTS
        .iter()
        .find(|s| s.2 == cmd)
        .map(|(m, k, _)| {
            let mut t = String::new();
            if m.command || m.ctrl {
                t += "Ctrl+";
            }
            if m.shift {
                t += "Shift+";
            }
            t + match k {
                Key::Plus => "+",
                Key::Minus => "-",
                Key::Num0 => "0",
                Key::Delete => "Del",
                other => other.name(),
            }
        })
        .unwrap_or_default()
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    let accent = Color32::from_rgb(0, 120, 215);
    v.panel_fill = Color32::from_rgb(43, 43, 43);
    v.window_fill = Color32::from_rgb(50, 50, 50);
    v.extreme_bg_color = Color32::from_rgb(30, 30, 30);
    v.faint_bg_color = Color32::from_rgb(56, 56, 56);
    v.selection.bg_fill = accent;
    v.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = Color32::from_rgb(90, 170, 255);
    v.window_stroke = egui::Stroke::new(1.0, Color32::from_rgb(80, 80, 80));
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(70, 70, 70));
    ctx.set_visuals(v);
}

/// What to do once an "unsaved changes" question or a save has been dealt with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum After {
    Nothing,
    CloseTab,
    Quit,
}

pub enum Dialog {
    None,
    NewImage {
        w: u32,
        h: u32,
        transparent: bool,
    },
    File(FileDialog, After),
    /// Editing the active layer live; `before` is restored on Cancel.
    LayerProps {
        before: Document,
    },
    /// Previewing an adjustment on the active layer; `before` is restored on Cancel.
    Adjust {
        before: Document,
        adj: Adjustment,
    },
    Unsaved {
        then: After,
    },
    Message(String),
}

/// One open image.
pub struct Editor {
    pub doc: Document,
    pub history: History,
    pub path: Option<PathBuf>,
    /// The history step that matches what is on disk, if any.
    saved_step: Option<usize>,
    pub zoom: f32,
    /// Where the middle of the image sits, relative to the middle of the canvas.
    pub pan: Vec2,
    fit_pending: bool,
    stroke: Option<Stroke>,
    textures: Vec<egui::TextureHandle>,
    tex_size: (u32, u32),
    /// Part of the picture that changed and hasn't been sent to the GPU yet.
    pending: Rect,
    untitled: u32,
}

impl Editor {
    fn new(doc: Document, label: &str, path: Option<PathBuf>, untitled: u32) -> Editor {
        let saved_step = path.is_some().then_some(0);
        Editor {
            history: History::new(label, doc.clone()),
            doc,
            path,
            saved_step,
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_pending: true,
            stroke: None,
            textures: vec![],
            tex_size: (0, 0),
            pending: Rect::empty(),
            untitled,
        }
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            None if self.untitled <= 1 => "Untitled".into(),
            None => format!("Untitled {}", self.untitled),
        }
    }

    pub fn unsaved(&self) -> bool {
        self.saved_step != Some(self.history.current())
    }

    fn mark(&mut self, r: Rect) {
        self.pending = self.pending.union(r);
    }
    fn mark_all(&mut self) {
        self.pending = self.doc.bounds();
    }

    /// Record the document as a history step.
    pub fn commit(&mut self, label: &str) {
        self.history.commit(label, &self.doc);
        // A step that replaced the saved one can never be "the saved step" again.
        if self.saved_step.is_some_and(|s| s >= self.history.current()) {
            self.saved_step = None;
        }
    }

    fn set_doc(&mut self, doc: Document) {
        self.doc = doc;
        self.stroke = None;
        self.mark_all();
    }

    /// Bring the GPU's copy of the picture up to date.
    fn upload(&mut self, ctx: &egui::Context) {
        let (w, h) = (self.doc.width(), self.doc.height());
        let (cols, rows) = (
            (w as i32 + CHUNK - 1) / CHUNK,
            (h as i32 + CHUNK - 1) / CHUNK,
        );
        let opts = egui::TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Linear,
            ..Default::default()
        };
        if self.tex_size != (w, h) {
            self.textures.clear();
            for cy in 0..rows {
                for cx in 0..cols {
                    let r = Rect::new(cx * CHUNK, cy * CHUNK, (cx + 1) * CHUNK, (cy + 1) * CHUNK)
                        .intersect(self.doc.bounds());
                    let img = color_image(r, &self.doc.composite(r));
                    self.textures
                        .push(ctx.load_texture(format!("canvas-{cx}-{cy}"), img, opts));
                }
            }
            self.tex_size = (w, h);
            self.pending = Rect::empty();
            return;
        }
        let dirty = self.pending.intersect(self.doc.bounds());
        self.pending = Rect::empty();
        if dirty.is_empty() {
            return;
        }
        for cy in dirty.y0 / CHUNK..=(dirty.y1 - 1) / CHUNK {
            for cx in dirty.x0 / CHUNK..=(dirty.x1 - 1) / CHUNK {
                let r = dirty.intersect(Rect::new(
                    cx * CHUNK,
                    cy * CHUNK,
                    (cx + 1) * CHUNK,
                    (cy + 1) * CHUNK,
                ));
                let img = color_image(r, &self.doc.composite(r));
                let pos = [(r.x0 - cx * CHUNK) as usize, (r.y0 - cy * CHUNK) as usize];
                self.textures[(cy * cols + cx) as usize].set_partial(pos, img, opts);
            }
        }
    }
}

fn color_image(r: Rect, px: &[Px]) -> egui::ColorImage {
    let pixels = px
        .iter()
        .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
        .collect();
    egui::ColorImage::new([r.w() as usize, r.h() as usize], pixels)
}

fn color32(p: Px) -> Color32 {
    Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3])
}

pub struct App {
    pub editors: Vec<Editor>,
    pub current: usize,
    pub tool: Tool,
    pub primary: Px,
    pub secondary: Px,
    editing_secondary: bool,
    pub brush: BrushSettings,
    pub fill: FillSettings,
    pub dialog: Dialog,
    pub status: String,
    show_tools: bool,
    show_history: bool,
    show_layers: bool,
    show_colors: bool,
    last_dir: Option<PathBuf>,
    jpeg_quality: u8,
    untitled_count: u32,
    checker: Option<egui::TextureHandle>,
    cursor_at: Option<(i32, i32)>,
    /// The mouse button a brush stroke in progress is being made with.
    painting: Option<PointerButton>,
    /// Where the canvas is on screen (last frame).
    pub canvas_rect: egui::Rect,
    quit_confirmed: bool,
    queue: Vec<Cmd>,
}

const PALETTE: [[u8; 3]; 32] = [
    [0, 0, 0],
    [64, 64, 64],
    [255, 0, 0],
    [255, 106, 0],
    [255, 216, 0],
    [182, 255, 0],
    [76, 255, 0],
    [0, 255, 33],
    [0, 255, 144],
    [0, 255, 255],
    [0, 148, 255],
    [0, 38, 255],
    [72, 0, 255],
    [178, 0, 255],
    [255, 0, 220],
    [255, 0, 110],
    [255, 255, 255],
    [128, 128, 128],
    [127, 0, 0],
    [127, 51, 0],
    [127, 106, 0],
    [91, 127, 0],
    [38, 127, 0],
    [0, 127, 14],
    [0, 127, 70],
    [0, 127, 127],
    [0, 74, 127],
    [0, 19, 127],
    [33, 0, 127],
    [87, 0, 127],
    [127, 0, 110],
    [127, 0, 55],
];

impl App {
    pub fn new(paths: &[PathBuf]) -> App {
        let mut app = App {
            editors: vec![],
            current: 0,
            tool: Tool::Brush,
            primary: BLACK,
            secondary: WHITE,
            editing_secondary: false,
            brush: BrushSettings::default(),
            fill: FillSettings::default(),
            dialog: Dialog::None,
            status: String::new(),
            show_tools: true,
            show_history: true,
            show_layers: true,
            show_colors: true,
            last_dir: None,
            jpeg_quality: 95,
            untitled_count: 0,
            checker: None,
            cursor_at: None,
            painting: None,
            canvas_rect: egui::Rect::ZERO,
            quit_confirmed: false,
            queue: vec![],
        };
        for p in paths {
            app.open_path(p);
        }
        if app.editors.is_empty() {
            app.new_image(800, 600, WHITE);
        }
        app
    }

    pub fn new_image(&mut self, w: u32, h: u32, fill: Px) {
        self.untitled_count += 1;
        self.editors.push(Editor::new(
            Document::new(w, h, fill),
            "New Image",
            None,
            self.untitled_count,
        ));
        self.current = self.editors.len() - 1;
    }

    pub fn open_path(&mut self, p: &Path) {
        // Compare real locations so the same file isn't opened twice under two names.
        let real = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        if let Some(i) = self
            .editors
            .iter()
            .position(|e| e.path.as_deref() == Some(real.as_path()))
        {
            self.current = i;
            return;
        }
        match io::open(&real) {
            Ok(doc) => {
                self.last_dir = real.parent().map(Path::to_path_buf);
                // A fresh, untouched "Untitled" makes way for the opened image, as in paint.net.
                if self.editors.len() == 1
                    && self.editors[0].path.is_none()
                    && self.editors[0].history.len() == 1
                {
                    self.editors.clear();
                }
                self.editors
                    .push(Editor::new(doc, "Open Image", Some(real), 0));
                self.current = self.editors.len() - 1;
                self.status.clear();
            }
            Err(e) => self.dialog = Dialog::Message(e),
        }
    }

    /// Save the current image to `path`. Returns whether it worked.
    pub fn save_to(&mut self, path: &Path) -> bool {
        let quality = self.jpeg_quality;
        let Some(ed) = self.editors.get_mut(self.current) else {
            return false;
        };
        match io::save(&ed.doc, path, quality) {
            Err(e) => {
                self.dialog = Dialog::Message(e);
                false
            }
            Ok(()) => {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let flat_only = !io::keeps_layers(path);
                let layered = ed.doc.layers.len() > 1
                    || ed.doc.layers.iter().any(|l| {
                        l.is_adjustment()
                            || !l.visible
                            || l.opacity < 255
                            || l.blend != BlendMode::Normal
                    });
                if flat_only && layered {
                    // The picture is on disk but the layers are not: still count as unsaved.
                    self.status = format!("Saved a flat copy as {name}. Your layers are not in that file: save as .ora to keep them.");
                } else {
                    ed.path = Some(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
                    ed.saved_step = Some(ed.history.current());
                    self.status = format!("Saved {name}.");
                }
                self.last_dir = path.parent().map(Path::to_path_buf);
                true
            }
        }
    }

    fn open_save_dialog(&mut self, then: After) {
        let Some(ed) = self.editors.get(self.current) else {
            return;
        };
        let layered = ed.doc.layers.len() > 1 || ed.doc.layers.iter().any(|l| l.is_adjustment());
        let stem = ed
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| ed.title());
        let ext = match ed
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_lowercase())
        {
            _ if layered => "ora".to_string(),
            Some(e) => e,
            None => "png".to_string(),
        };
        let dir = ed
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .or(self.last_dir.clone());
        self.dialog = Dialog::File(
            FileDialog::new(
                Mode::Save,
                dir.as_deref(),
                &format!("{stem}.{ext}"),
                self.jpeg_quality,
            ),
            then,
        );
    }

    /// Carry on with closing or quitting once the current image is safe to drop.
    fn proceed(&mut self, then: After) {
        match then {
            After::Nothing => {}
            After::CloseTab => {
                if self.current < self.editors.len() {
                    self.editors.remove(self.current);
                    self.current = self.current.min(self.editors.len().saturating_sub(1));
                }
            }
            After::Quit => {
                // Drop this image and ask about the next unsaved one, if any.
                if self.current < self.editors.len() {
                    self.editors.remove(self.current);
                }
                self.run(Cmd::Quit);
            }
        }
    }

    pub fn run(&mut self, cmd: Cmd) {
        // Menus stay usable while a dialog is open only for things that can't conflict with it.
        if !matches!(self.dialog, Dialog::None)
            && !matches!(
                cmd,
                Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::ZoomActual
            )
        {
            return;
        }
        match cmd {
            Cmd::New => {
                let (w, h) = self
                    .editors
                    .get(self.current)
                    .map_or((800, 600), |e| (e.doc.width(), e.doc.height()));
                self.dialog = Dialog::NewImage {
                    w,
                    h,
                    transparent: false,
                };
            }
            Cmd::Open => {
                self.dialog = Dialog::File(
                    FileDialog::new(Mode::Open, self.last_dir.as_deref(), "", self.jpeg_quality),
                    After::Nothing,
                )
            }
            Cmd::Save => match self.editors.get(self.current).and_then(|e| e.path.clone()) {
                Some(p) => {
                    self.save_to(&p);
                }
                None => self.open_save_dialog(After::Nothing),
            },
            Cmd::SaveAs => self.open_save_dialog(After::Nothing),
            Cmd::Close => match self.editors.get(self.current) {
                Some(e) if e.unsaved() => {
                    self.dialog = Dialog::Unsaved {
                        then: After::CloseTab,
                    }
                }
                Some(_) => self.proceed(After::CloseTab),
                None => {}
            },
            Cmd::Quit => match self.editors.iter().position(|e| e.unsaved()) {
                Some(i) => {
                    self.current = i;
                    self.dialog = Dialog::Unsaved { then: After::Quit };
                }
                None => self.quit_confirmed = true,
            },
            Cmd::SwapColors => std::mem::swap(&mut self.primary, &mut self.secondary),
            Cmd::ResetColors => (self.primary, self.secondary) = (BLACK, WHITE),
            _ => self.run_on_image(cmd),
        }
    }

    fn run_on_image(&mut self, cmd: Cmd) {
        let Some(ed) = self.editors.get_mut(self.current) else {
            return;
        };
        let mut note = "";
        match cmd {
            Cmd::Undo => match ed.history.undo() {
                Some(d) => ed.set_doc(d),
                None => note = "Nothing to undo.",
            },
            Cmd::Redo => match ed.history.redo() {
                Some(d) => ed.set_doc(d),
                None => note = "Nothing to redo.",
            },
            Cmd::AddLayer => {
                ed.doc.add_layer();
                ed.commit("Add New Layer");
            }
            Cmd::DuplicateLayer => {
                ed.doc.duplicate_active();
                ed.commit("Duplicate Layer");
                ed.mark_all();
            }
            Cmd::DeleteLayer => {
                if ed.doc.delete_active() {
                    ed.commit("Delete Layer");
                    ed.mark_all();
                } else {
                    note = "An image needs at least one layer.";
                }
            }
            Cmd::LayerUp | Cmd::LayerDown => {
                let up = cmd == Cmd::LayerUp;
                if ed.doc.move_active(if up { 1 } else { -1 }) {
                    ed.commit(if up {
                        "Move Layer Up"
                    } else {
                        "Move Layer Down"
                    });
                    ed.mark_all();
                }
            }
            Cmd::MergeDown => {
                if ed.doc.merge_down() {
                    ed.commit("Merge Layer Down");
                    ed.mark_all();
                } else if ed.doc.active == 0 {
                    note = "There is no layer beneath this one.";
                } else {
                    note = "The layer beneath is an adjustment layer, so there are no pixels to merge into.";
                }
            }
            Cmd::Flatten => {
                if ed.doc.layers.len() > 1 || ed.doc.layers[0].is_adjustment() {
                    ed.doc.flatten();
                    ed.commit("Flatten");
                    ed.mark_all();
                }
            }
            Cmd::LayerProps => {
                self.dialog = Dialog::LayerProps {
                    before: ed.doc.clone(),
                }
            }
            Cmd::AddAdjustment(i) => {
                ed.doc.add_adjustment_layer(Adjustment::KINDS[i]);
                ed.commit("Add Adjustment Layer");
                ed.mark_all();
                if Adjustment::KINDS[i].has_settings() {
                    self.dialog = Dialog::LayerProps {
                        before: ed.doc.clone(),
                    };
                }
            }
            Cmd::Adjust(i) => {
                let adj = Adjustment::KINDS[i];
                if ed.doc.layers[ed.doc.active].is_adjustment() {
                    note = "This is an adjustment layer. Pick a layer with pixels, or change this layer's settings with F4.";
                } else if adj.has_settings() {
                    self.dialog = Dialog::Adjust {
                        before: ed.doc.clone(),
                        adj,
                    };
                } else {
                    ed.doc.apply_adjustment(&adj);
                    ed.commit(adj.name());
                    ed.mark_all();
                }
            }
            Cmd::FlipH | Cmd::FlipV | Cmd::RotCw | Cmd::RotCcw | Cmd::Rot180 => {
                let label = match cmd {
                    Cmd::FlipH => {
                        ed.doc.flip_horizontal();
                        "Flip Horizontal"
                    }
                    Cmd::FlipV => {
                        ed.doc.flip_vertical();
                        "Flip Vertical"
                    }
                    Cmd::RotCw => {
                        ed.doc.rotate_cw();
                        "Rotate 90° Clockwise"
                    }
                    Cmd::RotCcw => {
                        ed.doc.rotate_ccw();
                        "Rotate 90° Counter-Clockwise"
                    }
                    _ => {
                        ed.doc.rotate_180();
                        "Rotate 180°"
                    }
                };
                ed.commit(label);
                ed.mark_all();
            }
            Cmd::ZoomIn => ed.zoom = (ed.zoom * 1.25).min(64.0),
            Cmd::ZoomOut => ed.zoom = (ed.zoom / 1.25).max(0.01),
            Cmd::ZoomActual => (ed.zoom, ed.pan) = (1.0, Vec2::ZERO),
            Cmd::ZoomFit => ed.fit_pending = true,
            _ => {}
        }
        if !note.is_empty() {
            self.status = note.to_string();
        }
    }

    /// Draw the whole window. Separate from `eframe::App` so tests can drive it without a display.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.menu_bar(ui);
        self.tool_bar(ui);
        self.status_bar(ui);
        self.tab_bar(ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(28, 28, 28)))
            .show(ui, |ui| self.canvas(ui));
        let area = ctx.content_rect();
        self.tools_window(&ctx, area);
        self.colors_window(&ctx, area);
        self.history_window(&ctx, area);
        self.layers_window(&ctx, area);
        self.dialogs(&ctx);
        for cmd in std::mem::take(&mut self.queue) {
            self.run(cmd);
        }

        // Closing the window with unsaved work asks first.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_confirmed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if matches!(self.dialog, Dialog::None) {
                self.run(Cmd::Quit);
            }
        }
        if self.quit_confirmed {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let title = match self.editors.get(self.current) {
            Some(e) => format!(
                "{}{} - Nouveau Aesthete",
                e.title(),
                if e.unsaved() { "*" } else { "" }
            ),
            None => "Nouveau Aesthete".into(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        for (m, k, cmd) in SHORTCUTS {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(*m, *k))) {
                self.queue.push(*cmd);
            }
        }
        for (key, flag) in [(Key::F5, 0), (Key::F6, 1), (Key::F7, 2), (Key::F8, 3)] {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                let f = [
                    &mut self.show_tools,
                    &mut self.show_history,
                    &mut self.show_layers,
                    &mut self.show_colors,
                ];
                *f[flag] = !*f[flag];
            }
        }
        // Single letters pick tools, unless they are being typed into a text box.
        if ctx.egui_wants_keyboard_input() || !matches!(self.dialog, Dialog::None) {
            return;
        }
        ctx.input(|i| {
            if i.modifiers.any() {
                return;
            }
            for t in Tool::ALL {
                if i.key_pressed(t.key()) {
                    self.tool = t;
                }
            }
            if i.key_pressed(Key::X) {
                self.queue.push(Cmd::SwapColors);
            }
            // [ and ] change the brush width, as in paint.net.
            if i.key_pressed(Key::OpenBracket) {
                self.brush.width =
                    (self.brush.width - if self.brush.width > 10.0 { 5.0 } else { 1.0 }).max(1.0);
            }
            if i.key_pressed(Key::CloseBracket) {
                self.brush.width = (self.brush.width
                    + if self.brush.width >= 10.0 { 5.0 } else { 1.0 })
                .min(2000.0);
            }
        });
    }

    fn item(&mut self, ui: &mut egui::Ui, label: &str, cmd: Cmd) {
        if ui
            .add(egui::Button::new(label).shortcut_text(shortcut_text(cmd)))
            .clicked()
        {
            self.queue.push(cmd);
            ui.close();
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    self.item(ui, "New…", Cmd::New);
                    self.item(ui, "Open…", Cmd::Open);
                    ui.separator();
                    self.item(ui, "Save", Cmd::Save);
                    self.item(ui, "Save As…", Cmd::SaveAs);
                    ui.separator();
                    self.item(ui, "Close", Cmd::Close);
                    self.item(ui, "Exit", Cmd::Quit);
                });
                ui.menu_button("Edit", |ui| {
                    self.item(ui, "Undo", Cmd::Undo);
                    self.item(ui, "Redo", Cmd::Redo);
                });
                ui.menu_button("View", |ui| {
                    self.item(ui, "Zoom In", Cmd::ZoomIn);
                    self.item(ui, "Zoom Out", Cmd::ZoomOut);
                    self.item(ui, "Zoom to Window", Cmd::ZoomFit);
                    self.item(ui, "Actual Size", Cmd::ZoomActual);
                });
                ui.menu_button("Image", |ui| {
                    self.item(ui, "Flip Horizontal", Cmd::FlipH);
                    self.item(ui, "Flip Vertical", Cmd::FlipV);
                    ui.separator();
                    self.item(ui, "Rotate 90° Clockwise", Cmd::RotCw);
                    self.item(ui, "Rotate 90° Counter-Clockwise", Cmd::RotCcw);
                    self.item(ui, "Rotate 180°", Cmd::Rot180);
                    ui.separator();
                    self.item(ui, "Flatten", Cmd::Flatten);
                });
                ui.menu_button("Layers", |ui| {
                    self.item(ui, "Add New Layer", Cmd::AddLayer);
                    ui.menu_button("Add Adjustment Layer", |ui| {
                        for (i, a) in Adjustment::KINDS.iter().enumerate() {
                            if ui.button(a.name()).clicked() {
                                self.queue.push(Cmd::AddAdjustment(i));
                                ui.close();
                            }
                        }
                    });
                    self.item(ui, "Delete Layer", Cmd::DeleteLayer);
                    self.item(ui, "Duplicate Layer", Cmd::DuplicateLayer);
                    self.item(ui, "Merge Layer Down", Cmd::MergeDown);
                    ui.separator();
                    self.item(ui, "Move Layer Up", Cmd::LayerUp);
                    self.item(ui, "Move Layer Down", Cmd::LayerDown);
                    ui.separator();
                    self.item(ui, "Layer Properties…", Cmd::LayerProps);
                });
                ui.menu_button("Adjustments", |ui| {
                    for (i, a) in Adjustment::KINDS.iter().enumerate() {
                        let label = if a.has_settings() {
                            format!("{}…", a.name())
                        } else {
                            a.name().to_string()
                        };
                        self.item(ui, &label, Cmd::Adjust(i));
                    }
                });
                ui.menu_button("Window", |ui| {
                    for (label, key, flag) in [
                        ("Tools", "F5", &mut self.show_tools),
                        ("History", "F6", &mut self.show_history),
                        ("Layers", "F7", &mut self.show_layers),
                        ("Colors", "F8", &mut self.show_colors),
                    ] {
                        if ui
                            .add(egui::Button::new(label).selected(*flag).shortcut_text(key))
                            .clicked()
                        {
                            *flag = !*flag;
                            ui.close();
                        }
                    }
                });
            });
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(self.tool.name());
                ui.separator();
                match self.tool {
                    Tool::Brush | Tool::Eraser => {
                        ui.label("Width:");
                        ui.add(
                            egui::DragValue::new(&mut self.brush.width)
                                .range(1.0..=2000.0)
                                .speed(0.25)
                                .max_decimals(0),
                        );
                        ui.label("Hardness:");
                        let mut pct = self.brush.hardness * 100.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut pct, 0.0..=100.0)
                                    .suffix("%")
                                    .max_decimals(0),
                            )
                            .changed()
                        {
                            self.brush.hardness = pct / 100.0;
                        }
                        ui.checkbox(&mut self.brush.antialias, "Antialiasing");
                    }
                    Tool::Fill => {
                        ui.label("Tolerance:");
                        let mut pct = self.fill.tolerance * 100.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut pct, 0.0..=100.0)
                                    .suffix("%")
                                    .max_decimals(0),
                            )
                            .changed()
                        {
                            self.fill.tolerance = pct / 100.0;
                        }
                        ui.selectable_value(&mut self.fill.contiguous, true, "Contiguous");
                        ui.selectable_value(&mut self.fill.contiguous, false, "Global");
                    }
                    _ => {
                        ui.weak(self.tool.hint());
                    }
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let text = if self.status.is_empty() {
                    self.tool.hint()
                } else {
                    self.status.as_str()
                };
                ui.label(text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(e) = self.editors.get(self.current) {
                        ui.monospace(format!("{:.0}%", e.zoom * 100.0));
                        ui.separator();
                        match self.cursor_at {
                            Some((x, y)) => ui.monospace(format!("{x}, {y}")),
                            None => ui.monospace("       "),
                        };
                        ui.separator();
                        ui.monospace(format!("{} × {}", e.doc.width(), e.doc.height()));
                    }
                });
            });
        });
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        if self.editors.len() < 2 {
            return;
        }
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for i in 0..self.editors.len() {
                    let e = &self.editors[i];
                    let label = format!("{}{}", e.title(), if e.unsaved() { "*" } else { "" });
                    if ui.selectable_label(i == self.current, label).clicked()
                        && matches!(self.dialog, Dialog::None)
                    {
                        self.current = i;
                    }
                }
            });
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let view = response.rect;
        self.canvas_rect = view;
        let ctx = ui.ctx().clone();
        let busy = !matches!(self.dialog, Dialog::None);
        let (tool, brush, fill, primary, secondary) = (
            self.tool,
            self.brush,
            self.fill,
            self.primary,
            self.secondary,
        );
        let Some(ed) = self.editors.get_mut(self.current) else {
            painter.text(
                view.center(),
                egui::Align2::CENTER_CENTER,
                "No image open. File → New or Open.",
                egui::FontId::proportional(16.0),
                Color32::GRAY,
            );
            self.cursor_at = None;
            return;
        };
        let size = Vec2::new(ed.doc.width() as f32, ed.doc.height() as f32);
        if ed.fit_pending && view.width() > 50.0 {
            let fit = ((view.width() - 40.0) / size.x).min((view.height() - 40.0) / size.y);
            ed.zoom = fit.clamp(0.01, 1.0).max(0.01);
            ed.pan = Vec2::ZERO;
            ed.fit_pending = false;
        }

        // Scrolling moves around; Ctrl+scroll zooms about the pointer.
        if response.contains_pointer() {
            let (scroll, zoom, at) =
                ctx.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0 {
                let before = ed.zoom;
                ed.zoom = (ed.zoom * zoom).clamp(0.01, 64.0);
                if let Some(at) = at {
                    // Keep the image point under the pointer where it is.
                    let rel = at - view.center() - ed.pan;
                    ed.pan -= rel * (ed.zoom / before - 1.0);
                }
            } else if scroll != Vec2::ZERO {
                ed.pan += scroll;
            }
        }
        if response.dragged_by(PointerButton::Middle)
            || (tool == Tool::Pan && response.dragged_by(PointerButton::Primary))
        {
            ed.pan += response.drag_delta();
        }

        let origin = view.center() + ed.pan - size * ed.zoom / 2.0;
        let zoom = ed.zoom;
        let to_image = |p: Pos2| ((p.x - origin.x) / zoom, (p.y - origin.y) / zoom);
        let hover = response.hover_pos().map(to_image);
        self.cursor_at = hover
            .map(|(x, y)| (x.floor() as i32, y.floor() as i32))
            .filter(|(x, y)| ed.doc.bounds().contains(*x, *y));

        // Tools.
        let button = [PointerButton::Primary, PointerButton::Secondary]
            .into_iter()
            .find(|b| ctx.input(|i| i.pointer.button_down(*b)));
        let mut note = None;
        if busy || !matches!(tool, Tool::Brush | Tool::Eraser) {
            self.painting = None;
        }
        if !busy {
            match tool {
                Tool::Brush | Tool::Eraser => {
                    // Start the moment a button goes down over the canvas (a single click
                    // paints a dot), and keep going until it comes up, even off the edge.
                    let (went_down, latest) = ctx.input(|i| {
                        let b = [PointerButton::Primary, PointerButton::Secondary]
                            .into_iter()
                            .find(|b| i.pointer.button_pressed(*b));
                        (b, i.pointer.latest_pos())
                    });
                    if self.painting.is_none() && response.contains_pointer() {
                        self.painting = went_down;
                    }
                    if self
                        .painting
                        .is_some_and(|b| !ctx.input(|i| i.pointer.button_down(b)))
                        && went_down.is_none()
                    {
                        self.painting = None;
                    }
                    let button = self.painting;
                    let pos = latest.map(to_image);
                    if let (true, Some((x, y))) = (button.is_some(), pos) {
                        let active = ed.doc.active;
                        let layer = &mut ed.doc.layers[active];
                        if layer.is_adjustment() {
                            note = Some("This is an adjustment layer. Pick a layer with pixels to paint on.");
                        } else if !layer.visible {
                            note = Some("This layer is hidden. Show it in the Layers window to paint on it.");
                        } else if let LayerKind::Raster(surface) = &mut layer.kind {
                            let stroke = ed.stroke.get_or_insert_with(|| {
                                let color = if button == Some(PointerButton::Secondary) {
                                    secondary
                                } else {
                                    primary
                                };
                                let kind = if tool == Tool::Eraser {
                                    StrokeKind::Erase
                                } else {
                                    StrokeKind::Paint
                                };
                                // The eraser removes fully whatever the color's own transparency.
                                let color = if tool == Tool::Eraser {
                                    [0, 0, 0, 255]
                                } else {
                                    color
                                };
                                Stroke::begin(surface, kind, color, brush)
                            });
                            let dirty = stroke.to(surface, x, y);
                            ed.pending = ed.pending.union(dirty);
                        }
                    } else if ed.stroke.take().is_some() {
                        ed.commit(if tool == Tool::Eraser {
                            "Eraser"
                        } else {
                            "Paintbrush"
                        });
                    }
                }
                Tool::Fill | Tool::Picker | Tool::Zoom => {
                    let clicked = [PointerButton::Primary, PointerButton::Secondary]
                        .into_iter()
                        .find(|b| response.clicked_by(*b));
                    if let (Some(b), Some((x, y))) =
                        (clicked, response.interact_pointer_pos().map(to_image))
                    {
                        let (px, py) = (x.floor() as i32, y.floor() as i32);
                        let second = b == PointerButton::Secondary;
                        match tool {
                            Tool::Fill => {
                                let active = ed.doc.active;
                                match &mut ed.doc.layers[active].kind {
                                    LayerKind::Adjustment(_) => note = Some("This is an adjustment layer. Pick a layer with pixels to fill."),
                                    LayerKind::Raster(s) => {
                                        let dirty = bucket_fill(s, px, py, if second { secondary } else { primary }, fill);
                                        if !dirty.is_empty() {
                                            ed.mark(dirty);
                                            ed.commit("Paint Bucket");
                                        }
                                    }
                                }
                            }
                            Tool::Picker => {
                                if ed.doc.bounds().contains(px, py) {
                                    let c = ed.doc.composite(Rect::new(px, py, px + 1, py + 1))[0];
                                    if second {
                                        self.secondary = c;
                                    } else {
                                        self.primary = c;
                                    }
                                }
                            }
                            _ => {
                                let before = ed.zoom;
                                ed.zoom = if second {
                                    (ed.zoom / 1.5).max(0.01)
                                } else {
                                    (ed.zoom * 1.5).min(64.0)
                                };
                                let at = Pos2::new(origin.x + x * before, origin.y + y * before);
                                let rel = at - view.center() - ed.pan;
                                ed.pan -= rel * (ed.zoom / before - 1.0);
                            }
                        }
                    }
                }
                Tool::Pan => {}
            }
        }
        if let Some(n) = note {
            self.status = n.to_string();
        } else if button.is_some() && response.is_pointer_button_down_on() {
            self.status.clear();
        }

        // Draw: transparency checkerboard, the picture, an outline.
        ed.upload(&ctx);
        let origin = view.center() + ed.pan - size * ed.zoom / 2.0;
        let image_rect = egui::Rect::from_min_size(origin, size * ed.zoom);
        let painter = painter.with_clip_rect(view);
        let checker = self.checker.get_or_insert_with(|| {
            let (a, b) = (Color32::from_gray(255), Color32::from_gray(204));
            let opts = egui::TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                ..egui::TextureOptions::NEAREST
            };
            ctx.load_texture(
                "checker",
                egui::ColorImage::new([2, 2], vec![a, b, b, a]),
                opts,
            )
        });
        let shown = image_rect.intersect(view);
        if shown.is_positive() {
            // Squares stay 8 points on screen whatever the zoom.
            let uv = egui::Rect::from_min_max(
                ((shown.min - origin) / 16.0).to_pos2(),
                ((shown.max - origin) / 16.0).to_pos2(),
            );
            painter.image(checker.id(), shown, uv, Color32::WHITE);
        }
        let cols = (ed.doc.width() as i32 + CHUNK - 1) / CHUNK;
        let full_uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for (i, tex) in ed.textures.iter().enumerate() {
            let (cx, cy) = (i as i32 % cols, i as i32 / cols);
            let [tw, th] = tex.resolution();
            let min = origin + Vec2::new((cx * CHUNK) as f32, (cy * CHUNK) as f32) * ed.zoom;
            let r = egui::Rect::from_min_size(min, Vec2::new(tw as f32, th as f32) * ed.zoom);
            if r.intersects(view) {
                painter.image(tex.id(), r, full_uv, Color32::WHITE);
            }
        }
        painter.rect_stroke(
            image_rect.expand(1.0),
            0.0,
            egui::Stroke::new(1.0, Color32::from_gray(90)),
            egui::StrokeKind::Outside,
        );

        // The brush's outline follows the pointer.
        if let (Tool::Brush | Tool::Eraser, Some(p)) = (tool, response.hover_pos()) {
            let r = (brush.width / 2.0 * ed.zoom).max(1.0);
            painter.circle_stroke(p, r + 1.0, egui::Stroke::new(1.0, Color32::BLACK));
            painter.circle_stroke(p, r, egui::Stroke::new(1.0, Color32::WHITE));
        }
        if ed.stroke.is_some() {
            ctx.request_repaint();
        }
    }

    fn tools_window(&mut self, ctx: &egui::Context, area: egui::Rect) {
        let mut open = self.show_tools;
        egui::Window::new("Tools")
            .open(&mut open)
            .auto_sized()
            .default_pos(area.left_top() + Vec2::new(12.0, 70.0))
            .show(ctx, |ui| {
                for t in Tool::ALL {
                    let label = format!("{}  ({})", t.name(), t.key().name());
                    if ui
                        .add_sized(
                            [150.0, 22.0],
                            egui::Button::selectable(self.tool == t, label),
                        )
                        .on_hover_text(t.hint())
                        .clicked()
                    {
                        self.tool = t;
                    }
                }
            });
        self.show_tools = open;
    }

    fn colors_window(&mut self, ctx: &egui::Context, area: egui::Rect) {
        let mut open = self.show_colors;
        egui::Window::new("Colors")
            .open(&mut open)
            .auto_sized()
            .default_pos(area.left_bottom() + Vec2::new(12.0, -470.0))
            .show(ctx, |ui| {
                ui.set_max_width(246.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.editing_secondary, false, "Primary");
                    ui.selectable_value(&mut self.editing_secondary, true, "Secondary");
                    if ui
                        .button("Swap")
                        .on_hover_text("Swap primary and secondary (X)")
                        .clicked()
                    {
                        self.queue.push(Cmd::SwapColors);
                    }
                    if ui
                        .button("Reset")
                        .on_hover_text("Black and white")
                        .clicked()
                    {
                        self.queue.push(Cmd::ResetColors);
                    }
                });
                ui.horizontal(|ui| {
                    for (label, c) in [("Primary", self.primary), ("Secondary", self.secondary)] {
                        let (r, p) =
                            ui.allocate_painter(Vec2::new(40.0, 24.0), egui::Sense::hover());
                        p.rect_filled(r.rect, 2.0, Color32::WHITE);
                        p.rect_filled(r.rect, 2.0, color32(c));
                        p.rect_stroke(
                            r.rect,
                            2.0,
                            egui::Stroke::new(1.0, Color32::GRAY),
                            egui::StrokeKind::Inside,
                        );
                        r.on_hover_text(format!(
                            "{label}: #{:02X}{:02X}{:02X}, opacity {}",
                            c[0], c[1], c[2], c[3]
                        ));
                    }
                });
                ui.spacing_mut().slider_width = 180.0; // the picker's square is this wide
                let target = if self.editing_secondary {
                    &mut self.secondary
                } else {
                    &mut self.primary
                };
                let mut c = color32(*target);
                if egui::color_picker::color_picker_color32(
                    ui,
                    &mut c,
                    egui::color_picker::Alpha::OnlyBlend,
                ) {
                    *target = c.to_srgba_unmultiplied();
                }
                ui.separator();
                for row in PALETTE.chunks(16) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(1.0);
                        for rgb in row {
                            let (r, p) =
                                ui.allocate_painter(Vec2::splat(14.0), egui::Sense::click());
                            p.rect_filled(r.rect, 0.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                            let px = [rgb[0], rgb[1], rgb[2], 255];
                            if r.clicked() {
                                self.primary = px;
                            }
                            if r.secondary_clicked() {
                                self.secondary = px;
                            }
                        }
                    });
                }
                ui.weak("Left-click: primary. Right-click: secondary.");
            });
        self.show_colors = open;
    }

    fn history_window(&mut self, ctx: &egui::Context, area: egui::Rect) {
        let mut open = self.show_history;
        let busy = !matches!(self.dialog, Dialog::None);
        let mut jump = None;
        egui::Window::new("History")
            .open(&mut open)
            .default_size([190.0, 200.0])
            .default_pos(area.right_top() + Vec2::new(-215.0, 70.0))
            .show(ctx, |ui| {
                let Some(ed) = self.editors.get(self.current) else {
                    return;
                };
                let current = ed.history.current();
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, label) in ed.history.labels().enumerate() {
                            let text = if i > current {
                                egui::RichText::new(label).weak().italics()
                            } else {
                                egui::RichText::new(label)
                            };
                            let r = ui.selectable_label(i == current, text);
                            if r.clicked() && !busy {
                                jump = Some(i);
                            }
                            if i == current && ui.ctx().input(|inp| inp.pointer.any_released()) {
                                r.scroll_to_me(None);
                            }
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(ed.history.can_undo(), egui::Button::new("Undo"))
                        .clicked()
                    {
                        self.queue.push(Cmd::Undo);
                    }
                    if ui
                        .add_enabled(ed.history.can_redo(), egui::Button::new("Redo"))
                        .clicked()
                    {
                        self.queue.push(Cmd::Redo);
                    }
                });
            });
        self.show_history = open;
        if let (Some(i), Some(ed)) = (jump, self.editors.get_mut(self.current)) {
            let d = ed.history.jump(i);
            ed.set_doc(d);
        }
    }

    fn layers_window(&mut self, ctx: &egui::Context, area: egui::Rect) {
        let mut open = self.show_layers;
        let busy = !matches!(self.dialog, Dialog::None);
        egui::Window::new("Layers")
            .open(&mut open)
            .default_size([190.0, 220.0])
            .default_pos(area.right_bottom() + Vec2::new(-215.0, -390.0))
            .show(ctx, |ui| {
                let Some(ed) = self.editors.get_mut(self.current) else {
                    return;
                };
                let mut toggled = false;
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Top of the stack first, as it appears in the picture.
                        for i in (0..ed.doc.layers.len()).rev() {
                            ui.horizontal(|ui| {
                                let l = &mut ed.doc.layers[i];
                                if ui
                                    .add_enabled(
                                        !busy,
                                        egui::Checkbox::without_text(&mut l.visible),
                                    )
                                    .on_hover_text("Show or hide this layer")
                                    .changed()
                                {
                                    toggled = true;
                                }
                                let name = if l.is_adjustment() {
                                    format!("◐ {}", l.name)
                                } else {
                                    l.name.clone()
                                };
                                let r = ui.selectable_label(i == ed.doc.active, name);
                                if r.clicked() && !busy {
                                    ed.doc.active = i;
                                }
                                if r.double_clicked() && !busy {
                                    ed.doc.active = i;
                                    self.queue.push(Cmd::LayerProps);
                                }
                            });
                        }
                    });
                if toggled {
                    ed.commit("Layer Visibility");
                    ed.mark_all();
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    for (label, tip, cmd) in [
                        ("Add", "Add New Layer", Cmd::AddLayer),
                        ("Del", "Delete Layer", Cmd::DeleteLayer),
                        ("Dup", "Duplicate Layer", Cmd::DuplicateLayer),
                        ("Merge", "Merge Layer Down", Cmd::MergeDown),
                        ("Up", "Move Layer Up", Cmd::LayerUp),
                        ("Down", "Move Layer Down", Cmd::LayerDown),
                        ("Props", "Layer Properties (F4)", Cmd::LayerProps),
                    ] {
                        if ui.small_button(label).on_hover_text(tip).clicked() {
                            self.queue.push(cmd);
                        }
                    }
                    ui.menu_button("Adjust +", |ui| {
                        for (i, a) in Adjustment::KINDS.iter().enumerate() {
                            if ui.button(a.name()).clicked() {
                                self.queue.push(Cmd::AddAdjustment(i));
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Add an adjustment layer");
                });
            });
        self.show_layers = open;
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let centered = |title: &str| {
            egui::Window::new(title.to_string())
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        };
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        match std::mem::replace(&mut self.dialog, Dialog::None) {
            Dialog::None => {}
            Dialog::Message(text) => {
                let mut close = escape;
                centered("Nouveau Aesthete").show(ctx, |ui| {
                    ui.label(&text);
                    close |= ui.button("OK").clicked();
                });
                if !close {
                    self.dialog = Dialog::Message(text);
                }
            }
            Dialog::NewImage {
                mut w,
                mut h,
                mut transparent,
            } => {
                let (mut ok, mut cancel) = (false, escape);
                centered("New Image").show(ctx, |ui| {
                    egui::Grid::new("new").show(ui, |ui| {
                        ui.label("Width:");
                        ui.add(egui::DragValue::new(&mut w).range(1..=30000).suffix(" px"));
                        ui.end_row();
                        ui.label("Height:");
                        ui.add(egui::DragValue::new(&mut h).range(1..=30000).suffix(" px"));
                        ui.end_row();
                    });
                    ui.checkbox(&mut transparent, "Transparent background");
                    ui.horizontal(|ui| {
                        ok = ui.button("OK").clicked();
                        cancel |= ui.button("Cancel").clicked();
                    });
                });
                if ok {
                    self.new_image(w, h, if transparent { [0; 4] } else { WHITE });
                } else if !cancel {
                    self.dialog = Dialog::NewImage { w, h, transparent };
                }
            }
            Dialog::File(mut fd, then) => match fd.show(ctx) {
                Outcome::Pending => self.dialog = Dialog::File(fd, then),
                Outcome::Cancelled => self.last_dir = Some(fd.dir().to_path_buf()),
                Outcome::Chosen(path) => {
                    self.jpeg_quality = fd.quality;
                    if fd.mode == Mode::Open {
                        self.open_path(&path);
                    } else if self.save_to(&path) {
                        // Only close or quit if nothing is left unsaved (a flat copy doesn't count).
                        if then != After::Nothing
                            && self.editors.get(self.current).is_some_and(|e| !e.unsaved())
                        {
                            self.proceed(then);
                        }
                    }
                }
            },
            Dialog::Unsaved { then } => {
                let mut choice = if escape { Some(2) } else { None };
                let name = self
                    .editors
                    .get(self.current)
                    .map(|e| e.title())
                    .unwrap_or_default();
                centered("Unsaved Changes").show(ctx, |ui| {
                    ui.label(format!("{name} has changes that haven't been saved."));
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            choice = Some(0);
                        }
                        if ui.button("Don't Save").clicked() {
                            choice = Some(1);
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(2);
                        }
                    });
                });
                match choice {
                    None => self.dialog = Dialog::Unsaved { then },
                    Some(0) => self.open_save_dialog(then),
                    Some(1) => self.proceed(then),
                    Some(_) => {}
                }
            }
            Dialog::LayerProps { before } => {
                let Some(ed) = self.editors.get_mut(self.current) else {
                    return;
                };
                let (mut ok, mut cancel, mut changed) = (false, escape, false);
                let active = ed.doc.active;
                centered("Layer Properties").show(ctx, |ui| {
                    let l = &mut ed.doc.layers[active];
                    egui::Grid::new("props").num_columns(2).show(ui, |ui| {
                        ui.label("Name:");
                        ui.text_edit_singleline(&mut l.name);
                        ui.end_row();
                        ui.label("Visible:");
                        changed |= ui.checkbox(&mut l.visible, "").changed();
                        ui.end_row();
                        if !l.is_adjustment() {
                            ui.label("Blend mode:");
                            egui::ComboBox::from_id_salt("blend")
                                .selected_text(l.blend.name())
                                .show_ui(ui, |ui| {
                                    for m in BlendMode::ALL {
                                        changed |= ui
                                            .selectable_value(&mut l.blend, m, m.name())
                                            .changed();
                                    }
                                });
                            ui.end_row();
                        }
                        ui.label(if l.is_adjustment() {
                            "Strength:"
                        } else {
                            "Opacity:"
                        });
                        changed |= ui.add(egui::Slider::new(&mut l.opacity, 0..=255)).changed();
                        ui.end_row();
                    });
                    if let LayerKind::Adjustment(a) = &mut l.kind {
                        ui.separator();
                        changed |= adjustment_ui(ui, a);
                    }
                    ui.horizontal(|ui| {
                        ok = ui.button("OK").clicked();
                        cancel |= ui.button("Cancel").clicked();
                    });
                });
                if changed {
                    ed.mark_all();
                }
                if cancel {
                    ed.set_doc(before);
                } else if ok {
                    ed.commit("Layer Properties");
                } else {
                    self.dialog = Dialog::LayerProps { before };
                }
            }
            Dialog::Adjust { before, mut adj } => {
                let Some(ed) = self.editors.get_mut(self.current) else {
                    return;
                };
                let (mut ok, mut cancel) = (false, escape);
                let was = adj;
                centered(adj.name()).show(ctx, |ui| {
                    adjustment_ui(ui, &mut adj);
                    ui.horizontal(|ui| {
                        ok = ui.button("OK").clicked();
                        cancel |= ui.button("Cancel").clicked();
                        if ui.button("Reset").clicked() {
                            adj = *Adjustment::KINDS
                                .iter()
                                .find(|k| {
                                    std::mem::discriminant(*k) == std::mem::discriminant(&adj)
                                })
                                .unwrap();
                        }
                    });
                });
                if adj != was {
                    // Always preview from the untouched layer, never on top of the last preview.
                    ed.doc = before.clone();
                    ed.doc.apply_adjustment(&adj);
                    ed.mark_all();
                }
                if cancel {
                    ed.set_doc(before);
                } else if ok {
                    if !adj.is_identity() {
                        ed.commit(adj.name());
                    }
                } else {
                    self.dialog = Dialog::Adjust { before, adj };
                }
            }
        }
    }
}

/// Sliders for an adjustment's settings. Returns whether anything changed.
fn adjustment_ui(ui: &mut egui::Ui, a: &mut Adjustment) -> bool {
    let mut changed = false;
    match a {
        Adjustment::BrightnessContrast {
            brightness,
            contrast,
        } => {
            changed |= ui
                .add(egui::Slider::new(brightness, -100..=100).text("Brightness"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(contrast, -100..=100).text("Contrast"))
                .changed();
        }
        Adjustment::HueSaturation {
            hue,
            saturation,
            lightness,
        } => {
            changed |= ui
                .add(egui::Slider::new(hue, -180..=180).text("Hue"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(saturation, 0..=200).text("Saturation"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(lightness, -100..=100).text("Lightness"))
                .changed();
        }
        _ => {
            ui.weak("This adjustment has no settings.");
        }
    }
    changed
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}
