# Android Dev Tools
These scripts are intended for development on Linux and macOS (with Windows Git Bash/MSYS support in `build.sh`).

- `build.sh`: Build the MateChimi ARM64 library (`libmain-arm64-v8a.so`, API 24, 16 KB page alignment) and generate `build/sha256.json`.
- `dev.sh`: Run the build script, deploy the binary to the current adb device, and run logcat. Device must be arm64 and rooted.
- `hachimi.sh`: **Executed on an Android device.** Helper script used by `dev.sh` to deploy the binary during development.
- `dev_nr.sh`: Run the build script, patch the app, install it to the current adb device, and run logcat (no root needed). Requires a keystore (JKS or PKCS#12). Usage: `dev_nr.sh <KEYSTORE> <BASE_APK> <ARCH_CONFIG_APK>`
- `dev_nr_no_split.sh`: Same as `dev_nr.sh`, but takes a single APK file.

`build.sh` auto-detects the Android NDK in order of precedence: `$ANDROID_NDK_ROOT`, `$ANDROID_NDK_HOME`, or `./ndk` at the project root.
