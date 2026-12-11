use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    pub theme: ThemeMode,
    pub shell_menu: bool,
    pub zip_association: bool,
    pub update_check: bool,
    pub last_update_check: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            theme: ThemeMode::Light,
            shell_menu: true,
            zip_association: true,
            update_check: true,
            last_update_check: 0,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let path = path();
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        parse(&text)
    }

    pub fn save(&self) {
        let path = path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, text);
        }
    }
}

pub fn path() -> PathBuf {
    match std::env::var_os("APPDATA") {
        Some(appdata) => PathBuf::from(appdata)
            .join("DoleunZip")
            .join("settings.json"),
        None => PathBuf::from("settings.json"),
    }
}

fn parse(text: &str) -> Settings {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utf8_bom() {
        let settings = parse("\u{feff}{\"schema_version\":1,\"shell_menu\":true}");
        assert!(settings.shell_menu);
    }

    #[test]
    fn parses_theme_and_association() {
        let settings = parse("{\"theme\":\"dark\",\"zip_association\":false}");
        assert_eq!(settings.theme, ThemeMode::Dark);
        assert!(!settings.zip_association);
    }

    #[test]
    fn defaults_register_shell_and_association() {
        let settings = Settings::default();
        assert!(settings.shell_menu);
        assert!(settings.zip_association);
        assert!(settings.update_check);
        assert_eq!(settings.theme, ThemeMode::Light);
    }

    #[test]
    fn broken_json_falls_back_to_default() {
        let settings = parse("{not json");
        assert!(settings.shell_menu);
    }
}
