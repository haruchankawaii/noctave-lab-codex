use std::sync::{Arc, OnceLock};

pub const NAME: &str = "Noctave Lab";

pub fn icon() -> Arc<egui::IconData> {
    static ICON: OnceLock<Arc<egui::IconData>> = OnceLock::new();
    ICON.get_or_init(|| {
        Arc::new(
            eframe::icon_data::from_png_bytes(include_bytes!("../assets/branding/noctave-lab.png"))
                .expect("The embedded Noctave Lab icon is a PNG"),
        )
    })
    .clone()
}
