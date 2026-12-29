# Guía de compilación de MateChimi

> [!NOTE]
> **Aviso de cambio de nombre:** Este proyecto se conocía anteriormente como **Hachimi Edge** (fork de `kairusds/Hachimi-Edge`). Se ha renombrado a **MateChimi** para reflejar el rediseño en Material Design 3 y evitar confusiones con el proyecto original. Los nombres de crate y binarios (`hachimi`, `hachimi.dll`, `libmain.so`) no cambian por compatibilidad.

MateChimi es un mod de mejora y traducción de juegos multiplataforma escrito en Rust, compatible con Windows (x64 MSVC) y Android (ARM64). Esta guía cubre la cadena de herramientas, la configuración del entorno y todos los comandos necesarios para generar artefactos funcionales.

> **Solo objetivos compatibles:** Los objetivos Linux y Windows GNU/MinGW no están soportados. `build.rs` fallará inmediatamente para esos objetivos con un mensaje claro que apunta a los comandos correctos.

> [!NOTE]
> El pipeline completo de publicación —incluido el instalador de Windows y las compilaciones de Cellar— se encuentra en [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml), la referencia autoritativa sobre cómo se generan los artefactos oficiales. El flujo de trabajo expone las entradas `build_main`, `build_plugins` y la opcional `plugin_tag`, publicando las compilaciones del mod principal (`v<version>`) y los plugins oficiales (`plugins-v<version>`) como lanzamientos separados.

---

## 1. Obtener el código fuente

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd Hachimi-Edge
```


---

## 2. Requisitos previos

### Cadena de herramientas de Rust
Instala la última versión estable de Rust a través de [rustup.rs](https://rustup.rs/).

### Windows (x64 MSVC)
- **En Windows:** la cadena de herramientas MSVC estándar, instalada mediante Visual Studio o las Build Tools independientes.
- **En Linux / macOS:** `cargo-xwin`, que descarga y configura el sysroot de MSVC automáticamente:
  ```bash
  cargo install cargo-xwin
  ```
  También se necesita la cadena de herramientas LLVM/Clang/LLD para la fase de enlazado; asegúrate de que `llvm-lib` esté disponible (en CI es un enlace simbólico a `llvm-ar`):
  ```bash
  # Debian / Ubuntu (LLVM 19, como en CI)
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- Se recomienda el **Android NDK r27d LTS**.
- Añade el objetivo ARM64 de Rust:
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. Configuración del NDK

El sistema de compilación descubre la ruta del NDK automáticamente, con este orden de prioridad:

1. Variable de entorno `$ANDROID_NDK_ROOT`
2. Variable de entorno `$ANDROID_NDK_HOME`
3. Un enlace simbólico o directorio `./ndk` en la raíz del proyecto

**Opción A — Variable de entorno (recomendado para CI y compilaciones puntuales):**
```bash
export ANDROID_NDK_ROOT=/ruta/a/android-ndk-r27d
```

**Opción B — Enlace simbólico local (recomendado para el desarrollo diario):**
```bash
# Linux / macOS
ln -s /ruta/a/android-ndk-r27d ndk

# Windows (Símbolo del sistema)
mklink /J ndk C:\ruta\a\android-ndk-r27d
```

No es necesario editar `.cargo/config.toml` manualmente: el sistema de compilación gestiona todos los hosts automáticamente.

---

## 4. Compilación

### Windows (x64 MSVC)

**Verificación del compilador:**
```bash
cargo xcheck
```

**Compilación de depuración:**
```bash
./tools/windows/build.sh
```

**Compilación de lanzamiento (release):**
```bash
RELEASE=1 ./tools/windows/build.sh
```

El script detecta el sistema operativo del host automáticamente:
- En Windows: compila de forma nativa con la cadena de herramientas MSVC.
- En Linux / macOS: compila de forma cruzada mediante `cargo-xwin`.

**Salida:** `build/hachimi.dll`, además de `build/blake3.json` (generado si `b3sum` está instalado).

### Android (ARM64)

**Verificación del compilador:**
```bash
cargo acheck
```

**Compilación de depuración:**
```bash
./tools/android/build.sh
```

**Compilación de lanzamiento (release):**
```bash
RELEASE=1 ./tools/android/build.sh
```

Compila contra el **nivel de API 24** con **alineación de páginas de 16 KB**, ofreciendo compatibilidad completa desde Android 7.0 hasta Android 15+.

**Salida:** `build/libmain-arm64-v8a.so`, además de `build/sha256.json` (generado si hay `sha256sum` o `shasum` disponible).

### Argumentos adicionales de Cargo

Ambos scripts de compilación reenvían argumentos adicionales a cargo mediante `CARGOARGS`:

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### Plugins oficiales (crates del workspace)

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

Plugins exportan `hachimi_init_v3` y usan Plugin API v4.

---

## 5. Referencia de alias de Cargo

Definidos en `.cargo/config.toml`. Los alias de `check`, `clippy` y `test` reproducen los comandos de CI byte a byte, incluido `-D warnings`, por lo que una ejecución local equivale a CI. Para generar artefactos de lanzamiento, usa los scripts de compilación anteriores en lugar de los alias de compilación.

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
