mod analysis;
mod app;
mod format;
mod graph;
mod luau_analyze;
mod luau_bridge;
mod model;
mod persistence;
mod project;
mod quickfix;
mod ui;
mod updater;
mod walkthrough;

use app::AnalyzerApp;
use eframe::egui::{self, Vec2};

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Luau Visual Analyzer")
            .with_inner_size(Vec2::new(1220.0, 820.0))
            .with_min_inner_size(Vec2::new(460.0, 560.0)),
        ..Default::default()
    };

    eframe::run_native(
        "Luau Visual Analyzer",
        options,
        Box::new(|creation_context| Ok(Box::new(AnalyzerApp::new(creation_context)))),
    )
}
