# Đóng gói Jkeyboard

## Microsoft Store - bản riêng

Xem hướng dẫn hiện hành trong [STORE.md](STORE.md).

```powershell
.\build.ps1 -Store -VerifyResources -VerifyInput
.\build-msix.ps1 -Mode Store -MakeAppxPath 'C:\Windows-SDK\makeappx.exe'
```

EXE Store ở `dist/store/Jkeyboard.exe`; gói upload là `dist/Jkeyboard_0.3.5.0_x64_store.msix`. Bản này chỉ dùng `runFullTrust`, không có admin hoặc `unvirtualizedResources`. Dùng StartupTask và dữ liệu riêng của gói. Microsoft Store ký gói khi phát hành.

Ảnh upload ở `dist/store/screenshots/` (PNG 1920 x 1080). Không upload lại ảnh có ba chấm màu của bản desktop.

## Desktop ngoài Store

`build.ps1` không có `-Store` build bản desktop. `TestUnsigned` và `ForSigning` của `build-msix.ps1` dùng EXE desktop ở thư mục gốc, không phải bản Store. Các gói desktop còn quyền phục vụ tương thích cấu hình/khởi động cũ, không dùng để gửi Store.

Gói thử chưa ký chỉ để kiểm tra trên Windows 11. Bản sideload phát hành chính thức cần chứng chỉ được tin cậy và Publisher khớp chứng chỉ. Không tự tạo/cài chứng chỉ khi build.

Không chạy đồng thời hai bản bộ gõ. Khi chuyển sang Store, tắt khởi động cùng Windows của bản desktop cũ trước. Build không sửa đăng ký startup hiện có.

Nguồn: [ký MSIX](https://learn.microsoft.com/en-us/windows/msix/package/sign-msix-package-guide), [StartupTask](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.startuptask).
