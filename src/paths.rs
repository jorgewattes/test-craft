use std::path::PathBuf;

/// Both executables use the same data folder, independently of the working directory.
pub fn data_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let is_cargo = exe.components().any(|part| part.as_os_str() == "target")
                && matches!(
                    parent.file_name().and_then(|s| s.to_str()),
                    Some("debug" | "release")
                );
            if !is_cargo {
                if parent.join("installed.txt").exists() {
                    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                        return PathBuf::from(local).join("Test Craft").join("data");
                    }
                }
                return parent.join("data");
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data")
}
