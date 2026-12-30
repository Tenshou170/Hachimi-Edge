# Building MateChimi

> [!NOTE]
> **Rebrand notice:** MateChimi was previously named **Hachimi Edge**. Binary and crate names (`hachimi`, `hachimi.dll`, `libmain.so`) are unchanged for compatibility.

MateChimi is a cross-platform game enhancement and translation mod written in Rust, supporting Windows (x64 MSVC) and Android (ARM64). This guide covers the toolchain, environment setup, and every command needed to produce working artifacts.

> **Supported targets only:** Linux and Windows GNU/MinGW targets are not supported. `build.rs` will hard-fail those targets immediately with a clear error message pointing to the correct commands.

> [!NOTE]
> The full release pipeline — including the Windows installer (`MateChimi-Installer`) and optional first-party plugin builds — lives in [`.github/workflows/create_release.yml`](.github/workflows/create_release.yml), which is the authoritative reference for how official artifacts are produced. The workflow exposes `build_main`, `build_plugins`, and optional `plugin_tag` inputs, publishing main mod builds (`v<version>`) and first-party plugins (`plugins-v<version>`) as separate releases.

---

## 1. Getting the Source

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd MateChimi
```

---

## 2. Prerequisites

### Rust Toolchain
Install the latest stable Rust toolchain via [rustup.rs](https://rustup.rs/).

### Windows (x64 MSVC)
- **On Windows:** Standard MSVC toolchain, installed via Visual Studio or the standalone Build Tools.
- **On Linux / macOS:** `cargo-xwin`, which downloads and sets up the MSVC sysroot automatically:
  ```bash
  cargo install cargo-xwin
  ```
  The LLVM/Clang/LLD toolchain is also required for the link stage; make sure `llvm-lib` is available (CI symlinks it to `llvm-ar`):
  ```bash
  # Debian / Ubuntu (LLVM 19, as used in CI)
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- **Android NDK r27d LTS** is recommended.
- Add the ARM64 Rust target:
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. NDK Setup

The build system discovers the NDK path automatically, in order of precedence:

1. `$ANDROID_NDK_ROOT` environment variable
2. `$ANDROID_NDK_HOME` environment variable
3. A `./ndk` symlink or directory at the project root

**Option A — Environment variable (recommended for CI and one-off builds):**
```bash
export ANDROID_NDK_ROOT=/path/to/android-ndk-r27d
```

**Option B — Local symlink (recommended for day-to-day development):**
```bash
# Linux / macOS
ln -s /path/to/android-ndk-r27d ndk

# Windows (Command Prompt)
mklink /J ndk C:\path\to\android-ndk-r27d
```

No manual edits to `.cargo/config.toml` are needed — the build system handles all host platforms automatically.

---

## 4. Building

### Windows (x64 MSVC)

**Compiler check:**
```bash
cargo xcheck
```

**Debug build:**
```bash
./tools/windows/build.sh
```

**Release build:**
```bash
RELEASE=1 ./tools/windows/build.sh
```

The script detects the host OS automatically:
- On Windows: builds natively using the MSVC toolchain.
- On Linux / macOS: cross-compiles via `cargo-xwin`.

**Output:** `build/hachimi.dll`, plus `build/blake3.json` (generated when `b3sum` is installed).

### Android (ARM64)

**Compiler check:**
```bash
cargo acheck
```

**Debug build:**
```bash
./tools/android/build.sh
```

**Release build:**
```bash
RELEASE=1 ./tools/android/build.sh
```

Builds against **API level 24** with **16 KB page-size alignment**, giving full compatibility from Android 7.0 through Android 15+.

**Output:** `build/libmain-arm64-v8a.so`, plus `build/sha256.json` (generated when `sha256sum` or `shasum` is available).

### Extra Cargo Arguments

The build scripts forward additional arguments to cargo via `CARGOARGS`:

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### First-Party Plugins (Workspace Crates)

Optional features live under `plugins/` as separate `cdylib` Cargo workspace members (`hachimi-freecam`):

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (matches CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

Plugins export `hachimi_init_v3` and target Plugin API v4.

---

## 5. Cargo Aliases Reference

Defined in [`.cargo/config.toml`](.cargo/config.toml). Every `*check` alias (and the workspace/plugin `*clippy` aliases) uses `--release` with an explicit `--target` so local runs match CI behavior.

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
