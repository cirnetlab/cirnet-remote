# Bản ứng viên native Windows x64

[English](../../en/operations/native-candidate.md)

Remote quản lý việc chọn đầu vào phát hành. Bản ứng viên sản phẩm dùng dải phiên bản
`0.3.0-dev.N`. Crate Database có phiên bản riêng được ghim trong `Cargo.toml`
của Remote. Contracts quản lý phiên bản giao thức. Bản đã đóng gói ở trạng
thái ứng viên phát triển. Khi chấp nhận ứng viên, lưu phạm vi kiểm tra và SHA-256
của manifest. Công bố bản phát hành là thao tác riêng.

## Build từ bộ nguồn đã chốt

Đặt `cirnet-remote`, `cirnet-contracts`, `cirnet-database`, `cirnet-simulator`,
`cirnet-hardware`, `cirnet-interface` và `cirnet-embedded-hardware` cạnh nhau.
Chạy PowerShell 7.4+ trong môi trường
MSVC Developer dành cho x64, với Rust theo cấu hình của repo, Node.js 26.12.1,
CMake và Windows SDK. Chọn một thư mục đầu ra có sẵn theo đường dẫn tuyệt
đối, nằm ngoài các checkout.

Từ checkout Remote, dùng một tệp lựa chọn mới:

```powershell
$output = (Resolve-Path 'E:/cirnet-output').Path
$selection = Join-Path $output 'next-selection.json'
node scripts/native-source-selection.mjs lock $selection
./scripts/build-native-windows.ps1 -Selection $selection -OutputParent $output
```

Tệp lựa chọn ghi đường dẫn tương đối, kích thước và SHA-256 của mã nguồn được
theo dõi hoặc không bị Git bỏ qua. Revision Git ghi ngữ cảnh nguồn. Các digest
chốt chính xác nội dung, gồm cả thay đổi đang chờ commit. Bước chuẩn bị từ chối
nguồn lệch với lựa chọn và chỉ sao chép nguồn đã chọn vào phiên build riêng.
Khi checkout Contracts cục bộ đang ở commit kích hoạt Foundation, thêm
`--contracts-revision SHA` vào lệnh `lock` và dùng revision mã nguồn sản phẩm
đầy đủ trong bản chọn Foundation đã kiểm chứng. Commit phải có sẵn cục bộ.
Công cụ lập danh mục và chuẩn bị cây nguồn của commit đó mà không chuyển
checkout hiện tại. Dùng checkout downstream sạch đã chọn để kiểm chứng.
Hardware và Remote biên dịch với Contracts đã dàn dựng. Remote cũng biên dịch
với Database đã dàn dựng. SDK của Interface
được sinh với OpenAPI xuất từ Remote vừa build. Gói nguồn Embedded Hardware
ghi schema giao thức FPGA đã chọn của Contracts. Dùng `-Offline` khi cache đã
có các phụ thuộc Rust và npm theo lockfile.

Chọn đúng commit của phần mở rộng Virtual Digital đã phê duyệt. Tiến trình hỗ trợ dự án trong Interface dùng Projection Adapter từ Contracts đã chọn cùng Project Manager và Format Core đã ghim. Manifest của ứng viên ghi định danh tệp thực thi của tiến trình này.

`assembly-result.json` trong phiên build ghi thư mục ứng viên, tệp nén và các
digest. Manifest ghi từng bộ nguồn, phiên bản công cụ và kích thước, SHA-256
của từng tệp đóng gói. Lưu tệp lựa chọn và SHA-256 của manifest đã duyệt cùng
bằng chứng kiểm tra. Các môi trường biên dịch khác nhau có thể tạo sản phẩm
khác byte với cùng bộ nguồn đầu vào.

## Khởi chạy môi trường phát triển cục bộ

Gọi launcher trong gói bằng PowerShell 7.4+ khi điều phối quy trình này.
Dùng cùng `-DataDirectory` bên ngoài checkout, `-Port` và
`-HardwarePort` cho `Start` và `Stop`. Chỉ định
`-InitializeDatabase` để khởi tạo SQLite khi chưa có cơ sở dữ liệu. Start
kiểm tra cơ sở dữ liệu hiện có mà không áp dụng migration hay tạo tài khoản
quản trị. Khi dùng Vite, truyền `-DevPort` vào `Start` để chỉ cấp quyền
cho đúng origin `127.0.0.1` đó khi gửi yêu cầu HTTP thay đổi dữ liệu và mở
kết nối WebSocket. Ba cổng phải khác nhau.

Để đọc trạng thái sẵn sàng RPC, đặt `CIRNET_HARDWARE_GRPC_TARGET` thành
endpoint loopback đã chọn rồi gọi `cirnet-remote.exe --check-hardware`.
Lệnh kiểm tra trạm số ảo đang khả dụng mà không mở cơ sở dữ liệu.

Bản build sinh thư viện native chuẩn và bảng ánh xạ model cho station từ các danh mục Contracts đã chọn. `Start`, `Restart` và `Doctor` đối chiếu bảng ánh xạ đóng gói với manifest. Để dùng bảng đã duyệt khác, truyền đường dẫn tuyệt đối qua `-NativeBindings` và SHA-256 viết thường qua `-NativeBindingsSha256`.

Chạy `-Action Author -ProjectFile DUONG_DAN_TUYET_DOI.cirproj` từ thư mục gốc của ứng viên. Helper đối chiếu thư viện đóng gói với manifest và in token dành cho bảng Native project. Tạo dự án và chọn **Initialize standard workspace** để đăng ký thư viện, schematic và assembly trong một giao dịch.

## Kiểm tra bản đã cài đặt

Trên máy Windows phát triển, đọc biên nhận build đã duyệt:

```powershell
$result = Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
node scripts/verify-native-windows.mjs $result.directory $result.manifestSha256
node scripts/test-native-windows.mjs $result.directory $result.manifestSha256 $chromiumCache
```

`$chromiumCache` là đường dẫn tuyệt đối tới thư mục chứa bản Chromium cài
theo phiên bản Playwright trong lockfile của Interface ở phiên build. Bài test
cài ứng viên vào thư mục mới, kiểm tra việc từ chối tệp bị sửa, chạy Remote,
Hardware và Simulator qua launcher, rồi kiểm tra thực thi ảo bằng trình
duyệt, kết nối lại luồng sự kiện, Stop, lưu dữ liệu và khôi phục snapshot.
Trình duyệt kiểm tra mốc thời gian, giá trị và SHA-256 của bản thu mạch AND
ảo. Bài test kiểm tra bản thu đã lưu, bản sao lưu và bản khôi phục khớp với
dữ liệu trình duyệt nhận được, đồng thời xác nhận các tiến trình native đã
quan sát thoát sau Stop. Bỏ đối số Chromium sẽ chạy phạm vi kiểm tra bản cài
và API.

FPGA vật lý và ngspice vẫn ở trạng thái **UNAVAILABLE** trong ứng viên phát
triển này. Để nghiệm thu sản xuất, cần bằng chứng tương ứng với máy triển
khai, khả năng phần cứng và các điều kiện an toàn được hỗ trợ.

## Hồ sơ nghiệm thu Phase 02 — 2026-11-30

Phase 02 — Core System Integration đạt **COMPLETED & QUALIFIED** trong phạm
vi ứng viên phát triển Virtual Digital. Human Acceptance được xác nhận ngày
2026-11-30. Đây không phải phê duyệt phát hành sản xuất hoặc quyền loại bỏ
các chức năng legacy.

| Repository | Commit nguồn đã nghiệm thu |
| --- | --- |
| Remote | `a09ce1bb295793f2f061545d0e67688adfd88635` |
| Interface | `3ca77dbf3b98b925089b036342380a00667509c9` |
| Hardware | `1b00b1b408bc2bd975123f1dbdd6d76271174e57` |
| Contracts bổ sung | `12b3c29d484730cfd75a1862e997588df424d90f` |
| Simulator | `526d516d36021da7cf68e753698ffe6854bb5a5c` |
| Embedded Hardware | `9133d9cc0e74fd04963ef8bd2ea3dde7500f8bf4` |

Foundation `1.0.0-candidate.2` giữ nguyên trạng thái qualified: Format Core
`9da9a3fdf37ba757b34146d81cc7c1666ec8bf87`, Project Manager
`904c039d91e46b75c692a182a02f0cd4020817c4`, Contracts và Projection Adapter
`f4c51a718cf5b1185a38f20cbd55c9769f0cf110`, commit kích hoạt
`d2747a0267e0e9bfc7f8db5165171961f24e6ce5`. Đầu vào Contracts bổ sung
không thay thế Foundation đã đóng băng.

| Bằng chứng | Kết quả |
| --- | --- |
| Ứng viên Windows cài đặt cục bộ và bằng chứng Ubuntu x64 được kế thừa | PASS — VD-01–VD-10 trong phạm vi đã ghi nhận |
| [Ứng viên Windows trên GitHub, lần 2](https://github.com/cirnetlab/cirnet-remote/actions/runs/46407277135/attempts/2) | PASS — đóng gói, kiểm chứng bản cài, manifest 118 tệp và upload artifact |
| [Interface với ứng viên đã duyệt, lần 2](https://github.com/cirnetlab/cirnet-interface/actions/runs/46420485946/attempts/2) | PASS — bàn giao artifact/SDK/OpenAPI, kiểm thử thành phần, build và kiểm thử nền tảng Chromium |
| Human Acceptance | APPROVED — 2026-11-30 |

| Định danh artifact | SHA-256 |
| --- | --- |
| Tệp nén Windows cục bộ | `1cc5a44d633884b877f4bdff63cd100e2b107706560bf9f48ac532c1aa98a44e` |
| Manifest cục bộ | `b1b3038f3cd8a4fec99784fe3f5b74101f28018a4410716e8874496c320059e9` |
| Tệp nén Windows trên GitHub | `dee420c798cef84cd76b8619b1665c5b177515883fca9165990939acc921f38e` |
| Manifest trên GitHub | `c604ead680514efaa961c8d7763f164aab683338c3b572b14f8a17ca388d4e22` |

Lần chạy ứng viên trên GitHub đầu tiên thất bại khi checkout Embedded
(HTTP 403); lần kiểm chứng Interface thủ công đầu tiên thiếu secret đọc
artifact. Cả hai đã được giải quyết mà không đổi nguồn sản phẩm đã chọn.
Lần chạy Interface thành công xác minh digest manifest trên GitHub nêu trên.
Artifact cục bộ và trên GitHub có định danh riêng. Commit tài liệu sau
nghiệm thu không thay thế commit nguồn hay digest artifact đã nghiệm thu.

Có thể chuyển sang Phase 03 — Legacy Processing Consolidation trong phạm vi
đã duyệt. Giữ lại chỉnh sửa và phục hồi ở workbench legacy, ngữ nghĩa
assignment/reference và công bố, placement gắn kết, chỉnh sửa memory,
preview powered/DC, bộ đọc lịch sử và fixture migration, hợp đồng thiết bị
đo độc lập và tính tương thích bản thu cho đến khi có giải pháp thay thế đã
kiểm chứng hoặc ranh giới giữ lại rõ ràng. Virtual Digital native hỗ trợ
luồng chỉnh sửa đồ họa và chạy đã nghiệm thu, không hỗ trợ mọi tính năng
legacy. Giữ ứng viên tương thích trước đó và các bản sao lưu dự án, cơ sở
dữ liệu, bản thu tương ứng để rollback. Triển khai Linux sản xuất, thực thi
vật lý và analog/SPICE đầy đủ nằm ngoài phạm vi nghiệm thu. Báo cáo chi
tiết vẫn được lưu trong hồ sơ nghiệm thu hệ thống riêng.
