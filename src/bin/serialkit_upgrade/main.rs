#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "串口升级",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_inner_size([440.0, 240.0])
                .with_min_inner_size([360.0, 200.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::UpgradeApp::new(cc)))),
    )
}
