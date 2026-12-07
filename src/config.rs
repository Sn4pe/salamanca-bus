//! Where salbus keeps its files: `$XDG_CONFIG_HOME/salbus`, else `~/.config/salbus`.

use std::fs;
use std::path::PathBuf;

pub fn file(name: &str) -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("salbus").join(name))
}

pub fn read(name: &str) -> Option<String> {
    fs::read_to_string(file(name)?).ok()
}

/// Best effort: losing a write only costs a setting or a pause.
pub fn write(name: &str, contents: &str) {
    let Some(path) = file(name) else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, contents);
}
