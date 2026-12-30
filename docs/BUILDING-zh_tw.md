# MateChimi 構建指南

> [!NOTE]
> **更名公告：** 本專案原名 **Hachimi Edge**（源自上游 `kairusds/Hachimi-Edge` 的分支）。為體現 Material Design 3 介面重做並與上游區分，現更名為 **MateChimi**。為保持相容性，crate 與二進位檔案名稱（`hachimi`、`hachimi.dll`、`libmain.so`）維持不變。

MateChimi 是一個使用 Rust 編寫的跨平台遊戲增強與翻譯模組，支援 Windows (x64 MSVC) 和 Android (ARM64)。本指南涵蓋工具鏈、環境配置以及產生可用構建產物所需的全部命令。

> **僅支援特定目標平台：** 不支援 Linux 或 Windows GNU/MinGW 目標。若嘗試使用這些目標，`build.rs` 會立即報錯並提示正確的構建命令。

> [!NOTE]
> 完整的發布流水線——包括 Windows 安裝器（`MateChimi-Installer`）——位於 [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml)，這是官方構建產物產生方式的權威參考。 該工作流提供 `build_main`、`build_plugins` 以及可選的 `plugin_tag` 輸入參數，並將主模組構建（`v<version>`）與第一方外掛（`plugins-v<version>`）作為獨立的 Release 發布。

---

## 1. 取得原始碼

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd MateChimi
```


---

## 2. 前置要求

### Rust 工具鏈
請通過 [rustup.rs](https://rustup.rs/) 安裝最新的穩定版 Rust 工具鏈。

### Windows (x64 MSVC)
- **在 Windows 上：** 標準 MSVC 工具鏈（通過 Visual Studio 或獨立的 Build Tools 安裝）。
- **在 Linux / macOS 上：** 需要 `cargo-xwin`，它會自動下載並配置 MSVC sysroot：
  ```bash
  cargo install cargo-xwin
  ```
  連結階段還需要 LLVM/Clang/LLD 工具鏈；請確保 `llvm-lib` 可用（CI 中它是 `llvm-ar` 的符號連結）：
  ```bash
  # Debian / Ubuntu（CI 使用 LLVM 19）
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- 推薦使用 **Android NDK r27d LTS**。
- 新增 ARM64 Rust 目標：
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. NDK 環境配置

構建系統會按以下優先級自動查找 NDK 路徑：

1. `$ANDROID_NDK_ROOT` 環境變數
2. `$ANDROID_NDK_HOME` 環境變數
3. 專案根目錄下名為 `ndk` 的符號連結或目錄

**方式 A — 環境變數（推薦用於 CI 及臨時構建）：**
```bash
export ANDROID_NDK_ROOT=/path/to/android-ndk-r27d
```

**方式 B — 本機符號連結（推薦用於日常開發）：**
```bash
# Linux / macOS
ln -s /path/to/android-ndk-r27d ndk

# Windows（命令提示字元）
mklink /J ndk C:\path\to\android-ndk-r27d
```

無需手動修改 `.cargo/config.toml`——構建系統會自動處理所有主機平台。

---

## 4. 編譯模組

### Windows (x64 MSVC)

**編譯器檢查：**
```bash
cargo xcheck
```

**偵錯構建：**
```bash
./tools/windows/build.sh
```

**發布構建：**
```bash
RELEASE=1 ./tools/windows/build.sh
```

腳本會自動偵測主機作業系統：
- 在 Windows 上：直接使用 MSVC 工具鏈進行原生構建。
- 在 Linux / macOS 上：通過 `cargo-xwin` 進行交叉編譯。

**構建產物：** `build/hachimi.dll`，以及 `build/blake3.json`（安裝了 `b3sum` 時產生）。

### Android (ARM64)

**編譯器檢查：**
```bash
cargo acheck
```

**偵錯構建：**
```bash
./tools/android/build.sh
```

**發布構建：**
```bash
RELEASE=1 ./tools/android/build.sh
```

使用 **API 級別 24** 及 **16KB 記憶體頁面大小對齊** 進行構建，完全相容 Android 7.0 至 Android 15+。

**構建產物：** `build/libmain-arm64-v8a.so`，以及 `build/sha256.json`（有 `sha256sum` 或 `shasum` 時產生）。

### 額外的 Cargo 參數

兩個構建腳本都會透過 `CARGOARGS` 將額外參數轉發給 cargo：

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### 第一方外掛（工作區 crate）

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

外掛匯出 `hachimi_init_v3` 並使用 Plugin API v4。

---

## 5. Cargo 別名參考

定義於 `.cargo/config.toml`。`check`、`clippy` 與 `test` 別名與 CI 中的命令逐字一致（包括 `-D warnings`），因此本機執行結果與 CI 完全相同。產生發布產物請使用上述構建腳本，而非構建別名。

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
