#![allow(dead_code)]
#[path = "phosphor_codepoints.rs"]
mod codepoints;

pub mod regular {
    pub use super::codepoints::*;
}

#[derive(Debug, Clone, Copy)]
pub enum Variant {
    Regular,
}

impl Variant {
    pub const fn font_bytes(&self) -> &'static [u8] {
        include_bytes!("../assets/fonts/Phosphor.ttf")
    }
}

pub fn add_to_fonts(fonts: &mut eframe::egui::FontDefinitions, variant: Variant) {
    let name = "phosphor";
    fonts.font_data.insert(
        name.into(),
        eframe::egui::FontData::from_static(variant.font_bytes()).into(),
    );
    if let Some(font_keys) = fonts.families.get_mut(&eframe::egui::FontFamily::Proportional) {
        let at = font_keys.len().min(1);
        font_keys.insert(at, name.into());
    }
    let mut keys = fonts
        .families
        .get(&eframe::egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if !keys.contains(&name.to_string()) {
        keys.insert(keys.len().min(1), name.into());
    }
    fonts
        .families
        .insert(eframe::egui::FontFamily::Name(name.into()), keys);
}
