//! User settings, stored as TOML.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::hotkey::{Binding, Hotkey, Platform};
use crate::{Error, Result, fsutil};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub hotkeys: Hotkeys,
    pub history: HistorySettings,
    pub privacy: PrivacySettings,
    pub general: GeneralSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct PrivacySettings {
    /// Apps whose copies are never recorded, by bundle identifier (macOS), e.g.
    /// "com.apple.keychainaccess". Content password managers mark as concealed
    /// is always skipped, listed or not.
    pub excluded_apps: Vec<String>,
}

impl PrivacySettings {
    pub fn is_excluded(&self, app_id: &str) -> bool {
        self.excluded_apps.iter().any(|a| a.eq_ignore_ascii_case(app_id))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GeneralSettings {
    /// Start Klipp when you log in.
    pub launch_at_login: bool,
    /// Check GitHub for a newer Klipp and install it (on by default).
    pub auto_update: bool,
    /// The language of Klipp's windows and menu.
    pub language: Language,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            launch_at_login: false,
            auto_update: true,
            language: Language::Auto,
        }
    }
}

/// The language Klipp shows. `Auto` follows the system's preferred language,
/// with English for any language Klipp has no translation for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Auto,
    En,
    Vi,
}

impl Language {
    /// `"auto"`, `"en"` or `"vi"`, as in the config file.
    pub fn code(self) -> &'static str {
        match self {
            Language::Auto => "auto",
            Language::En => "en",
            Language::Vi => "vi",
        }
    }

    pub fn from_code(code: &str) -> Option<Language> {
        match code {
            "auto" => Some(Language::Auto),
            "en" => Some(Language::En),
            "vi" => Some(Language::Vi),
            _ => None,
        }
    }

    /// The language to show: this one, or for `Auto` the first of the system's
    /// preferred languages (BCP 47 tags such as "vi-VN" or "en_US") that Klipp
    /// has, else English.
    pub fn resolve<'a>(self, system_languages: impl IntoIterator<Item = &'a str>) -> Language {
        if self != Language::Auto {
            return self;
        }
        for tag in system_languages {
            let primary = tag
                .split(['-', '_', '.', '@'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            match primary.as_str() {
                "vi" => return Language::Vi,
                "en" => return Language::En,
                _ => {}
            }
        }
        Language::En
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    /// Opens the history popup, or closes it if it is already open.
    pub toggle_history: Binding,
    /// Pastes the newest entry as plain text, without opening the popup.
    pub paste_plain_last: Binding,
    pub pause_recording: Binding,
    pub clear_history: Binding,
}

impl Default for Hotkeys {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Hotkeys {
                toggle_history: Binding::default_of("Cmd+Shift+V"),
                paste_plain_last: Binding::default_of("Cmd+Alt+Shift+V"),
                pause_recording: Binding::unbound(),
                clear_history: Binding::unbound(),
            }
        } else {
            // Super+V belongs to the desktop on Linux (GNOME's notification list,
            // KDE's Klipper). On GNOME Wayland an input method sees keys before the
            // desktop's shortcuts, and some (ibus-unikey, for Vietnamese) turn
            // Super+Shift+V into a typed "V"; they let combinations with Ctrl or
            // Alt through, so the popup uses Super+Alt+V (easy to press: Super and
            // Alt sit side by side). "Paste newest" is left unbound
            // there: Ctrl+V pastes the newest copy anyway (only without stripping
            // its formatting).
            Hotkeys {
                toggle_history: Binding::default_of("Super+Alt+V"),
                paste_plain_last: Binding::unbound(),
                pause_recording: Binding::unbound(),
                clear_history: Binding::unbound(),
            }
        }
    }
}

impl Hotkeys {
    /// `(action name, binding)` for every action, in display order.
    pub fn iter(&self) -> [(&'static str, &Binding); 4] {
        [
            ("toggle_history", &self.toggle_history),
            ("paste_plain_last", &self.paste_plain_last),
            ("pause_recording", &self.pause_recording),
            ("clear_history", &self.clear_history),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HistorySettings {
    /// How many unpinned entries to keep. Pinned entries never count.
    pub max_items: usize,
    /// How often to check the clipboard for changes.
    pub poll_interval_ms: u64,
}

impl Default for HistorySettings {
    fn default() -> Self {
        HistorySettings {
            max_items: 200,
            poll_interval_ms: 250,
        }
    }
}

pub const MAX_ITEMS_LIMIT: usize = 10_000;
pub const POLL_INTERVAL_RANGE_MS: std::ops::RangeInclusive<u64> = 50..=5_000;

impl Config {
    /// Loads the config at `path`, or the defaults if the file does not exist.
    pub fn load(path: &Path) -> Result<Config> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|source| Error::ConfigParse {
                path: path.to_path_buf(),
                source: Box::new(source),
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(Error::io(path, e)),
        }
    }

    /// Writes the config atomically (unique temp file, fsync, rename), creating
    /// parent directories.
    pub fn save(&self, path: &Path) -> Result<()> {
        use std::io::Write;
        if let Some(dir) = path.parent() {
            fsutil::create_private_dir(dir)?;
        }
        let text = self.to_toml_string()?;
        let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()
        };
        if let Err(e) = write() {
            let _ = std::fs::remove_file(&tmp);
            return Err(Error::io(&tmp, e));
        }
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            Error::io(path, e)
        })
    }

    pub fn to_toml_string(&self) -> Result<String> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Every problem a user should fix. An empty list means the config is usable as-is.
    pub fn validate(&self) -> Vec<String> {
        let mut problems = self.history_problems();
        problems.extend(self.hotkey_problems());
        problems
    }

    /// Problems with `[history]`. Recording must not start while there are any,
    /// because a wrong `max_items` would prune entries for good.
    pub fn history_problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let h = &self.history;
        if h.max_items == 0 || h.max_items > MAX_ITEMS_LIMIT {
            problems.push(format!(
                "history.max_items must be between 1 and {MAX_ITEMS_LIMIT}"
            ));
        }
        if !POLL_INTERVAL_RANGE_MS.contains(&h.poll_interval_ms) {
            problems.push(format!(
                "history.poll_interval_ms must be between {} and {}",
                POLL_INTERVAL_RANGE_MS.start(),
                POLL_INTERVAL_RANGE_MS.end()
            ));
        }
        problems
    }

    /// Problems with `[hotkeys]`: reserved or duplicated shortcuts.
    pub fn hotkey_problems(&self) -> Vec<String> {
        let platform = Platform::current();
        let mut problems = Vec::new();
        let mut seen: HashMap<&Hotkey, &str> = HashMap::new();
        for (action, binding) in self.hotkeys.iter() {
            let Some(hotkey) = &binding.0 else { continue };
            if hotkey.is_reserved(platform) {
                problems.push(format!(
                    "hotkeys.{action}: {} is reserved by the system",
                    hotkey.display(platform)
                ));
            }
            if let Some(other) = seen.insert(hotkey, action) {
                problems.push(format!(
                    "hotkeys.{action} and hotkeys.{other} both use {}",
                    hotkey.display(platform)
                ));
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert!(Config::default().validate().is_empty());
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::load(&dir.path().join("nope.toml")).unwrap();
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.toml");
        let mut cfg = Config::default();
        cfg.history.max_items = 42;
        cfg.hotkeys.clear_history = Binding::default_of("Ctrl+Alt+K");
        cfg.hotkeys.paste_plain_last = Binding::unbound();
        cfg.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), cfg);
    }

    #[test]
    fn partial_file_fills_in_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[history]\nmax_items = 5\n").unwrap();
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg.history.max_items, 5);
        assert_eq!(cfg.history.poll_interval_ms, 250);
        assert_eq!(cfg.hotkeys, Hotkeys::default());
    }

    #[test]
    fn bad_hotkey_is_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[hotkeys]\ntoggle_history = \"Ctrl+Nope\"\n").unwrap();
        let err = Config::load(&path).unwrap_err().to_string();
        assert!(err.contains("Nope"), "{err}");
    }

    #[test]
    fn validate_finds_duplicates_and_ranges() {
        let mut cfg = Config::default();
        cfg.hotkeys.clear_history = cfg.hotkeys.toggle_history.clone();
        cfg.history.max_items = 0;
        assert_eq!(cfg.validate().len(), 2);
        assert_eq!(cfg.history_problems().len(), 1);
        assert_eq!(cfg.hotkey_problems().len(), 1);
    }

    #[test]
    fn privacy_and_general_sections_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut cfg = Config::default();
        cfg.privacy.excluded_apps = vec!["com.apple.keychainaccess".into()];
        cfg.general.launch_at_login = true;
        cfg.general.auto_update = false;
        cfg.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded, cfg);
        assert!(loaded.privacy.is_excluded("COM.APPLE.KeychainAccess"));
        assert!(!loaded.privacy.is_excluded("com.apple.Safari"));
    }

    #[test]
    fn languages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[general]\nlanguage = \"vi\"\n").unwrap();
        assert_eq!(Config::load(&path).unwrap().general.language, Language::Vi);
        std::fs::write(&path, "[general]\nlanguage = \"fr\"\n").unwrap();
        assert!(Config::load(&path).is_err());
        assert_eq!(Config::default().general.language, Language::Auto);
        assert_eq!(Language::Auto.resolve(["vi-VN", "en-US"]), Language::Vi);
        assert_eq!(Language::Auto.resolve(["fr-FR", "en_GB.UTF-8"]), Language::En);
        assert_eq!(Language::Auto.resolve(["de"]), Language::En);
        assert_eq!(Language::En.resolve(["vi"]), Language::En);
        assert_eq!(Language::from_code("vi"), Some(Language::Vi));
        assert_eq!(Language::Vi.code(), "vi");
    }

    #[test]
    fn updates_are_on_unless_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        // A config saved before the setting existed keeps updates on.
        std::fs::write(&path, "[general]\nlaunch_at_login = true\n").unwrap();
        assert!(Config::load(&path).unwrap().general.auto_update);
        std::fs::write(&path, "[general]\nauto_update = false\n").unwrap();
        assert!(!Config::load(&path).unwrap().general.auto_update);
    }

    #[test]
    fn unknown_keys_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for text in [
            "[history]\nmax_item = 5\n",
            "[History]\nmax_items = 5\n",
            "typo = 1\n",
        ] {
            std::fs::write(&path, text).unwrap();
            assert!(Config::load(&path).is_err(), "{text:?} should be rejected");
        }
    }
}
