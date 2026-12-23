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
            // A debug showcase run can use its own persisted preferences and window.
            #[cfg(debug_assertions)]
            persistence_path: std::env::var_os("FRETFORGE_UI_TEST_PROFILE").map(Into::into),
            ..Default::default()
        },
        Box::new(|context| Ok(Box::new(ui::FretForge::new(context)))),
    )
}
