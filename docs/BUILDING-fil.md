# Gabay sa Pagbu-build ng MateChimi

> [!NOTE]
> **Paunawa ng rebrand:** Ang proyektong ito ay dating kilala bilang **Hachimi Edge** (isang fork ng upstream `kairusds/Hachimi-Edge`). Pinalitan ito ng pangalan bilang **MateChimi** upang ipakita ang Material Design 3 UI rework at maiwasan ang pagkalito sa upstream. Hindi nagbago ang pangalan ng crate at binary (`hachimi`, `hachimi.dll`, `libmain.so`) para sa compatibility.

Ang MateChimi ay isang cross-platform na game enhancement at translation mod na nakasulat sa Rust, na sumusuporta sa Windows (x64 MSVC) at Android (ARM64). Saklaw ng gabay na ito ang toolchain, setup ng environment, at lahat ng kinakailangang command para makabuo ng mga gumaganang artifact.

> **Mga suportadong target lang:** Hindi sinusuportahan ang mga Linux at Windows GNU/MinGW na target. Magha-hard fail agad ang `build.rs` sa mga target na iyon na may malinaw na mensaheng nagtuturo sa tamang mga command.

> [!NOTE]
> Ang buong release pipeline —kabilang ang Windows installer (`MateChimi-Installer`)— ay nasa [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml), ang awtoritatibong sanggunian kung paano ginagawa ang mga opisyal na artifact. Naglalantad ang workflow ng mga input na `build_main`, `build_plugins`, at opsyonal na `plugin_tag`, at naglalathala ng mga build ng pangunahing mod (`v<version>`) at mga first-party plugin (`plugins-v<version>`) bilang magkahiwalay na release.

---

## 1. Pagkuha ng Source

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd MateChimi
```


---

## 2. Mga Kailangan

### Rust Toolchain
I-install ang pinakabagong stable na Rust toolchain sa pamamagitan ng [rustup.rs](https://rustup.rs/).

### Windows (x64 MSVC)
- **Sa Windows:** Standard na MSVC toolchain, na naka-install sa pamamagitan ng Visual Studio o ng standalone na Build Tools.
- **Sa Linux / macOS:** `cargo-xwin`, na awtomatikong nagda-download at nagse-setup ng MSVC sysroot:
  ```bash
  cargo install cargo-xwin
  ```
  Kailangan din ang LLVM/Clang/LLD toolchain para sa link stage; siguraduhing available ang `llvm-lib` (sa CI ito ay symlink sa `llvm-ar`):
  ```bash
  # Debian / Ubuntu (LLVM 19, gaya sa CI)
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- Inirerekomenda ang **Android NDK r27d LTS**.
- Idagdag ang ARM64 na Rust target:
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. NDK Setup

Awtomatikong nadedetect ng build system ang NDK path, ayon sa ganitong pagkakasunod:

1. Environment variable na `$ANDROID_NDK_ROOT`
2. Environment variable na `$ANDROID_NDK_HOME`
3. Isang `./ndk` na symlink o directory sa project root

**Opsyon A — Environment variable (inirerekomenda para sa CI at one-off builds):**
```bash
export ANDROID_NDK_ROOT=/path/to/android-ndk-r27d
```

**Opsyon B — Lokal na symlink (inirerekomenda para sa pang-araw-araw na development):**
```bash
# Linux / macOS
ln -s /path/to/android-ndk-r27d ndk

# Windows (Command Prompt)
mklink /J ndk C:\path\to\android-ndk-r27d
```

Hindi na kailangang i-edit nang mano-mano ang `.cargo/config.toml` — hinahandle ng build system ang lahat ng host platform.

---

## 4. Pagbu-build

### Windows (x64 MSVC)

**Pag-check ng compiler:**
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

Awtomatikong nadadetect ng script ang host OS:
- Sa Windows: native na build gamit ang MSVC toolchain.
- Sa Linux / macOS: cross-compile gamit ang `cargo-xwin`.

**Output:** `build/hachimi.dll`, pati na rin ang `build/blake3.json` (ginagawa kapag naka-install ang `b3sum`).

### Android (ARM64)

**Pag-check ng compiler:**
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

Nagbu-build laban sa **API level 24** na may **16 KB page-size alignment**, na buong komportable mula Android 7.0 hanggang Android 15+.

**Output:** `build/libmain-arm64-v8a.so`, pati na rin ang `build/sha256.json` (ginagawa kapag may `sha256sum` o `shasum`).

### Mga Karagdagang Cargo Argument

Parehong ipinapasa ng mga build script ang mga karagdagang argumento sa cargo sa pamamagitan ng `CARGOARGS`:

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### Mga First-Party Plugin (Workspace Crates)

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

Ang mga plugin ay nag-e-export ng `hachimi_init_v3` at tumatarget sa Plugin API v4.

---

## 5. Sanggunian sa mga Cargo Alias

Nakadefine sa `.cargo/config.toml`. Ang mga alias ng `check`, `clippy`, at `test` ay eksaktong kumokopya sa mga command sa CI, kabilang ang `-D warnings`, kaya ang lokal na pagtakbo ay kapareho ng CI. Para sa paggawa ng mga release artifact, gamitin ang mga build script sa itaas sa halip na mga build alias.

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
