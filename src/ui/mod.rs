mod app;
mod quickbar;
mod script;
mod session_tab;
mod theme;
mod transfer;

pub use app::SerialKit;

use eframe::egui;

fn choices<T: Copy + PartialEq + std::fmt::Debug>(
    ui: &mut egui::Ui,
    label: &str,
    selected: &mut T,
    values: &[T],
) {
    egui::ComboBox::from_id_salt(label)
        .selected_text(format!("{label}: {selected:?}"))
        .show_ui(ui, |ui| {
            for &value in values {
                ui.selectable_value(selected, value, format!("{value:?}"));
            }
        });
}
