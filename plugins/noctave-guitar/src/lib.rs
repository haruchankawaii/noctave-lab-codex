mod bank;
mod effects;
mod engine;
#[cfg(windows)]
#[path = "../../shared/favorites.rs"]
mod favorites;
mod patch;
mod profile;
#[cfg(windows)]
#[path = "../../shared/sampled_view.rs"]
mod view;
#[path = "../../shared/sampled_vst.rs"]
mod vst;
