# Руководство по сборке MateChimi

> [!NOTE]
> **Уведомление о ребрендинге:** Ранее этот проект назывался **Hachimi Edge** (форк `kairusds/Hachimi-Edge`). Он переименован в **MateChimi**, чтобы отразить переработку интерфейса на Material Design 3 и избежать путаницы с апстримом. Имена крейта и бинарников (`hachimi`, `hachimi.dll`, `libmain.so`) не изменены ради совместимости.

MateChimi — кроссплатформенный мод улучшения и перевода игры, написанный на Rust и поддерживающий Windows (x64 MSVC) и Android (ARM64). Это руководство охватывает инструментарий, настройку окружения и все команды, необходимые для получения работающих артефактов.

> **Только поддерживаемые цели:** Цели Linux и Windows GNU/MinGW не поддерживаются. `build.rs` немедленно завершится ошибкой для этих целей с понятным сообщением, указывающим правильные команды.

> [!NOTE]
> Полный конвейер выпуска — включая установщик Windows (`MateChimi-Installer`) — находится в [`.github/workflows/create_release.yml`](../.github/workflows/create_release.yml), это авторитетный справочник по созданию официальных артефактов. Рабочий процесс предоставляет параметры `build_main`, `build_plugins` и необязательный `plugin_tag`, публикуя сборки основного мода (`v<version>`) и официальных плагинов (`plugins-v<version>`) в виде отдельных релизов.

---

## 1. Получение исходников

```bash
git clone https://github.com/Tenshou170/MateChimi.git
cd MateChimi
```


---

## 2. Необходимые компоненты

### Инструментарий Rust
Установите последнюю стабильную версию Rust через [rustup.rs](https://rustup.rs/).

### Windows (x64 MSVC)
- **На Windows:** стандартный инструментарий MSVC, устанавливаемый через Visual Studio или отдельные Build Tools.
- **На Linux / macOS:** `cargo-xwin`, который автоматически скачивает и настраивает sysroot MSVC:
  ```bash
  cargo install cargo-xwin
  ```
  Для этапа компоновки также нужны LLVM/Clang/LLD; убедитесь, что `llvm-lib` доступен (в CI это символическая ссылка на `llvm-ar`):
  ```bash
  # Debian / Ubuntu (LLVM 19, как в CI)
  sudo apt-get install -y clang-19 lld-19 llvm-19
  sudo ln -sf /usr/lib/llvm-19/bin/llvm-ar /usr/local/bin/llvm-lib

  # macOS
  brew install llvm
  sudo ln -sf "$(brew --prefix llvm)/bin/llvm-ar" /usr/local/bin/llvm-lib
  ```

### Android (ARM64)
- Рекомендуется **Android NDK r27d LTS**.
- Добавьте цель ARM64 в Rust:
  ```bash
  rustup target add aarch64-linux-android
  ```

---

## 3. Настройка NDK

Система сборки находит путь к NDK автоматически в следующем порядке приоритета:

1. Переменная окружения `$ANDROID_NDK_ROOT`
2. Переменная окружения `$ANDROID_NDK_HOME`
3. Символическая ссылка или каталог `./ndk` в корне проекта

**Вариант A — переменная окружения (рекомендуется для CI и разовых сборок):**
```bash
export ANDROID_NDK_ROOT=/путь/к/android-ndk-r27d
```

**Вариант B — локальная символическая ссылка (рекомендуется для повседневной разработки):**
```bash
# Linux / macOS
ln -s /путь/к/android-ndk-r27d ndk

# Windows (командная строка)
mklink /J ndk C:\путь\к\android-ndk-r27d
```

Ручные правки `.cargo/config.toml` не нужны — система сборки сама учитывает все хост-платформы.

---

## 4. Сборка

### Windows (x64 MSVC)

**Проверка компилятором:**
```bash
cargo xcheck
```

**Отладочная сборка:**
```bash
./tools/windows/build.sh
```

**Релизная сборка:**
```bash
RELEASE=1 ./tools/windows/build.sh
```

Скрипт автоматически определяет ОС хоста:
- На Windows: нативная сборка инструментариеm MSVC.
- На Linux / macOS: кросс-компиляция через `cargo-xwin`.

**Результат:** `build/hachimi.dll`, а также `build/blake3.json` (создаётся, если установлен `b3sum`).

### Android (ARM64)

**Проверка компилятором:**
```bash
cargo acheck
```

**Отладочная сборка:**
```bash
./tools/android/build.sh
```

**Релизная сборка:**
```bash
RELEASE=1 ./tools/android/build.sh
```

Сборка выполняется для **API уровня 24** с **выравниванием по страницам 16 КБ**, что обеспечивает полную совместимость от Android 7.0 до Android 15+.

**Результат:** `build/libmain-arm64-v8a.so`, а также `build/sha256.json` (создаётся при наличии `sha256sum` или `shasum`).

### Дополнительные аргументы Cargo

Оба скрипта сборки передают дополнительные аргументы в cargo через `CARGOARGS`:

```bash
RELEASE=1 CARGOARGS="--features some_feature" ./tools/windows/build.sh
```

### Официальные плагины (крейты workspace)

```bash
# Windows (x64 MSVC via cargo-xwin)
cargo xpbuild

# Android (ARM64)
cargo apbuild
# or via cargo-ndk (CI)
cargo ndk -t arm64-v8a -o build/plugins-android build --release \
  -p hachimi-freecam
```

Плагины экспортируют `hachimi_init_v3` и используют Plugin API v4.

---

## 5. Справочник псевдонимов Cargo

Определены в `.cargo/config.toml`. Псевдонимы `check`, `clippy` и `test` побайтово повторяют команды CI, включая `-D warnings`, поэтому локальный запуск в точности воспроизводит CI. Для создания релизных артефактов используйте скрипты сборки выше, а не псевдонимы сборки.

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
