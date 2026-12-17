mod bank;
#[path = "../../shared/sampled_space.rs"]
mod effects;
#[path = "../../shared/sampled_parameter.rs"]
mod parameter;
mod strings {
    pub mod engine;
    pub mod patch;
    #[cfg(test)]
    mod tests;
}
mod winds {
    pub mod engine;
    pub mod patch;
    #[cfg(test)]
    mod tests;
}
mod voices {
    pub mod engine;
    pub mod patch;
    #[cfg(test)]
    mod tests;
}
mod percussion {
    pub mod engine;
    pub mod patch;
    #[cfg(test)]
    mod tests;
}

pub mod contract;
mod engine;
mod gallery;
mod patch;
mod profile;
mod scenes;
mod state;
#[cfg(test)]
mod tests;

#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod favorites;
mod monitor;
#[cfg(windows)]
mod view;
mod vst;
