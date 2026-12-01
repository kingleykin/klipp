// Klipp UI strings in English and Vietnamese.
//
// Both windows load this before their own script. The app tells each page which
// language to use (`app_status` / `get_settings`); until then the pages show English.
// Strings are only ever inserted with textContent or as attributes, never as HTML.
(() => {
  const DICT = {
    en: {
      // --- history popup ---------------------------------------------------------
      "popup.setup.title": "Paste from your history",
      "popup.setup.body": "Allow Accessibility access so Klipp can paste into the app you’re using.",
      "popup.setup.where": "In System Settings → Privacy & Security → Accessibility, turn on Klipp.",
      "popup.setup.open": "Open System Settings…",
      "popup.setup.skip": "Use Copy Only",
      "popup.setup.note": "You can still save history and copy entries without this permission.",
      "popup.setup.resetQuestion": "Klipp is on in System Settings but still asks?",
      "popup.setup.reset": "Reset Klipp’s permission",

      "popup.searchPlaceholder": "Search history",
      "popup.searchLabel": "Search clipboard history",
      "popup.listLabel": "Clipboard history",

      "popup.empty.noMatches": "No matches",
      "popup.empty.tryOther": "Try a different word.",
      "popup.empty.nothing": "Nothing copied yet",
      "popup.empty.withShortcut": "Copy text with {copy}. Open Klipp with {keys} to paste it later.",
      "popup.empty.withoutShortcut": "Copy text with {copy}, then open Klipp from the menu bar to paste it later.",

      "popup.hint.paste": "Paste",
      "popup.hint.copy": "Copy",
      "popup.hint.closePreview": "Close preview",
      "popup.hint.pasteFormatted": "Paste formatted",
      "popup.hint.copyFormatted": "Copy formatted",
      "popup.hint.select": "Select",
      "popup.hint.preview": "Preview",
      "popup.hint.pin": "Pin",
      "popup.hint.browse": "Browse",
      "popup.hint.quickPaste": "Quick paste",
      "popup.hint.quickCopy": "Quick copy",
      "popup.hint.pastePlain": "Paste as plain text",
      "popup.hint.copyPlain": "Copy as plain text",

      "popup.entry.image": "Image",
      "popup.entry.imageSize": "Image · {width}×{height}",
      "popup.entry.formatted": "Formatted",
      "popup.entry.chars": "{count} chars",
      "popup.entry.formattedTitle": "Original formatting will be pasted. Press Shift+Enter for plain text.",
      "popup.entry.pin": "Pin",
      "popup.entry.unpin": "Unpin",
      "popup.entry.delete": "Delete",
      "popup.entry.pinned": "Pinned",
      "popup.entry.from": "from {name}",

      "popup.announce.pasted": "Pasted",
      "popup.announce.copied": "Copied",
      "popup.announce.pinned": "Pinned",
      "popup.announce.unpinned": "Unpinned",
      "popup.announce.cleared.one": "Deleted {count} entry",
      "popup.announce.cleared.other": "Deleted {count} entries",

      "popup.toast.deleted": "Deleted",
      "popup.toast.deleteFailed": "Couldn't delete this entry.",
      "popup.toast.undoHint": "{text}. Press {keys} to undo.",
      "popup.toast.restored": "Restored",
      "popup.toast.restoredHidden": "Restored · Hidden by search",
      "popup.toast.undo": "Undo",

      "popup.preview.text": "Text preview",
      "popup.preview.formatted": "Formatted text preview",
      "popup.preview.image": "Image preview",
      "popup.preview.mono": "Use monospace font",
      "popup.preview.fit": "Fit",
      "popup.preview.loading": "Loading preview…",
      "popup.preview.failed": "Couldn't load this entry.",
      "popup.preview.characters": "{count} characters",
      "popup.preview.formattedKind": "Formatted",
      "popup.preview.plainKind": "Plain text",
      "popup.preview.formattedNote": "Text preview. Original formatting is preserved on paste.",
      "popup.preview.imageAlt": "Image, {width} by {height} pixels",

      "popup.clear.button": "Clear…",
      "popup.clear.cancel": "Cancel",
      "popup.clear.ok": "Clear",
      "popup.clear.okCount": "Clear {count}",
      "popup.clear.confirm.one": "Delete {count} unpinned item? Pinned items stay.",
      "popup.clear.confirm.other": "Delete {count} unpinned items? Pinned items stay.",

      "popup.banner.pasteFailed": "Couldn’t paste",
      "popup.banner.pasteFailedSub": "The entry is copied; press {paste}. Klipp needs the Accessibility permission.",
      "popup.banner.enable": "Enable…",
      "popup.banner.paused": "Recording paused",
      "popup.banner.pausedSub": "New copies are not saved.",
      "popup.banner.resume": "Resume",
      "popup.banner.recordingOff": "Recording is off",
      "popup.banner.autoPasteOff": "Automatic paste is off",
      "popup.banner.autoPasteOffMac": "↵ copies · paste with {paste}",
      "popup.banner.autoPasteOffLinux": "↵ copies · paste with Ctrl+V. To paste for you, allow keyboard control when your desktop asks (restart Klipp to be asked again).",

      // --- Settings window ---------------------------------------------------------
      "settings.windowTitle": "Klipp Settings",
      "settings.nav.label": "Settings",
      "settings.nav.shortcuts": "Shortcuts",
      "settings.nav.history": "History",
      "settings.nav.general": "General",
      "settings.nav.privacy": "Privacy",
      "settings.nav.about": "About",
      "settings.readonly":
        "config.toml has a problem, so changes can’t be saved. Fix the file (see the popup), then reopen Settings.",
      "settings.saving": "Saving…",
      "settings.saved": "Saved",
      "settings.cancel": "Cancel",
      "settings.remove": "Remove",

      "settings.shortcuts.title": "Shortcuts",
      "settings.shortcuts.restoreDefaults": "Restore defaults",
      "settings.shortcuts.restored": "Default shortcuts restored.",
      "settings.shortcuts.record": "Record shortcut",
      "settings.shortcuts.press": "Press shortcut…",
      "settings.shortcuts.recordingHelp": "Esc cancels · Klipp shortcuts are temporarily off.",
      "settings.shortcuts.checking": "Checking shortcut…",
      "settings.shortcuts.changeFor": "Change shortcut for {label}",
      "settings.shortcuts.removed": "Shortcut removed.",
      "settings.shortcuts.notSetUp": "Not set up yet",
      "settings.shortcuts.notSet": "Not set",
      "settings.shortcuts.waylandNote":
        "On Wayland your desktop manages global shortcuts. It asked you to confirm Klipp's the first time; change them there.",
      "settings.shortcuts.changeInSystem": "Change in System Settings…",
      "settings.shortcuts.setUpInSystem": "Set Up in System Settings…",
      "settings.shortcuts.opening": "Opening…",
      "settings.shortcuts.inputMethodWarning":
        "Your input method ({inputMethod}) may catch {keys} while you type in a text field. " +
        "Some input methods, Vietnamese ones for example, then type a letter and the history does not open. " +
        "Switch to your plain keyboard layout (Super+Space) first, or set a shortcut with Alt or Ctrl, such as Super+Alt+V, in System Settings.",

      "shortcut.label.toggle_history": "Show or hide history",
      "shortcut.label.paste_plain_last": "Paste newest entry",
      "shortcut.label.pause_recording": "Pause or resume recording",
      "shortcut.label.clear_history": "Clear unpinned history",
      "shortcut.help.toggle_history": "Open or close the history popup.",
      "shortcut.help.paste_plain_last": "Paste the newest entry as plain text without opening history.",
      "shortcut.help.pause_recording": "Stop or resume saving new copies.",
      "shortcut.help.clear_history": "Ask before clearing. Pinned items stay.",

      "settings.history.title": "History",
      "settings.history.maxItems": "Keep unpinned items",
      "settings.history.maxItemsHelp": "Keep 1–10,000 items. Pinned items never count toward this limit.",
      "settings.history.maxItemsInvalid": "Enter a whole number from 1 to {max}.",
      "settings.history.limitTitle": "Keep {count} unpinned items?",
      "settings.history.limitText.one": "This removes {count} older item. Pinned items stay.",
      "settings.history.limitText.other": "This removes {count} older items. Pinned items stay.",
      "settings.history.limitOk": "Keep {count}",
      "settings.history.advanced": "Advanced",
      "settings.history.poll": "Clipboard check interval",
      "settings.history.pollUnit": "ms",
      "settings.history.pollHelp": "Lower values detect copies sooner and use more power. Applies after Klipp restarts.",
      "settings.history.pollInvalid": "Enter a whole number from 50 to 5,000.",
      "settings.history.savedRestart": "Saved. Applies after Klipp restarts.",

      "settings.general.title": "General",
      "settings.general.language": "Language",
      "settings.general.languageAuto": "Automatic (system)",
      "settings.general.login": "Launch at login",
      "settings.general.loginHelp": "Start Klipp when you sign in.",
      "settings.updates.title": "Updates",
      "settings.updates.auto": "Install updates automatically",
      "settings.updates.autoHelp":
        "Klipp checks GitHub every few hours and restarts into a new version when you are not using it.",
      "settings.updates.macNote":
        "If macOS asks for the Accessibility permission again after an update, open the history and choose “Reset Klipp’s permission”.",

      "update.idle": "Klipp checks for updates every few hours.",
      "update.checking": "Checking for updates…",
      "update.upToDate": "Klipp {version} is up to date.",
      "update.available": "Klipp {version} is available.",
      "update.downloading": "Downloading Klipp {version}…{percent}",
      "update.downloaded": "Klipp {version} is ready to install. Installing asks for your password.",
      "update.installing": "Installing Klipp {version}…",
      "update.installed": "Klipp {version} is installed. Klipp restarts into it when you are not using it.",
      "update.failed": "The last update did not work: {message}",
      "update.unsupported": "This copy of Klipp was not installed from a release, so it cannot update itself.",
      "update.button.checkNow": "Check Now",
      "update.button.tryAgain": "Try Again",
      "update.button.install": "Install and Restart",
      "update.button.restart": "Restart Now",

      "settings.privacy.title": "Excluded apps",
      "settings.privacy.intro":
        "Copies from these apps are never added to history. Existing entries stay until you delete them.",
      "settings.privacy.addApp": "Add app…",
      "settings.privacy.runningApps": "Running apps",
      "settings.privacy.bundleId": "Bundle ID",
      "settings.privacy.appId": "App ID",
      "settings.privacy.searchRunning": "Search running apps",
      "settings.privacy.add": "Add",
      "settings.privacy.passwordManagers": "Content marked as private by password managers is always skipped.",
      "settings.privacy.limits":
        "Klipp tells apps apart by the app in front when a copy is detected, a fraction of a second after the copy. " +
        "On Linux the id is the window class (X11); Wayland does not reveal the app, so exclusions cannot apply there.",
      "settings.privacy.emptyTitle": "No excluded apps",
      "settings.privacy.emptyText": "Add an app to keep its copies out of history.",
      "settings.privacy.removed": "{name} can now be recorded.",
      "settings.privacy.finding": "Finding running apps…",
      "settings.privacy.noMatches": "No matching apps",
      "settings.privacy.cannotList": "Running apps can't be listed here. Use the {tab} tab.",

      "settings.about.version": "Version {version}",
      "settings.about.github": "Klipp on GitHub ↗",
      "settings.about.configFile": "Configuration file",
      "settings.about.showInFinder": "Show in Finder",
      "settings.about.openFolder": "Open folder",

      // --- relative times ----------------------------------------------------------
      "time.justNow": "Just now",
      "time.minutesAgo": "{count} min ago",
      "time.hoursAgo": "{count} h ago",
      "time.yesterday": "Yesterday",

      // --- update needs the user ---------------------------------------------------
      "popup.update.available": "Klipp {version} is available",
      "popup.update.downloaded": "Klipp {version} is ready to install",
      "popup.update.install": "Install…",
      "popup.update.dismiss": "Hide update notice",
      "settings.nav.attention": "Update needs attention",
    },
    vi: {
      // --- history popup ---------------------------------------------------------
      "popup.setup.title": "Dán từ lịch sử",
      "popup.setup.body": "Hãy cấp quyền Trợ năng (Accessibility) để Klipp có thể dán vào ứng dụng bạn đang dùng.",
      "popup.setup.where": "Trong Cài đặt hệ thống → Quyền riêng tư & Bảo mật → Trợ năng (System Settings → Privacy & Security → Accessibility), hãy bật Klipp.",
      "popup.setup.open": "Mở Cài đặt hệ thống…",
      "popup.setup.skip": "Chỉ sao chép",
      "popup.setup.note": "Không có quyền này, bạn vẫn lưu được lịch sử và sao chép các mục.",
      "popup.setup.resetQuestion": "Đã bật Klipp trong Cài đặt hệ thống mà vẫn bị hỏi?",
      "popup.setup.reset": "Đặt lại quyền của Klipp",

      "popup.searchPlaceholder": "Tìm trong lịch sử",
      "popup.searchLabel": "Tìm kiếm trong lịch sử clipboard",
      "popup.listLabel": "Lịch sử clipboard",

      "popup.empty.noMatches": "Không có kết quả",
      "popup.empty.tryOther": "Hãy thử từ khác.",
      "popup.empty.nothing": "Chưa sao chép gì",
      "popup.empty.withShortcut": "Sao chép văn bản bằng {copy}. Mở Klipp bằng {keys} để dán sau.",
      "popup.empty.withoutShortcut": "Sao chép văn bản bằng {copy}, rồi mở Klipp từ thanh menu để dán sau.",

      "popup.hint.paste": "Dán",
      "popup.hint.copy": "Sao chép",
      "popup.hint.closePreview": "Đóng xem trước",
      "popup.hint.pasteFormatted": "Dán có định dạng",
      "popup.hint.copyFormatted": "Sao chép có định dạng",
      "popup.hint.select": "Chọn",
      "popup.hint.preview": "Xem trước",
      "popup.hint.pin": "Ghim",
      "popup.hint.browse": "Duyệt",
      "popup.hint.quickPaste": "Dán nhanh",
      "popup.hint.quickCopy": "Sao chép nhanh",
      "popup.hint.pastePlain": "Dán dạng văn bản thuần",
      "popup.hint.copyPlain": "Sao chép dạng văn bản thuần",

      "popup.entry.image": "Hình ảnh",
      "popup.entry.imageSize": "Hình ảnh · {width}×{height}",
      "popup.entry.formatted": "Có định dạng",
      "popup.entry.chars": "{count} ký tự",
      "popup.entry.formattedTitle": "Sẽ dán kèm định dạng gốc. Nhấn Shift+Enter để dán văn bản thuần.",
      "popup.entry.pin": "Ghim",
      "popup.entry.unpin": "Bỏ ghim",
      "popup.entry.delete": "Xóa",
      "popup.entry.pinned": "Đã ghim",
      "popup.entry.from": "từ {name}",

      "popup.announce.pasted": "Đã dán",
      "popup.announce.copied": "Đã sao chép",
      "popup.announce.pinned": "Đã ghim",
      "popup.announce.unpinned": "Đã bỏ ghim",
      "popup.announce.cleared.one": "Đã xóa {count} mục",
      "popup.announce.cleared.other": "Đã xóa {count} mục",

      "popup.toast.deleted": "Đã xóa",
      "popup.toast.deleteFailed": "Không xóa được mục này.",
      "popup.toast.undoHint": "{text}. Nhấn {keys} để hoàn tác.",
      "popup.toast.restored": "Đã khôi phục",
      "popup.toast.restoredHidden": "Đã khôi phục · Bị ẩn do đang tìm kiếm",
      "popup.toast.undo": "Hoàn tác",

      "popup.preview.text": "Xem trước văn bản",
      "popup.preview.formatted": "Xem trước văn bản có định dạng",
      "popup.preview.image": "Xem trước hình ảnh",
      "popup.preview.mono": "Dùng phông chữ đơn cách",
      "popup.preview.fit": "Vừa khung",
      "popup.preview.loading": "Đang tải bản xem trước…",
      "popup.preview.failed": "Không tải được mục này.",
      "popup.preview.characters": "{count} ký tự",
      "popup.preview.formattedKind": "Có định dạng",
      "popup.preview.plainKind": "Văn bản thuần",
      "popup.preview.formattedNote": "Bản xem trước dạng văn bản. Định dạng gốc vẫn được giữ khi dán.",
      "popup.preview.imageAlt": "Hình ảnh, {width} × {height} điểm ảnh",

      "popup.clear.button": "Xóa…",
      "popup.clear.cancel": "Hủy",
      "popup.clear.ok": "Xóa",
      "popup.clear.okCount": "Xóa {count}",
      "popup.clear.confirm.one": "Xóa {count} mục chưa ghim? Các mục đã ghim vẫn được giữ.",
      "popup.clear.confirm.other": "Xóa {count} mục chưa ghim? Các mục đã ghim vẫn được giữ.",

      "popup.banner.pasteFailed": "Không dán được",
      "popup.banner.pasteFailedSub": "Mục đã được sao chép, hãy nhấn {paste}. Klipp cần quyền Trợ năng (Accessibility).",
      "popup.banner.enable": "Bật…",
      "popup.banner.paused": "Đã tạm dừng ghi",
      "popup.banner.pausedSub": "Nội dung sao chép mới sẽ không được lưu.",
      "popup.banner.resume": "Tiếp tục",
      "popup.banner.recordingOff": "Ghi đang tắt",
      "popup.banner.autoPasteOff": "Tự động dán đang tắt",
      "popup.banner.autoPasteOffMac": "↵ để sao chép · dán bằng {paste}",
      "popup.banner.autoPasteOffLinux": "↵ để sao chép · dán bằng Ctrl+V. Để Klipp tự dán, hãy cho phép điều khiển bàn phím khi hệ thống hỏi (khởi động lại Klipp để được hỏi lại).",

      // --- Settings window ---------------------------------------------------------
      "settings.windowTitle": "Cài đặt Klipp",
      "settings.nav.label": "Cài đặt",
      "settings.nav.shortcuts": "Phím tắt",
      "settings.nav.history": "Lịch sử",
      "settings.nav.general": "Chung",
      "settings.nav.privacy": "Quyền riêng tư",
      "settings.nav.about": "Giới thiệu",
      "settings.readonly":
        "Tệp config.toml có lỗi nên không thể lưu thay đổi. Hãy sửa tệp (xem cửa sổ lịch sử), rồi mở lại Cài đặt.",
      "settings.saving": "Đang lưu…",
      "settings.saved": "Đã lưu",
      "settings.cancel": "Hủy",
      "settings.remove": "Xóa",

      "settings.shortcuts.title": "Phím tắt",
      "settings.shortcuts.restoreDefaults": "Khôi phục mặc định",
      "settings.shortcuts.restored": "Đã khôi phục phím tắt mặc định.",
      "settings.shortcuts.record": "Ghi phím tắt",
      "settings.shortcuts.press": "Nhấn phím tắt…",
      "settings.shortcuts.recordingHelp": "Esc để hủy · Phím tắt của Klipp tạm thời bị tắt.",
      "settings.shortcuts.checking": "Đang kiểm tra phím tắt…",
      "settings.shortcuts.changeFor": "Đổi phím tắt cho {label}",
      "settings.shortcuts.removed": "Đã xóa phím tắt.",
      "settings.shortcuts.notSetUp": "Chưa thiết lập",
      "settings.shortcuts.notSet": "Chưa đặt",
      "settings.shortcuts.waylandNote":
        "Trên Wayland, hệ thống quản lý phím tắt toàn cục. Lần đầu, hệ thống đã hỏi bạn xác nhận phím tắt của Klipp; hãy đổi phím tắt ở đó.",
      "settings.shortcuts.changeInSystem": "Đổi trong Cài đặt hệ thống…",
      "settings.shortcuts.setUpInSystem": "Thiết lập trong Cài đặt hệ thống…",
      "settings.shortcuts.opening": "Đang mở…",
      "settings.shortcuts.inputMethodWarning":
        "Bộ gõ của bạn ({inputMethod}) có thể chặn {keys} khi bạn gõ trong ô văn bản. " +
        "Một số bộ gõ, chẳng hạn bộ gõ tiếng Việt, sẽ gõ ra một chữ cái và lịch sử không mở. " +
        "Hãy chuyển sang bố cục bàn phím thường (Super+Space) trước, hoặc đặt phím tắt có Alt hoặc Ctrl, chẳng hạn Super+Alt+V, trong Cài đặt hệ thống.",

      "shortcut.label.toggle_history": "Hiện hoặc ẩn lịch sử",
      "shortcut.label.paste_plain_last": "Dán mục mới nhất",
      "shortcut.label.pause_recording": "Tạm dừng hoặc tiếp tục ghi",
      "shortcut.label.clear_history": "Xóa lịch sử chưa ghim",
      "shortcut.help.toggle_history": "Mở hoặc đóng cửa sổ lịch sử.",
      "shortcut.help.paste_plain_last": "Dán mục mới nhất dưới dạng văn bản thuần mà không cần mở lịch sử.",
      "shortcut.help.pause_recording": "Tạm dừng hoặc tiếp tục lưu nội dung sao chép mới.",
      "shortcut.help.clear_history": "Hỏi trước khi xóa. Các mục đã ghim vẫn được giữ.",

      "settings.history.title": "Lịch sử",
      "settings.history.maxItems": "Số mục chưa ghim được giữ",
      "settings.history.maxItemsHelp": "Giữ 1–10.000 mục. Các mục đã ghim không tính vào giới hạn này.",
      "settings.history.maxItemsInvalid": "Nhập số nguyên từ 1 đến {max}.",
      "settings.history.limitTitle": "Chỉ giữ {count} mục chưa ghim?",
      "settings.history.limitText.one": "Thao tác này sẽ xóa {count} mục cũ hơn. Các mục đã ghim vẫn được giữ.",
      "settings.history.limitText.other": "Thao tác này sẽ xóa {count} mục cũ hơn. Các mục đã ghim vẫn được giữ.",
      "settings.history.limitOk": "Giữ {count}",
      "settings.history.advanced": "Nâng cao",
      "settings.history.poll": "Chu kỳ kiểm tra clipboard",
      "settings.history.pollUnit": "ms",
      "settings.history.pollHelp":
        "Giá trị càng thấp thì phát hiện nội dung sao chép càng sớm nhưng tốn điện hơn. Có hiệu lực sau khi khởi động lại Klipp.",
      "settings.history.pollInvalid": "Nhập số nguyên từ 50 đến 5.000.",
      "settings.history.savedRestart": "Đã lưu. Có hiệu lực sau khi khởi động lại Klipp.",

      "settings.general.title": "Chung",
      "settings.general.language": "Ngôn ngữ",
      "settings.general.languageAuto": "Tự động (theo hệ thống)",
      "settings.general.login": "Mở khi đăng nhập",
      "settings.general.loginHelp": "Khởi động Klipp khi bạn đăng nhập.",
      "settings.updates.title": "Cập nhật",
      "settings.updates.auto": "Tự động cài đặt bản cập nhật",
      "settings.updates.autoHelp":
        "Klipp kiểm tra GitHub vài giờ một lần và tự khởi động lại để dùng bản mới khi bạn không dùng Klipp.",
      "settings.updates.macNote":
        "Nếu sau khi cập nhật macOS lại hỏi quyền Trợ năng (Accessibility), hãy mở lịch sử và chọn “Đặt lại quyền của Klipp”.",

      "update.idle": "Klipp kiểm tra cập nhật vài giờ một lần.",
      "update.checking": "Đang kiểm tra cập nhật…",
      "update.upToDate": "Klipp {version} là phiên bản mới nhất.",
      "update.available": "Có bản cập nhật Klipp {version}.",
      "update.downloading": "Đang tải Klipp {version}…{percent}",
      "update.downloaded": "Klipp {version} đã sẵn sàng để cài đặt. Khi cài đặt, hệ thống sẽ hỏi mật khẩu của bạn.",
      "update.installing": "Đang cài đặt Klipp {version}…",
      "update.installed": "Đã cài đặt Klipp {version}. Klipp sẽ tự khởi động lại để dùng bản này khi bạn không dùng Klipp.",
      "update.failed": "Lần cập nhật gần nhất không thành công: {message}",
      "update.unsupported": "Bản Klipp này không được cài từ bản phát hành nên không thể tự cập nhật.",
      "update.button.checkNow": "Kiểm tra ngay",
      "update.button.tryAgain": "Thử lại",
      "update.button.install": "Cài đặt và khởi động lại",
      "update.button.restart": "Khởi động lại ngay",

      "settings.privacy.title": "Ứng dụng bị loại trừ",
      "settings.privacy.intro":
        "Nội dung sao chép từ các ứng dụng này không bao giờ được thêm vào lịch sử. Các mục đã có vẫn giữ nguyên cho đến khi bạn xóa.",
      "settings.privacy.addApp": "Thêm ứng dụng…",
      "settings.privacy.runningApps": "Ứng dụng đang chạy",
      "settings.privacy.bundleId": "Bundle ID",
      "settings.privacy.appId": "ID ứng dụng",
      "settings.privacy.searchRunning": "Tìm ứng dụng đang chạy",
      "settings.privacy.add": "Thêm",
      "settings.privacy.passwordManagers": "Nội dung được trình quản lý mật khẩu đánh dấu là riêng tư luôn bị bỏ qua.",
      "settings.privacy.limits":
        "Klipp nhận biết ứng dụng theo ứng dụng đang ở phía trước khi phát hiện nội dung sao chép, chậm hơn thao tác sao chép một chút. " +
        "Trên Linux, ID là window class (X11); Wayland không cho biết ứng dụng nên không thể loại trừ ở đó.",
      "settings.privacy.emptyTitle": "Chưa loại trừ ứng dụng nào",
      "settings.privacy.emptyText": "Thêm một ứng dụng để không lưu nội dung sao chép từ ứng dụng đó.",
      "settings.privacy.removed": "Klipp sẽ ghi lại nội dung sao chép từ {name}.",
      "settings.privacy.finding": "Đang tìm ứng dụng đang chạy…",
      "settings.privacy.noMatches": "Không có ứng dụng phù hợp",
      "settings.privacy.cannotList": "Không thể liệt kê ứng dụng đang chạy ở đây. Hãy dùng thẻ {tab}.",

      "settings.about.version": "Phiên bản {version}",
      "settings.about.github": "Klipp trên GitHub ↗",
      "settings.about.configFile": "Tệp cấu hình",
      "settings.about.showInFinder": "Hiện trong Finder",
      "settings.about.openFolder": "Mở thư mục",

      // --- relative times ----------------------------------------------------------
      "time.justNow": "Vừa xong",
      "time.minutesAgo": "{count} phút trước",
      "time.hoursAgo": "{count} giờ trước",
      "time.yesterday": "Hôm qua",

      // --- update needs the user ---------------------------------------------------
      "popup.update.available": "Có bản cập nhật Klipp {version}",
      "popup.update.downloaded": "Klipp {version} đã sẵn sàng để cài đặt",
      "popup.update.install": "Cài đặt…",
      "popup.update.dismiss": "Ẩn thông báo cập nhật",
      "settings.nav.attention": "Bản cập nhật cần bạn xử lý",
    },
  };

  const has = (obj, key) => Object.prototype.hasOwnProperty.call(obj, key);
  let lang = "en";

  /** Switches the language; anything unknown falls back to English. */
  function setLanguage(next) {
    lang = typeof next === "string" && has(DICT, next) ? next : "en";
    document.documentElement.lang = lang;
    return lang;
  }

  function language() {
    return lang;
  }

  /** The locale for numbers and dates: the system's own variant when it is in the
   * UI language (en-GB keeps its date order), otherwise the UI language. */
  function locale() {
    const system = navigator.language || "";
    return system.toLowerCase().split("-")[0] === lang ? system : lang;
  }

  /** The string for `key` with `{name}` placeholders filled from `vars`; English when
   * the current language lacks it, the key itself when English does too. */
  function t(key, vars) {
    const text = has(DICT[lang], key) ? DICT[lang][key] : has(DICT.en, key) ? DICT.en[key] : key;
    if (!vars) return text;
    return text.replace(/\{(\w+)\}/g, (match, name) => (has(vars, name) ? String(vars[name]) : match));
  }

  /** Fills the static markup: data-i18n (text), data-i18n-placeholder,
   * data-i18n-aria-label and data-i18n-title. */
  function apply(root = document) {
    for (const el of root.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
    for (const el of root.querySelectorAll("[data-i18n-placeholder]")) {
      el.setAttribute("placeholder", t(el.dataset.i18nPlaceholder));
    }
    for (const el of root.querySelectorAll("[data-i18n-aria-label]")) {
      el.setAttribute("aria-label", t(el.dataset.i18nAriaLabel));
    }
    for (const el of root.querySelectorAll("[data-i18n-title]")) el.setAttribute("title", t(el.dataset.i18nTitle));
  }

  /** "Just now", "5 min ago", "3 h ago", "Yesterday", or a date. */
  function ago(ms) {
    const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
    if (s < 60) return t("time.justNow");
    if (s < 3600) return t("time.minutesAgo", { count: Math.floor(s / 60) });
    if (s < 86400) return t("time.hoursAgo", { count: Math.floor(s / 3600) });
    if (s < 2 * 86400) return t("time.yesterday");
    return new Date(ms).toLocaleDateString(locale());
  }

  window.klippI18n = Object.freeze({ setLanguage, language, locale, t, apply, ago });
})();
