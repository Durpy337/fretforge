#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use eframe::egui;

mod ui;

fn main() -> eframe::Result {
    ui::identify_process();
    // A debug showcase run can use its own persisted preferences and window.
    #[cfg(debug_assertions)]
    let storage = std::env::var_os("FRETFORGE_UI_TEST_PROFILE").map(std::path::PathBuf::from);
    #[cfg(not(debug_assertions))]
    let storage: Option<std::path::PathBuf> = None;
    let splash = ui::Splash::start(storage.as_deref());
    eframe::run_native(
        ui::APP_ID,
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1140.0, 720.0])
                .with_min_inner_size([760.0, 500.0])
                .with_icon(ui::icon()),
            persistence_path: storage,
            ..Default::default()
        },
        Box::new(|context| Ok(Box::new(ui::FretForge::new(context, splash)))),
    )
}
