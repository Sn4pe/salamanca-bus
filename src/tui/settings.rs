//! Settings and favourites on disk, and the system's language and appearance.

use std::fs;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::api::Lang;

use super::theme::Appearance;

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
    #[serde(
        default,
        deserialize_with = "or_unset",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) theme: Option<Appearance>,
    #[serde(
        default,
        deserialize_with = "or_unset",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) lang: Option<Lang>,
}

/// An unknown value counts as unset instead of throwing away the whole file.
fn or_unset<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(T::deserialize(Value::deserialize(d)?).ok())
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
pub(super) fn system_lang() -> Lang {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C."));
    let spanish = match locale {
        Some(locale) => locale.starts_with("es"),
        None => macos_default("AppleLanguages").is_some_and(|text| {
            text.split('"')
                .nth(1)
                .is_some_and(|first| first.starts_with("es"))
        }),
    };
    if spanish { Lang::Es } else { Lang::En }
}

/// macOS's appearance setting; dark anywhere else, or if it cannot be read.
pub(super) fn system_appearance() -> Appearance {
    match macos_default("AppleInterfaceStyle") {
        Some(style) if !style.contains("Dark") => Appearance::Light,
        _ => Appearance::Dark,
    }
}

/// A global macOS default as `defaults` prints it; `None` elsewhere or if it cannot be run.
fn macos_default(key: &str) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("defaults")
        .args(["read", "-g", key])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keep_their_json_and_ignore_unknown_values() {
        let read: Settings = serde_json::from_str(r#"{"theme":"blue","lang":"en"}"#).unwrap();
        assert_eq!((read.theme, read.lang), (None, Some(Lang::En)));
        let saved = Settings {
            theme: Some(Appearance::Light),
            lang: None,
        };
        assert_eq!(
            serde_json::to_string(&saved).unwrap(),
            r#"{"theme":"light"}"#
        );
    }
}
