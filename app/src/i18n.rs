//! The language of Klipp's windows and menu-bar menu: English or Vietnamese.
//!
//! The windows translate themselves (app/ui/i18n.js) from the language this
//! module resolves; the menu-bar menu is built here, so its text lives here too.

use klipp_core::config::Language;
use tauri::{AppHandle, Manager};

use crate::AppState;

/// The language to show now: the user's choice, or for "Automatic" the system's
/// preferred language when Klipp has it, else English.
pub fn current(app: &AppHandle) -> Language {
    let setting = app
        .state::<AppState>()
        .config
        .read()
        .map(|c| c.general.language)
        .unwrap_or_default();
    let system: Vec<String> = sys_locale::get_locales().collect();
    setting.resolve(system.iter().map(String::as_str))
}

/// Text of the menu-bar menu.
pub enum Text<'a> {
    ShowHistory,
    PauseRecording,
    Settings,
    Quit,
    CheckForUpdates,
    Checking,
    Downloading(&'a str),
    Installing(&'a str),
    Install(&'a str),
    Restart(&'a str),
    SettingsTitle,
}

pub fn tr(lang: Language, text: Text) -> String {
    let vi = lang == Language::Vi;
    match text {
        Text::ShowHistory if vi => "Hiện lịch sử clipboard".into(),
        Text::ShowHistory => "Show Clipboard History".into(),
        Text::PauseRecording if vi => "Tạm dừng ghi".into(),
        Text::PauseRecording => "Pause Recording".into(),
        Text::Settings if vi => "Cài đặt…".into(),
        Text::Settings => "Settings…".into(),
        Text::Quit if vi => "Thoát Klipp".into(),
        Text::Quit => "Quit Klipp".into(),
        Text::CheckForUpdates if vi => "Kiểm tra cập nhật…".into(),
        Text::CheckForUpdates => "Check for Updates…".into(),
        Text::Checking if vi => "Đang kiểm tra cập nhật…".into(),
        Text::Checking => "Checking for Updates…".into(),
        Text::Downloading(v) if vi => format!("Đang tải Klipp {v}…"),
        Text::Downloading(v) => format!("Downloading Klipp {v}…"),
        Text::Installing(v) if vi => format!("Đang cài đặt Klipp {v}…"),
        Text::Installing(v) => format!("Installing Klipp {v}…"),
        Text::Install(v) if vi => format!("Cài đặt Klipp {v}…"),
        Text::Install(v) => format!("Install Klipp {v}…"),
        Text::Restart(v) if vi => format!("Khởi động lại để dùng Klipp {v}"),
        Text::Restart(v) => format!("Restart to Use Klipp {v}"),
        Text::SettingsTitle if vi => "Cài đặt Klipp".into(),
        Text::SettingsTitle => "Klipp Settings".into(),
    }
}
