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

