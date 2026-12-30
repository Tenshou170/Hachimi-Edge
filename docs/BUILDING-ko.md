# MateChimi 빌드 가이드

> [!NOTE]
> **리브랜드 안내:** 이 프로젝트는 기존에 **Hachimi Edge**(`kairusds/Hachimi-Edge` 포크)로 알려져 있었습니다. Material Design 3 UI 개편을 반영하고 업스트림과의 혼동을 피하기 위해 **MateChimi**로 이름을 변경했습니다. 호환성을 위해 크레이트 및 바이너리 이름(`hachimi`, `hachimi.dll`, `libmain.so`)은 유지됩니다.

MateChimi는 Rust로 작성된 크로스 플랫폼 게임 개선 및 번역 모드로, Windows(x64 MSVC)와 Android(ARM64)를 지원합니다. 이 가이드는 툴체인, 환경 설정, 동작하는 아티팩트를 만드는 데 필요한 모든 명령을 다룹니다.

> **지원 대상 한정:** Linux 및 Windows GNU/MinGW 대상은 지원되지 않습니다. 이 대상들을 사용하려 하면 `build.rs`가 올바른 명령을 알려주는 명확한 오류 메시지와 함께 즉시 실패합니다.

> [!NOTE]
> Windows 설치 프로그램(`MateChimi-Installer`)을 포함한 전체 릴리스 파이프라인은 [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml)에 있으며, 이것이 공식 아티팩트가 생성되는 방식의 권위 있는 참고 자료입니다. 이 워크플로는 `build_main`, `build_plugins` 및 선택적 `plugin_tag` 입력을 제공하며, 메인 모드 빌드(`v<version>`)와 퍼스트파티 플러그인(`plugins-v<version>`)을 별도의 릴리스로 게시합니다.

---

## 1. 소스 가져오기

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd MateChimi
```


---

## 2. 사전 준비

### Rust 툴체인
[rustup.rs](https://rustup.rs/)를 통해 최신 안정版 Rust 툴체인을 설치하세요.

### Windows (x64 MSVC)
- **Windows에서:** Visual Studio 또는 독립 실행형 Build Tools로 설치하는 표준 MSVC 툴체인.
- **Linux / macOS에서:** `cargo-xwin`. MSVC sysroot를 자동으로 다운로드하고 설정합니다:
  ```bash
  cargo install cargo-xwin
  ```
  링크 단계에는 LLVM/Clang/LLD 툴체인도 필요합니다. `llvm-lib`을 사용할 수 있는지 확인하세요(CI에서는 `llvm-ar`에 대한 심볼릭 링크입니다):
  ```bash
  # Debian / Ubuntu (CI와 동일한 LLVM 19)
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- **Android NDK r27d LTS**를 권장합니다.
- ARM64 Rust 대상을 추가합니다:
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. NDK 설정

빌드 시스템은 다음 우선순위로 NDK 경로를 자동으로 찾습니다:

1. `$ANDROID_NDK_ROOT` 환경 변수
2. `$ANDROID_NDK_HOME` 환경 변수
3. 프로젝트 루트의 `./ndk` 심볼릭 링크 또는 디렉터리

**방법 A — 환경 변수(CI 및 일회성 빌드에 권장):**
```bash
export ANDROID_NDK_ROOT=/path/to/android-ndk-r27d
```

**방법 B — 로컬 심볼릭 링크(일상적인 개발에 권장):**
```bash
# Linux / macOS
ln -s /path/to/android-ndk-r27d ndk

# Windows (명령 프롬프트)
mklink /J ndk C:\path\to\android-ndk-r27d
```

`.cargo/config.toml`을 수동으로 편집할 필요가 없습니다. 빌드 시스템이 모든 호스트 플랫폼을 자동으로 처리합니다.

---

## 4. 빌드

### Windows (x64 MSVC)

**컴파일러 검사:**
```bash
cargo xcheck
```

**디버그 빌드:**
```bash
./tools/windows/build.sh
```

**릴리스 빌드:**
```bash
RELEASE=1 ./tools/windows/build.sh
```

스크립트는 호스트 OS를 자동으로 감지합니다:
- Windows에서: MSVC 툴체인으로 네이티브 빌드합니다.
- Linux / macOS에서: `cargo-xwin`으로 크로스 컴파일합니다.

**출력:** `build/hachimi.dll`, 그리고 `build/blake3.json`(`b3sum`이 설치된 경우 생성).

### Android (ARM64)

**컴파일러 검사:**
```bash
cargo acheck
```

**디버그 빌드:**
```bash
./tools/android/build.sh
```

**릴리스 빌드:**
```bash
RELEASE=1 ./tools/android/build.sh
```

**API 레벨 24**와 **16KB 페이지 크기 정렬**로 빌드되어 Android 7.0부터 Android 15+까지 완전히 호환됩니다.

**출력:** `build/libmain-arm64-v8a.so`, 그리고 `build/sha256.json`(`sha256sum` 또는 `shasum`이 있는 경우 생성).

### 추가 Cargo 인수

두 빌드 스크립트 모두 `CARGOARGS`를 통해 추가 인수를 cargo에 전달합니다:

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### 퍼스트파티 플러그인 (워크스페이스 크레이트)

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

플러그인은 `hachimi_init_v3`을 내보내며 Plugin API v4를 대상으로 합니다.

---

## 5. Cargo 별칭 참고

`.cargo/config.toml`에 정의되어 있습니다. `check`, `clippy`, `test` 별칭은 `-D warnings`를 포함해 CI의 명령과 바이트 단위로 동일하여, 로컬 실행 결과가 CI와 정확히 일치합니다. 릴리스 아티팩트를 만들 때는 빌드 별칭 대신 위의 빌드 스크립트를 사용하세요.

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
