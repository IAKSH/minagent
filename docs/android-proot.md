# Android PRoot 可选环境

## 定位

PRoot 在 MinAgent 里是 **会话级可选运行环境**，不是工作区类型，也不是安全沙盒。

- 工作区（`Session.workspace`）始终是宿主机上的真实目录；文件工具、附件与媒体都使用这个目录。
- 运行环境（`Session.environment`）默认是 `native`；Android 会话可以选 `proot` 和一个已安装的 rootfs。
- 第一版只有 `run_command` 会进入 PRoot。文件工具、附件、媒体、MCP stdio 和原生插件都不受影响，
  但也不会进入 PRoot。MCP 与插件本身仍是全局/宿主进程。
- 工作区通过 PRoot `--bind` 映射到 Linux 内的**相同绝对路径**；Linux 的 `/etc`、`/usr` 等目录只在
  `run_command` 中可见。`run_command` 的 `cwd` 参数必须位于工作区内，命令内部可以 `cd` 到其他位置。
- PRoot 不改变内核 UID/SELinux 域，PATH 改写不是隔离边界；不要把“选 PRoot”理解成安全隔离。

## 数据与接口

- `Session.environment`：`{"kind":"native"}` 或 `{"kind":"proot","id":"debian"}`。旧会话缺少该字段时按
  `native` 反序列化。
- `new_session(workspace?, environment?)`：省略参数时使用当前默认工作区与 `native`。
- `update_session_setup(session_id, workspace, environment)`：只允许修改没有消息的空会话；
  仅检查目标会话未在运行，其他会话并行运行不影响选择工作区/环境。
- 写入前默认工作区由设置页的 `workspace` 字段决定；未设置时的默认目录为
  `<app_data_dir>/workspace`。修改默认值只影响之后创建的会话。
- rootfs 安装目录：`<app_data_dir>/proot/<id>/rootfs`，完成标记是 `<app_data_dir>/proot/<id>/.installed`。
- 会话之间可以并行运行，但 PRoot 环境的安装/删除仍是全局管理操作，要求所有会话空闲；
  删除前会统计全部会话引用。

## 运行方式

`minagent-proot` 的 `ProotLauncher` 会以 APK native library 目录中的 `libproot.so` 启动，设置
`PROOT_LOADER=<nativeLibDir>/libproot-loader.so` 和 `PROOT_TMP_DIR`，并传入：

```text
--kill-on-exit --link2symlink --sysvipc -L -0
-r <rootfs> -w <host workspace path>
--bind=/dev --bind=/proc --bind=/sys
--bind=/dev/urandom:/dev/random
--bind=/proc/self/fd:/dev/fd ...
--bind=/dev/shm ...
--bind=<dns file>:/etc/resolv.conf
--bind=<workspace>:<workspace>
/bin/sh -c <command>
```

子进程环境被清空后重新设置为 Linux 身份（`HOME=/root`、`USER=root`、`PATH` 等），宿主 Android
环境变量不会进入 guest。DNS 优先读取 Android `net.dns1..4`，拿不到时回退到 `223.5.5.5` / `1.1.1.1`。

## 安装与构建

Android 应用对 targetSdk 29+ 禁止直接 `execve()` 应用私有目录里的文件，所以 PRoot 不能简单放进
`files/`：

1. `scripts/prepare-proot-android.sh` 下载固定版本的 Termux PRoot 包、`libtalloc` 与
   `libandroid-shmem`，校验 SHA-256，用 `patchelf` 把 `$ORIGIN` 设为 RUNPATH 并把
   `libtalloc.so.2` 改为可打包的 `libtalloc.so`、对齐 SONAME，并用 16 KB 页大小改写 ELF，
   复制为 `libproot.so` / `libproot-loader.so` / `libtalloc.so` / `libandroid-shmem.so`。
2. 这些库放进生成的 `src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a/`。
3. `scripts/patch-android.sh` 让生成的 Gradle 使用 `useLegacyPackaging = true`（并在合并后的
   manifest 中产生 `extractNativeLibs=true`），从而把库真正解压到 `nativeLibraryDir`；同时在
   `MainActivity` 的 `MinAgentNative` 桥增加 `nativeLibDir()`。
4. 前端启动时把 `nativeLibraryDir` 通过 `set_android_native_lib_dir` 交给 Rust，
   `minagent-proot` 用它拼出 `PROOT_LOADER` 路径并检查运行时文件是否存在。

`scripts/android-build.sh` 会自动执行上述准备和补丁。若重新生成 `src-tauri/gen`，请重新运行
`bash scripts/android-build.sh`（或先 `bash scripts/patch-android.sh` 再
`bash scripts/prepare-proot-android.sh`）。

rootfs 来源固定在 Termux proot-distro v4.29.0 的 aarch64 资源；安装时校验 SHA-256：

| id | 名称 | 大小 | 来源 |
| --- | --- | --- | --- |
| `debian` | Debian 13 (trixie) | ~34 MB | `proot-distro` v4.29.0 `debian-trixie-aarch64-pd-v4.29.0.tar.xz` |
| `alpine` | Alpine Linux 3.22 | ~3.3 MB | `proot-distro` v4.29.0 `alpine-aarch64-pd-v4.29.0.tar.xz` |

`apt`/`apk` 可用，但 `systemd`、Docker、mount、loop device 等需要真实内核权限的功能不可用。
安装完成后会跳过归档里的字符/块设备条目，`/dev` 在运行时由 PRoot bind 提供。

## 限制

- 只支持 Android `aarch64`。`x86_64` 设备以及旧 32 位设备会显示不可用。
- 只接管 `run_command`；MCP stdio、原生插件和文件工具不会进入 PRoot。
- 入口程序和 loader 依赖 `useLegacyPackaging` / `nativeLibraryDir`；如果手动跳过
  `scripts/prepare-proot-android.sh`，APK 会缺少运行时并显示不可用。
- PRoot 的 ptrace 兼容性受设备厂商 SELinux/seccomp 影响；本项目没有在真机上完成验收，首次发布前
  必须在目标 Android 设备上验证 `apt update`、Python/Node、编译和长命令取消。
- 下载安装过程没有进度条与取消按钮；中途杀进程会留下未完成目录，下次安装会清理重装。
- 16 KB 页设备要求 libproot、loader、talloc 和 rootfs 二进制都兼容；准备脚本会检查自带 ELF 的
  LOAD 对齐，rootfs 自身由上游构建决定。

## 许可证与来源

PRoot 来自 Termux 的 PRoot 分支（GPLv2），`libtalloc`（LGPL）和 `libandroid-shmem` 随 Termux
包分发；rootfs 来自 Termux proot-distro（GPLv3 工具生成的归档，内部软件有各自许可证）。
对应源码/发行页：

- <https://github.com/termux/proot>
- <https://github.com/termux/proot-distro>
- <https://github.com/termux/libandroid-shmem>
- <https://www.samba.org/ftp/talloc/>

发布 APK 时要按 GPL/LGPL 要求提供相应源码或书面要约。
