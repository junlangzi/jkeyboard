# Build Jkeyboard EXE trên GitHub

Workflow ở **`.github/workflows/build.yml`**, tính từ thư mục gốc repository. Workflow build bản **desktop Windows x64**, không tạo MSIX và không tự đăng bản phát hành.

## 1. Đưa mã nguồn lên repository

Mở https://github.com/junlangzi/jkeyboard và upload mã nguồn đã giải nén. Tại thư mục gốc repo phải có:

```text
.github/
  workflows/
    build.yml
src/
assets/
tools/
Cargo.toml
Cargo.lock
rust-toolchain.toml
build.rs
build.ps1
LICENSE
```

Không upload chỉ riêng ZIP mã nguồn: GitHub Actions cần nhìn thấy các tệp đã giải nén. Không đặt thêm một thư mục `Jkeyboard/` bao ngoài toàn bộ cây trên. Đưa đủ thư mục `tools/`, gồm cả dữ liệu tham chiếu phục vụ kiểm tra layout nếu có.

Nếu tạo workflow trực tiếp trên web: **Add file → Create new file**, nhập tên `.github/workflows/build.yml`, dán nội dung file rồi **Commit changes**. Nếu đã có workflow, sửa file hiện tại thay vì tạo trùng.

Không cần upload LLVM-MinGW, thư mục `target/`, `dist/`, hoặc EXE có sẵn. Runner tự tải công cụ build.

**Cần upload cả `build.ps1` mới cùng workflow**, vì workflow sử dụng tham số `-SkipUiSmoke` vừa được thêm cho môi trường CI.

## 2. Chạy build

1. Mở tab **Actions** của repo.
2. Nếu GitHub yêu cầu bật Actions, chọn cho phép chạy workflow của repository.
3. Chọn **Build Jkeyboard EXE** ở cột bên trái.
4. Chọn **Run workflow**, chọn nhánh muốn build rồi bấm **Run workflow** để bắt đầu.
5. Mở lần chạy vừa tạo để xem tiến độ. Dấu tích xanh nghĩa là các bước đã hoàn thành.

Nút Run workflow xuất hiện khi file workflow có trên nhánh mặc định của repository. Ngoài chạy thủ công, workflow tự chạy khi push vào `main`/`master`, mở pull request vào các nhánh này hoặc push tag bắt đầu bằng `v`.

## 3. Tải EXE

Trong trang của lần chạy thành công, kéo xuống **Artifacts**, bấm **Jkeyboard-<phiên-bản>-windows-x64** để tải ZIP. Giải nén rồi chạy **`Jkeyboard.exe`**. ZIP còn có `LICENSE` và `SHA256SUMS.txt` để kiểm tra tệp.

Đây là artifact của Actions, không phải GitHub Release. Cần đăng nhập GitHub để tải; artifact được lưu 30 ngày theo cấu hình workflow.

## Phiên bản và kiểm tra

- Phiên bản lấy tự động từ `Cargo.toml`; workflow không cố định ở 0.3.4. Nếu mã nguồn đang đặt 0.3.6 thì artifact mang phiên bản 0.3.6.
- Workflow dùng Rust GNU và LLVM-MinGW UCRT x64 20261117, có kiểm tra SHA-256 của công cụ tải về.
- Kiểm thử Rust và kiểm tra tài nguyên/layout vẫn chạy. Kiểm tra giao diện và nhập phím thật không chạy trên CI; hãy kiểm tra trực tiếp EXE sau khi tải về.
- Không cần cấu hình Secrets hoặc chứng chỉ. EXE đầu ra chưa ký số.
- Nếu build lỗi, mở bước màu đỏ để xem log. Khi báo lỗi, gửi tên bước và đoạn thông báo lỗi cuối cùng.

Để build có kiểm tra giao diện trên máy Windows của bạn, vẫn chạy `build.ps1 -VerifyResources` như trước, không thêm `-SkipUiSmoke`.

Tài liệu GitHub: [chạy workflow thủ công](https://docs.github.com/en/actions/managing-workflow-runs-and-deployments/managing-workflow-runs/manually-running-a-workflow), [tải artifact](https://docs.github.com/en/actions/managing-workflow-runs-and-deployments/managing-workflow-runs/downloading-workflow-artifacts).
