mod params;
mod presets;
#[cfg(test)]
mod showcase;
mod synth;
mod vst;

#[cfg(windows)]
mod editor;
#[cfg(windows)]
#[path = "../../shared/favorites.rs"]
#[allow(dead_code)]
mod favorites;
#[cfg(windows)]
mod view;
