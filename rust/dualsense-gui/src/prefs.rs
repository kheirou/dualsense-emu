//! Persistent UI preferences stored in `%APPDATA%\DualSenseEmu\ui.json` (kept separate from
//! `profile.json` so controller mapping schema parity with C# golden tests stays untouched).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_WINDOW_SIZE: [f32; 2] = [1080.0, 780.0];
pub const MIN_WINDOW_SIZE: [f32; 2] = [920.0, 660.0];
const MAX_WINDOW_SIZE: [f32; 2] = [2560.0, 1600.0];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    pub theme: ThemeMode,
    pub window_size: Option<[f32; 2]>,
    pub link_deadzones: Option<bool>,
}

impl UiPrefs {
    pub fn default_path() -> PathBuf {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_default();
        appdata.join("DualSenseEmu").join("ui.json")
    }

    pub fn from_json(text: &str) -> Self {
        serde_json::from_str(text.trim_start_matches('\u{FEFF}')).unwrap_or_default()
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|t| Self::from_json(&t))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        std::fs::write(path, json)
    }

    pub fn effective_window_size(&self) -> [f32; 2] {
        match self.window_size {
            Some([w, h]) if w.is_finite() && h.is_finite() => [
                w.clamp(MIN_WINDOW_SIZE[0], MAX_WINDOW_SIZE[0]),
                h.clamp(MIN_WINDOW_SIZE[1], MAX_WINDOW_SIZE[1]),
            ],
            _ => DEFAULT_WINDOW_SIZE,
        }
    }

    pub fn is_light(&self) -> bool {
        match self.theme {
            ThemeMode::Dark => false,
            ThemeMode::Light => true,
            ThemeMode::System => system_prefers_light(),
        }
    }
}

/// Reads Windows' `AppsUseLightTheme` registry preference (defaults to dark if unavailable).
pub fn system_prefers_light() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(KEY)
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v != 0)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_roundtrip_and_invalid_json_fallback() {
        let p = UiPrefs {
            theme: ThemeMode::Light,
            window_size: Some([1200.0, 820.0]),
            link_deadzones: Some(false),
        };
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(UiPrefs::from_json(&json), p);
        assert_eq!(UiPrefs::from_json(&format!("\u{FEFF}{json}")), p);
        assert_eq!(UiPrefs::from_json("not valid json"), UiPrefs::default());
    }

    #[test]
    fn window_size_clamps_out_of_bounds_values() {
        let tiny = UiPrefs {
            window_size: Some([200.0, 100.0]),
            ..Default::default()
        };
        assert_eq!(tiny.effective_window_size(), MIN_WINDOW_SIZE);

        let huge = UiPrefs {
            window_size: Some([9999.0, 9999.0]),
            ..Default::default()
        };
        assert_eq!(huge.effective_window_size(), MAX_WINDOW_SIZE);

        let nan = UiPrefs {
            window_size: Some([f32::NAN, 800.0]),
            ..Default::default()
        };
        assert_eq!(nan.effective_window_size(), DEFAULT_WINDOW_SIZE);
    }

    #[test]
    fn save_and_load_roundtrip_on_disk() {
        let path = std::env::temp_dir().join("dualsense_emu_prefs_test.json");
        let prefs = UiPrefs {
            theme: ThemeMode::System,
            window_size: Some([1120.0, 790.0]),
            link_deadzones: Some(true),
        };
        prefs.save(&path).unwrap();
        assert_eq!(UiPrefs::load(&path), prefs);
        let _ = std::fs::remove_file(&path);
    }
}
