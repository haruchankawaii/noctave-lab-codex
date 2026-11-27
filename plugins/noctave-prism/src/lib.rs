mod params;
mod presets;
mod synth;
mod vst;

#[cfg(windows)]
#[path = "../../shared/favorites.rs"]
mod favorites;
#[cfg(windows)]
mod view;
