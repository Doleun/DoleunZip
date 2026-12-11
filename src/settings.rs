use std::fs;
use std::path::{Path, PathBuf};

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
        let backup = backup_path(&path);
        load_file(&path)
            .or_else(|| load_file(&backup))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };

        let temporary = path.with_extension("json.tmp");
        if fs::write(&temporary, text).is_err() {
            return;
        }

        if path.is_file() {
            let _ = fs::copy(&path, backup_path(&path));
        }
        #[cfg(windows)]
        {
            let _ = fs::remove_file(&path);
        }
        let _ = fs::rename(&temporary, &path);
    }
}

fn load_file(path: &Path) -> Option<Settings> {
    let text = fs::read_to_string(path).ok()?;
    parse_optional(&text)
}

pub fn path() -> PathBuf {
    if let Some(directory) = std::env::var_os("DOLEUNZIP_SETTINGS_DIR") {
        return PathBuf::from(directory).join("settings.json");
    }
    match std::env::var_os("APPDATA") {
        Some(appdata) => PathBuf::from(appdata)
            .join("DoleunZip")
            .join("settings.json"),
        None => PathBuf::from("settings.json"),
    }
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

#[cfg(test)]
fn parse(text: &str) -> Settings {
    parse_optional(text).unwrap_or_default()
}

fn parse_optional(text: &str) -> Option<Settings> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(text).ok()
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
