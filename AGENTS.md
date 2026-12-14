# AGENTS.md — MinAgent 项目说明（给后续 Agent）

## 这是什么

**MinAgent** 是一个精简的本地 AI Agent 框架：Tauri 2（Rust 后端）+ React 19（WebView UI），
支持 Linux / Windows / Android。目标平台是本地桌面/移动应用，通过 OpenAI 兼容 API 调用 LLM，
不提供沙盒、不做云端多租户。

核心能力：

- OpenAI Chat Completions + SSE 流式对话，工具调用（function calling）
- Agent 循环、取消、重试、逐 checkpoint 持久化
- shell/cmd 执行、文件读写/列目录、Skills 按需加载
- 上下文 token 估算、阈值自动压缩（LLM 摘要）、精确 usage 统计
- 思维链（`reasoning_content` / `reasoning` / `<thinking>` 标签）展示
- 原生插件：`.so`/`.dll`，C ABI v1 + JSON，插件可起线程/子进程，可扩展声明式 UI 或 `ui.js`
- MCP 客户端：stdio 与 Streamable HTTP，工具自动并入 Agent 工具表

## 硬性架构约束

1. **核心逻辑必须在 Rust**：LLM/SSE、Agent 循环、工具执行、上下文压缩/统计、Skills、
   插件加载、MCP 协议、会话与配置持久化都在 Rust（`crates/*` 与 `src-tauri`）。
2. **React 只负责 UI**：展示、表单、路由/页面状态、流式渲染；不要在前端实现工具执行、
   上下文决策、压缩、MCP/插件协议或持久化。新增能力优先加 Rust command + event，
   前端只调用/渲染。
3. **无沙盒是已知设计**：shell、文件、原生插件、MCP stdio 均以当前用户权限运行。
   不要把不可信输入/不可信插件接入，除非同时引入隔离方案。
4. 不使用 `unsafe` 除非有明确必要；FFI 边界只允许 C ABI + UTF-8 JSON。

## 仓库组成

```
crates/
  agent-core/     纯 Rust 核心：LLM 客户端/SSE、Agent 循环、工具、上下文、思维链、Skills、会话/存储
  plugin-abi/     C ABI v1 结构、UI JSON 类型与校验、include/minagent_plugin.h
  plugin-sdk/     写 Rust 原生插件用的 SDK（export! 宏、Host 回调、缓冲协议）
  plugin-host/    宿主侧动态库加载、manifest、UI 回调解析、ABI 测试
  mcp/            MCP 客户端：stdio / Streamable HTTP、握手、tools/list、tools/call
src-tauri/
  src/commands.rs        Tauri 命令（会话/配置/Skills/插件/MCP）
  src/plugin_manager.rs  插件生命周期、工具/UI 状态、崩溃哨兵、工具名分配
  src/mcp_manager.rs     MCP 连接、状态、工具并入
  src/state.rs, src/paths.rs, src/events.rs, src/lib.rs
src/
  lib/ipc.ts      invoke/listen 封装
  lib/useAgent.ts 流式事件与会话 UI 状态
  lib/usePlugins.ts / useMcp.ts
  views/ components/  聊天、统计、设置、Skills、插件页、MCP 页
examples/plugins/native-hello/  原生插件示例（Rust cdylib + plugin.json + index.js）
packaging/linux/                Linux 测试包说明与 run.sh
scripts/                        构建、插件交叉编译、Tauri 无系统依赖检查、Linux 打包
```

数据流：

```
React --invoke--> Tauri commands --> agent-core / plugin-host / mcp
  ^                                      |
  +------------ agent://event -----------+
```

事件统一走 `agent://event`（`src-tauri/src/events.rs`），payload 是 `type` 标记的 JSON；
前端 `types.ts` 的 `AgentEvent` 必须与 `agent-core::AgentEvent` 及插件/MCP 事件保持同步。

## 配置与运行数据

配置：`<app_config_dir>/config.json`（Linux `~/.config/dev.minagent.app/`，
Windows `%APPDATA%\dev.minagent.app\`，Android 应用私有目录）。

主要字段：`provider`（base_url/api_key/model/...）、`context`、`agent`、`ui`、
`skills_disabled`、`plugins_disabled`、`mcp_servers`、`workspace`。

会话：`<app_data_dir>/sessions/<uuid>.json`；工作区默认 `<app_data_dir>/workspace/`。
Skills：`<app_config_dir>/skills/<name>/SKILL.md`；插件：`<app_config_dir>/plugins/<id>/`。

API Key 以明文保存在本机配置中；不要提交配置、测试 key 或任何用户数据。

## 开发命令

本仓库的容器环境 `$HOME` 只读，因此本地构建统一使用仓库内目录：

```bash
export CARGO_HOME="$PWD/.cargo-home"   # 本环境必需；普通开发机可省略
pnpm install                          # .npmrc 已把 pnpm store 指向 ./.pnpm-store
pnpm build                            # tsc --noEmit && vite build
pnpm tauri dev                        # 需要 GTK/WebKit 开发包与显示服务
```

纯 Rust 测试（不需要 Tauri 系统依赖）：

```bash
export CARGO_HOME="$PWD/.cargo-home"
cargo test -p minagent-core -p minagent-mcp \
  -p minagent-plugin-abi -p minagent-plugin-sdk -p minagent-plugin-host
```

插件真实加载测试（先构建示例插件）：

```bash
bash scripts/build-plugin-linux.sh
MINAGENT_PLUGIN_DIR="$PWD/examples/plugins/native-hello" \
  cargo test -p minagent-plugin-host --test load_example -- --ignored
```

真实 LLM 流式回归（key 只通过环境变量传入）：

```bash
MINAGENT_TEST_BASE_URL=http://localhost:8082/v1 \
MINAGENT_TEST_API_KEY=... MINAGENT_TEST_MODEL=... \
cargo run -p minagent-core --example live_smoke
```

没有 GTK/WebKit 开发包时，只能做 Tauri 层编译检查（**不链接、不可运行**）：

```bash
bash scripts/check-tauri-nodeps.sh
```

Linux 测试包（需要 GTK/WebKit 开发包，或使用本仓库 `tools/sysroot`）：

```bash
bash scripts/package-linux.sh
# 产物：dist-artifacts/minagent-linux-x86_64.tar.gz
```

Android（本机工具链在 `./tools/`，详见 README）：

```bash
. scripts/android-env.sh
export CI=true CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=debuginfo
CI=true pnpm tauri android build --debug --apk
```

## 已知环境/平台坑

- **Android SDK**：包名是 `platforms;android-37.0`，但 Tauri 模板 `compileSdk = 37` 查找
  `platforms/android-37`，需要 `ln -sfn android-37.0 "$ANDROID_HOME/platforms/android-37"`；
  不要同时设置 `ANDROID_SDK_HOME` 和 `ANDROID_USER_HOME`（AGP 会报路径冲突）。
- **Tauri 版本**：`tauri 2.13.1` / `tauri-build 2.8.1`，模板使用 Gradle 9.9.2、AGP 9.5.2、
  compileSdk 37、NDK `29.0.13846066`。升级时同步检查这些常量。
- **Linux 打包**：release 二进制动态链接系统 WebKitGTK/GTK；`--no-bundle` 只出二进制，
  用 `scripts/package-linux.sh` 生成 tar 包。
- **Android debug APK 体积**：默认带 debug 符号会膨胀到数百 MB；用上面的
  `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=debuginfo` 可降到 ~140MB。
- **无桌面环境验证**：可用 Xvfb + `WEBKIT_DISABLE_COMPOSITING_MODE=1` 做启动/UI 冒烟；
  设置 `HOME`/`XDG_CONFIG_HOME`/`XDG_DATA_HOME` 到可写目录。
- **Cargo 缓存**：`$HOME` 只读时必须 `CARGO_HOME=$PWD/.cargo-home`，否则 crates 缓存写入失败。

## 功能实现要点（改代码前先看）

### Agent / 上下文

- `crates/agent-core/src/agent/mod.rs`：`run_turn` 循环、流式聚合、工具调度、事件。
- `context/estimate.rs`：启发式 token 估算；`context/compress.rs`：压缩裁剪与摘要请求。
- 压缩会保留最近 N 条，且不拆散 assistant tool_calls 与 tool 结果；失败时用占位摘要。
- `thinking.rs`：`<thinking>` 流式拆分器，**只允许按 char boundary 切片**（历史 bug：
  按字节倒推导致中文 panic）；已有中文/emoji 回归测试。
- 工具错误语义在 `Message.is_error` 中持久化，前端不得用 `ERROR:` 前缀猜测。

### 插件（原生）

- manifest：`plugin.json`；库路径 `native/<linux|windows|android>/<arch>/...`。
- ABI：C ABI v1，见 `crates/plugin-abi/include/minagent_plugin.h`；只传 C 字符串/缓冲/JSON。
- 生命周期：启动异步加载；`libloading` 加载后**不卸载**；禁用只停止新调用；更新需重启。
- 初始化前写 `<plugin>/.loading` 哨兵；启动时发现则标记错误，需禁用再启用重试。
- 插件工具名：`plugin_<id>_<tool>`；MCP 工具名：`mcp_<server>_<tool>`；都需合法化并 ≤64。
- UI：默认声明式 JSON（`set_page/set_slot/set_status/notify`）；可选 `ui.js` 在 WebView
  执行，仅负责 UI，通过 `plugin_action` 调 Rust。

### MCP

- `crates/mcp` 实现客户端：`initialize` → `notifications/initialized` → `tools/list` → `tools/call`。
- stdio 子进程换行 JSON-RPC；HTTP 为 Streamable HTTP，处理 `Mcp-Session-Id` 与 SSE。
- 配置在 `config.json.mcp_servers`；UI 在 `src/views/McpView.tsx`；运行中禁止改配置。
- Android 上 stdio 仅能起系统二进制，通常应使用 HTTP。
- 当前未实现 MCP 服务端、prompts/resources/sampling、OAuth、旧版 HTTP+SSE。

### 前端 / UI 主题

- 配色、字体、圆角、阴影全部走 `src/styles.css` 的 CSS 变量：`:root` 是日间主题
  （暖白 + 赤陶色），`:root[data-theme="dark"]` 是夜间主题。组件样式只引用变量，
  不要写死十六进制颜色。
- 主题状态在 `src/lib/useTheme.ts`：`initTheme()` 在 `main.tsx` 首屏渲染前应用；
  偏好存 `localStorage["minagent.theme"]`，未手动选择时跟随系统 `prefers-color-scheme`。
  设置页「外观」与侧边栏底部的 `ThemeToggle` 都是一键切换。
- 图标统一用 `src/components/Icon.tsx` 的内联 SVG，不要再用 `☰`、`×` 等字符按钮。
- 新增页面只要复用现有 token 就会自动适配两套主题；需要新颜色时先加语义变量。

## 测试与验收

- Rust：core / MCP / 插件 crate 单测 + MCP stdio/HTTP 端到端 + 示例插件真实 dlopen。
- 前端：`pnpm build`（类型检查 + 构建）。
- Tauri 层：有系统依赖时 `pnpm tauri dev`；无依赖时 `scripts/check-tauri-nodeps.sh` 仅编译检查。
- Linux GUI：可在 Xvfb 下启动并截图验证布局；真实桌面/GPU 仍需人工验收。
- 添加核心行为时补 Rust 单测；涉及真实流式/协议时优先补带 mock 的 e2e，不要依赖外部网络。

## 约定

- Rust edition 2021；模块/字段 snake_case；TS 类型与 Rust serde 字段保持一致。
- 前端只通过 `src/lib/ipc.ts` 的 `api` 调命令；事件只在 `listenAgentEvents` 聚合。
- 新增 Tauri command 时同时更新 `src-tauri/src/lib.rs` 的 `generate_handler!` 和
  `src/lib/ipc.ts`；新增事件时同步 `src/types.ts`。
- 不提交：`node_modules/`、`dist/`、`target/`、`.cargo-home/`、`.pnpm-store/`、`tools/`、
  `dist-artifacts/`、`src-tauri/gen/`、任何 `config.json`/key/日志。
- 提交信息用 Conventional Commits（`feat/fix/refactor/docs/chore/...`），保持简洁。
- 本仓库由 LLM 编写代码时，提交身份与 trailer 按项目既有约定执行
  （`IAKSH <021askmenot@gmail.com>` + `Co-authored-by: deepseek-harness <deepseek-harness@localhost>`），
  用环境变量临时设置，不修改持久 git 配置。

## 当前已知缺口 / 可选后续

- 无沙盒、无命令审批、无插件签名；原生插件崩溃会带崩应用。
- 工具顺序执行，未并行；未实现子 agent / 多模态 / Responses API。
- 插件/MCP 管理器仍在 `src-tauri` 适配层（Rust 但与 Tauri 耦合）；若要可复用核心，
  可抽独立 runtime crate（`RuntimeEvent` + `RuntimeHost`）。
- Android 应用内插件安装器未实现；通过 adb/开发脚本或构建期预置。
- 前端无单元测试；插件 `ui.js` 无隔离。

保持本文件与架构同步；新增 crate/命令/协议或改变约束时请更新它。
