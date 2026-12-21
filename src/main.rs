#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use eframe::egui;

mod ui;

fn main() -> eframe::Result {
    ui::identify_process();
    eframe::run_native(
        "FretForge",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1140.0, 720.0])
                .with_min_inner_size([760.0, 500.0]),
            ..Default::default()
        },
        Box::new(|context| Ok(Box::new(ui::FretForge::new(context)))),
    )
}
