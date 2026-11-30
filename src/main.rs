#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod ui;

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "serialkit",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default().with_inner_size([960.0, 640.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(ui::SerialKit::new(cc)))),
    )
}
