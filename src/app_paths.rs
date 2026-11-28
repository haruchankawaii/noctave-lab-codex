use std::path::{Path, PathBuf};

pub fn installed_data_dir(application: &Path) -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    installed_data_dir_at(application, local_app_data.as_deref())
}

fn installed_data_dir_at(application: &Path, local_app_data: Option<&Path>) -> Option<PathBuf> {
    let data = local_app_data.filter(|path| path.is_absolute())?;
    application
        .join(".noctave-installed")
        .is_file()
        .then(|| data.join("Noctave Lab"))
}

pub fn script_directory(runtime: &Path, tool: &str) -> Option<PathBuf> {
    let relative = Path::new("scripts").join(tool);
    let installed = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|root| root.join(&relative)));
    [
        Some(runtime.join(&relative)),
        Some(runtime.join("..").join(&relative)),
        installed,
    ]
    .into_iter()
    .flatten()
    .find(|path| path.join("engine.py").is_file() && path.join("setup.ps1").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_app_keeps_writable_data_in_the_users_profile() {
        let install = tempfile::tempdir().unwrap();
        let profile = tempfile::tempdir().unwrap();
        assert_eq!(
            installed_data_dir_at(install.path(), Some(profile.path())),
            None
        );
        std::fs::write(install.path().join(".noctave-installed"), "installed").unwrap();
        assert_eq!(
            installed_data_dir_at(install.path(), Some(profile.path())),
            Some(profile.path().join("Noctave Lab"))
        );
    }
}
