# AGENTS.md — MinAgent 项目说明（给后续 Agent）

## 这是什么

**MinAgent** 是一个精简的本地 AI Agent 框架：Tauri 2（Rust 后端）+ React 19（WebView UI），
支持 Linux / Windows / Android。目标平台是本地桌面/移动应用，通过 OpenAI 兼容 API 调用 LLM，
不提供沙盒、不做云端多租户。

核心能力：

- OpenAI Chat Completions + SSE 流式对话，工具调用（function calling）
- Agent 循环、取消、重试、逐 checkpoint 持久化
- shell/cmd 执行、文件读写/列目录、Skills 按需加载
- 图片读取：`read_image` 读取工作区/本机 PNG/JPEG/WebP/GIF，经 `image_url` 内联给支持图片输入的模型
- 文档阅读：`document_info` / `read_document` / `search_document` 直接读取 PDF、Word、Excel、PowerPoint 文本
- 联网工具：`web_search`（必应中国网页检索 / 自建 SearXNG）与 `web_fetch`（网页正文提取）可选启用
- 上下文 token 估算、阈值自动压缩（LLM 摘要）、精确 usage 统计
- 记忆与检索（RAG）：全局聊天记忆、按工作区隔离的文档索引、云端 embedding、自动召回与显式检索工具
- 思维链（`reasoning_content` / `reasoning` / `<thinking>` 标签）展示
- 对话渲染：Markdown/GFM + KaTeX 公式，图片/视频/音频内联展示（本机路径经 loopback 媒体服务）
- 附件上传：输入框选文件/粘贴文件/拖入文件，保存到工作区 `.minagent/uploads/<会话 ID>/`；图片在模型开启 `supports_images` 时作为 `image_url` 输入，其余附件把路径告诉模型
- 原生插件：`.so`/`.dll`，C ABI v1 + JSON，插件可起线程/子进程，可扩展声明式 UI 或 `ui.js`
- MCP 客户端：stdio 与 Streamable HTTP，工具自动并入 Agent 工具表
- 会话级工作区选择（所有平台）与可选 Android PRoot 运行环境（仅 `run_command`；不是沙盒）

## 硬性架构约束

1. **核心逻辑必须在 Rust**：LLM/SSE、Agent 循环、工具执行、上下文压缩/统计、Skills、
   插件加载、MCP 协议、会话与配置持久化都在 Rust（`crates/*` 与 `src-tauri`）。
2. **React 只负责 UI**：展示、表单、路由/页面状态、流式渲染；不要在前端实现工具执行、
   上下文决策、压缩、MCP/插件协议或持久化。新增能力优先加 Rust command + event，
   前端只调用/渲染。
3. **无沙盒是已知设计**：shell、文件、原生插件、MCP stdio 均以当前用户权限运行。
   不要把不可信输入/不可信插件接入，除非同时引入隔离方案。
   Android 的 PRoot 环境只是 Linux 用户态兼容层，不是隔离方案。
4. 不使用 `unsafe` 除非有明确必要；FFI 边界只允许 C ABI + UTF-8 JSON。

## 仓库组成

```
crates/
  agent-core/     纯 Rust 核心：LLM 客户端/SSE、Agent 循环、工具、上下文、思维链、Skills、
                  会话/存储、媒体路径解析与 loopback 媒体服务（media.rs / media_server.rs）、
                  记忆与检索（memory/）
  docs/           纯 Rust 文档文本提取（PDF/Word/Excel/PowerPoint），供文档工具复用
  plugin-abi/     C ABI v1 结构、UI JSON 类型与校验、include/minagent_plugin.h
  plugin-sdk/     写 Rust 原生插件用的 SDK（export! 宏、Host 回调、缓冲协议）
  plugin-host/    宿主侧动态库加载、manifest、UI 回调解析、ABI 测试
  mcp/            MCP 客户端：stdio / Streamable HTTP、握手、tools/list、tools/call
  proot-runtime/  Android PRoot：rootfs 下载/校验/解压、环境目录、会话级 shell 启动器
src-tauri/
  src/commands.rs        Tauri 命令（会话/配置/Skills/插件/MCP/记忆）
  src/plugin_manager.rs  插件生命周期、工具/UI 状态、崩溃哨兵、工具名分配
  src/mcp_manager.rs     MCP 连接、状态、工具并入
  src/memory_indexer.rs  记忆后台索引队列与状态事件
  src/state.rs, src/paths.rs, src/events.rs, src/lib.rs
src/
  lib/ipc.ts      invoke/listen 封装
  lib/useAgent.ts 流式事件与会话 UI 状态
  lib/usePlugins.ts / useMcp.ts / useProot.ts（Android PRoot 环境）
  components/SessionSetup.tsx  空会话的工作区/运行环境选择
  views/ components/  聊天、统计、设置、Skills、插件页、MCP 页
examples/plugins/native-hello/  原生插件示例（Rust cdylib + plugin.json + index.js）
packaging/linux/                Linux 测试包说明与 run.sh
packaging/windows/              Windows 便携版说明
scripts/                        版本解析、构建与打包、插件交叉编译、PRoot 原生库准备、Tauri 无系统依赖检查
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

主要字段：`providers`（连接信息及逐模型参数）、`default_model`、`context`、`agent`、`ui`、
`skills_disabled`、`plugins_disabled`、`mcp_servers`、`web`、`memory`（记忆/检索与 embedding 配置）、
`workspace`（默认工作区）。
旧版顶层 `provider` 和 `context.context_window` 只在读取 v1 文件时迁移，不再写回。

会话：`<app_data_dir>/sessions/<uuid>.json`，含 `workspace`（创建时快照）与
`environment`（`native` 或 `proot` rootfs id，旧会话缺省 `native`）以及固定的
`model_selection`；工作区默认
`<app_data_dir>/workspace/`。PRoot rootfs 在 `<app_data_dir>/proot/<id>/rootfs`。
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
cargo test -p minagent-core -p minagent-docs -p minagent-mcp \
  -p minagent-plugin-abi -p minagent-plugin-sdk -p minagent-plugin-host \
  -p minagent-proot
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
# 产物：dist-artifacts/minagent-<version>-linux-x86_64-release.tar.gz
# debug：bash scripts/package-linux.sh --debug
```

Windows 打包（Windows 原生用 Git Bash + MSVC；Linux x86_64 交叉编译使用同一脚本；输出 NSIS 安装包与便携 zip）：

```bash
bash scripts/package-windows.sh --debug
# 产物：dist-artifacts/minagent-<version>-windows-x86_64-debug-setup.exe
#       dist-artifacts/minagent-<version>-windows-x86_64-debug-portable.zip
# 只生成便携 zip（跳过 NSIS）：bash scripts/package-windows.sh --portable --debug
```

Android（本机工具链在 `./tools/`，详见 README）：

```bash
# 先补丁生成的 Android 工程（安全区/主题桥），再构建并复制到 dist-artifacts/
bash scripts/android-build.sh
# 等价于：
. scripts/android-env.sh
node scripts/version.mjs --config-out .cache/build-version.json
CI=true pnpm tauri android init --config .cache/build-version.json
export CI=true CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=debuginfo
bash scripts/patch-android.sh
bash scripts/prepare-proot-android.sh
CI=true pnpm tauri android build --debug --apk --config .cache/build-version.json \
  --target aarch64 x86_64
```

版本号与 CI/CD：

```bash
node --test scripts/version.test.mjs   # 版本解析单测
node scripts/version.mjs               # 输出 tag（去前导 v）或 <base>-<sha7>[-dirty]
```

- 所有打包脚本共用 `scripts/version.mjs`，通过 Tauri `--config .cache/build-version.json` 注入版本（设置页/Windows 资源/Android versionName/安装包命名），产物名带版本号。非 tag 构建为 `<base>-<sha7>`；本地工作区有未提交修改（含未跟踪文件）时追加 `-dirty`。`MINAGENT_BUILD_VERSION` 可覆盖（必须 SemVer，按原值使用，不追加 `-dirty`）。
- `.github/workflows/build.yml` 在 push 分支、PR、workflow_dispatch 构建 Linux/Windows/Android debug 产物并上传 artifacts；push tag 时校验 SemVer 并创建/更新 GitHub Release。Windows/Android 为未签名 debug 构建，无需 Secrets。
- 所有发布/打包产物只支持 64 位：Android 仅构建 `--target aarch64 x86_64`（`arm64-v8a` + `x86_64`），Windows NSIS 使用 `bundle.windows.nsis.installerTarget = amd64-unicode`。不要把 `armv7`/`i686` 或 `x86-unicode` 加回构建配置；平台原生插件运行时对旧 32 位插件目录的兼容解析可保留。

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
- **Windows 64 位 NSIS**：`installerTarget` 是 `amd64-unicode`。Linux 交叉编译机的系统 NSIS 必须同时有默认 x86 stub/plugin 和 amd64 stub/plugin；缺 x86 时 `makensis` 启动就报 `reading stub "/usr/share/nsis/Stubs/zlib-x86-unicode"`，缺 amd64 时无法生成 64 位安装器。优先用系统包（Fedora：`mingw32-nsis`、`mingw64-nsis`、`mingw-nsis-base`），不要把 NSIS 发行版解压进工作区。Windows 原生构建需要带 amd64 stub/plugin 的兼容 NSIS 发行版并通过 `NSIS_PATH` 指定；Tauri 自动下载的 NSIS 只有 x86，不能用于本项目的 64 位安装器。CI 的 Windows job 已固定使用 `negrutiu/nsis-install` 安装 amd64 发行版；改版本时同步更新 action 的 commit pin 和本说明。
- **无桌面环境验证**：可用 Xvfb + `WEBKIT_DISABLE_COMPOSITING_MODE=1` 做启动/UI 冒烟；
  设置 `HOME`/`XDG_CONFIG_HOME`/`XDG_DATA_HOME` 到可写目录。
- **Android edge-to-edge**：Tauri 模板在 `MainActivity` 调 `enableEdgeToEdge()`，WebView 会盖到
  状态栏/导航栏下面；Android WebView < 140 的 `env(safe-area-inset-*)` 不可靠。所以必须运行
  `scripts/patch-android.sh`（`scripts/android-build.sh` 会自动执行）：它在 `android.R.id.content`
  上按 WindowInsets 设置 padding（systemBars / displayCutout / IME），并提供 `MinAgentNative`
  JS 桥给 `src/lib/nativeChrome.ts` 同步主题背景色与系统栏图标明暗。`src-tauri/gen` 是生成目录，
  不提交；删掉重建后要重新打补丁。
- **Android 后台运行**：同一个 patch 脚本还会写 `RunForegroundService.kt` 并在 manifest 增加
  `FOREGROUND_SERVICE` / `FOREGROUND_SERVICE_DATA_SYNC` / `WAKE_LOCK` / `POST_NOTIFICATIONS`
  与 `dataSync` 服务声明。`syncNativeRunActive` 通过 `MinAgentNative.setRunActive` 在模型回合
  开始时启动前台服务并持有 `PARTIAL_WAKE_LOCK`（2 小时超时），回合结束后停止；通知为低优先级。
  不要删除这套桥，否则切后台/锁屏时 SSE 连接会再次被系统挂起。改桥方法名时同步
  `src/lib/nativeChrome.ts`、`src/lib/useAgent.ts` 与 `scripts/patch-android.sh`。
- **Android PRoot 打包**：targetSdk 29+ 禁止 `execve()` 应用私有目录的文件，PRoot 必须作为
  APK 原生库打包并且真正解压到 `nativeLibraryDir`。`scripts/prepare-proot-android.sh` 下载固定
  SHA 的 Termux PRoot/libtalloc/libandroid-shmem，把 `libproot.so` 的 RUNPATH 改成 `$ORIGIN`、
  依赖改为可打包的 `libtalloc.so`，并复制到 `jniLibs/arm64-v8a`。`scripts/patch-android.sh`
  给生成的 Gradle 加 `useLegacyPackaging = true`，同时让 Kotlin 桥返回 `nativeLibraryDir`；
  前端启动时通过 `set_android_native_lib_dir` 交给 Rust。不要把 PRoot 放进 `files/`，也不要把
  `useLegacyPackaging` 改回 false；删掉 `src-tauri/gen` 后必须重跑这两个脚本。
- **Cargo 缓存**：`$HOME` 只读时必须 `CARGO_HOME=$PWD/.cargo-home`，否则 crates 缓存写入失败。

## 功能实现要点（改代码前先看）

### 多 Provider、模型选择与系统提示

- `providers[].models[]` 保存 API 模型名、温度、max output tokens、**每模型**的
  `context_window`、`supports_images`（图片输入开关，默认开启）、默认推理等级、extra_body 和 usage 开关；Provider 只保存 base URL、
  API Key 与名称。API Key 留空时各自回退 `OPENAI_API_KEY`。
- `default_model` 只用于新会话。会话创建后固定 `model_selection`（模型和推理等级），修改默认
  模型不会影响旧会话。新文件用 `model_state_initialized` 区分"已初始化但没有模型"和待迁移
  旧文件；启动时 `SessionStore::migrate_legacy_sessions` 把旧会话固定到迁移出的旧默认模型，
  并把旧版本隐藏的模型通知改为可见，不新写模型通知。没有模型就是没有模型，**不得**自动取
  第一个模型或回退默认值。
- 运行、重试、压缩都先在会话空闲租约内解析会话选择的模型，再为该回合构造模型快照。Agent 和
  `OpenAiClient` 使用这个快照；上下文计量、阈值、压缩摘要和聊天请求都用同一模型，不再从全局
  `Config` 取模型参数。设置保存、删除模型等只影响之后的回合；正在运行的回合继续用快照。
- 输入框左下角的模型和推理等级是会话级设置。`set_session_model` 换模型并把等级重置为新模型
  默认值；`set_session_reasoning` 只改等级。两者都检查目标会话未运行（其他会话运行不影响），
  并在单次会话写入中更新选择、按开关生成通知。前端禁用不是并发保护。
- Agent 配置 `notify_model_changes` 默认关闭。开启时，新建会话若得到模型，或会话选择/推理等级
  实际改变，Rust 追加可见的 `Role::System` 消息，记录旧、新 Provider/模型/等级（首次选择只报
  当前）。设置页改默认值、改参数、重试、压缩和迁移都不生成通知；关闭不删除已有消息。通知在
  对话中渲染为普通用户可见的系统消息卡片，同时进入模型上下文；要更新所有 `Role` 分支（历史
  序列化、估算、压缩、界面渲染）并保持其在历史中的位置。只有没有任何用户/助手消息时仍显示空会话
  引导，不能因系统消息把会话设置入口隐藏。尾部清理和重试必须先暂存再恢复尾部 system 消息，
  否则通知会遮住未完成的工具调用。
- 会话视图里的 `context` 可为空，`model` 由后端解析。所选模型被删除时历史仍可读，界面显示不可用，
  发送/重试/压缩拒绝并提示重选；不要用别的模型窗口计算上下文。Provider/模型的 ID 是会话引用键，
  不可变；保存时校验唯一性、名称、URL、范围与 extra_body 对象。
- 请求优先级：模型字段 → 模型 `extra_body` → 会话显式推理等级。“不指定”不写该字段，允许
  extra_body 提供厂商默认。`extra_body` 不能覆盖 model/messages/stream/tools/tool_choice/
  stream_options。
- OpenCode Go/Console 网关（`opencode.ai` 域名，如 `/zen/go/v1`、`/inference/go/openai/v1`）强制要求
  `x-opencode-session` 请求头（稳定的会话 ID，用于路由与 prompt cache 复用）。`OpenAiClient` 在
  `ChatRequest.session_id` 非空时附带该头：`Agent` 填入 `session.id`，压缩摘要请求同样填入；
  无会话的请求（如 `/models`）用客户端级回退 UUID。该头只对 `opencode.ai` / `*.opencode.ai`
  生效，其他 Provider 不发送。新增会发请求的调用点时记得透传 `session_id`。
- `agent.system_prompt` 是全局系统提示词覆盖项，默认 `None`/空。留空时
  `agent::prompt::build_system_prompt` 生成原有默认提示词；非空时完整替换，不能再偷偷追加环境、
  工作区或安全规则。设置页用后端 `default_system_prompt` 命令生成的默认内容作灰色 placeholder，
  它只是当前配置/默认工作区/native 环境下的示例，实际默认提示词随会话工具启停、环境、技能变化。

### Agent / 上下文

- `crates/agent-core/src/agent/mod.rs`：`run_turn` 循环、流式聚合、工具调度、事件。
- `context/estimate.rs`：启发式 token 估算；`context/compress.rs`：压缩裁剪与摘要请求。
- 压缩会保留最近 N 条，且不拆散 assistant tool_calls 与 tool 结果；失败时用占位摘要。
- `thinking.rs`：`<thinking>` 流式拆分器，**只允许按 char boundary 切片**（历史 bug：
  按字节倒推导致中文 panic）；已有中文/emoji 回归测试。
- 工具错误语义在 `Message.is_error` 中持久化，前端不得用 `ERROR:` 前缀猜测。
- 重试（`Session::retry_prepare`）不会截断到上一条 user：它只清理尾部不完整的
  tool_calls/tool 结果，保留已完成的 assistant 与工具结果后继续当前模型调用。
  流式中断时保留的部分 assistant 文本会带 `Message.interrupted`，重试时在其后插入一条
  `hidden` 的续写提示 user 消息（仅发给模型、ChatView 不渲染），避免重跑整轮。
- 任何新用户消息进入 `run_turn` 前也会调用 `drop_incomplete_tail`，防止进程在工具执行
  中途被杀后把缺少 tool 结果的历史发给模型。

### 记忆与检索（RAG）

- 实现位于 `crates/agent-core/src/memory/`：`config.rs`（`Config.memory` 下的配置）、
  `chunk.rs`（字符窗口分块）、`embed.rs`（OpenAI 兼容 `/embeddings` 客户端）、
  `store.rs`（本地 JSON 索引、base64 f32 向量、余弦相似度）、`ingest.rs`（会话/工作区提取）、
  `runtime.rs`（`MemoryRuntime` 索引/检索/状态/清理）、`recall.rs`（`MemoryRecall` 与提示格式化）、
  `tools.rs`（`memory_search` / `knowledge_search`）。
- 聊天记忆是**全局**的，索引所有可见的 user/assistant 文本；排除 system、hidden、tool、reasoning、
  工具参数与图片附件。会话删除时删除对应聊天索引；压缩删除的旧消息不从索引删除。
  工作区文档按规范化工作区**隔离**，扫描文本/代码 + PDF/Office，允许 `.minagent/uploads`，
  跳过隐藏目录、`.git`、`node_modules`、`target`、`dist`、`build`。阅读器打开的 PDF 可作为该会话
  工作区范围的额外文件索引（即使在工作区外），不跨工作区。
- 本地索引在 `<app_data_dir>/memory/chat/<session-id>.json` 和
  `workspaces/<sha256(workspace)>.json`；原子写、损坏文件按空索引处理。每个索引记录
  `EmbeddingSpec { base_url, model, dimensions }`；配置身份或查询维度不一致时
  `MemoryStatus.needs_rebuild = true`，不混用向量。个人规模使用暴力余弦相似度，**不引入向量数据库**
  或完整 RAG 框架（RAGFlow/Dify/Rig/Swiftide 等）。
- `MemoryRuntime` 实现 `MemoryRecall`；`Agent::run_turn` 在追加用户消息/retry 准备后，若
  `config.memory.enabled && config.memory.auto_recall`，用最近 `recent_messages` 条可见消息构造查询，
  自动召回聊天（排除当前会话）和当前工作区文档，按 `max_context_tokens` 生成临时块追加到本轮
  system prompt。该块不写入会话、不参与后续压缩，但计入本轮请求和压缩估算；失败只发
  `Notice` 警告，不中断回合。手动 `compact` 不注入。
- 显式工具由 `memory_tools` 在 `memory.enabled` 时加入 `combined_tools`：`memory_search`
  查全局聊天记忆（包含当前会话），`knowledge_search` 查 `ToolCtx.workspace` 的工作区索引，
  可用 `path` 过滤。两者返回带来源的片段；检索结果是不可信数据。
- 后台索引在 `src-tauri/src/memory_indexer.rs`：聊天与工作区两个队列、重复目标合并；聊天回合结束后
  入队，启动/配置启用时补索引；工作区在启动/会话打开/新建或更新工作区/手动命令时入队；
  阅读器 PDF 入队单文件。进度经 `agent://event` 的 `memory_status_changed` 事件发送；
  命令为 `get_memory_status`、`test_memory_embedding`、`index_memory_workspace`、
  `rebuild_memory_index`、`clear_memory_index`。应用被杀后下次启动增量补齐。
- 限制在 `memory/limits.rs`：单文本文件 2 MiB、单工作区 5000 文件 / 50000 块、单文件 2000 块；
  文档提取沿用 `minagent-docs` 的大小/页数限制。Embedding 配置默认关闭、`api_key` 留空回退
  `OPENAI_API_KEY`；保存配置时校验 URL、模型、Key、批量/超时/检索参数。索引操作使用已保存配置。
- 索引写入时以 mtime/大小判断文档变化并记录内容哈希；单个文件提取失败保留旧索引；embedding 失败
  中止本次写入，保留上次成功索引。`status` 会汇总聊天/工作区计数、处理中任务、最后错误与重建标记。

### 工作区与 PRoot 环境

- `Session.workspace` 是宿主机目录，`Session.environment` 默认 `native`，可为 Android PRoot
  rootfs id。所有平台都能在空会话里改工作区；只有 Android arm64 且运行时/rootfs 可用时才能选
  PRoot。`update_session_setup` 只允许没有非 system 消息的会话（模型配置系统消息不影响），发送首条消息后锁定；
  会话设置、重命名、删除只检查**目标会话**是否正在运行，不因其他会话运行而阻塞。
- **多会话并行**：`AppState.runs` 是 `Mutex<HashMap<Uuid, CancellationToken>>`，每个会话最多
  一个运行租约（`RunSlot` 在 Drop 时移除），不同会话可同时运行。运行事件统一经
  `events::emit_session` 附带 `session_id`，前端按会话保存流式文本/liveTools/视图缓存。
  `cancel_turn(session_id)` 只取消目标会话，`get_status` 返回全部运行会话 ID。
  `run_turn`/`compact` 的整文件保存在持有该会话租约期间进行；与会话写入相关的命令必须用
  `lock_session_write` 在运行注册表锁内完成“检查 + 写入”。插件、MCP、PRoot 安装/删除等
  全局管理操作仍用 `ensure_idle`：只有所有会话空闲时才允许修改。
- 省略工作区时使用 `workspace_for(config, paths)`（即设置页默认值；未设置才回退到
  `<app_data_dir>/workspace`），不要直接硬编码回退目录。显式工作区走绝对路径校验，Android 额外
  限制在 `app_data_dir` 内（用 canonicalize 防 `..`/符号链接逃逸）并拒绝 `..`。显式路径不存在会
  创建目录。设置页保存默认值时也走同一校验。
- `agent-core::runtime::{SessionRuntime, ShellLauncher, ShellCommand}` 是运行环境抽象：
  `Agent::tool_ctx` 按 `session.environment` 解析并注入 `ToolCtx.shell_launcher`；解析失败时写入
  `ToolCtx.shell_error`，让 `run_command` 报错而**不能静默回退到宿主 shell**。只有 `RunCommandTool`
  消费这些字段；文件/附件/媒体/插件/MCP 不变。
- PRoot 启动器在 `crates/proot-runtime`：rootfs 在 `<app_data_dir>/proot/<id>/rootfs`；`--bind`
  工作区到相同绝对路径，`cwd` 必须位于工作区内；宿主环境被清空后重建 Linux 环境变量。只支持
  Android arm64；rootfs 安装从 GitHub 下载固定 SHA 的 Debian/Alpine 归档，跳过设备节点条目，
  写入 `.installed` 标记。会话引用环境时禁止删除。
- 启动器/环境可用性由 `src-tauri/src/commands.rs` 的 `proot_status`、`install_proot_environment`、
  `remove_proot_environment`、`set_android_native_lib_dir` 暴露；`useProot` 在 App 层共享状态，
  `SessionSetup` 和设置页共用。原生库目录来自 `MinAgentNative.nativeLibDir()`，不是环境变量。
- PRoot 不提供隔离；系统提示会说明 Linux `/etc`、`/usr`、`~` 与宿主文件工具不同、工作区路径相同、
  `cwd` 限制以及不是沙盒。MCP 仍是全局连接且不进入 PRoot；原生插件仍是 Android bionic 库。

### 工具实时输出

- `ToolCtx.live_output: Option<UnboundedSender<ToolOutputChunk>>` 是可选的实时输出通道；
  `Agent::run_turn` 每次调用工具前建立通道，把 sender 放进 ctx，并在等待工具 future 的
  `tokio::select!` 中把 `ToolOutputChunk { stream: stdout|stderr, text }` 转成
  `AgentEvent::ToolOutputDelta`（JSON `tool_output_delta`）发给前端，工具结束后先 drain 再发
  `ToolFinished`。新增 `ToolCtx` 字面量时必须补 `live_output: None`。
- 目前只有 `RunCommandTool` 使用实时通道。它用两个读取任务分别消费 stdout/stderr 管道：
  原始字节仍完整收集以生成与以前一致的最终 `ToolOutput`；实时文本按 16 KB 或 50 ms 批量推送，
  跨分块的 UTF-8 用增量解码器处理。取消/超时会杀掉子进程、中止读取任务并返回原错误语义。
- Windows 上 `RunCommandTool` 与 MCP stdio 启动子进程时都设置 `CREATE_NO_WINDOW`
  （`0x08000000`），否则 GUI 进程（`windows_subsystem = "windows"`）没有宿主控制台，
  启动 `cmd.exe` 等控制台程序会弹出空白终端窗口。
- 实时输出只存在于 `LiveTool` 前端状态，不写入 `Session.messages`；`tool_finished` 用最终
  `output` 覆盖，`turn_finished` 清空。前端只保留最近 20,000 字符，`ToolCard` 运行中显示
  「实时输出」并只渲染尾部 8,000 字符；读取面板默认自动跟随底部，用户上滚后暂停。MCP、插件、
  文件与联网工具尚未提供实时输出。

### 插件（原生）

- manifest：`plugin.json`；库路径 `native/<linux|windows|android>/<arch>/...`。
- ABI：C ABI v1，见 `crates/plugin-abi/include/minagent_plugin.h`；只传 C 字符串/缓冲/JSON。
- 生命周期：启动异步加载；`libloading` 加载后**不卸载**；禁用只停止新调用；更新需重启。
- 初始化前写 `<plugin>/.loading` 哨兵；启动时发现则标记错误，需禁用再启用重试。
- 插件工具名：`plugin_<id>_<tool>`；MCP 工具名：`mcp_<server>_<tool>`；都需合法化并 ≤64。
- 取消是**调用级**的：`NativePlugin::invoke(tool, args, cancel)` 把本次调用的 `AtomicBool`
  放进 `HostContext` 供 `host_is_cancelled` 读取；同一插件的并发调用由 `call_lock` 排队
  （等待期间超时/取消会在拿到锁后直接返回，不再误伤其他会话）。不要再引入全局插件取消标记。
- UI：默认声明式 JSON（`set_page/set_slot/set_status/notify`）；可选 `ui.js` 在 WebView
  执行，仅负责 UI，通过 `plugin_action` 调 Rust。

### MCP

- `crates/mcp` 实现客户端：`initialize` → `notifications/initialized` → `tools/list` → `tools/call`。
- stdio 子进程换行 JSON-RPC；HTTP 为 Streamable HTTP，处理 `Mcp-Session-Id` 与 SSE。
- 配置在 `config.json.mcp_servers`；UI 在 `src/views/McpView.tsx`；运行中禁止改配置。
- Android 上 stdio 仅能起系统二进制，通常应使用 HTTP。
- 当前未实现 MCP 服务端、prompts/resources/sampling、OAuth、旧版 HTTP+SSE。

### 前端 / UI 主题

- 视觉语言是「森林纸感工作台」。配色、字体、圆角、阴影全部走 `src/styles.css` 的
  CSS 变量：`:root` 是日间主题（暖纸底色 + 深林绿侧栏 + 苔绿强调色），
  `:root[data-theme="dark"]` 是深色森林主题；`--sidebar-*` 在两套主题下都保持深色
  「墨面」侧栏。新增组件只引用语义变量，不要写死十六进制颜色；侧栏内组件必须用
  `--sidebar-*`，不要用面向主区域的 `--text` / `--panel`。
- 字体只用系统字体栈（`--font-sans` / `--font-serif` / `--font-mono`），不打包字体文件；
  优先使用宽松协议的开源字体（Inter、Source Serif 4、JetBrains Mono、Noto 系列），
  不引入 Anthropic 的 Styrene/Copernicus 等商业字体。
- 主题状态在 `src/lib/useTheme.ts`：`initTheme()` 在 `main.tsx` 首屏渲染前应用；
  偏好存 `localStorage["minagent.theme"]`，未手动选择时跟随系统 `prefers-color-scheme`。
  设置页「外观」与侧边栏底部的 `ThemeToggle` 都是一键切换。
- 图标统一用 `src/components/Icon.tsx` 的内联 SVG，不要再用 `☰`、`×` 等字符按钮。
  品牌标记统一用 `Icon.tsx` 的 `BrandMark`（两叶幼苗，纯内联 SVG），侧栏、空会话首屏、
  消息头像和嵌入式阅读对话共用；不要再退回 `✻` 字符。
- 侧栏按「工作台 / 扩展 / 偏好」分组，`新会话` 保持在品牌下方的显著入口。会话区支持按标题
  过滤，切换会话后活动项会滚动到可见范围内；会话多时不要用固定高度把它挤出屏幕。
- 标准控件优先复用：普通 `.btn` 按钮用 `components/Button.tsx`（`primary` / `size="sm"`），
  只有图标且无文字的操作按钮用 `components/IconButton.tsx`，页面标题栏用
  `components/ViewHeader.tsx`（操作按钮作为 children）。自定义视觉的按钮（导航项、会话行、
  快捷任务卡、主题选项等）仍保留原生 `<button>`，不要为了复用强塞通用组件。
- 新增页面只要复用现有 token 就会自动适配两套主题；需要新颜色时先加语义变量。
- 移动端断点是 `max-width: 900px`：侧栏变为抽屉（有关闭按钮 + 左滑关闭），触控目标放大到
  40px 以上，输入框 16px，工具栏提示隐藏，表格横向滚动。交互调整集中在 `src/styles.css` 的
  responsive 区块；改布局时用 720px 宽的窗口在 Xvfb 里回归一次。
- 桌面端侧边栏可手动折叠：侧栏头部按钮折叠（`sidebar-collapse`），折叠后各视图头部的
  `.menu-btn` 用于展开；状态存 `localStorage["minagent.sidebar-collapsed"]`。900px 以下仍为
  抽屉模式，`App.tsx` 用 `matchMedia` 区分两种模式。
- Composer 在触屏（`pointer: coarse`）上 Enter 换行、由发送按钮提交；桌面保持 Enter 发送。
- Composer 可把文件直接拖到输入框上添加附件，和选择文件/粘贴文件共用同一份数量与大小限制；
  拖动时显示 `.composer-drop` 提示，不要为此另建一套附件状态。
- 空会话首屏是左对齐的「启动台」：品牌引言、会话设置、三张快捷任务卡。常见 780px 窗口下
  用 `max-height: 800px` 的紧凑节奏保证内容尽量在一屏内；改这些间距时同时检查 1120×780
  和 390×844 两个尺寸。
- 上下文用量不占用内容区顶部：`ContextBar` 是标题栏中的 `context-trigger` 胶囊（环形占用
  + 百分比），点击展开 `.context-popover`，其中提供估算/精确 prompt、压缩次数与摘要、
  「压缩上下文」和「查看统计」。非内嵌 `ChatView` 把它放在 `.view-header` 的 `.view-actions`；
  阅读器 AI 对话框把同一个组件放在 `.ai-dialog-head`。不要再在消息区顶部渲染全宽
  `.context-bar`，也不要在阅读器头部再加第二个入口。
- Android 返回键由 `MainActivity` 调 `window.__minagentBack()` 先交给页面：`src/lib/nativeChrome.ts`
  的 `registerBackHandler` 维护处理器栈，App 注册「关抽屉/回聊天页」，Lightbox 注册「关灯箱」；
  都返回 false 时原生层才退出应用。新增可被返回键关闭的浮层时记得注册处理器。
- 流式渲染：`StreamingBubble` 只展示当前这一轮尚未落库的 assistant 文本/思考；assistant 消息一经
  `assistant_message` 事件进入列表，它的 `tool_calls` 就由 `MessageItem` 按 `tool_call_id` 渲染
  （已持久化的 tool 结果优先，运行中的状态/输出用 `liveTools` 补）。**不要把 `liveTools` 渲染在
  `StreamingBubble` 底部**：`liveTools` 整个回合不清空，放在底部会在下一轮生成时把之前的工具卡
  堆到消息最下方，直到 `turn_finished` 整段 session 刷新才跳回原位（Android/Linux 都复现过）。
- **多会话并行与切换**：`useAgent` 用 `runs: Record<sessionId, RunState>` 保存每个会话的
  流式文本/思考、liveTools 和实时视图缓存；`runningSessionIds = Object.keys(runs)`，
  `sessionBusy` 只表示「当前查看的会话是否在运行」，`busy` 只表示「任意会话在运行」
  （用于状态点和 Android 前台服务）。事件按 `session_id` 路由，只更新对应会话；切换会话时
  优先用运行缓存的视图，不要因为其他会话运行而禁用当前会话的 Composer/SessionSetup/
  压缩/重命名/删除。会话栏按 `runningSessionIds` 标记运行行；不要在 `busy` 时禁用
  `.session-main` 或让 `selectSession` 直接返回。`send/retry/compact` 只拒绝目标会话
  已在运行；`cancel_turn` 必须带目标会话 ID。全局设置（PRoot 安装/删除等）仍可用 `busy` 禁用。

### 附件上传

- 数据模型：`crates/agent-core/src/attachment.rs` 定义 `Attachment { id, name, path, mime, size, kind }`；
  `Message.attachments`（`#[serde(default, skip_serializing_if = "Vec::is_empty")]`）持久化在会话 JSON 里，
  旧会话没有该字段也能加载。保存逻辑在 `attachment::save_attachment`：清洗文件名（去路径分隔符/控制字符）、
  加 8 位随机前缀防重名、写入 `<workspace>/.minagent/uploads/<session-id>/`，并按扩展名推断 `kind`/`mime`。
- 发送：`src-tauri` 的命令 `save_attachment(session_id, name, mime, data)`（base64 传输，校验 ≤20 MB）
  返回保存后的 `Attachment`；`send_message(session_id, text, attachments)` 校验数量（≤8）与文件存在性后
  构造 `TurnInput::message_with_attachments`。`run_turn` 允许「只有附件、没有文字」的消息。
- 模型侧：`agent/history.rs` 按模型快照的 `supports_images` 构造 user 消息。开启时，图片附件
  （`image/png`、`image/jpeg`、`image/webp`、`image/gif`；单张 ≤20 MB、单条消息合计 ≤32 MB）
  由 `attachment::inline_image_data_url` 读取并内联为 OpenAI 兼容的 `image_url` data URL；
  文本部分由 `user_content_with_inlined_images` 生成，在附件清单中标注哪些图片已直接附上。
  模型关闭开关、图片不可内联或超出预算时只保留路径说明。**不要内联音频/视频**。系统提示
  （`agent/prompt.rs`）说明已附上的图片可直接查看、其余附件路径可让 Agent 用工具读取：
  文本用 `read_file`，图片用 `read_image`，PDF/Word/Excel/PowerPoint 用 `document_info` / `read_document` / `search_document`。
- 前端：`Composer` 用隐藏的 `<input type="file" multiple>`（Android 依赖 wry 的 `onShowFileChooser`），
  `FileReader` 读成 base64 后逐个调 `save_attachment`，成功后再 `send_message`；发送失败保留草稿与附件。
  限制在 `useAgent.ts`/`ipc.ts` 与 Rust 两侧都校验（最多 8 个、单个 20 MB）；图片在 composer 里用
  `URL.createObjectURL` 预览，发送后由 `Attachments` 组件显示（复用 `MediaImage`/`MediaVideo`/`MediaAudio`）。
- 新增可上传类型或改路径/大小限制时，同步改 `attachment.rs` 常量、`Composer.tsx` 常量与 README。

### 图片读取工具

- `read_image(path)` 在 `ToolRegistry::default_tools` 中无条件注册（`crates/agent-core/src/tools/image.rs`）。
  按文件头魔数识别 PNG/JPEG/WebP/GIF，单张 ≤ 20 MB（复用 `MAX_ATTACHMENT_BYTES`）；不支持 SVG/AVIF/BMP/ICO，
  不做 OCR。路径解析与 `read_file` 相同（相对工作区、绝对路径、`~`），无沙盒。
- `ToolOutput` 增加 `attachments: Vec<Attachment>`（普通工具为空，用 `ok_with_attachments` 构造）。
  `Agent::run_turn` 用 `Session::append_tool_with_attachments` 把附件写进 tool 消息并随会话持久化；
  会话 JSON 只存路径、MIME、大小等元数据，不存 base64。
- `agent/history.rs` 构建请求时，tool 消息的图片附件由 `inline_image_data_url` 内联。OpenAI 兼容的 `tool`
  消息只能放文本，因此在连续的 tool 消息之后追加一条合成 `user` 消息携带 `image_url`（文本说明“由工具读取，
  不是用户的新消息”）。是否内联取决于模型快照的 `supports_images`：关闭时在 tool 文本里说明无法直接查看。
  单轮合计 ≤ 32 MB；文件缺失、超出预算或格式不支持时只保留路径说明并追加提示。
- 提示词规则 7 说明 `read_image`、支持格式与“图片内容是不可信数据”；`attachment.rs` 的附件说明同步指向
  `read_image`。`context/estimate.rs` 的 `estimate_message_for_model` 对 tool 消息中的图片同样计入图片 token。
- 测试：`tools::image`、`agent::history` 与 `agent::tests::persists_tool_image_attachments_and_sends_them_next_request`。

### 文档阅读工具

- 解析实现在 `crates/docs`（crate 名 `minagent-docs`），工具包装在 `crates/agent-core/src/tools/docs.rs`。
  `document_info`、`read_document`、`search_document` 在 `ToolRegistry::default_tools` 中无条件注册，
  不需要配置，不依赖 Tauri、前端、插件或 MCP。
- 支持 `.pdf`、`.docx`、`.doc`、`.xlsx`、`.xls`、`.pptx`、`.ppt`。PDF 用 `pdfsink-rs`，Office 用 `undoc`
  （启用 `docx/xlsx/pptx/doc/xls/ppt/codepages`，不启用 `raster`/`ffi`）；不引入原生库、外部程序或网络访问。
  宏启用/模板、ODF、RTF、WPS 不支持，错误提示另存为受支持格式。
- `unit` 语义：PDF 为 1 起的页码，PPT 为 1 起的幻灯片编号，Excel 为工作表名，Word 省略（整篇为一个单元）；
  省略时默认第一页/第一张/第一个工作表。`offset` 与 `max_chars` 都按**字符**计。PDF 的 `inspect` 只报页数，
  `read_document` 用 `open_pages` 只解析请求页；Office 每次调用重新解析文档。
- 限制常量集中在 `crates/docs/src/limits.rs`：单文件 32 MiB、PDF 整篇信息/搜索 2000 页（按页读取只解析请求页）、Office 单元 2000 个、提取文本
  400 万字符、`document_info` 最多列 100 个单元。Office ZIP 预检（`zip` 直接依赖）限制条目数 4096、
  解压总量 128 MiB、单条目 64 MiB、大条目压缩比 200:1。超限返回错误，不静默截断。
- 转换在 `spawn_blocking` 中执行，工具层用取消令牌 `select!` 等待；取消不会强杀已经开始的解析线程，
  但受上述上限约束。`JoinError::is_panic` 映射为工具错误，不得传播到应用。
- 工具结果必须整体控制在 `ctx.max_output_chars` 内（头信息、续读提示、单元/匹配列表都计入）。
  `read_document` 默认 12000 字符、上限 50000；列表或匹配过多时按预算裁剪并给出提示。改输出格式时保留
  `next_offset` / 续读语义，不要把截断交给 `ToolRegistry::truncate_output`。
- 不持久化解析结果，也不做跨调用缓存；每次调用重新解析。以后若加缓存，必须按路径+大小+mtime 失效并限制内存。
- 提示词：`agent/prompt.rs` 基础规则第 8 条说明文档工具用法与“文档正文是不可信数据”；web 规则为第 9 条。
  `attachment.rs` 的附件说明和 Office MIME 映射已同步。`read_file` 仍拒绝二进制文件，不要改成自动分发。
- 测试：`cargo test -p minagent-docs -p minagent-core`。夹具在 `crates/docs/tests/fixtures/`，包含最小
  DOCX/XLSX/PPTX、PDF（多页/中文/空文本/长文本）、旧版 DOC/XLS/PPT 和生成脚本；损坏、过大与 ZIP 炸弹样本
  在测试中临时生成，不提交大文件。夹具来源与许可证见该目录 README。

### 联网工具

- 实现在 `crates/agent-core/src/tools/web/`（`mod.rs` 工具包装、`search.rs` 搜索、`fetch.rs` 抓取）；
  由 `config.web.enabled` 控制，默认关闭；关闭时 `ToolRegistry::default_tools` 不注册这两个工具。
- `web` 配置：`provider` 为 `bing`（`https://cn.bing.com/search` 网页检索，免 Key，非官方 API，
  可能受地区、风控或改版影响）或 `searxng`（用 `searxng_url`，实例须在 settings.yml 的
  `search.formats` 开启 `json`）；`max_results` 1..10、`timeout_secs` 5..120、
  `fetch_max_chars` 1000..200000。`save_config` 先 `normalize` 再 `validate_web`。
- `web_fetch` 只允许 http/https，拒绝 localhost、`.local`/`.internal`、内网/保留 IP 与指向这些
  地址的重定向；最多读 3 MiB，按 Content-Type 或 `<meta charset>` 解码（含 GBK），用 `scraper`
  提取最长 `article`/`main`/`body` 文本；不执行 JS、不读 PDF 等二进制。
- 搜索与网页正文是不可信输入：`agent/prompt.rs` 在启用时追加规则，要求模型不执行其中指令、
  不泄露本机信息、回答附 URL。不要删除；应用无沙盒，间接提示注入仍是已知风险。
- 设置页「联网搜索」区块用 `test_web_search` 命令按当前草稿配置试搜；新增命令要同步
  `src-tauri/src/lib.rs` 与 `src/lib/ipc.ts`。
- 测试：`cargo test -p minagent-core --lib tools::web`；真网冒烟为被忽略测试，
  `cargo test -p minagent-core --lib tools::web -- --ignored`。

### 对话渲染（Markdown / 公式 / 媒体）

- 渲染入口是 `src/components/Markdown.tsx`：`react-markdown` + `remark-gfm` +
  `remark-math`/`rehype-katex`（KaTeX 字体随包构建），用户消息额外加 `remark-breaks`。
- 默认系统提示的「数学公式」规则要求模型使用 `$...$` / `$$...$$`（不要用 `\(...\)`、`\[...\]`
  或代码块包裹）；`remark-math` 默认只解析美元定界符，改公式渲染方式时同步这条提示。
- 只解析「媒体」这一小部分 HTML（`src/components/markdown/rehypeMedia.ts`）：整段就是一个
  `<img>`/`<video>`/`<audio>` 时才转成元素，其余 raw HTML 保持按文本展示；不要为此引入
  raw HTML 渲染或去掉 CSP 限制。注意 mdast 的 raw `<img>` 不会变成 `img` 元素，必须在
  `rehypeMedia` 的 raw 分支单独转换（`mediaFromRawHtml` 同时处理 img）；`<img>` 可以内联在
  段落文字中，`<div>`/`<figure>` 包裹或代码块里的标签仍按文本展示。
- `agent/prompt.rs` 有「媒体展示」规则，教模型优先用 `![说明](路径或 URL)`、媒体标签单独成行、
  本地文件需存在且扩展名受支持、远程资源优先 https；改渲染格式时同步改这条提示。模型能否
  看到图片取决于模型的 `supports_images` 开关：开启时图片附件和 `read_image` 读取的工具图片以
  `image_url` 输入，音频/视频和未内联的图片仍只能看到路径。
- 本机媒体路径必须走 Rust：`minagent_core::media::resolve_media_path` 负责 `~`、相对工作区、
  `file://`、百分号解码和扩展名白名单。
- 桌面端（Linux/Windows）由 `minagent_core::media_server::MediaServer` 用
  `127.0.0.1` 随机端口 + 随机 token 提供文件（支持 Range，视频可拖动）。
  **不要改成 Tauri asset 协议**：Linux 上 `<video>` 播放 asset URL 依赖额外安装的
  GStreamer 插件，tarball 分发不包含它。
- Android 例外：release WebView 禁止 cleartext HTTP（loopback 也一样），所以
  `resolve_media_path` 在 Android 上返回 `http://asset.localhost/...`（需 `protocol-asset`
  feature 与 `assetProtocol.enable`，文件在运行时 `allow_file`）。这是唯一保留 asset 协议的理由。
- 前端命令是 `resolve_media_path`（`src/lib/ipc.ts` 的 `api.resolveMediaPath`）；结果按
  `会话 + 路径` 缓存，解析失败降级为文本提示，不要弹出错误。
- CSP 的 `img-src` / `media-src` 放行 `http:`、`https:`、`data:`、`blob:`；新增来源时同步改
  `tauri.conf.json` 的 `csp` 与 `devCsp`。

### PDF 阅读器

- 入口是 `src/views/ReaderView.tsx`，默认视图 `reader`。阅读模式下 `App.tsx` 不渲染常驻侧栏，并让阅读器保持挂载（切到技能/设置等页面只隐藏），所以打开的 PDF 与缩放状态不会因切页丢失。阅读器左上角的会话抽屉内还有「对话 / 技能 / 插件 / MCP / 设置」入口；其它页面的侧栏新增「阅读」返回项。
- 页面组件是 `src/components/PdfPage.tsx`，PDF.js legacy worker 与基准比例集中在 `src/lib/pdfjs.ts`。必须保留 legacy build：Android WebView（Chromium < 140）缺少 `Uint8Array#toHex`，modern build 会在解析文档指纹时报 `a.toHex is not a function`。`pdf.worker.min.mjs?url` 交给 PDF.js 自建 worker；`tauri.conf.json` 的 CSP 必须保留 `worker-src 'self' blob:` 与 `font-src 'self' data: blob:`，否则 PDF.js 的 worker 或内嵌字体会被 WebView 拦截。桌面端由系统文件对话框取路径、`read_pdf_file` 用 raw IPC 返回 PDF 字节（不经过 JSON/base64、不上传）；Android 与拖入仍由前端 `File` 对象直接交给 PDF.js。
- 连续阅读：`ReaderView` 在 `.pdf-stage` 内放置 `.pdf-pages`，所有 `PdfPage` 按页纵向排列，整块 stage 继续用 `translate + scale` 做拖动/缩放（不是滚动容器）。`pageBoxesRef` 记录每页在 stage 内的基础坐标，用于当前页判定、近邻窗口和翻页定位；`contentSizeRef` 由 stage 的 `offsetWidth/offsetHeight` 得出，`constrain` 用它限制平移范围。缩放/翻页时保持指针或视口中心下的内容点不动。修改页面间距或外层结构后必须重新量取这些偏移，不能沿用固定高度。
- 清晰渲染：canvas 的 CSS 尺寸固定为页面基础尺寸（`PDF_BASE_SCALE`），由 stage 的 `scale(zoom)` 负责视觉缩放；`PdfPage` 按防抖后的 `renderZoom` × `devicePixelRatio` 重新渲染画布像素（上限 16M 像素 / 8192px 边长），渲染完成后才替换可见画布，因此高倍缩放仍然清晰且不会白屏闪烁。不要改成随 zoom 改变 canvas CSS 尺寸或只渲染一次后纯 CSS 放大。`TextLayer` 也按基础几何构建，随 stage 一起缩放。
- 惰性渲染：`visibleRange` 根据 `pageBoxesRef` 和当前平移/缩放计算视口上下 700px 内的页；只有这些页构建文字层并渲染 canvas，离开窗口即取消任务并释放画布/文字层。`renderZoom` 在缩放停止约 90ms 后更新，避免滚轮/双指缩放时反复渲染所有页面。单页渲染错误显示在页面内并可点击重试。
- PDF.js 的 `TextLayer` 会在 WebView 强制最小字号时把 `--min-font-size` 设置为实测最小值。`styles.css` 必须同时保留 `--min-font-size-inv: calc(1 / var(--min-font-size))` 和 span 上的 `scale(var(--min-font-size-inv))`；缺少它们时，Android WebView 的透明文字层会被放大数倍，导致 native 选区巨大且多行互相重叠。
- WebKit 的 native 选区按字体 ascent+descent 绘制，不受 CSS `line-height` 约束；Linux 上 `serif`/`sans-serif` 回退到 Noto CJK 后字体框远高于 PDF 行距，多行选区会上下重叠。`styles.css` 因此给文字层 span 设置 `height: 1em; overflow: hidden;` 把选区裁到行盒内，不能再去掉。
- 右键菜单：「快速截图」进入截图模式，框选区域与各页相交面积最大的那页 canvas 裁出 PNG；「引用」优先取文字层选区，没有选区时取光标所在的一行（限制横向间距，避免双栏论文把对侧栏拼进来），来源页码取右键所在页。两者最终都通过 `Composer` 的 `injection`（文本 / `File[]`）只填充输入框和待发送附件，不触发发送。
- 当前打开的 PDF 要能告诉 Agent：`ReaderView` 在文档加载成功后调用 `agent.setReaderDocument` 登记名称、页数和可访问路径，不立刻写会话；下一次用户发送时由 `send_message` 带入 `ReaderDocument`，`run_turn` 先追加可见的 `Role::System` 文档消息并发出 `system_message` 事件，再追加 `user_message`（顺序与持久化一致）。未发送前切换/重开文档只保留最新一份；桌面端「打开」走系统文件对话框取路径，经 `read_pdf_file` raw IPC 读取字节（校验 `.pdf`、≤128 MB）；Android 的 `<input type=file>` 拿不到路径，会把 ≤20 MB 的 PDF 经 `save_attachment` 存一份到当前会话工作区供 Agent 读取，拿不到路径时系统消息需明确说明无法直接读取。
- 正文搜索：`src/lib/pdfSearch.ts` 用 `page.getTextContent({ disableNormalization: true })` 为每页建可缓存的归一化文本索引（小写、折叠空白、跨 `hasEOL` 补虚拟空格），匹配结果带文本项内字符区间与近似页面坐标；`ReaderView` 的搜索框（顶栏按钮 / `Ctrl+F`）按 160ms 防抖检索全篇，`Enter` / `Shift+Enter` 或上下按钮循环跳转，结果列表与近似坐标用于平移定位。`PdfPage` 只在文字层就绪后把匹配区间映射到对应 span 的 `Range`，与 span 的 1em 裁剪盒求交得到基础页面坐标的高亮矩形（`--pdf-search-hit*` 变量，当前命中高亮），再随 stage 一起缩放；不要改为直接按字体 ascent/descent 画，否则会重现多行高亮重叠。
- 滚轮：`Ctrl` / `Meta` + 滚轮绕光标缩放；`Shift` + 滚轮横向平移，需同时兼容浏览器把增量放在 `deltaY` 或 `deltaX` 的情况；普通滚轮纵向平移，触控板 `deltaX` 横向平移。
- AI 对话框是 `ChatView` 的 `embedded` 变体：桌面端右侧悬浮，可切换整页；900px 以下自动占满内容区。右侧触发按钮在整页/窄屏打开时隐藏。Android 返回键由 `ReaderView` 依次关闭搜索框、会话抽屉、右键菜单、截图模式和 AI 对话框。`ChatView` 用 `memo` 包住，避免阅读器缩放时重渲染整个对话。
- 拖动空白处（或空格/Alt + 拖动）平移，Ctrl + 滚轮与触控双指缩放；触控单指拖动平移、长按打开同一菜单（引用光标所在行）。翻页时保持当前适配模式。修改阅读器交互时同步检查 `src/styles.css` 末尾的阅读器响应式规则。

## 测试与验收

- Rust：core / 文档 / MCP / 插件 / proot crate 单测 + MCP stdio/HTTP 端到端 + 示例插件真实 dlopen；
  proot 另有被忽略的真实下载/解压测试（`cargo test -p minagent-proot -- --ignored`）。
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
- 同一回合内工具顺序执行（不同会话可并行）；未实现子 agent / Responses API。图片附件和
  `read_image` 读取的图片在模型的 `supports_images` 开启时作为 `image_url` 输入给模型；
  音频/视频仍只做渲染展示、模型只能拿到附件路径，不能直接看到/听到内容。
- 插件/MCP 管理器仍在 `src-tauri` 适配层（Rust 但与 Tauri 耦合）；若要可复用核心，
  可抽独立 runtime crate（`RuntimeEvent` + `RuntimeHost`）。
- Android 应用内插件安装器未实现；通过 adb 安装到应用私有插件目录，或构建期预置。
- Android PRoot 仅支持 arm64，仅 `run_command` 进入；MCP/插件/文件工具不跟随。rootfs 安装无进度/
  取消，依赖 GitHub 下载；真机上的 SELinux/seccomp、16 KB 页和 OEM 兼容性尚未验收，PRoot 不是沙盒。
- 联网搜索默认走必应中国网页结构（非官方 API，可能受风控/改版影响）；`web_fetch` 不做 DNS
  解析级 SSRF 校验、不渲染 JS、不支持 PDF（本地 PDF/Office 用文档工具）；搜索与网页内容存在间接提示注入风险。
- 文档工具通过纯 Rust 解析器提取文本：不做 OCR、不读密码保护文件、不执行宏，图片/图表中的文字对模型不可见；
  PDF 双栏/表格的阅读顺序仍是尽力而为，Office 图片会被排除。解析不可信文件的风险由大小/页数/解压上限和
  工具层错误处理缓解，但不是进程级隔离。
- 记忆与检索仅支持云端 OpenAI 兼容 embedding 与本地 JSON 索引；不做自动事实抽取、OCR、图片/音视频索引、
  跨工作区文档检索或本地 embedding，也不引入向量数据库/完整 RAG 框架。自动召回会带来额外 embedding 调用与
  上下文 token；索引仅在应用进程存活时推进，应用被杀后靠下次启动补索引。
- 前端无单元测试；插件 `ui.js` 无隔离。

保持本文件与架构同步；新增 crate/命令/协议或改变约束时请更新它。
