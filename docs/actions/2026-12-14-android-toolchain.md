# Android 工具链下载记录

计划中批准的本机（无 root）工具链下载清单，全部放在 `./tools/`（已 gitignore）：

| 组件 | 来源 | 体积（约） | 用途 |
|---|---|---|---|
| Temurin JDK 25 | adoptium.net / GitHub Releases | 134 MB | Gradle/AGP 构建 |
| rustup-init | static.rust-lang.org | 21 MB | 独立 CARGO_HOME/RUSTUP_HOME |
| Rust stable + 4 个 Android targets | static.rust-lang.org | 250–350 MB | 交叉编译 Tauri/原生插件 |
| Android cmdline-tools | dl.google.com | 130 MB | sdkmanager |
| Android SDK Platform 37 / Build-Tools 37 / Platform-Tools | dl.google.com | 150–200 MB | compileSdk 37 |
| Android NDK 29.0.13846066 | dl.google.com | 700–900 MB | Tauri 2.13.1 期望版本 |
| Gradle 9.9.2 发行版 + Maven 依赖 | services.gradle.org / Maven | 400–600 MB | 首次 Android 构建 |

合计约 2–2.5 GB。Fedora 44 官方源只有 `rustup`、`android-tools`、`java-25-openjdk-devel`，没有 Android SDK/NDK；本机无 root，因此采用本地下载。


## 实际执行结果（2026-12-14）

- JDK：Temurin 25.0.5.1（`tools/jdk`）
- Rust：rustup stable 1.100.1（`tools/rustup`、`tools/cargo`）+ 4 个 Android targets
- cmdline-tools：`commandlinetools-linux-17093898_latest.zip`（旧版 11076708 无法识别 API 37）
- SDK：platform-tools、`platforms;android-37.0`、build-tools 37.0.0、NDK 29.0.13846066
- Gradle 9.9.2（`tools/gradle`）
- `CI=true pnpm tauri android build --debug --apk` 成功，产物：
  `src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`
  （package `dev.minagent.app`，targetSdk 37，四种 ABI，约 133MB；debug 符号未剥离时约 625MB）
- 注意事项：
  - SDK 包名是 `platforms;android-37.0`，Tauri 模板 `compileSdk = 37` 却查找 `platforms/android-37`，需 `ln -sfn android-37.0 platforms/android-37`。
  - 只能设置 `ANDROID_USER_HOME`；同时设置 `ANDROID_SDK_HOME` 会让 AGP 报 preferences 路径冲突。
  - 示例插件已交叉编译验证：`examples/plugins/native-hello/native/android/arm64-v8a/libnative_hello.so`（ELF aarch64, Android 24, NDK r29）。
