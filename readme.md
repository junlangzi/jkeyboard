# Jkeyboard 0.3.4

**Bộ gõ tiếng Việt và tùy chỉnh bàn phím dành cho Windows, viết bằng Rust.**

Jkeyboard kết hợp gõ tiếng Việt, gõ tắt và ánh xạ phím trong một ứng dụng chạy ở khay hệ thống. Bạn có thể dùng cấu hình chung hoặc thiết lập riêng cho từng ứng dụng.

**Tác giả:** Junlangzi  
**Mã nguồn:** https://github.com/junlangzi/jkeyboard  
**Nền tảng:** Windows 10/11 x64  
**Phiên bản:** 0.3.4 — bản desktop

![Giao diện bộ gõ Jkeyboard](https://github.com/junlangzi/jkeyboard/blob/HEAD/demo/bo-go.png?raw=true)

## Gõ tiếng Việt

- Hỗ trợ **Telex, VNI, Simple Telex và Simple Telex 2**.
- Đặt dấu linh hoạt trong từ đang gõ, trước khi kết thúc từ bằng dấu cách hoặc ký tự phân cách.
- Kiểm tra chính tả, tự khôi phục phím khi nhập từ sai và tùy chọn gõ nhanh.
- Tùy chỉnh vị trí dấu, viết hoa chữ cái đầu câu và xử lý gợi ý trong trình duyệt, Excel.
- Hỗ trợ **Unicode, Unicode tổ hợp, TCVN3, VNI Windows và CP1258**.
- Chuyển Việt/Anh bằng tổ hợp phím tùy chọn; ghi nhớ ngôn ngữ và bảng mã theo ứng dụng.
- Có chế độ gửi văn bản bằng clipboard và tùy chọn tương thích với ô mật khẩu.

## Gõ tắt

Tạo các mục thay thế cho từ, cụm từ và đoạn văn thường dùng. Danh sách gõ tắt có thể nhập, xuất và chỉnh sửa trong chương trình, kèm tùy chọn xử lý viết hoa và sử dụng khi đang ở chế độ tiếng Anh.

## Tùy chỉnh bàn phím

Ánh xạ một phím hoặc tổ hợp phím thành tổ hợp khác. Bàn phím ảo hỗ trợ chọn phím thông thường, phím media, âm lượng và điều chỉnh độ sáng trên thiết bị tương thích.

Mỗi quy tắc có thể áp dụng cho toàn bộ ứng dụng, chỉ các ứng dụng được chọn hoặc bỏ qua một danh sách ứng dụng.

| Tổ hợp gốc | Thay thế | Tác dụng |
|---|---|---|
| `Alt+5` | `F5` | Gửi phím F5 |
| `Ctrl+PageUp` | `PageDown` | Gửi phím Page Down |
| `Alt+Up` | `BrightnessUp` | Tăng độ sáng |
| `Alt+Left` | `VolumeDown` | Giảm âm lượng |

Có thể gán phím tắt để bật/tắt **12 tùy chọn bộ gõ** và **chế độ gửi bằng clipboard**. Thông báo trạng thái hiển thị phía trên taskbar với chữ trắng đậm, nền bán trong suốt và công tắc ON/OFF có hiệu ứng chuyển động.

![Tùy chỉnh bàn phím và phạm vi ứng dụng](https://github.com/junlangzi/jkeyboard/blob/HEAD/demo/tuy-chinh-ban-phim.png?raw=true)

## Giao diện và tiện ích

- **Chín giao diện:** Kim loại, Sáng, Tối, Deep Space, Midnight Purple, Forest & Cream, Nordic Ice, Terracotta và Rose Quartz.
- Tùy chỉnh màu nhấn, độ trong suốt, âm thanh và hiệu ứng giao diện.
- Chạy ở **khay hệ thống**, với menu chuyển Việt/Anh, mở cài đặt và tạm dừng các chức năng.
- Tùy chọn khởi động cùng Windows và chạy với quyền quản trị của bản desktop.
- Chuyển đổi bảng mã, chuyển chữ hoa/thường và loại bỏ dấu tiếng Việt.
- Sao lưu, khôi phục cấu hình và danh sách tùy chỉnh.

![Tùy chỉnh giao diện và màu sắc](https://github.com/junlangzi/jkeyboard/blob/HEAD/demo/giao-dien.png?raw=true)

## Sơ đồ build

Mã nguồn Rust và tài nguyên Win32 được kiểm tra, biên dịch thành **một tệp ứng dụng chính: `Jkeyboard.exe`**.

```mermaid
flowchart LR
    A["Mã nguồn Rust<br/>src/"] --> C["build.ps1"]
    B["Tài nguyên Win32<br/>assets/"] --> C
    C --> D["Kiểm thử Rust"]
    D --> E["Biên dịch release<br/>Rust GNU + LLVM-MinGW"]
    E --> F["Kiểm tra giao diện<br/>và tài nguyên"]
    F --> G["Jkeyboard.exe"]
```

Công cụ build gồm **PowerShell, Rust GNU và LLVM-MinGW UCRT x64**. Python được dùng cho các bước kiểm tra tài nguyên. Ảnh minh họa nằm trong thư mục [`demo`](https://github.com/junlangzi/jkeyboard/tree/HEAD/demo).

## Giấy phép

Jkeyboard sử dụng và chuyển đổi các thành phần từ **OpenKey**, giữ thông tin nguồn gốc trong các tệp tương ứng. Dự án được phân phối theo **GNU GPL v3.0 hoặc mới hơn**; xem [LICENSE](https://github.com/junlangzi/jkeyboard/blob/HEAD/LICENSE).
