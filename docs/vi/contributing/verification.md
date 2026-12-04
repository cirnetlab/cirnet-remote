# Kiểm chứng Remote

[English](../../en/contributing/verification.md)

Workflow kiểm chứng thành phần Windows x64 chạy khi push lên `master`. Workflow chọn đúng commit Contracts được ghim trong workflow và commit Database trong `.github/database-revision`. Có thể thay các ghim này khi chạy thủ công. Workflow ứng viên native Windows x64 chạy thủ công và yêu cầu commit chính xác cho từng phụ thuộc, gồm cả Database.

Workflow thành phần mặc định chọn mã nguồn sản phẩm Contracts của Foundation
`1.0.0-candidate.2` đã qua kiểm chứng. Khi tạo ứng viên, trình build lấy gói
cấp phát artifact từ revision Contracts đã chọn và hỗ trợ cấu trúc gói cũ.

Tạo Actions secret `CIRNET_DEPENDENCIES_READ_TOKEN` trong [cài đặt tổ chức cirnetlab](https://github.com/organizations/cirnetlab/settings/secrets/actions). Chọn **Selected repositories** và thêm các repo chạy workflow. Dùng fine-grained token có resource owner là `cirnetlab` và quyền `Contents: read` trên các repo phụ thuộc private. Workflow thành phần cần `cirnet-contracts` và `cirnet-database`. Workflow ứng viên native thủ công cần thêm `cirnet-simulator` và `cirnet-embedded-hardware`. Để giữ phạm vi token dùng chung cho CI thành phần, dùng secret cùng tên ở cấp repo Remote với các quyền mà workflow ứng viên cần.

Cấp phiên bên ngoài bằng công cụ phân bổ artifact của Contracts và đưa các checkout Remote, Contracts và Database vào danh sách thư mục nguồn. Đặt đích Cargo, tệp cơ sở dữ liệu và nhật ký tại đó. Đặt `CIRNET_CONTRACTS_ROOT` thành checkout Contracts đã chọn rồi chạy `cargo fmt --all --check` và `cargo test --locked`. Để kiểm chứng CLI chuyển đổi cơ sở dữ liệu, đặt `CIRNET_REMOTE_CLI_DIR` thành thư mục mới trong phiên rồi chạy `cargo test --locked --test cli -- --ignored`.

## Fixture hồi quy legacy

Chạy bộ kiểm chứng fixture Windows x64 từ checkout Remote với Python 3.14,
Node, Git và toolchain Rust đã ghim. Đặt `CIRNET_ARTIFACTS_DIR` thành thư mục cha
đầu ra tuyệt đối bên ngoài checkout và `CIRNET_CONTRACTS_ROOT` thành checkout
Contracts đã chọn.

```powershell
python -I -B tests/reference/verify.py
python -I -B tests/reference/verify.py --postgres-dsn-file <tệp-dsn-của-phiên>
```

Remote lưu bộ dữ liệu JSON và bản chụp cơ sở dữ liệu đã kiểm chứng trong
`tests/fixtures`. Trình chạy kiểm tra SHA-256, khôi phục cơ sở dữ liệu cô lập
và sinh mã RPC cho trạm kiểm thử từ Contracts.
[Hướng dẫn fixture](../../../tests/reference/README.md) ghi nguồn gốc và các
mốc di trú dự kiến. CI thành phần chạy bộ SQLite với `--release` để dùng lại
bản build thành phần.
Để chạy ngoại tuyến, dùng `--wheelhouse` với wheel đã khóa cùng `--offline-cargo`.
Để kiểm tra preview vật lý, bộ quản lý thí nghiệm, khôi phục và Stop với binary đã chọn, truyền đường dẫn
manifest trong gói qua `--candidate-manifest` cùng SHA-256 đã duyệt qua
`--candidate-manifest-sha256`.

Công cụ phân bổ của Contracts quản lý cơ sở dữ liệu đã khôi phục, mã RPC sinh
cho trạm kiểm thử, bản dựng Cargo và nhật ký. `--prepare-only` khôi phục fixture SQLite và
ghi mã băm bộ dữ liệu mà không chạy Cargo. Với PostgreSQL, dùng máy chủ dùng một
lần và tệp chứa URL quản trị loopback dạng
`postgresql://user:password@127.0.0.1:port/postgres`. Trình chạy tạo và xóa các
cơ sở dữ liệu riêng có tên duy nhất.

Các bài kiểm thử được chọn bao phủ đối chiếu trình biên dịch, topo, định tuyến,
thân HTTP, xác thực, dự án và bài tập, chuyển đổi dữ liệu và chặn ghi cạnh
tranh, thẩm quyền lập lịch, quyền yêu cầu Stop, giao thức WebSocket và toàn vẹn
bản thu. Bộ dữ liệu đơn vị cho trạm dùng thành phần kiểm thử gRPC loopback.
Kiểm chứng gói native chạy Hardware và Simulator thật. Đo thời gian trên Linux và HIL vật lý có đầu vào và trạng thái kết quả
riêng. Python chỉ chạy trong môi trường fixture cô lập.

Chạy kiểm chứng toàn hệ thống trên gói ứng viên theo manifest trước khi chấp nhận. Ghi lại chính xác nguồn, toolchain, đầu vào và các bài đã qua, thất bại hoặc chưa thể chạy. Dẫn từ bản tóm tắt đã duyệt đến bằng chứng nằm ngoài Git.

## Lưu trữ phát triển cục bộ

Khi đã đặt `CIRNET_LOCAL_STORAGE_ROOT`, build-native-windows.ps1 có thể bỏ `-OutputParent` và dùng namespace cirnet-remote. Vẫn có thể chỉ định thư mục cha. Mã nguồn dàn dựng, đầu ra build và xác minh dùng chung ngữ cảnh và phiên candidate. Dùng phiên mới cho tập mã nguồn khác. Có thể xác minh phiên tại vị trí ban đầu bằng biên nhận đã review.

Để kiểm tra tái sử dụng, chạy `node scripts/native-source-selection.mjs reuse-check RECEIPT EVIDENCE EVIDENCE_SHA256 MANIFEST_SHA256` trong shell MSVC x64. Dùng biên nhận lắp ráp và `native-smoke/.../result.json` được ghim hash độc lập từ xác minh trình duyệt đóng gói. Lệnh đối chiếu danh sách nguồn, định danh Git, manifest, các tệp và toolchain đã ghim. Lệnh build vẫn yêu cầu lắp ráp mới.

## Kiểm tra thay đổi tài liệu

Chạy `git diff --check` trong repo này. Từ checkout `cirnet-rules` đã được
duyệt, chạy `cargo run --offline --locked --bin check-docs -- --product --root PATH_TO_REMOTE`.
Truyền `--new-file` cho mỗi tệp Markdown mới thuộc cấu trúc mà checker quét.
Đối chiếu các cặp EN/VI đã sửa và xác minh đích liên kết giữa các repo.
