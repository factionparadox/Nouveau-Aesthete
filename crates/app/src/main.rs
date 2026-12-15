// SPDX-License-Identifier: GPL-3.0-or-later
//! Nouveau Aesthete: a paint.net-style image editor for Linux.

mod app;
mod files;
#[cfg(test)]
mod tests;

fn main() -> eframe::Result {
    let paths: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    if paths
        .iter()
        .any(|p| p.as_os_str() == "--version" || p.as_os_str() == "-V")
    {
        println!("Nouveau Aesthete {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Nouveau Aesthete")
            .with_app_id("nouveau-aesthete")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "nouveau-aesthete",
        options,
        Box::new(move |cc| {
            app::apply_theme(&cc.egui_ctx);
            Ok(Box::new(app::App::new(&paths)))
        }),
    )
}
