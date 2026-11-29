//! Parsing, formatting and validating hotkeys such as `Cmd+Shift+V` or `Super+V`.
//!
//! The "super" modifier is the ⌘ Command key on macOS and the Windows/Super key on
//! Linux. In config files it is written `Cmd` on macOS and `Super` on Linux, but
//! both spellings (and `Meta`, `Win`, `Command`) are accepted everywhere.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// ⌘ Command on macOS, Super/Windows key on Linux.
    pub super_key: bool,
}

impl Modifiers {
    pub fn is_empty(&self) -> bool {
        !(self.ctrl || self.alt || self.shift || self.super_key)
    }
}

/// A non-modifier key. Letters are stored upper-case (`V`), digits as-is (`1`),
/// named keys in their canonical spelling (`F5`, `Space`, `PageDown`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key(String);

impl Key {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn parse(token: &str) -> Option<Key> {
        let mut chars = token.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && c.is_ascii_alphanumeric()
        {
            return Some(Key(c.to_ascii_uppercase().to_string()));
        }

        let lower = token.to_ascii_lowercase();
        if let Some(n) = lower.strip_prefix('f')
            && let Ok(n) = n.parse::<u8>()
            && (1..=24).contains(&n)
        {
            return Some(Key(format!("F{n}")));
        }

        const NAMED: &[(&[&str], &str)] = &[
            (&["space"], "Space"),
            (&["enter", "return"], "Enter"),
            (&["tab"], "Tab"),
            (&["esc", "escape"], "Escape"),
            (&["backspace"], "Backspace"),
            (&["delete", "del"], "Delete"),
            (&["insert", "ins"], "Insert"),
            (&["home"], "Home"),
            (&["end"], "End"),
            (&["pageup", "pgup"], "PageUp"),
            (&["pagedown", "pgdn"], "PageDown"),
            (&["up"], "Up"),
            (&["down"], "Down"),
            (&["left"], "Left"),
            (&["right"], "Right"),
        ];
        NAMED
            .iter()
            .find(|(aliases, _)| aliases.contains(&lower.as_str()))
            .map(|(_, canonical)| Key((*canonical).to_string()))
    }

    /// Letters, digits and Space: keys that type something.
    fn is_character(&self) -> bool {
        self.0 == "Space" || self.0.len() == 1
    }

    fn symbol(&self) -> &str {
        match self.0.as_str() {
            "Enter" => "↩",
            "Tab" => "⇥",
            "Escape" => "⎋",
            "Backspace" => "⌫",
            "Delete" => "⌦",
            "Up" => "↑",
            "Down" => "↓",
            "Left" => "←",
            "Right" => "→",
            "PageUp" => "⇞",
            "PageDown" => "⇟",
            "Home" => "↖",
            "End" => "↘",
            other => other,
        }
    }
}

/// A global hotkey: at least one modifier plus exactly one key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub mods: Modifiers,
    pub key: Key,
}

/// Which spelling to use for the super modifier when formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
}

impl Platform {
    pub const fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

impl Hotkey {
    pub fn parse(input: &str) -> Result<Hotkey> {
        let err = |reason: &str| Error::Hotkey {
            input: input.to_string(),
            reason: reason.to_string(),
        };

        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(err("it is empty"));
        }

        let mut mods = Modifiers::default();
        let mut key: Option<Key> = None;

        for raw in trimmed.split('+') {
            let token = raw.trim();
            if token.is_empty() {
                return Err(err("it has an empty part (two `+` in a row?)"));
            }
            let slot = match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => Some(&mut mods.ctrl),
                "alt" | "option" | "opt" => Some(&mut mods.alt),
                "shift" => Some(&mut mods.shift),
                "cmd" | "command" | "super" | "meta" | "win" | "windows" => Some(&mut mods.super_key),
                _ => None,
            };
            match slot {
                Some(flag) => {
                    if *flag {
                        return Err(err(&format!("modifier `{token}` is listed twice")));
                    }
                    if key.is_some() {
                        return Err(err("modifiers must come before the key"));
                    }
                    *flag = true;
                }
                None => {
                    if key.is_some() {
                        return Err(err("only one non-modifier key is allowed"));
                    }
                    key = Some(Key::parse(token).ok_or_else(|| err(&format!("unknown key `{token}`")))?);
                }
            }
        }

        let key = key.ok_or_else(|| err("it has no key, only modifiers"))?;
        if mods.is_empty() {
            return Err(err(
                "a global hotkey needs at least one modifier (Ctrl, Alt, Shift, Cmd/Super)",
            ));
        }
        if key.is_character() && !mods.ctrl && !mods.super_key {
            return Err(err(
                "letters, digits and Space need Ctrl or Cmd/Super; with only Shift or Alt the shortcut would block typing",
            ));
        }
        Ok(Hotkey { mods, key })
    }

    /// The form written to config files, e.g. `Cmd+Shift+V` (macOS) or `Super+Shift+V` (Linux).
    pub fn to_config_string(&self, platform: Platform) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(5);
        if self.mods.super_key {
            parts.push(match platform {
                Platform::MacOs => "Cmd",
                Platform::Linux => "Super",
            });
        }
        if self.mods.ctrl {
            parts.push("Ctrl");
        }
        if self.mods.alt {
            parts.push("Alt");
        }
        if self.mods.shift {
            parts.push("Shift");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }

    /// The form shown in the UI: `⌘⇧V` on macOS, `Super+Shift+V` on Linux.
    pub fn display(&self, platform: Platform) -> String {
        match platform {
            Platform::Linux => self.to_config_string(platform),
            Platform::MacOs => {
                // Apple's canonical order is ⌃ ⌥ ⇧ ⌘.
                let mut s = String::new();
                if self.mods.ctrl {
                    s.push('⌃');
                }
                if self.mods.alt {
                    s.push('⌥');
                }
                if self.mods.shift {
                    s.push('⇧');
                }
                if self.mods.super_key {
                    s.push('⌘');
                }
                s.push_str(self.key.symbol());
                s
            }
        }
    }

    /// Shortcuts the OS keeps for itself; binding them would break the system.
    pub fn is_reserved(&self, platform: Platform) -> bool {
        let m = self.mods;
        let k = self.key.as_str();
        let only = |ctrl, alt, shift, sup| {
            m == Modifiers {
                ctrl,
                alt,
                shift,
                super_key: sup,
            }
        };
        match platform {
            Platform::MacOs => {
                // ⌘ + Q W H M Tab Space, and the editing shortcuts every app relies on.
                (only(false, false, false, true)
                    && matches!(
                        k,
                        "Q" | "W" | "H" | "M" | "Tab" | "Space" | "C" | "V" | "X" | "Z" | "A"
                    ))
                    || (only(false, false, true, true) && k == "Z")
                    || (only(false, true, false, true) && k == "Escape")
                    || (only(true, false, false, true) && matches!(k, "Q" | "Space"))
                    || (only(false, false, true, true) && matches!(k, "3" | "4" | "5"))
            }
            Platform::Linux => {
                // Ctrl + C V X Z A, and Ctrl+Shift+C/V which terminals use for copy/paste.
                (only(true, false, false, false) && matches!(k, "C" | "V" | "X" | "Z" | "A"))
                    || (only(true, false, true, false) && matches!(k, "C" | "V"))
                    || (only(false, true, false, false) && matches!(k, "Tab" | "F4"))
                    || (only(true, true, false, false) && matches!(k, "Delete" | "Backspace"))
                    || (only(false, false, false, true) && matches!(k, "L" | "Tab"))
            }
        }
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_config_string(Platform::current()))
    }
}

impl FromStr for Hotkey {
    type Err = Error;
    fn from_str(s: &str) -> Result<Hotkey> {
        Hotkey::parse(s)
    }
}

/// A config slot that may hold a hotkey or be left unbound (`""` in TOML).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Binding(pub Option<Hotkey>);

impl Binding {
    pub fn unbound() -> Binding {
        Binding(None)
    }

    /// Builds a binding from a string known to be valid. Panics otherwise; only
    /// use it for built-in defaults.
    pub fn default_of(s: &str) -> Binding {
        Binding(Some(
            Hotkey::parse(s).expect("built-in default hotkey must be valid"),
        ))
    }
}

impl Serialize for Binding {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match &self.0 {
            Some(h) => serializer.serialize_str(&h.to_config_string(Platform::current())),
            None => serializer.serialize_str(""),
        }
    }
}

impl<'de> Deserialize<'de> for Binding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        if s.trim().is_empty() {
            return Ok(Binding(None));
        }
        Hotkey::parse(&s)
            .map(|h| Binding(Some(h)))
            .map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hk(s: &str) -> Hotkey {
        Hotkey::parse(s).unwrap()
    }

    #[test]
    fn parses_and_normalizes() {
        let h = hk(" cmd + shift + v ");
        assert!(h.mods.super_key && h.mods.shift && !h.mods.ctrl && !h.mods.alt);
        assert_eq!(h.key.as_str(), "V");
        assert_eq!(hk("Super+V"), hk("Meta+v"));
        assert_eq!(hk("Win+V"), hk("Command+V"));
        assert_eq!(hk("Ctrl+Option+f5").key.as_str(), "F5");
        assert_eq!(hk("Alt+pgdn").key.as_str(), "PageDown");
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            "",
            "V",
            "Shift",
            "Ctrl+",
            "Ctrl++V",
            "Ctrl+Ctrl+V",
            "Ctrl+V+B",
            "V+Ctrl",
            "Shift+A",
            "Alt+V",
            "Shift+Alt+1",
            "Alt+Space",
            "Ctrl+F25",
            "Ctrl+Hyper",
        ] {
            assert!(Hotkey::parse(bad).is_err(), "`{bad}` should be rejected");
        }
    }

    #[test]
    fn formats_per_platform() {
        let h = hk("Shift+Alt+Cmd+V");
        assert_eq!(h.to_config_string(Platform::MacOs), "Cmd+Alt+Shift+V");
        assert_eq!(h.to_config_string(Platform::Linux), "Super+Alt+Shift+V");
        assert_eq!(h.display(Platform::MacOs), "⌥⇧⌘V");
        assert_eq!(hk("Ctrl+Shift+Enter").display(Platform::MacOs), "⌃⇧↩");
    }

    #[test]
    fn round_trips_through_config_string() {
        for s in [
            "Cmd+Shift+V",
            "Super+V",
            "Ctrl+Alt+Shift+F12",
            "Ctrl+Alt+Space",
            "Shift+F5",
        ] {
            for p in [Platform::MacOs, Platform::Linux] {
                let h = hk(s);
                assert_eq!(hk(&h.to_config_string(p)), h);
            }
        }
    }

    #[test]
    fn knows_reserved_shortcuts() {
        assert!(hk("Cmd+Q").is_reserved(Platform::MacOs));
        assert!(hk("Cmd+Tab").is_reserved(Platform::MacOs));
        assert!(!hk("Cmd+Shift+V").is_reserved(Platform::MacOs));
        assert!(hk("Alt+F4").is_reserved(Platform::Linux));
        assert!(!hk("Super+V").is_reserved(Platform::Linux));
        assert!(hk("Cmd+V").is_reserved(Platform::MacOs));
        assert!(hk("Ctrl+Shift+V").is_reserved(Platform::Linux));
        assert!(!hk("Ctrl+Shift+V").is_reserved(Platform::MacOs));
    }
}
