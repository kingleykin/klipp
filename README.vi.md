<p align="center">
  <img src="app/icons/128x128.png" width="96" alt="Biểu tượng Klipp">
</p>

<h1 align="center">Klipp</h1>

<p align="center">
  Lịch sử clipboard, chỉ cách một phím tắt.<br>
  macOS · Linux · <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> / <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>
</p>

<p align="center">
  <a href="https://github.com/kingleykin/klipp/releases/latest"><img alt="Phiên bản mới nhất" src="https://img.shields.io/github/v/release/kingleykin/klipp"></a>
  <a href="https://github.com/kingleykin/klipp/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/kingleykin/klipp/actions/workflows/ci.yml/badge.svg"></a>
  <a href="#giấy-phép"><img alt="Giấy phép: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-green"></a>
</p>

<p align="center"><a href="#cài-đặt">Tải về</a> · <a href="#cách-dùng">Cách dùng</a> · <a href="README.md">English</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/popup-dark-vi.jpg">
    <img src="docs/images/popup-light-vi.jpg" width="440" alt="Bảng lịch sử của Klipp: ô tìm kiếm và các mục đã copy (chữ, đường link, hình ảnh), mục đã ghim nằm trên cùng">
  </picture>
</p>

<details>
<summary>Thêm ảnh chụp màn hình</summary>
<p align="center">
  <img src="docs/images/popup-update-vi.jpg" width="380" alt="Bảng lịch sử báo có bản cập nhật, kèm nút Cài đặt…">
  <img src="docs/images/settings-shortcuts-vi.jpg" width="380" alt="Cài đặt, mục Shortcuts: nút ghi phím tắt cho từng chức năng">
  <img src="docs/images/settings-general-vi.jpg" width="380" alt="Cài đặt, mục General: mở cùng máy và tự động cập nhật">
  <img src="docs/images/setup-macos-vi.jpg" width="380" alt="Bảng lịch sử xin quyền Accessibility trên macOS">
  <img src="docs/images/settings-linux-vi.jpg" width="380" alt="Cài đặt trên Linux: các phím tắt do hệ thống quản lý">
</p>
</details>

## Tính năng

- **Một phím tắt.** Mở lịch sử clipboard từ bất kỳ ứng dụng nào, giống <kbd>Win</kbd>+<kbd>V</kbd> trên Windows.
- **Tìm khi gõ.** Tìm lại mục cũ theo bất kỳ chữ nào trong đó, kể cả tiếng Việt, hoặc theo ứng dụng đã copy.
- **Ghim.** Giữ các đoạn hay dùng ở trên cùng. Mục đã ghim không tính vào giới hạn lịch sử.
- **Chữ và hình ảnh.** Klipp lưu chữ, định dạng của chữ và hình ảnh. Chưa hỗ trợ file được copy.
- **Dán theo ý bạn.** Dán giữ nguyên định dạng, dán chữ thường, hoặc chỉ copy rồi tự dán.
- **Dùng bàn phím.** Phím mũi tên để chọn, <kbd>Space</kbd> để xem trước, <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd> để dán một trong chín mục đầu.
- **Quyền riêng tư.** Tạm dừng ghi, bỏ qua nội dung mà trình quản lý mật khẩu đánh dấu là bí mật, và loại trừ ứng dụng.
- **Liquid Glass.** Bảng lịch sử gọn theo phong cách kính của Apple, có giao diện sáng và tối.
- **Tự động cập nhật.** Klipp tự kiểm tra và cài bản mới, có chữ ký và được xác minh. Một chấm nhỏ trên biểu tượng ở thanh menu báo khi bản cập nhật cần bạn xử lý. Tắt được trong Cài đặt.
- **Tiếng Việt và tiếng Anh.** Klipp theo ngôn ngữ của hệ thống; đổi trong Cài đặt → General.
- **Dòng lệnh.** `klipp list`, `klipp paste 42`, `klipp toggle` và các lệnh khác.

## Cài đặt

Tải file cho máy của bạn ở **[bản phát hành mới nhất](https://github.com/kingleykin/klipp/releases/latest)**.

Phiên bản mới nhất: **0.3.5**

| Hệ thống | Tải về |
|---|---|
| macOS 11+, chip Apple (M1 trở lên) | [Klipp_0.3.5_aarch64.dmg](https://github.com/kingleykin/klipp/releases/download/v0.3.5/Klipp_0.3.5_aarch64.dmg) |
| macOS 11+, chip Intel | [Klipp_0.3.5_x64.dmg](https://github.com/kingleykin/klipp/releases/download/v0.3.5/Klipp_0.3.5_x64.dmg) |
| Ubuntu / Debian, x86_64 | [Klipp_0.3.5_amd64.deb](https://github.com/kingleykin/klipp/releases/download/v0.3.5/Klipp_0.3.5_amd64.deb) |
| Ubuntu / Debian, arm64 | [Klipp_0.3.5_arm64.deb](https://github.com/kingleykin/klipp/releases/download/v0.3.5/Klipp_0.3.5_arm64.deb) |
| Linux bất kỳ, x86_64 | [Klipp_0.3.5_amd64.AppImage](https://github.com/kingleykin/klipp/releases/download/v0.3.5/Klipp_0.3.5_amd64.AppImage) |
| Linux bất kỳ, arm64 | [Klipp_0.3.5_aarch64.AppImage](https://github.com/kingleykin/klipp/releases/download/v0.3.5/Klipp_0.3.5_aarch64.AppImage) |

> Klipp chưa được ký bằng Apple Developer ID, nên lần đầu mở macOS sẽ cảnh báo. Các bước dưới đây chỉ cần làm một lần.

### macOS

1. Mở file `.dmg` và kéo **Klipp** vào **Applications**.
2. Mở Klipp. macOS báo không xác minh được nhà phát triển. Bấm **Done**.
3. Mở **System Settings → Privacy & Security**, kéo xuống và bấm **Open Anyway** cạnh Klipp.
4. Bấm <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd>. Lần đầu, Klipp xin quyền **Accessibility** để tự dán cho bạn: bấm **Open System Settings…** rồi bật Klipp. Nếu không cấp quyền, Klipp vẫn copy mục bạn chọn và bạn tự bấm <kbd>⌘</kbd><kbd>V</kbd>.

Hoặc chạy lệnh này một lần trong Terminal thay cho bước 2 và 3:

```bash
xattr -dr com.apple.quarantine /Applications/Klipp.app
```

Klipp chạy nền trên thanh menu, không có biểu tượng trên Dock.

### Linux

Ubuntu hoặc Debian:

```bash
sudo apt install ./Klipp_*_amd64.deb
```

AppImage:

```bash
chmod +x Klipp_*_amd64.AppImage
./Klipp_*_amd64.AppImage
```

Máy ARM64 thì dùng file có đuôi `_arm64.deb` hoặc `_aarch64.AppImage`.

Sau đó mở **Klipp** từ danh sách ứng dụng. Trên Wayland (mặc định của Ubuntu), GNOME sẽ hỏi xác nhận phím tắt của Klipp: bấm **Add**. Bản `.deb` cho Klipp tự bấm <kbd>Ctrl</kbd>+<kbd>V</kbd> thay bạn bằng bàn phím ảo của riêng nó; xem [ghi chú cho Linux](docs/linux.md#pasting-for-you) (tiếng Anh) về quyền này và cách tắt. Với bản AppImage, GNOME sẽ hỏi một lần có cho Klipp điều khiển bàn phím không.

Phím tắt là <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>: nhờ có <kbd>Alt</kbd>, bộ gõ tiếng Việt và các ngôn ngữ khác (IBus, Fcitx) cho phím này đi qua kể cả khi bạn đang gõ, và <kbd>Super</kbd> với <kbd>Alt</kbd> nằm sát nhau nên dễ bấm. Nếu bạn đổi sang phím có <kbd>Super</kbd> mà không có <kbd>Alt</kbd> hay <kbd>Ctrl</kbd>, bộ gõ có thể "nuốt" phím tắt; xem [ghi chú cho Linux](docs/linux.md#input-methods-vietnamese-and-others) (tiếng Anh).

## Cách dùng

1. Copy như bình thường. Khi Klipp đang chạy, mọi thứ bạn copy đều được ghi lại.
2. Ở chỗ muốn dán, bấm <kbd>⌘</kbd><kbd>⇧</kbd><kbd>V</kbd> (macOS) hoặc <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> (Linux).
3. Chọn mục bằng phím mũi tên hoặc gõ để tìm, rồi bấm <kbd>↵</kbd>. Klipp dán vào ứng dụng bạn đang dùng.

| Phím trong bảng lịch sử | Tác dụng |
|---|---|
| gõ chữ | tìm kiếm |
| <kbd>↵</kbd> hoặc bấm chuột | dán, giữ nguyên định dạng |
| <kbd>⇧</kbd><kbd>↵</kbd> | dán chữ thường |
| <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd> | dán mục 1–9 (<kbd>Ctrl</kbd> trên Linux) |
| <kbd>⌘</kbd><kbd>↵</kbd> | chỉ copy |
| <kbd>Space</kbd> | xem trước toàn bộ mục |
| <kbd>P</kbd> / <kbd>⌘</kbd><kbd>⌫</kbd> | ghim / xóa (<kbd>⌘</kbd><kbd>Z</kbd> để hoàn tác trong 5 giây) |
| <kbd>esc</kbd> | đóng |

Mở **Settings** từ biểu tượng trên thanh menu (hoặc <kbd>⌘</kbd><kbd>,</kbd> trong bảng lịch sử) để đổi phím tắt, số mục lưu, ứng dụng bỏ qua, mở cùng máy và cập nhật.

## Hỏi đáp

### Klipp có gửi clipboard của tôi đi đâu không?

Không. Lịch sử nằm trên máy của bạn. Klipp chỉ kết nối mạng để kiểm tra bản mới trên GitHub và tải bản đó về.

### Klipp có ghi lại mật khẩu không?

Klipp bỏ qua nội dung mà trình quản lý mật khẩu đánh dấu là bí mật hoặc tạm thời (kiểu `org.nspasteboard` trên macOS, `x-kde-passwordManagerHint` trên Linux), và nội dung copy từ các ứng dụng bạn loại trừ trong **Settings → Privacy**. Việc loại trừ dựa vào ứng dụng đang ở phía trước lúc Klipp thấy nội dung được copy, nên có thể sót nếu bạn chuyển ứng dụng đúng lúc đó, và không hoạt động trên Linux Wayland. Khi làm việc với thông tin bí mật, hãy tạm dừng ghi từ biểu tượng trên thanh menu.

### Sao chọn một mục lại chỉ copy mà không dán?

Klipp cần quyền để bấm dán thay bạn: **Trợ năng (Accessibility)** trên macOS; trên Linux Wayland, hệ thống sẽ hỏi bạn ở lần chọn mục đầu tiên (hoặc dùng `wtype`/`ydotool`, xem [ghi chú cho Linux](docs/linux.md#pasting-for-you)). Nếu chưa có, mục đã nằm trong clipboard và bạn tự bấm <kbd>⌘</kbd><kbd>V</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd>.

### Bấm phím tắt lại ra chữ "V" thay vì mở Klipp (Linux)

Bộ gõ đã "nuốt" phím tắt: trên GNOME Wayland, bộ gõ nhận phím trước phím tắt của hệ thống, và một số bộ gõ (như Unikey) biến tổ hợp có <kbd>Super</kbd> (mà không có <kbd>Alt</kbd> hay <kbd>Ctrl</kbd>) thành chữ. Hãy dùng <kbd>Super</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>, phím mặc định của Klipp từ bản 0.3.2: mở **Settings → Shortcuts → Change in System Settings…** trong Klipp rồi đặt phím ở đó. Hoặc chuyển sang bàn phím thường (<kbd>Super</kbd>+<kbd>Space</kbd>) trước khi bấm phím tắt.

### Cập nhật hoạt động thế nào?

Klipp kiểm tra GitHub ngay sau khi mở và cứ vài giờ một lần. Klipp chỉ cài bản cập nhật có chữ ký của dự án. Trên macOS và bản AppImage, Klipp tự cài và khởi động lại khi bạn không dùng. Bản `.deb` cần mật khẩu, nên Klipp chờ bạn chọn **Install Klipp x.y.z…** ở biểu tượng trên thanh menu hoặc trong Settings. Tắt tự động cập nhật trong **Settings → General**.

### macOS cứ xin quyền Accessibility dù Klipp đã được bật

System Settings vẫn còn giữ mục của một bản Klipp cũ, không còn khớp với app. Trong bảng lịch sử, bấm **Reset Klipp’s permission**: Klipp xóa mục cũ và xin quyền lại, rồi bạn bật Klipp lên.

macOS gắn quyền này với chữ ký của app. Từ bản 0.3.1, mọi phiên bản đều được ký bằng cùng một chứng chỉ của Klipp, nên quyền được giữ qua các lần cập nhật và cài lại. Nếu bạn đang dùng 0.3.0 trở về trước, bạn cần cấp quyền thêm một lần nữa.

### Lịch sử được lưu ở đâu?

Trong một file SQLite chỉ tài khoản của bạn đọc được: `~/Library/Application Support/klipp/` trên macOS, `~/.local/share/klipp/` trên Linux. Mục bị xóa được ghi đè trên ổ đĩa, và log không bao giờ chứa nội dung clipboard. Xem [cấu hình](docs/configuration.md) (tiếng Anh).

## Tài liệu thêm

- [Ghi chú cho Linux](docs/linux.md): phím tắt trên Wayland, bộ gõ, dán, khắc phục sự cố.
- [Cấu hình](docs/configuration.md): các file và `config.toml`.
- [Dòng lệnh](docs/cli.md): lệnh `klipp`.
- [Phát triển](docs/development.md): build, phát hành, cấu trúc dự án.
- [Kế hoạch dự án](docs/PLAN.md) (tiếng Việt).

Các tài liệu trên bằng tiếng Anh, trừ kế hoạch dự án.

## Giấy phép

Dùng theo một trong hai giấy phép [Apache License 2.0](LICENSE-APACHE) hoặc [MIT](LICENSE-MIT), tùy bạn chọn.
