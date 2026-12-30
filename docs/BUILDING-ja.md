# MateChimi ビルドガイド

> [!NOTE]
> **リブランドのお知らせ：** このプロジェクトは以前 **Hachimi Edge**（`kairusds/Hachimi-Edge` のフォーク）として知られていました。Material Design 3 UI の刷新を反映し、アップストリームとの混同を避けるため **MateChimi** に改名されました。互換性のため、クレート名およびバイナリ名（`hachimi`、`hachimi.dll`、`libmain.so`）は変更されていません。

MateChimi は Rust で書かれたクロスプラットフォームのゲーム強化・翻訳 Mod で、Windows (x64 MSVC) と Android (ARM64) に対応しています。本ガイドでは、ツールチェーン、環境構築、動作する成果物を生成するために必要なすべてのコマンドを説明します。

> **対応ターゲットのみ：** Linux および Windows GNU/MinGW ターゲットは非対応です。これらのターゲットを指定すると、`build.rs` が正しいコマンドを案内する明確なエラーを出して即座に失敗します。

> [!NOTE]
> Windows インストーラー（`MateChimi-Installer`）を含む完全なリリースパイプラインは [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml) にあります。公式の成果物がどのように生成されるかの権威あるリファレンスです。 このワークフローは `build_main`、`build_plugins`、および任意の `plugin_tag` 入力を提供し、メイン MOD のビルド（`v<version>`）とファーストパーティプラグイン（`plugins-v<version>`）を別々のリリースとして公開します。

---

## 1. ソースの取得

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd MateChimi
```


---

## 2. 事前に必要なもの

### Rust ツールチェーン
[rustup.rs](https://rustup.rs/) から最新の安定版 Rust ツールチェーンをインストールしてください。

### Windows (x64 MSVC)
- **Windows 上：** Visual Studio または単体の Build Tools でインストールする標準の MSVC ツールチェーン。
- **Linux / macOS 上：** `cargo-xwin`。MSVC sysroot を自動的にダウンロード・セットアップします：
  ```bash
  cargo install cargo-xwin
  ```
  リンク段階では LLVM/Clang/LLD ツールチェーンも必要です。`llvm-lib` が利用可能であることを確認してください（CI では `llvm-ar` へのシンボリックリンクです）：
  ```bash
  # Debian / Ubuntu（CI と同じく LLVM 19）
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- **Android NDK r27d LTS** を推奨します。
- ARM64 Rust ターゲットを追加します：
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. NDK のセットアップ

ビルドシステムは次の優先順位で NDK のパスを自動検出します：

1. 環境変数 `$ANDROID_NDK_ROOT`
2. 環境変数 `$ANDROID_NDK_HOME`
3. プロジェクトルートにある `./ndk` のシンボリックリンクまたはディレクトリ

**方法 A — 環境変数（CI や単発ビルドに推奨）：**
```bash
export ANDROID_NDK_ROOT=/path/to/android-ndk-r27d
```

**方法 B — ローカルのシンボリックリンク（日々の開発に推奨）：**
```bash
# Linux / macOS
ln -s /path/to/android-ndk-r27d ndk

# Windows（コマンドプロンプト）
mklink /J ndk C:\path\to\android-ndk-r27d
```

`.cargo/config.toml` を手動で編集する必要はありません。ビルドシステムがすべてのホストプラットフォームを自動的に処理します。

---

## 4. ビルド

### Windows (x64 MSVC)

**コンパイラチェック：**
```bash
cargo xcheck
```

**デバッグビルド：**
```bash
./tools/windows/build.sh
```

**リリースビルド：**
```bash
RELEASE=1 ./tools/windows/build.sh
```

スクリプトはホスト OS を自動判別します：
- Windows 上： MSVC ツールチェーンでネイティブにビルドします。
- Linux / macOS 上： `cargo-xwin` 経由でクロスコンパイルします。

**出力：** `build/hachimi.dll`、および `build/blake3.json`（`b3sum` がインストールされている場合に生成）。

### Android (ARM64)

**コンパイラチェック：**
```bash
cargo acheck
```

**デバッグビルド：**
```bash
./tools/android/build.sh
```

**リリースビルド：**
```bash
RELEASE=1 ./tools/android/build.sh
```

**API レベル 24** と **16 KB ページサイズアラインメント** でビルドされ、Android 7.0 から Android 15+ まで完全に互換性があります。

**出力：** `build/libmain-arm64-v8a.so`、および `build/sha256.json`（`sha256sum` または `shasum` がある場合に生成）。

### 追加の Cargo 引数

どちらのビルドスクリプトも、`CARGOARGS` 経由で追加の引数を cargo に渡します：

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### ファーストパーティプラグイン（ワークスペースクレート）

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

プラグインは `hachimi_init_v3` をエクスポートし、Plugin API v4 をターゲットにします。

---

## 5. Cargo エイリアス一覧

`.cargo/config.toml` で定義されています。`check`・`clippy`・`test` のエイリアスは CI のコマンドを（`-D warnings` を含めて）バイト単位で再現するため、ローカルでの実行は CI と完全に一致します。リリース成果物の生成には、ビルド系エイリアスではなく上記のビルドスクリプトを使用してください。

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
