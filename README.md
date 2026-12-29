<div align="center">
  <img src="assets/icon.png" width="128" height="128" alt="MateChimi Logo">
  <h1>MateChimi</h1>
  <p><b>Material Design 3 rework of Hachimi — game enhancement & translation mod for UM:PD</b></p>

  <p>English | <a href="docs/README-es.md">Español</a> | <a href="docs/README-fil.md">Filipino</a> | <a href="docs/README-id.md">Bahasa Indonesia</a> | <a href="docs/README-ja.md">日本語</a> | <a href="docs/README-ko.md">한국어</a> | <a href="docs/README-pt-br.md">Português (Brasil)</a> | <a href="docs/README-ru.md">Русский</a> | <a href="docs/README-vi.md">Tiếng Việt</a> | <a href="docs/README-zh_cn.md">简体中文</a> | <a href="docs/README-zh_tw.md">繁體中文</a></p>

  <p>
    <a href="https://github.com/Tenshou170/MateChimi/actions"><img src="https://img.shields.io/github/actions/workflow/status/Tenshou170/MateChimi/test_build.yml?branch=main&label=Build&style=for-the-badge" alt="Build Status"></a>
    <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20Android-blue?style=for-the-badge" alt="Target Platforms">
    <img src="https://img.shields.io/badge/UI-Material%203-6750A4?style=for-the-badge" alt="Material Design 3">
  </p>
  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL%203.0-blue.svg?style=flat-square" alt="License"></a>
  </p>
</div>

<div align="center">
  <img height="400" src="assets/Screenshot.png" alt="MateChimi Screenshot">
</div>

> [!NOTE]
> **Rebrand notice:** This project was previously known as **Hachimi Edge** (a fork of upstream `kairusds/Hachimi-Edge`). It has been rebranded to **MateChimi** to reflect the Material Design 3 UI rework and avoid confusion with the upstream project. Crate and binary names (`hachimi`, `hachimi.dll`, `libmain.so`) remain unchanged for compatibility with existing installs, installers, and plugins.

## ⚠️ Sharing & Redistribution Guidelines

This project modifies game runtime behavior and violates the target application's Terms of Service (TOS). The game's developer most definitely wants it gone if they were ever to learn about it. To minimize risk to the project and its userbase, please observe the following guidelines:

- **Do not post direct links** to this repository, project website, or associated tools on public websites, forums, or social media platforms.
- Share information exclusively via direct private messaging or self-managed community groups.
- When referencing the target application publicly, use indirect references (such as "UM:PD" or "The Honse Game") to prevent search engine indexing.

> [!WARNING]
> **If you're going to share it anyways**
> Do what you must, but please label the game as "UM:PD" or "The Honse Game" instead of the actual name of the game to avoid search engine parsing.

## Features

- **Material Design 3 Interface:** Rebuilt in-game overlay powered by `egui-material3` with dynamic tonal palettes, a theme editor, and responsive portrait/landscape layout.
- **High-Quality Localizations:** Advanced text formatting (plural forms, ordinal numbers, dynamic layout fitting) without manual asset patching across UI text, `master.mdb`, stories, lyrics, textures, and sprite atlases.
- **Automatic Translation Updates & Repo Switcher:** Background translation updater reloads data in-game without restarting, shows accurate ZIP download sizes via `Content-Length`, and includes a built-in repo switcher.
- **Optional Machine Translation:** Community-sourced and machine translation fallback applied directly in-game.
- **Race Director & Telemetry HUD:** Live timing tower, followed horse stats, win probability, and optional predicted results overlay.
- **Live Vocals Swap:** Override singing character vocal slots globally or per concert.
- **Graphics Enhancement:** FPS unlocking, resolution scaling, and SMAA/Bloom/Shadow overrides.
- **Cross-Platform:** Windows (DirectX 11 proxy DLL) and Android (Dobby inline hooks).
- **Windows Desktop Integrations:** Discord Rich Presence and taskbar progress reporting.
- **Extensible Plugin API (v4):** Load native plugins for optional features. First-party workspace plugins ship in a separate release listing:
  - `hachimi-freecam` — Free Camera & Live/Race camera overrides

## Installation

Refer to the official [Getting Started Documentation](https://hachimi.noccu.art/docs/hachimi/getting-started.html).

## Building from Source

Detailed compilation, workspace plugin builds, and Cargo alias instructions are documented in [BUILDING.md](BUILDING.md).

## AI / LLM Usage Disclaimer

Parts of MateChimi — including code, documentation, and translation content — have been written or refined with the assistance of large language models (LLMs) and other AI tools. All AI-assisted output is reviewed before being included, but it may still contain inaccuracies, mistranslations, or unintended behavior. Use at your own discretion; no guarantee of correctness is provided for AI-generated content.

## Credits & References

MateChimi builds on the original **Hachimi** project and incorporates code and fixes from multiple **Hachimi-Edge** forks (see [NOTICE](NOTICE) for full attribution):

- **LeadRDRK** — Original Hachimi
- **kairusds** — [Hachimi-Edge](https://github.com/kairusds/Hachimi-Edge)
- **Mario0051** — [Hachimi-Edge](https://github.com/Mario0051/Hachimi-Edge) (keybind & Android keymap reference implementations)
- **Rekoiru** — [Hachimi-Edge](https://github.com/Rekoiru/Hachimi-Edge) (core translation engine, TL repo updater, addon compatibility, and hook updates)

It also incorporates concepts and techniques from:

- [Trainers' Legend G](https://github.com/MinamiChiwa/Trainers-Legend-G)
- [umamusume-localify-android](https://github.com/Kimjio/umamusume-localify-android)
- [umamusume-localify](https://github.com/GEEKiDoS/umamusume-localify)
- [Carotenify](https://github.com/KevinVG207/Uma-Carotenify)
- [umamusu-translate](https://github.com/noccu/umamusu-translate)
- [frida-il2cpp-bridge](https://github.com/vfsfitvnm/frida-il2cpp-bridge)

## License

This project is licensed under the [GNU General Public License v3.0](LICENSE).
