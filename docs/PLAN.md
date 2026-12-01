# Kế hoạch phát triển Klipp

Mục tiêu: công cụ lịch sử clipboard cho macOS và Linux, dùng giống <kbd>Win</kbd>+<kbd>V</kbd> trên Windows.

## Phong cách thiết kế

Theo ngôn ngữ **Liquid Glass** của macOS 26:
- Cửa sổ dùng hiệu ứng `liquidGlassRegular` (macOS 26+), tự lùi về vật liệu `popover` trên macOS 15 trở xuống.
- Kính chỉ dùng cho khung và nút điều khiển; mọi vùng có chữ có lớp nền ≥90% để đọc được trên mọi hình nền. Không dùng bóng chữ.
- Linux và chế độ "Giảm độ trong suốt" dùng màu nền đặc (`tauri.linux.conf.json`, `data-platform="linux"`, `prefers-reduced-transparency`).
- Icon: hai mẩu giấy xếp chồng và một kẹp, vẽ bằng các lớp trong mờ có viền sáng và bóng đổ (`scripts/make_icon.py`); bản 16/32px được vẽ riêng cho rõ nét.
- Mọi thiết kế giao diện và icon đều lấy thêm góp ý từ Codex và opencode.

## Phím tắt và cách bật/tắt

| | Phím mặc định | Hành vi |
|---|---|---|
| macOS | ⌘⇧V | Nhấn lần 1 mở popup, nhấn lần 2 đóng |
| Linux | Super+Alt+V | Như trên (Super+V để lại cho GNOME/KDE; Ctrl+Shift+V là phím dán của terminal; bộ gõ tiếng Việt trên GNOME Wayland "nuốt" tổ hợp có Super, nhưng cho tổ hợp có Alt đi qua, nên từ 0.3.2 dùng Super+Alt+V, dễ bấm vì Super và Alt nằm sát nhau) |

Popup đóng khi nhấn lại phím tắt, nhấn Esc, click ra ngoài, hoặc sau khi chọn một mục để dán.
Popup hiện gần vị trí con trỏ soạn thảo (macOS qua Accessibility API), nếu không lấy được thì hiện cạnh con trỏ chuột.

Trùng phím cần lưu ý:
- macOS: ⌘⇧V là "dán không định dạng" trong Slack, Google Docs, VS Code… Popup có Shift+Enter để dán văn bản thuần, bù lại chức năng này.
- GNOME: Super+V đang mở khay thông báo. KDE: Super+V đang mở Klipper.
- Lần chạy đầu, nếu không đăng ký được phím mặc định, app báo trùng phím, gợi ý phím khác và mở trang cài đặt.

## Đăng ký phím tắt theo hệ thống

| Hệ thống | Cách làm |
|---|---|
| macOS, Linux X11 | Crate `global-hotkey`, đổi phím ngay khi app đang chạy |
| Wayland có GlobalShortcuts portal (KDE, GNOME 48+, Hyprland) | Crate `ashpd`; hệ thống hiện hộp thoại để người dùng xác nhận |
| Wayland không có portal (Sway, GNOME cũ) | Lệnh `klipp toggle` qua Unix socket; app tự ghi phím tắt vào cấu hình DE (`gsettings`, `bindsym`) hoặc hướng dẫn người dùng |

## Thiết lập phím tắt

Các hành động: bật/tắt lịch sử, dán mục mới nhất dạng văn bản thuần, tạm dừng ghi, xóa lịch sử.

Trang Cài đặt → Phím tắt:
- Ô "Ghi phím": click rồi nhấn tổ hợp phím.
- Kiểm tra: phải có phím bổ trợ, không trùng hành động khác, không phải phím hệ thống (⌘Q, ⌘Tab, Alt+F4…).
- Đổi phím không cần khởi động lại; nếu phím mới không đăng ký được thì khôi phục phím cũ.
- Nút Khôi phục mặc định và Xóa phím.
- Trên Wayland dùng portal: nút "Đổi trong hệ thống…" mở hộp thoại của portal.

Cấu hình lưu trong `config.toml` (xem README).

## Lộ trình

- [x] **1. Core:** workspace, SQLite, theo dõi clipboard trên macOS, cấu hình TOML, phân tích và kiểm tra phím tắt, CLI, cửa sổ lịch sử.
- [x] **2. Popup trên macOS:** ⌘⇧V bật/tắt popup cạnh caret (hoặc con trỏ chuột), Enter/click/⌘1–9 để dán (CGEvent, cần quyền Accessibility), ⌘↵ chỉ copy, Esc đóng; tray icon trên thanh menu, không icon Dock; màn hình hướng dẫn cấp quyền và chế độ chỉ copy; popup co theo nội dung; chỉ chạy một bản; lệnh `klipp toggle|open|close|paste|status` qua Unix socket.
  - Còn lại cho các bước sau: đọc cài đặt "Reduce Transparency" khi nó thay đổi lúc đang chạy; xem trước toàn bộ nội dung (phím Space); hoàn tác khi xóa; hiện app nguồn của mỗi mục.
- [x] **3. Cài đặt:** cửa sổ Settings (Shortcuts, History, General, Privacy, About); ô ghi phím, kiểm tra trùng/phím hệ thống, đổi phím ngay và tự khôi phục khi lỗi, tạm tắt phím tắt khi đang ghi; số mục lưu (hỏi trước khi xoá bớt); khởi động cùng máy; danh sách app loại trừ. Popup: xem trước bằng Space, hoàn tác xoá trong 5 giây (⌘Z), hiện app nguồn.
- [x] **4. Linux:** X11 dùng XFixes (không hỏi lặp), Wayland dùng data-control (wl-clipboard-rs), tự lùi về XWayland rồi arboard; bỏ qua `x-kde-passwordManagerHint`; tự dán bằng XTEST (X11) hoặc `wtype`/`ydotool` (Wayland); app đang ở trước qua `_NET_ACTIVE_WINDOW`. Đã test trong container (Xvfb + openbox, Sway headless).
  - Phím tắt trên Wayland qua GlobalShortcuts portal (GNOME 48+, KDE, Hyprland); `Klipp.AppImage toggle` thay cho lệnh `klipp`.
  - Còn lại: chạy thử portal trên GNOME/KDE/Hyprland thật; `XDG_ACTIVATION_TOKEN` để popup nhận focus trên Wayland; vị trí caret qua AT-SPI.
- [x] **5. Hoàn thiện và đóng gói:** lưu định dạng gốc (HTML/RTF) và ảnh (kèm ảnh thu nhỏ), ⇧↵ dán chữ thuần; tìm phím "v" theo bố cục bàn phím (Dvorak…); workflow Release tạo `.dmg` (Apple Silicon, Intel), `.deb` và AppImage (amd64, arm64) khi đẩy tag `v*`.
  - Còn lại: ký bằng Developer ID và notarize (cần tài khoản Apple Developer); lưu file được copy; RTF trên Linux.

## Rủi ro

- GNOME trên Wayland có thể không cho theo dõi clipboard ở nền; phương án dự phòng là một GNOME Shell extension nhỏ.
- Quyền Accessibility trên macOS phải cấp thủ công; ký lại binary khi phát triển có thể phải cấp lại.
- Trả focus về app cũ trước khi dán dễ lỗi với một số app; cần thử sớm ở bước 2.
