# Hướng dẫn biên dịch MateChimi

> [!NOTE]
> **Thông báo đổi tên:** Dự án này trước đây có tên là **Hachimi Edge** (bản fork từ `kairusds/Hachimi-Edge`). Dự án được đổi tên thành **MateChimi** để phản ánh bản làm lại giao diện Material Design 3 và tránh nhầm lẫn với bản gốc. Tên crate và binary (`hachimi`, `hachimi.dll`, `libmain.so`) giữ nguyên để đảm bảo tương thích.

MateChimi là mod cải thiện và dịch thuật game đa nền tảng viết bằng Rust, hỗ trợ Windows (x64 MSVC) và Android (ARM64). Hướng dẫn này bao gồm bộ công cụ, thiết lập môi trường và mọi lệnh cần thiết để tạo ra các sản phẩm build hoạt động được.

> **Chỉ hỗ trợ các đích được liệt kê:** Các đích Linux và Windows GNU/MinGW không được hỗ trợ. `build.rs` sẽ báo lỗi ngay lập tức với các đích đó kèm thông báo rõ ràng chỉ đến lệnh đúng.

> [!NOTE]
> Toàn bộ quy trình phát hành — bao gồm trình cài Windows và các bản build Cellar — nằm trong [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml), tài liệu tham chiếu chính thức về cách các sản phẩm chính thức được tạo ra. Quy trình cung cấp các đầu vào `build_main`, `build_plugins` và `plugin_tag` tùy chọn, phát hành các bản build mod chính (`v<version>`) và plugin chính chủ (`plugins-v<version>`) thành các release riêng biệt.

---

## 1. Lấy mã nguồn

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd Hachimi-Edge
```


---

## 2. Yêu cầu trước

### Bộ công cụ Rust
Cài bộ công cụ Rust stable mới nhất qua [rustup.rs](https://rustup.rs/).

### Windows (x64 MSVC)
- **Trên Windows:** Bộ công cụ MSVC tiêu chuẩn, cài qua Visual Studio hoặc Build Tools độc lập.
- **Trên Linux / macOS:** `cargo-xwin`, tự tải về và thiết lập sysroot MSVC:
  ```bash
  cargo install cargo-xwin
  ```
  Bộ công cụ LLVM/Clang/LLD cũng cần cho bước liên kết; đảm bảo `llvm-lib` khả dụng (trên CI nó là symlink tới `llvm-ar`):
  ```bash
  # Debian / Ubuntu (LLVM 19, như trên CI)
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- Khuyến nghị **Android NDK r27d LTS**.
- Thêm đích ARM64 cho Rust:
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. Thiết lập NDK

Hệ thống build tự động tìm đường dẫn NDK theo thứ tự ưu tiên sau:

1. Biến môi trường `$ANDROID_NDK_ROOT`
2. Biến môi trường `$ANDROID_NDK_HOME`
3. Symlink hoặc thư mục `./ndk` ở gốc dự án

**Cách A — Biến môi trường (khuyến nghị cho CI và build một lần):**
```bash
export ANDROID_NDK_ROOT=/đường/dẫn/android-ndk-r27d
```

**Cách B — Symlink cục bộ (khuyến nghị cho phát triển hằng ngày):**
```bash
# Linux / macOS
ln -s /đường/dẫn/android-ndk-r27d ndk

# Windows (Command Prompt)
mklink /J ndk C:\đường\dẫn\android-ndk-r27d
```

Không cần chỉnh `.cargo/config.toml` thủ công — hệ thống build tự xử lý mọi nền tảng máy chủ.

---

## 4. Biên dịch

### Windows (x64 MSVC)

**Kiểm tra trình biên dịch:**
```bash
cargo xcheck
```

**Build debug:**
```bash
./tools/windows/build.sh
```

**Build release:**
```bash
RELEASE=1 ./tools/windows/build.sh
```

Tập lệnh tự phát hiện hệ điều hành của máy:
- Trên Windows: build gốc bằng bộ công cụ MSVC.
- Trên Linux / macOS: biên dịch chéo qua `cargo-xwin`.

**Kết quả:** `build/hachimi.dll`, cùng với `build/blake3.json` (tạo khi `b3sum` đã cài).

### Android (ARM64)

**Kiểm tra trình biên dịch:**
```bash
cargo acheck
```

**Build debug:**
```bash
./tools/android/build.sh
```

**Build release:**
```bash
RELEASE=1 ./tools/android/build.sh
```

Build với **API level 24** và **căn chỉnh kích thước trang 16 KB**, tương thích hoàn toàn từ Android 7.0 đến Android 15+.

**Kết quả:** `build/libmain-arm64-v8a.so`, cùng với `build/sha256.json` (tạo khi có `sha256sum` hoặc `shasum`).

### Tham số Cargo bổ sung

Cả hai tập lệnh build đều chuyển tiếp tham số bổ sung tới cargo qua `CARGOARGS`:

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### Plugin chính chủ (workspace crates)

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

Các plugin export `hachimi_init_v3` và nhắm tới Plugin API v4.

---

## 5. Tham chiếu alias Cargo

Được định nghĩa trong `.cargo/config.toml`. Các alias `check`, `clippy` và `test` sao chép chính xác lệnh trong CI, bao gồm `-D warnings`, nên chạy cục bộ cho kết quả y hệt CI. Để tạo sản phẩm release, hãy dùng các tập lệnh build ở trên thay vì alias build.

| Scope | Windows (`cargo-xwin`) | Android (`aarch64-linux-android`) | Description |
|---|---|---|---|
| Main mod (`-p hachimi`) | `cargo xcheck` | `cargo acheck` | Release compiler check |
| Main mod (`-p hachimi`) | `cargo xbuild` | `cargo abuild` | Release build |
| Main mod (`-p hachimi`) | `cargo xclippy` | `cargo aclippy` | Clippy (`-D warnings`) |
| Main mod (`-p hachimi`) | `cargo xtest` | `cargo atest` | Compile unit tests (`--no-run`) |
| Full workspace (`--workspace`) | `cargo xwcheck` | `cargo awcheck` | Release check (main + plugins) |
| Full workspace (`--workspace`) | `cargo xwbuild` | `cargo awbuild` | Release build (main + plugins) |
| Full workspace (`--workspace`) | `cargo xwclippy` | `cargo awclippy` | Release Clippy (`-D warnings`) |
| Plugins only | `cargo xpcheck` | `cargo apcheck` | Release check (first-party plugins) |
| Plugins only | `cargo xpbuild` | `cargo apbuild` | Release build (first-party plugins) |
| Plugins only | `cargo xpclippy` | `cargo apclippy` | Release Clippy (`-D warnings`) |
