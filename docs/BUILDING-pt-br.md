# Guia de compilação do MateChimi

> [!NOTE]
> **Aviso de rebrand:** Este projeto era anteriormente conhecido como **Hachimi Edge** (um fork de `kairusds/Hachimi-Edge`). Ele foi renomeado para **MateChimi** para refletir o redesign em Material Design 3 e evitar confusão com o projeto upstream. Os nomes de crate e binários (`hachimi`, `hachimi.dll`, `libmain.so`) permanecem inalterados por compatibilidade.

O MateChimi é um mod de aprimoramento e tradução de jogos multiplataforma escrito em Rust, com suporte a Windows (x64 MSVC) e Android (ARM64). Este guia cobre a toolchain, a configuração do ambiente e todos os comandos necessários para produzir artefatos funcionais.

> **Apenas destinos suportados:** Os destinos Linux e Windows GNU/MinGW não são suportados. O `build.rs` falhará imediatamente para esses destinos com uma mensagem clara apontando para os comandos corretos.

> [!NOTE]
> O pipeline completo de lançamento — incluindo o instalador do Windows e as compilações do Cellar — está em [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml), a referência oficial de como os artefatos oficiais são produzidos. O fluxo de trabalho expõe as entradas `build_main`, `build_plugins` e a opcional `plugin_tag`, publicando os builds do mod principal (`v<version>`) e os plugins oficiais (`plugins-v<version>`) como lançamentos separados.

---

## 1. Obtendo o código-fonte

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd Hachimi-Edge
```


---

## 2. Pré-requisitos

### Toolchain Rust
Instale a versão estável mais recente do Rust via [rustup.rs](https://rustup.rs/).

### Windows (x64 MSVC)
- **No Windows:** toolchain MSVC padrão, instalada pelo Visual Studio ou pelas Build Tools independentes.
- **No Linux / macOS:** `cargo-xwin`, que baixa e configura o sysroot do MSVC automaticamente:
  ```bash
  cargo install cargo-xwin
  ```
  A toolchain LLVM/Clang/LLD também é necessária para a etapa de linkedição; garanta que o `llvm-lib` esteja disponível (no CI é um symlink para o `llvm-ar`):
  ```bash
  # Debian / Ubuntu (LLVM 19, como no CI)
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- Recomenda-se o **Android NDK r27d LTS**.
- Adicione o destino ARM64 do Rust:
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. Configuração do NDK

O sistema de compilação descobre o caminho do NDK automaticamente, nesta ordem de prioridade:

1. Variável de ambiente `$ANDROID_NDK_ROOT`
2. Variável de ambiente `$ANDROID_NDK_HOME`
3. Um symlink ou diretório `./ndk` na raiz do projeto

**Opção A — Variável de ambiente (recomendado para CI e compilações pontuais):**
```bash
export ANDROID_NDK_ROOT=/caminho/para/android-ndk-r27d
```

**Opção B — Symlink local (recomendado para o desenvolvimento do dia a dia):**
```bash
# Linux / macOS
ln -s /caminho/para/android-ndk-r27d ndk

# Windows (Prompt de comando)
mklink /J ndk C:\caminho\para\android-ndk-r27d
```

Não é necessário editar o `.cargo/config.toml` manualmente — o sistema de compilação lida com todos os hosts automaticamente.

---

## 4. Compilação

### Windows (x64 MSVC)

**Verificação do compilador:**
```bash
cargo xcheck
```

**Compilação de depuração:**
```bash
./tools/windows/build.sh
```

**Compilação de lançamento (release):**
```bash
RELEASE=1 ./tools/windows/build.sh
```

O script detecta o sistema operacional do host automaticamente:
- No Windows: compila nativamente com a toolchain MSVC.
- No Linux / macOS: compilação cruzada via `cargo-xwin`.

**Saída:** `build/hachimi.dll`, além de `build/blake3.json` (gerado quando o `b3sum` está instalado).

### Android (ARM64)

**Verificação do compilador:**
```bash
cargo acheck
```

**Compilação de depuração:**
```bash
./tools/android/build.sh
```

**Compilação de lançamento (release):**
```bash
RELEASE=1 ./tools/android/build.sh
```

Compila com o **nível de API 24** e **alinhamento de páginas de 16 KB**, garantindo compatibilidade total do Android 7.0 ao Android 15+.

**Saída:** `build/libmain-arm64-v8a.so`, além de `build/sha256.json` (gerado quando `sha256sum` ou `shasum` está disponível).

### Argumentos extras do Cargo

Ambos os scripts de compilação repassam argumentos adicionais ao cargo via `CARGOARGS`:

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### Plugins oficiais (crates do workspace)

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

Os plugins exportam `hachimi_init_v3` e visam a Plugin API v4.

---

## 5. Referência de aliases do Cargo

Definidos em `.cargo/config.toml`. Os aliases de `check`, `clippy` e `test` espelham os comandos do CI byte a byte, incluindo `-D warnings`, então uma execução local reproduz o CI exatamente. Para produzir artefatos de lançamento, use os scripts de compilação acima em vez dos aliases de build.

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
