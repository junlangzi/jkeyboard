# Jkeyboard 0.3.5 - Microsoft Store

Đây là bản build riêng (`--features store`). EXE desktop ở thư mục gốc được giữ nguyên.

## Tệp upload

- Gói: `dist/Jkeyboard_0.3.5.0_x64_store.msix`.
- Ảnh giới thiệu: `dist/store/screenshots/` và ZIP ảnh đi kèm.
- Chỉ chọn Desktop/PC trong Partner Center. Thay các ảnh cũ ở mọi Store listing đang sử dụng.

## Khác biệt của bản Store

- Nút cửa sổ dùng ký hiệu Windows, không có ba chấm màu kiểu macOS.
- Cài đặt nâng cao có mục Giới thiệu: Jkeyboard, tác giả Junlangzi, link https://github.com/junlangzi/jkeyboard.
- Chỉ khai báo `runFullTrust`. Không khai báo `allowElevation`, `unvirtualizedResources` hoặc tắt ảo hóa registry/AppData.
- Không có chế độ admin. Không gửi phím vào các ứng dụng đang chạy bằng quyền admin.
- Dùng cấu hình riêng trong `ApplicationData.LocalFolder` của gói MSIX. Bản EXE xem thử chưa cài gói dùng `%LOCALAPPDATA%/Jkeyboard-Store`.
- Khởi động cùng Windows dùng `Windows.ApplicationModel.StartupTask`, không ghi Run key hoặc tạo Scheduled Task. Người dùng có thể tắt/bật trong Windows Settings. Khi Windows đã chặn, ứng dụng không tự ghi đè lựa chọn đó.
- Không tạo lối tắt Desktop ngoài gói; sử dụng Start Menu do Windows quản lý.

## Build

```powershell
.\build.ps1 -Store -VerifyResources -VerifyInput
.\build-msix.ps1 -Mode Store -MakeAppxPath 'C:\Windows-SDK\makeappx.exe'
```

EXE của bản Store ở `dist/store/Jkeyboard.exe`; metadata SHA-256 đảm bảo script đóng gói không lấy nhầm bản desktop. Gói gửi Store không tự ký; Microsoft ký khi phát hành. Gói không dùng `-AllowUnsigned` để cài thử.

## Ghi chú cho người kiểm duyệt (tiếng Anh)

Jkeyboard is a native Windows desktop Vietnamese input utility authored by Junlangzi. The original source is https://github.com/junlangzi/jkeyboard. The new screenshots show the actual Windows application with Windows-style caption controls. The Store build does not request administrator elevation or unvirtualized resources. It only declares runFullTrust to run its Win32 desktop process, keyboard hooks and text replacement functions. Settings are stored in package-local app data; startup is managed using the declared MSIX StartupTask. Users explicitly enable custom keyboard mappings and clipboard-based input.

Các kiểm tra build và giao diện không thay thế chứng nhận Store. Luồng StartupTask và cấu hình có package identity cần kiểm tra sau khi cài gói; không đăng ký startup thật hay cài gói lên máy khi build.
