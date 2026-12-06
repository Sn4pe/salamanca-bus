//! Settings and favourites on disk, and the system's language and appearance.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

fn config_file(name: &str) -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("salbus").join(name))
}

fn favourites_path() -> Option<PathBuf> {
    config_file("favourites.json")
}

/// Only what the user picked; anything left out follows the system.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) lang: Option<String>,
}

pub(super) fn load_settings() -> Settings {
    config_file("settings.json")
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn save_settings(settings: &Settings) {
    let Some(path) = config_file("settings.json") else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, serde_json::to_string(settings).unwrap_or_default());
}

/// The locale variables first; if none says a language, macOS's preferred languages.
pub(super) fn system_spanish() -> bool {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C."));
    if let Some(locale) = locale {
        return locale.starts_with("es");
    }
    cfg!(target_os = "macos")
        && std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
            .is_ok_and(|out| {
                let text = String::from_utf8_lossy(&out.stdout);
                text.split('"')
                    .nth(1)
                    .is_some_and(|first| first.starts_with("es"))
            })
}

/// macOS's appearance setting; dark anywhere else, or if it cannot be read.
pub(super) fn system_light() -> bool {
    cfg!(target_os = "macos")
        && std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .is_ok_and(|out| !String::from_utf8_lossy(&out.stdout).contains("Dark"))
}

pub(super) fn load_favourites() -> Vec<String> {
    let saved: Vec<String> = favourites_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // Ids end up in a URL: keep only stop numbers.
    saved
        .into_iter()
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .collect()
}

pub(super) fn save_favourites(favourites: &[String]) {
    let Some(path) = favourites_path() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, serde_json::to_string(favourites).unwrap_or_default());
}
