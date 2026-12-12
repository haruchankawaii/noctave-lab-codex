#[path = "../../shared/stereo_bank.rs"]
mod bank;
#[path = "../../shared/sampled_space.rs"]
mod effects;
mod engine;
#[cfg(windows)]
#[path = "../../shared/favorites.rs"]
mod favorites;
#[path = "../../shared/sampled_parameter.rs"]
mod parameter;
mod patch;
mod profile;
#[cfg(test)]
mod tests;
#[cfg(windows)]
#[path = "../../shared/sampled_view.rs"]
mod view;
#[path = "../../shared/sampled_vst.rs"]
mod vst;
