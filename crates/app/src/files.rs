// SPDX-License-Identifier: GPL-3.0-or-later
//! Open and Save dialogs drawn by the app itself, so it needs no GTK, Qt or
//! desktop portal and looks the same everywhere.

use aesthete_core::io;
use eframe::egui;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Open,
    Save,
}

pub enum Outcome {
    Pending,
    Cancelled,
    Chosen(PathBuf),
}

pub struct FileDialog {
    pub mode: Mode,
    dir: PathBuf,
    pub name: String,
    path_text: String,
    dirs: Vec<String>,
    files: Vec<String>,
    error: Option<String>,
    replace: Option<PathBuf>,
    show_hidden: bool,
    /// JPEG quality, 1..=100.
    pub quality: u8,
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

impl FileDialog {
    pub fn new(mode: Mode, dir: Option<&Path>, name: &str, quality: u8) -> FileDialog {
        let dir = dir
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| {
                let pictures = home().join("Pictures");
                if pictures.is_dir() {
                    pictures
                } else {
                    home()
                }
            });
        let mut d = FileDialog {
            mode,
            dir: PathBuf::new(),
            name: name.to_string(),
            path_text: String::new(),
            dirs: vec![],
            files: vec![],
            error: None,
            replace: None,
            show_hidden: false,
            quality,
        };
        d.go(dir);
        d
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn go(&mut self, dir: PathBuf) {
        match std::fs::read_dir(&dir) {
            Err(e) => self.error = Some(format!("Can't open {}: {e}", dir.display())),
            Ok(rd) => {
                self.dirs.clear();
                self.files.clear();
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') && !self.show_hidden {
                        continue;
                    }
                    let path = e.path();
                    if path.is_dir() {
                        self.dirs.push(name);
                    } else if io::can_open(&path) {
                        self.files.push(name);
                    }
                }
                let key = |s: &String| s.to_lowercase();
                self.dirs.sort_by_key(key);
                self.files.sort_by_key(key);
                self.path_text = dir.display().to_string();
                self.dir = dir;
                self.error = None;
                self.replace = None;
            }
        }
    }

    /// Accept what is in the name box: a folder to enter, or the file to open or save.
    fn accept(&mut self) -> Outcome {
        let typed = self.name.trim();
        if typed.is_empty() {
            return Outcome::Pending;
        }
        let typed = match typed.strip_prefix("~/") {
            Some(rest) => home().join(rest),
            None => PathBuf::from(typed),
        };
        let path = if typed.is_absolute() {
            typed
        } else {
            self.dir.join(typed)
        };
        if path.is_dir() {
            self.name.clear();
            self.go(path);
            return Outcome::Pending;
        }
        match self.mode {
            Mode::Open => {
                if path.is_file() {
                    Outcome::Chosen(path)
                } else {
                    self.error = Some(format!("There is no file called {}.", path.display()));
                    Outcome::Pending
                }
            }
            Mode::Save => {
                let path = if path.extension().is_none() {
                    path.with_extension("png")
                } else {
                    path
                };
                if !io::can_open(&path) {
                    self.error = Some("End the name with a type: .png, .jpg, .webp, .bmp, .tiff, or .ora to keep layers.".into());
                    Outcome::Pending
                } else if path.exists() && self.replace.as_deref() != Some(&path) {
                    self.replace = Some(path);
                    Outcome::Pending
                } else {
                    Outcome::Chosen(path)
                }
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::Pending;
        let title = if self.mode == Mode::Open {
            "Open"
        } else {
            "Save As"
        };
        egui::Window::new(title)
            .collapsible(false)
            .resizable(true)
            .default_size([560.0, 420.0])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button("Up")
                        .on_hover_text("The folder containing this one")
                        .clicked()
                    {
                        if let Some(p) = self.dir.parent() {
                            self.go(p.to_path_buf());
                        }
                    }
                    if ui.button("Home").clicked() {
                        self.go(home());
                    }
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.path_text)
                            .desired_width(f32::INFINITY),
                    );
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.go(PathBuf::from(self.path_text.trim()));
                    }
                });
                ui.separator();
                let mut enter: Option<PathBuf> = None;
                let mut picked = false;
                let list_height = (ui.available_height() - 110.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for d in &self.dirs {
                            if ui.selectable_label(false, format!("[{d}]")).clicked() {
                                enter = Some(self.dir.join(d));
                            }
                        }
                        for f in &self.files {
                            let r = ui.selectable_label(self.name == *f, f);
                            if r.clicked() {
                                self.name = f.clone();
                                self.replace = None;
                            }
                            if r.double_clicked() {
                                self.name = f.clone();
                                picked = true;
                            }
                        }
                        if self.dirs.is_empty() && self.files.is_empty() {
                            ui.weak("No folders or pictures here.");
                        }
                    });
                if let Some(d) = enter {
                    self.go(d);
                }
                ui.separator();
                let mut go = picked;
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY),
                    );
                    if r.changed() {
                        self.replace = None;
                        self.error = None;
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        go = true;
                    }
                });
                if self.mode == Mode::Save {
                    let lower = self.name.to_lowercase();
                    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                        ui.add(egui::Slider::new(&mut self.quality, 1..=100).text("JPEG quality"));
                    } else if lower.ends_with(".ora") {
                        ui.weak("OpenRaster keeps your layers. Krita and GIMP can open it too.");
                    } else {
                        ui.weak("Use .ora to keep layers. Other types save one flat picture.");
                    }
                }
                if let Some(e) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                if let Some(p) = &self.replace {
                    let name = p
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("{name} already exists. Press Replace to overwrite it."),
                    );
                }
                ui.horizontal(|ui| {
                    let label = match (self.mode, self.replace.is_some()) {
                        (Mode::Open, _) => "Open",
                        (Mode::Save, false) => "Save",
                        (Mode::Save, true) => "Replace",
                    };
                    if ui.button(label).clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        outcome = Outcome::Cancelled;
                    }
                    if ui.checkbox(&mut self.show_hidden, "Show hidden").changed() {
                        self.go(self.dir.clone());
                    }
                });
                if go {
                    outcome = self.accept();
                }
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            outcome = Outcome::Cancelled;
        }
        outcome
    }

    /// For tests: type a name and press the confirm button.
    #[cfg(test)]
    pub fn confirm(&mut self, name: &str) -> Outcome {
        self.name = name.to_string();
        self.accept()
    }
}
