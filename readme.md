# Jkeyboard

**Bộ gõ tiếng Việt và tùy chỉnh bàn phím dành cho Windows, viết bằng Rust.**

Jkeyboard kết hợp gõ tiếng Việt, gõ tắt và ánh xạ phím trong một ứng dụng chạy ở khay hệ thống. Chương trình hỗ trợ cấu hình chung và cấu hình riêng cho từng ứng dụng.

Tác giả: **Junlangzi** · [Mã nguồn gốc trên GitHub](https://github.com/junlangzi/jkeyboard)

**Windows 10/11 x64 · Phiên bản 0.3.5 · GPL-3.0-or-later**

![Giao diện bộ gõ Jkeyboard](https://github.com/junlangzi/jkeyboard/blob/HEAD/demo/bo-go.png?raw=true)

## Gõ tiếng Việt

- Hỗ trợ **Telex, VNI, Simple Telex và Simple Telex 2**.
- Đặt dấu linh hoạt trong từ đang gõ; tự phân bố dấu lên nguyên âm phù hợp.
- Có kiểm tra chính tả, khôi phục phím khi từ sai và các tùy chọn gõ nhanh.
- Hỗ trợ Unicode, TCVN3, VNI Windows, Unicode tổ hợp và CP1258.
- Chuyển nhanh giữa chế độ Tiếng Việt và Tiếng Anh bằng tổ hợp phím tùy chọn.

Một số ví dụ Telex khi chưa kết thúc từ:

| Phím gõ | Kết quả |
|---|---|
| `dduwa`, `duwda`, `duwad` | đưa |
| `duomwdj`, `duomjwd` | đượm |
| `duongwfd`, `duongdfw` | đường |
| `dienjde`, `dienedj` | điện |
| `tiengse`, `tienges` | tiếng |
| `nguoifw`, `nguoiwf` | người |

## Gõ tắt

Tạo các mục thay thế cho những từ và đoạn văn thường dùng. Danh sách có thể nhập, xuất và quản lý trong giao diện, kèm tùy chọn xử lý viết hoa.

## Tùy chỉnh bàn phím

Đổi một phím hoặc tổ hợp phím thành tổ hợp khác. Ngoài phím thông thường, chương trình hỗ trợ phím media, âm lượng và điều chỉnh độ sáng trên thiết bị tương thích.

Có thể gán phím bật/tắt các tùy chọn bộ gõ và chế độ gửi bằng clipboard; mỗi lần chuyển sẽ có thông báo nhỏ không lấy mất con trỏ gõ.

Quy tắc có thể áp dụng cho toàn bộ ứng dụng, chỉ các ứng dụng được chọn hoặc bỏ qua một danh sách ứng dụng. Có thể đặt riêng ngôn ngữ, kiểu gõ và trạng thái tùy chỉnh phím cho từng ứng dụng.

![Tùy chỉnh bàn phím và phạm vi ứng dụng](https://github.com/junlangzi/jkeyboard/blob/HEAD/demo/tuy-chinh-ban-phim.png?raw=true)

| Tổ hợp gốc | Thay thế | Tác dụng |
|---|---|---|
| `Alt+5` | `F5` | Gửi phím F5 |
| `Ctrl+PageUp` | `PageDown` | Gửi phím Page Down |
| `Alt+Up` | `BrightnessUp` | Tăng độ sáng |

## Giao diện và tiện ích

Chọn một trong chín giao diện: **Kim loại, Sáng, Tối, Deep Space, Midnight Purple, Forest & Cream, Nordic Ice, Terracotta, Rose Quartz**. Màu nhấn, độ trong suốt và hiệu ứng có thể tùy chỉnh.

Chương trình hoạt động ở khay hệ thống, cho phép chuyển Việt/Anh, mở cài đặt hoặc tạm dừng nhanh. Cấu hình có thể sao lưu và khôi phục bằng định dạng `JLZCFG1`.

![Tùy chỉnh giao diện và màu sắc](https://github.com/junlangzi/jkeyboard/blob/HEAD/demo/giao-dien.png?raw=true)

## Sơ đồ build

Mã nguồn Rust và tài nguyên Win32 được kiểm tra, biên dịch rồi đóng gói thành **một tệp ứng dụng chính: `Jkeyboard.exe`**.

```mermaid
flowchart LR
    A["Mã nguồn Rust<br/>src/"] --> C["build.ps1"]
    B["Tài nguyên Win32<br/>assets/"] --> C
    C --> D["Kiểm thử Rust"]
    D --> E["Biên dịch release<br/>Rust GNU + LLVM-MinGW"]
    E --> F["Kiểm tra giao diện<br/>và tài nguyên"]
    F --> G["Jkeyboard.exe"]
```

Công cụ build gồm PowerShell, Rust GNU và LLVM-MinGW UCRT x64. Python được dùng khi chạy thêm kiểm tra tài nguyên. Giao diện demo nằm trong thư mục [`demo`](https://github.com/junlangzi/jkeyboard/tree/HEAD/demo).

## Giấy phép

Jkeyboard sử dụng và chuyển đổi các thành phần từ **OpenKey**, giữ thông tin nguồn gốc trong các tệp tương ứng. Dự án được phân phối theo **GNU GPL v3.0 hoặc mới hơn**; xem [LICENSE](https://github.com/junlangzi/jkeyboard/blob/HEAD/LICENSE).