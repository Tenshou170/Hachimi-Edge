## Summary
<!-- Briefly describe what this PR changes and why. -->

## Scope
- [ ] Core mod (`hachimi`)
- [ ] First-party plugin (`plugins/hachimi-freecam`)
- [ ] Plugin API v4 (`src/core/plugin_api.rs`)
- [ ] CI / Workflows / Cargo config
- [ ] Docs / Locales

## Verification
- [ ] `cargo xwclippy` (Windows release Clippy, `-D warnings`)
- [ ] `cargo awclippy` (Android release Clippy, `-D warnings`)
- [ ] `cargo audit --deny warnings` (if `Cargo.toml` / `Cargo.lock` changed)
- [ ] Tested on target platform(s): <!-- Windows JP/GLB/TW, Android JP/GLB -->

## Notes
<!-- Any breaking changes, config migrations, or follow-ups. -->
