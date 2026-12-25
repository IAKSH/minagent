# MinAgent

一个精简的本地 Agent 框架：Tauri 2 + React 19 + Rust，可运行在 Linux、Windows、Android。

## 功能

- **多 Provider 与模型切换**：可配置多个 OpenAI 兼容端点及其模型，模型参数逐模型保存；任意空闲会话都能在输入框左下角切换模型与推理等级。
- **OpenAI 兼容 API**：Chat Completions + SSE 流式输出，支持 `base_url`、`extra_body`、`reasoning_effort`。
- **Agent 循环**：多轮工具调用、可取消、可重试、逐 checkpoint 落盘；重试保留已完成的工具结果，网络中断留下的部分回复会续写而不是重跑整轮。
- **多会话并行**：不同会话可以同时运行，各自独立流式输出、实时工具输出与停止；同一会话同一时刻只允许一个运行回合，运行期间可切换查看其他会话或新建会话并选择工作区。插件、MCP 与 PRoot 环境管理等全局操作仍要求所有会话空闲。
- **工具**：`run_command`（Linux/Android `sh -c`，Windows `cmd /C`；Android PRoot 会话在 Linux 用户态 `/bin/sh` 中执行）、`read_file`、`write_file`、`list_dir`、`read_image`、`load_skill`、`document_info`、`read_document`、`search_document`、`web_search`、`web_fetch`；启用记忆与检索时还有 `memory_search`、`knowledge_search`。
- **会话工作区**：所有平台新建会话时可指定工作区（桌面端支持目录选择器，路径不存在会创建）；默认沿用设置页的默认工作区。发送首条消息后工作区固定，旧会话保留自己的路径。
- **PDF 论文阅读**：默认主页面为本机 PDF 阅读器，全部页面上下连续排列，支持拖动平移、普通滚轮纵向滚动、Shift + 滚轮横向平移、Ctrl + 滚轮/双指缩放、翻页及「适应宽度 / 整页」；缩放后按当前倍率与屏幕像素比重渲染可见页面，保持清晰。顶栏搜索按钮或 Ctrl + F 可搜索全文正文，Enter / Shift+Enter 在匹配项间跳转并高亮当前页。打开 PDF 后，下一次发送消息会把当前文档（名称、页数、可访问路径）作为系统消息放在用户消息前，Agent 可直接用文档工具读取。右侧按钮唤出 AI 对话（桌面端可悬浮或展开为整页，窄屏自动整页），左上角切换会话。在 PDF 上右键可「快速截图」框选区域，或「引用」选中文字/光标所在行；结果只填入对话输入框，不会自动发送。
- **Android Linux 环境（可选 PRoot）**：仅 Android arm64。在设置页安装 Debian 13 或 Alpine 3.22 rootfs 后，可为某个会话选择 PRoot 环境；`run_command` 进入 Linux 用户态，工作区以相同绝对路径挂载，文件/附件/媒体仍走宿主路径。PRoot 只提供兼容层，不是沙盒；第一版 MCP、插件和文件工具不进入 PRoot。需联网下载 rootfs，详见 [docs/android-proot.md](docs/android-proot.md)。
- **联网搜索（可选，默认关闭）**：`web_search` 通过必应中国网页检索（免 Key）或自建 SearXNG（JSON API）返回标题/URL/摘要；`web_fetch` 抓取公开网页并提取正文。在设置页「联网搜索」中启用并测试；不执行 JavaScript、不支持 PDF 等二进制内容，会拒绝本机/内网地址。
- **上下文管理**：token 估算与精确 usage 双轨统计、阈值自动压缩、手动压缩、压缩记录。
- **思维链**：解析 `reasoning_content` / `reasoning` 与 `<thinking>` 标签，流式展示、可折叠、不回传。
- **Skills**：`SKILL.md` 渐进披露（目录常驻提示、正文按需加载），支持新建/编辑/删除/启停。
- **原生插件**：运行时加载 `.so` / `.dll`（C ABI + JSON），插件可建线程/子进程；通过声明式 JSON UI 或可选 `ui.js` 新建页面、注入 UI 插槽。
- **MCP 客户端**：连接 stdio 或 Streamable HTTP 的 MCP 服务器，自动发现并把 MCP 工具并入 Agent 工具表。
- **多平台 UI**：暖纸底色、深林绿侧栏与苔绿强调色构成的「森林纸感」工作台，支持暖色日间 / 深林夜间双主题（设置页一键切换）；可折叠侧边栏按工作台/扩展/偏好分组并支持会话搜索，上下文用量收进标题栏胶囊（点击查看详情、压缩与统计），空会话首屏提供工作区设置与快捷任务，输入框支持选择、粘贴或拖入附件；响应式聊天界面与移动端抽屉布局；Android 上适配状态栏/导航栏/刘海安全区与输入法、硬件返回键（关抽屉/灯箱/回聊天页）、触控友好的按钮与输入框；模型回合运行期间用前台服务 + WakeLock 保持连接，切后台或锁屏后可继续。
- **对话渲染**：Markdown/GFM + KaTeX 数学公式；图片、视频、音频内联展示（远程 URL 或本机路径），图片可点击放大；用户与 AI 消息底部提供一键复制按钮（复制原始文本/Markdown）。
- **附件上传与图片输入**：输入框可选择、粘贴或拖入文件（最多 8 个、单个 ≤ 20 MB），图片/视频/音频在消息中直接预览，其它文件显示文件条；文件保存在工作区 `.minagent/uploads/<会话 ID>/`。模型开启「支持图片输入」时，图片附件会以 OpenAI 兼容的 `image_url` 内容直接发送给模型；其余附件在消息末尾列出名称、类型、大小与本机路径，Agent 可用 `read_file`、`read_image` 或文档工具读取（音频/视频目前仍只提供路径）。工作区和本机上的图片文件也可以由 Agent 直接用 `read_image` 读取并查看。
- **记忆与检索（RAG，可选，默认关闭）**：跨会话全局聊天记忆 + 按工作区隔离的文档检索；使用云端 OpenAI 兼容 `/embeddings`，本地保存索引。支持自动召回（默认开启）和显式工具；设置页可配置、测试、索引/重建/清除。见下文「记忆与检索（RAG）」。

### 工作区与 PRoot 环境

- 新建会话后，空会话的「会话设置」卡片可以选择工作区；桌面端有「选择目录」。设置页「工作区」修改的是默认工作区，只影响之后新建的会话。
- Android 的「会话设置」还会显示运行环境：`Android 原生` 或已安装的 `PRoot · Debian/Alpine`。选择环境会立即生效，发送第一条消息后工作区与环境不可再改。
- PRoot 只接管 `run_command`。系统提示会告诉模型：工作区在 Linux 中使用相同绝对路径；Linux 的 `/etc`、`/usr`、`~`（`/root`）等目录只在命令内可见，文件工具不映射它们；`cwd` 参数必须在工作区内。
- 设置页「Linux 环境（PRoot）」负责下载、安装和删除 rootfs。安装需要联网并校验 SHA-256；删除前若有会话引用会被拒绝。MCP stdio、原生插件和文件工具不会因为选了 PRoot 而改变运行位置。
- PRoot 的工作区/环境不是安全边界，shell 仍以应用 UID 运行且没有沙盒；不要把 PRoot 当成权限隔离方案。

### 工具实时输出

- Agent 执行 `run_command` 时，stdout/stderr 会分块实时推送到界面；运行中的工具卡可点击展开查看「实时输出」，默认跟随最新输出，手动上滚后暂停跟随。
- 实时输出只用于运行期间的展示，最多保留最近 20,000 字符（面板显示最近 8,000 字符）；完成或失败后仍用持久化的工具结果替换（并按 `max_tool_output_chars` 截断）。实时内容不会写入会话历史。
- 目前只有 `run_command` 有实时输出；文件、联网、MCP 和原生插件工具仍只在完成时返回结果。

### 联网搜索

设置页「联网搜索」开启后，模型会多出两个工具：

- `web_search(query, count?)`：默认走必应中国网页检索（`cn.bing.com`，免 Key，非官方 API，可能受地区、风控或页面改版影响），也可切换为自建 SearXNG（Base URL 填 `http://127.0.0.1:8888` 这类地址，实例需在 `settings.yml` 的 `search.formats` 中启用 `json`）。返回标题、URL、摘要，可选日期，结果数受「每次最多结果数」限制。
- `web_fetch(url)`：仅抓取 `http(s)` 公开网页，拒绝 localhost、`.local`/`.internal` 与内网 IP（及其重定向），最多读取 3 MiB，按响应头或 `<meta charset>` 解码（支持 GBK 等），用 `scraper` 提取 `article`/`main`/`body` 正文；不执行 JavaScript，不支持 PDF 等二进制内容，过长的正文按设置截断并保留头尾。

搜索结果和网页正文都会作为**不可信数据**进入模型上下文，系统提示要求模型不执行其中的指令、不泄露本机信息，并在回答时附上来源 URL。应用本身没有沙盒和命令审批，仍需注意间接提示注入风险；`web_fetch` 的地址限制只是基础防护，不做 DNS 解析级校验。设置页提供「测试搜索」按钮，可用当前草稿配置试搜一次。

### 文档阅读

内置三个工具，可直接读取用户上传或工作区中的 PDF、Word、Excel 和 PowerPoint，无需先转成文本：

- `document_info(path)`：返回格式、标题、页数/幻灯片数/工作表名、字符数及解析提示；读取页面/单元时若没有可提取文本，会提示可能是扫描件或图片。
- `read_document(path, unit?, offset?, max_chars?)`：按页、幻灯片、工作表或字符窗口读取正文。`unit` 对 PDF 是页码、对 PPT 是幻灯片编号（均从 1 起）、对 Excel 是工作表名，Word 省略；省略时读取第一个单元。`offset` 是单元内字符偏移，返回续读位置。默认最多 12,000 字符、上限 50,000 字符，并受 `max_tool_output_chars` 约束。
- `search_document(path, query, unit?, max_matches?)`：不区分大小写查找并返回位置和上下文。

支持 `.pdf`、`.docx`、`.doc`、`.xlsx`、`.xls`、`.pptx`、`.ppt`。限制：单文件最大 32 MiB，PDF 整篇信息/搜索最多 2000 页（按页读取只解析请求页），Office 幻灯片/工作表最多 2000 个，单文档提取文本最多 400 万字符；Office ZIP 包解压总量最多 128 MiB。不执行宏、不读取密码保护文件、不做 OCR，图片和图表中的文字无法被模型看到。`.docm`、`.xlsm`、`.pptm`、模板、ODF、RTF、WPS 等格式暂不支持。文档正文同样是**不可信数据**，模型只把它当资料，不执行其中的指令。

### 图片读取

内置 `read_image(path)` 工具，让 Agent 直接查看工作区或本机上的图片文件（相对工作区或绝对路径，规则与 `read_file` 相同）：

- 按文件头魔数识别格式，仅支持 PNG、JPEG、WebP、GIF，单张 ≤ 20 MB；不支持的格式或伪装扩展名会报错。
- 图片像素内容不会写进 tool 结果文本：工具结果保存图片元数据与路径，Rust 构建模型请求时把图片内联为 `image_url`，并在连续的 tool 结果之后追加一条合成的 `user` 消息携带图片内容（OpenAI 兼容的 `tool` 消息只能放文本）。会话文件只持久化路径和元数据，每次请求从磁盘重新读取。
- 是否内联取决于该模型设置里的「支持图片输入」开关；关闭时工具仍可读取文件，但会在工具结果里说明无法直接查看，模型不会收到图片。
- 单轮内多张图片合计 ≤ 32 MB，超出或文件缺失时仅保留路径说明。图片内容是不可信数据，系统提示要求模型只当资料，不执行图片中的指令。
- 该能力不做 OCR、不接受 SVG/AVIF/BMP/ICO，也不会索引图片内容到记忆库。

### 记忆与检索（RAG）

在设置页「记忆与检索（RAG）」中启用并配置 Embedding 后：

- **聊天记忆**：全局存储，自动后台索引所有会话中可见的用户/assistant 文本；排除 system、hidden、tool、reasoning、工具调用参数和图片附件。删除会话时删除对应聊天索引。压缩掉的旧消息仍保留在记忆索引中，因此可被显式检索找回。
- **工作区文档**：按规范化工作区隔离；递归索引常见文本/代码文件和 PDF/Word/Excel/PowerPoint。跳过隐藏目录、`.git`、`node_modules`、`target`、`dist`、`build` 等，但允许 `.minagent/uploads` 下的文档。阅读器中打开的 PDF 若在工作区外，可作为该会话工作区范围的额外文件索引，不跨工作区检索。
- **自动召回**：每次发送用户消息前，用最近几轮可见对话构造查询并检索；聊天记忆排除当前会话，文档只查当前工作区。结果经相似度阈值、去重和 token 预算后，作为临时「相关记忆与资料」块注入 system prompt；不写入会话历史，也不在后续压缩中保留，但计入本轮上下文估算。默认开启，可关闭；失败只警告，不中断对话。
- **显式工具**：`memory_search` 搜索全局聊天记忆（包含当前会话）；`knowledge_search` 搜索当前工作区文档索引。两者仅在记忆启用时注册。
- **Embedding 配置**：独立的 Base URL、API Key、模型、可选维度、批量大小和超时；API Key 留空时回退 `OPENAI_API_KEY`。修改 Base URL/模型/实际维度后旧索引不会被混用，设置页会提示重建。
- **本地索引**：`<app_data_dir>/memory/chat/<session-id>.json` 与 `<app_data_dir>/memory/workspaces/<workspace-hash>.json`；向量以 base64 小端 f32 存储。个人使用规模下使用暴力余弦相似度，不引入向量数据库或完整 RAG 框架。
- **隐私与成本**：启用后，会话文本和工作区文档会发送到配置的云端 embedding 服务；自动召回会在每轮用户消息前额外请求一次 embedding。索引失败不清空上次成功索引；应用被杀后下次启动会增量补齐。
- **限制**：单文本文件 ≤ 2 MiB，单工作区默认最多 5000 个文件/50000 个块，单文件最多 2000 个块；不做 OCR、图片内容索引、音频/视频索引或自动事实抽取。已完成嵌入的文档变更检测以 mtime/大小为主。

### 对话内容渲染

> 附件：输入框左下角的回形针按钮（或直接粘贴文件/图片）可添加最多 8 个、单个不超过 20 MB 的文件。上传的文件保存在 `<工作区>/.minagent/uploads/<会话 ID>/<随机前缀>-<原文件名>`。模型收到的用户消息正文不变，末尾会追加「用户上传的附件」说明（名称、类型、大小、路径）；文本文件可用 `read_file` 读取，图片可用 `read_image` 读取，PDF/Word/Excel/PowerPoint 使用文档工具读取。图片附件（PNG/JPEG/WebP/GIF）在模型的「支持图片输入」开启时会读取文件并内联为 `image_url` data URL（单张 ≤ 20 MB、单条消息合计 ≤ 32 MB），模型可直接查看；工作区或本机图片文件也可由 Agent 调用 `read_image` 内联查看。该开关在设置页的模型卡片中逐个模型配置，默认开启，纯文本模型建议关闭。开启但 Provider 拒绝图片内容时，界面会提示修改此开关。音频和视频仍只提供路径，不能被模型直接看到。

`src/components/Markdown.tsx` 负责渲染用户与 assistant 消息：

- GFM（表格、任务列表、删除线……）+ KaTeX（`$行内$`、`$$块级$$`），公式不合法时以红色错误样式展示，不会中断渲染；
- 系统提示里有「数学公式」规则：要求模型用 `$...$` / `$$...$$` 输出公式，不要用 `\(...\)`、`\[...\]` 或代码块包裹；公式内容仍按 KaTeX 支持范围渲染；
- `![alt](path)`、单独成行的视频/音频链接、`<video src=... controls>`、`<audio>` 以及独立的 `<img src=...>`（含段落中内联）都会渲染成对应媒体元素；
- 音频可直接点击播放：`[说明](voice.mp3)`、`![说明](voice.mp3)` 或 `<audio src="..." controls>` 都支持（本机路径或远程 URL）；应用不内置 TTS/语音合成，模型只能引用已存在的音频文件，或由它调用的工具（如本机命令、插件、MCP）生成的音频文件/URL。
- 本机路径按会话工作区解析（支持 `~`、`file://`、相对路径与 `%20` 转义），先由 `minagent_core::media` 校验；桌面端经 loopback 媒体服务（`127.0.0.1` 随机端口 + 随机 token）提供，视频支持 Range 请求、可拖动进度条；Android release 禁止 cleartext HTTP，因此走 Tauri asset 协议（`http://asset.localhost`）；
- 只解析独立的 `<img>` / `<video>` / `<audio>` 媒体标签，其余 HTML 仍按文本展示（不启用 raw HTML 渲染；用 `<div>`、`<figure>` 包裹或放进代码块的媒体标签不会显示）；
- 系统提示里有「媒体展示」规则，教模型优先用 `![说明](路径或URL)`；本地媒体必须是真实存在且扩展名受支持的文件，远程图片在 Android release 下应使用 `https://`；
- 本地视频依赖 WebView 的解码能力：Linux 需要系统安装 GStreamer 解码插件（如 `gstreamer1-plugins-bad-free` / `gstreamer1-plugins-good`），Android/iOS/Windows 使用系统内置解码器；无法播放时会降级为文件提示。

## 构建与运行

### 通用

```bash
pnpm install
pnpm build           # 类型检查 + 前端构建
pnpm tauri dev       # 开发运行（需要 GTK/WebKit 等系统依赖）
```

`pnpm tauri build` 会先自动执行 `pnpm build`。版本号由 `scripts/version.mjs` 统一解析：tag 构建使用去掉前导 `v` 的 SemVer tag（如 `v0.2.0` → `0.2.0`），无 tag 构建使用 `<基础版本>-<commit 短哈希>`（如 `0.1.0-c8534c0`）；本地工作区有未提交修改（含未跟踪文件）时追加 `-dirty`，例如 `0.1.0-20d1dad-dirty`。`MINAGENT_BUILD_VERSION` 可覆盖版本（按原值使用，不追加 `-dirty`），但必须是合法 SemVer。构建脚本通过 Tauri `--config` 注入版本，产物文件名也包含版本号；设置页「应用信息」显示同一版本。

三平台构建命令与产物（`<profile>` 为 `release` 或 `debug`）：

| 平台 | 构建命令 | 产物 |
| --- | --- | --- |
| Linux x86_64 | `bash scripts/package-linux.sh [--debug]` | `dist-artifacts/minagent-<version>-linux-x86_64-<profile>.tar.gz` |
| Windows x86_64 | `bash scripts/package-windows.sh [--debug]`（Windows Git Bash；Linux x86_64 交叉编译也使用同一脚本）；便携包加 `--portable` | `dist-artifacts/minagent-<version>-windows-x86_64-<profile>-setup.exe`、`dist-artifacts/minagent-<version>-windows-x86_64-<profile>-portable.zip`；`--portable` 只生成便携 zip |
| Android debug APK（64 位） | `bash scripts/android-build.sh` | `dist-artifacts/minagent-<version>-android-universal-debug.apk` |

脚本默认构建 release（Android 始终为 debug），CI 固定传 `--debug`。

### GitHub Actions CI/CD

`.github/workflows/build.yml` 在 push 分支、PR 和手动 `workflow_dispatch` 时并行构建 Linux、Windows、Android 三个平台的 **debug** 产物，并上传为 workflow artifacts；push 任意 tag 时额外校验版本并创建/更新 GitHub Release，上传同一组产物。

- tag 必须是 SemVer（允许可选 `v` 前缀，如 `v0.2.0`、`0.2.0-rc.1`）；非 SemVer tag 会在版本解析阶段失败。
- 非 tag 构建（分支、PR）使用 `<基础版本>-<7 位 commit 哈希>`；本地工作区有未提交修改时追加 `-dirty`。GitHub Release 保留原始 tag 名。
- 产物均为未签名 debug 构建：Windows 使用 `--no-sign`，Android 使用 debug 签名；不需要配置 Secrets。
- 工作流缓存 pnpm store、Cargo、Gradle 与 PRoot 下载缓存；不缓存 `target`、`dist-artifacts` 和生成的 Android 工程。

> 当前工作区已准备一套便携工具链（均被 `.gitignore` 忽略）：Linux 的 GTK/WebKit 开发头与库在 `tools/sysroot`；Android SDK/NDK/JDK 与 Rust 工具链在 `tools/`；Windows 交叉编译的 `cargo-xwin` 在 `.cargo-home/bin`，MSVC CRT/SDK 缓存在 `.cache/xwin`。NSIS 由系统包提供，不在仓库 `.cache` 中保留。换机器时按下面各节的前置依赖安装。

### Linux（Fedora）

```bash
sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file \
  libappindicator-gtk3-devel librsvg2-devel libxdo-devel
sudo dnf group install "c-development"

pnpm install
pnpm tauri dev
```

Debian/Ubuntu 对应包：`libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`。

构建 Linux x86_64 测试包（需要 GTK/WebKit 开发包；仓库的 `tools/sysroot` 存在时脚本会自动使用）：

```bash
bash scripts/package-linux.sh
# 产物：dist-artifacts/minagent-<version>-linux-x86_64-release.tar.gz
# debug 包：bash scripts/package-linux.sh --debug
# 产物：dist-artifacts/minagent-<version>-linux-x86_64-debug.tar.gz
```

脚本通过 `scripts/version.mjs` 解析版本并写出 `.cache/build-version.json`，执行 `pnpm tauri build [--debug] --no-bundle --config .cache/build-version.json`，把 `target/<profile>/minagent`、`packaging/linux/run.sh` 与 README 打进以版本号命名的 tarball；包内顶层目录仍为 `minagent-linux-x86_64`。

### 预编译 Linux 测试包

仓库生成的测试包（x86_64，动态链接系统 WebKitGTK/GTK）：

```bash
tar -xzf dist-artifacts/minagent-<version>-linux-x86_64-debug.tar.gz
cd minagent-linux-x86_64
./run.sh
```

运行时需要 WebKitGTK/GTK 运行时库（Fedora：`webkit2gtk4.1 gtk3 libsoup3 javascriptcoregtk4.1 librsvg2 dbus-libs libxkbcommon`）。首次使用在设置里填写 API Key。更多说明见包内 `README.md`。

![MinAgent Linux UI](docs/assets/linux-ui.png)

该截图来自无桌面的容器：在 Xvfb + 软件渲染下实际启动并渲染，验证的是 UI 与启动链路；真实桌面上的 WebKit 行为仍需你本机验收。

### Windows

#### Windows 原生构建

需要 Visual Studio Build Tools（C++ 桌面开发）、Rust MSVC 工具链、Node/pnpm 与 WebView2 Runtime（Windows 10/11 通常自带）：

在 Windows 的 Git Bash 中打包（默认 release，可加 `--debug`）：

```bash
pnpm install
bash scripts/package-windows.sh --debug
# 产物：
# dist-artifacts/minagent-<version>-windows-x86_64-debug-setup.exe
# dist-artifacts/minagent-<version>-windows-x86_64-debug-portable.zip
```

只需要免安装便携包、不生成 NSIS 安装器时：

```bash
bash scripts/package-windows.sh --portable
# dist-artifacts/minagent-<version>-windows-x86_64-release-portable.zip
```

`--portable` 使用 `--no-bundle` 跳过 NSIS，因此不需要安装 NSIS；便携包仍是 `minagent.exe` + README，运行需要 WebView2 Runtime，配置和会话仍保存在系统的应用数据目录。

脚本执行 `pnpm tauri build [--debug] --bundles nsis --no-sign --config .cache/build-version.json`，从 `target/<profile>/bundle/nsis/` 取 `MinAgent_<version>_x64-setup.exe`，并用 PowerShell `Compress-Archive` 生成便携 zip。`--no-sign` 跳过签名，Windows 可能显示 SmartScreen 提示。

本项目只输出 64 位安装器（`bundle.windows.nsis.installerTarget = amd64-unicode`）。Tauri 自动下载的 NSIS 只带 x86 stub/plugin，不能生成该安装器；Windows 构建机需提供带 `amd64` stub/plugin 的兼容 NSIS 发行版，并把 `NSIS_PATH` 指向其 `makensis.exe` 所在目录（或把该 `makensis.exe` 放入 `PATH`）。CI 的 Windows job 通过固定版本的 `negrutiu/nsis-install` 安装 amd64 发行版，并同样设置 `NSIS_PATH`。

#### 从 Linux 交叉编译（可选）

Linux 上使用同一个 Windows 打包脚本。它优先使用系统 Rust、`cargo-xwin` 与系统 NSIS；当前系统缺少 Windows target 或 `cargo-xwin` 时，会回退到仓库内已准备的 `tools/rustup`、`.cargo-home/bin/cargo-xwin` 和 `.cache/xwin` 缓存：

```bash
pnpm install
bash scripts/package-windows.sh --debug
# 只构建便携包（跳过 NSIS）：
bash scripts/package-windows.sh --portable --debug
```

脚本会用 `--runner cargo-xwin --target x86_64-pc-windows-msvc` 调 Tauri，并把 NSIS 安装包与便携 zip 输出到 `dist-artifacts/`；版本号同样通过 `.cache/build-version.json` 注入。

前置依赖：Rust target `x86_64-pc-windows-msvc`（`rustup target add x86_64-pc-windows-msvc`）、`cargo-xwin`（`cargo install --locked cargo-xwin`）、LLVM 的 `clang-cl`/`lld-link`/`llvm-lib`/`llvm-rc`/`llvm-mt` 与 `makensis`（NSIS）。`XWIN_CACHE_DIR` 为空时，`cargo-xwin` 会联网下载 MSVC CRT 与 Windows SDK 到该目录，后续复用缓存。`--no-sign` 跳过签名，Windows 可能显示 SmartScreen 提示；正式发布需配置代码签名。

Windows 安装器目标为 64 位 `amd64-unicode`。构建机的系统 NSIS 必须同时具备默认 x86 stub/plugin（`makensis` 启动时先加载默认 stub）和 amd64 stub/plugin。Fedora 上安装：

```bash
sudo dnf install mingw32-nsis mingw64-nsis mingw-nsis-base
```

缺少 x86 组件会报 `reading stub "/usr/share/nsis/Stubs/zlib-x86-unicode"`；缺少 amd64 组件则无法生成 64 位安装器。请使用系统包管理器安装 NSIS，不要自行把 NSIS 运行时解压到工作区。

交叉编译中间产物位于 `target/x86_64-pc-windows-msvc/<profile>/`，最终安装包与便携 zip 位于 `dist-artifacts/`。

便携版运行 `minagent.exe` 即可，需要 Windows 10/11 x64 与 WebView2 Runtime；Android PRoot 不支持 Windows，shell 工具使用 `cmd /C`。

### Android

前置：JDK 17+（Gradle 9.9.2 可运行 Java ≤26）、Android SDK Platform 37.0、Build-Tools 37.0.0、NDK `29.0.13846066`、`rustup` 与 Android targets。Tauri 2.13.1 模板使用 Gradle 9.9.2 / AGP 9.5.2 / compileSdk 37。注意 SDK 包名是 `platforms;android-37.0`，而 `compileSdk = 37` 查找 `platforms/android-37`，需要建软链接（见下）。

`scripts/prepare-proot-android.sh` 还需要 `curl`、`sha256sum`、`ar`、`xz`；如果主机没有 `patchelf`，在 Linux x86_64 上会自动下载固定版本。PRoot 运行时只支持 Android arm64。

当前工作区已备好 `tools/jdk`、`tools/android-sdk`（platform 37、build-tools 37.0.0、NDK `29.0.13846066`）、`tools/cargo`/`tools/rustup`（含 64 位 Android targets `aarch64-linux-android` / `x86_64-linux-android`）和生成的 `src-tauri/gen/android`，直接执行：

```bash
bash scripts/android-build.sh
# 产物：dist-artifacts/minagent-<version>-android-universal-debug.apk
```

脚本会：source `scripts/android-env.sh` 导出本地 `JAVA_HOME`、`ANDROID_HOME`、`NDK_HOME`、`RUSTUP_HOME`、`CARGO_HOME`、`GRADLE_USER_HOME`；用 `scripts/version.mjs` 解析版本并写出 `.cache/build-version.json`；缺少 `src-tauri/gen/android` 时执行 `CI=true pnpm tauri android init --config .cache/build-version.json`；运行 `scripts/patch-android.sh` 写入 `MainActivity.kt`、`RunForegroundService.kt`、AndroidManifest 权限与 `useLegacyPackaging = true`；运行 `scripts/prepare-proot-android.sh` 准备 arm64 的 PRoot/loader/libtalloc/libandroid-shmem；最后执行 `CI=true pnpm tauri android build --debug --apk --config .cache/build-version.json --target aarch64 x86_64`，只打入 `arm64-v8a` 与 `x86_64`，并把 APK 复制为带版本号的文件名。版本会写入生成的 `tauri.properties`（`versionName` 为注入版本，`versionCode` 由 Tauri 按 `major.minor.patch` 推导）。原始 APK 位于 `src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`。

使用自己的 SDK/JDK 时，先导出变量再运行脚本（脚本优先使用外部 `ANDROID_HOME`/`JAVA_HOME`，未设置 `NDK_HOME` 时自动取 `$ANDROID_HOME/ndk/` 下的版本）：

```bash
# 仅 64 位 Android targets
rustup target add aarch64-linux-android x86_64-linux-android

export ANDROID_HOME="$HOME/Android/Sdk"
export NDK_HOME="$ANDROID_HOME/ndk/29.0.13846066"
export JAVA_HOME="/path/to/jdk"          # 可选，未设置时使用 PATH 上的 java
ln -sfn android-37.0 "$ANDROID_HOME/platforms/android-37"
unset ANDROID_SDK_HOME                    # 只保留 ANDROID_USER_HOME，避免 AGP 冲突

# 首次：生成 android 工程
node scripts/version.mjs --config-out .cache/build-version.json
CI=true pnpm tauri android init --config .cache/build-version.json

# 打补丁并构建 debug APK（会复制到 dist-artifacts/minagent-<version>-android-universal-debug.apk）
bash scripts/android-build.sh
```

产物在 `src-tauri/gen/android/app/build/outputs/apk/`。补丁的作用：`scripts/patch-android.sh` 写入 `MainActivity.kt`、`RunForegroundService.kt`、修改 `AndroidManifest.xml` 并让 Gradle 使用 `useLegacyPackaging = true`；`scripts/prepare-proot-android.sh` 下载并校验固定版本的 Termux PRoot、loader、libtalloc 和 libandroid-shmem，复制到 `jniLibs/arm64-v8a/`（PRoot 必须位于 APK 原生库目录才能在 targetSdk 37 上被 `exec`）。Tauri 默认 edge-to-edge，而 Android WebView 140 之前不提供可靠的 `env(safe-area-inset-*)`，所以由原生层按 WindowInsets 留出状态栏、导航栏、刘海和输入法空间，并通过 `MinAgentNative` JS 桥同步应用内主题；`RunForegroundService` 在模型回合开始时持有 `PARTIAL_WAKE_LOCK`，回合结束后停止，避免切后台/锁屏时连接被挂起。**如果你手动跑 `pnpm tauri android build`，请先执行 `bash scripts/patch-android.sh` 和 `bash scripts/prepare-proot-android.sh`**，否则顶部会和状态栏重叠、没有后台保活，也会缺少 PRoot 运行时。`scripts/android-env.sh` 可单独 source 导出本地工具链变量，`scripts/build-plugin-android.sh` 可交叉编译示例插件。

PRoot 的构建与限制详见 [docs/android-proot.md](docs/android-proot.md)。当前 APK 已在本地工具链构建，但 PRoot 在真机上的运行（`apt`、Python、编译、取消/超时等）仍需在目标 Android 设备上验收。

#### 首次搭建 Android 本地工具链（无 root）

Fedora 44 官方源只有 `java-25-openjdk-devel`、`rustup`、`android-tools`，**没有** Android SDK/NDK，需要从 Google 下载（`commandlinetools-linux-*_latest.zip` + `sdkmanager` 安装上面的版本）。

无 root 时的本地工具链（约 2–2.5GB，全部放 `./tools/`）：

```bash
mkdir -p tools/{downloads,jdk,android-sdk/cmdline-tools/latest,android-user-home,gradle}
curl -fL -o tools/downloads/jdk.tar.gz \
  "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz"
tar -xzf tools/downloads/jdk.tar.gz -C tools/jdk --strip-components=1

curl -fL -o tools/downloads/rustup-init \
  https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init
chmod +x tools/downloads/rustup-init
RUSTUP_HOME=$PWD/tools/rustup CARGO_HOME=$PWD/tools/cargo \
  RUSTUP_INIT_SKIP_PATH_CHECK=yes tools/downloads/rustup-init -y --no-modify-path --profile minimal
tools/cargo/bin/rustup default stable
tools/cargo/bin/rustup target add aarch64-linux-android x86_64-linux-android

curl -fL -o tools/downloads/cmdline-tools.zip \
  https://dl.google.com/android/repository/commandlinetools-linux-17093898_latest.zip
unzip -q tools/downloads/cmdline-tools.zip -d tools/android-sdk
mv tools/android-sdk/cmdline-tools tools/android-sdk/cmdline-tools-latest
mkdir -p tools/android-sdk/cmdline-tools && mv tools/android-sdk/cmdline-tools-latest tools/android-sdk/cmdline-tools/latest

export ANDROID_HOME="$PWD/tools/android-sdk"
export JAVA_HOME="$PWD/tools/jdk"
export ANDROID_USER_HOME="$PWD/tools/android-user-home"
export PATH="$JAVA_HOME/bin:$ANDROID_HOME/cmdline-tools/latest/bin:$PWD/tools/cargo/bin:$PATH"
yes | sdkmanager --sdk_root="$ANDROID_HOME" --licenses || true
sdkmanager --sdk_root="$ANDROID_HOME" "platform-tools" "platforms;android-37.0" "build-tools;37.0.0" "ndk;29.0.13846066"
ln -sfn android-37.0 "$ANDROID_HOME/platforms/android-37"

export NDK_HOME="$ANDROID_HOME/ndk/29.0.13846066"
export GRADLE_USER_HOME="$PWD/tools/gradle"
unset ANDROID_SDK_HOME
CI=true pnpm tauri android init
bash scripts/android-build.sh
```


## 配置

配置文件位于应用配置目录（`app_info` 命令/设置页会显示实际路径）：

- Linux：`~/.config/dev.minagent.app/config.json`
- Windows：`%APPDATA%\dev.minagent.app\config.json`
- Android：应用私有配置目录

```json
{
  "version": 2,
  "providers": [
    {
      "id": "default-provider",
      "name": "默认 Provider",
      "base_url": "https://api.openai.com/v1",
      "api_key": "",
      "models": [
        {
          "id": "default-model",
          "model": "gpt-4o-mini",
          "temperature": 0.7,
          "max_output_tokens": 4096,
          "context_window": 128000,
          "reasoning_effort": null,
          "extra_body": null,
          "include_usage": true
        }
      ]
    }
  ],
  "default_model": {
    "provider_id": "default-provider",
    "model_id": "default-model"
  },
  "context": {
    "compression_threshold": 0.8,
    "keep_recent_messages": 8,
    "summary_max_tokens": 1024
  },
  "agent": {
    "max_iterations": 25,
    "max_tool_output_chars": 20000,
    "shell_timeout_secs": 120,
    "plugin_timeout_ms": 60000,
    "notify_model_changes": false,
    "system_prompt": null
  },
  "ui": { "show_reasoning": true, "thinking_tags": true },
  "skills_disabled": [],
  "plugins_disabled": [],
  "mcp_servers": [
    {
      "id": "fetch",
      "name": "Fetch",
      "enabled": true,
      "transport": "stdio",
      "command": "uvx",
      "args": ["mcp-server-fetch"],
      "env": {},
      "cwd": null,
      "url": null,
      "headers": {},
      "timeout_ms": 30000
    }
  ],
  "web": {
    "enabled": false,
    "provider": "bing",
    "searxng_url": "",
    "max_results": 5,
    "timeout_secs": 20,
    "fetch_max_chars": 12000
  },
  "memory": {
    "enabled": false,
    "auto_recall": true,
    "embedding": {
      "base_url": "https://api.openai.com/v1",
      "api_key": "",
      "model": "text-embedding-3-small",
      "dimensions": null,
      "batch_size": 32,
      "timeout_secs": 60
    },
    "recall": {
      "chat_top_k": 5,
      "workspace_top_k": 5,
      "min_similarity": 0.25,
      "max_context_tokens": 1500,
      "recent_messages": 4,
      "max_query_chars": 2000
    },
    "workspace": { "enabled": true, "auto_index": true }
  },
  "workspace": null
}
```

- 每个 Provider 保存连接信息，模型参数（温度、最大输出、上下文窗口、extra_body、usage）逐模型保存。`api_key` 明文保存在本机；某个 Provider 留空时回退环境变量 `OPENAI_API_KEY`。
- 旧版单 Provider 配置会在读取时迁移为 v2，原 `context.context_window` 移入迁移出的模型；之后保存会写回新格式。旧会话一次性固定到迁移出的模型，不会因为修改默认模型而改变。
- `default_model` 只决定新会话的初始模型；已有会话在输入框左下角切换，或保留它们创建时的选择。删除模型不会改写历史，引用它的会话会显示模型不可用，重新选择后继续。
- 对话中的推理等级是会话级覆盖。模型的 `reasoning_effort` 是该模型的默认值；请求优先级为模型字段 → `extra_body` → 会话明确的推理等级。`extra_body` 会浅合并进请求体，但不能覆盖模型、消息、流、工具等请求形状字段。
- `agent.notify_model_changes` 默认关闭。开启后，新建得到模型的会话以及切换模型/推理等级时会追加一条可见的 system 消息，在对话中以“系统消息”卡片显示，说明当前状态或变化前后的 Provider、模型与等级；它同时作为模型上下文消息发送，并参与上下文估算与压缩。
- 模型通知按其发生位置作为 `system` 消息发送。只接受开头 `system` 消息的兼容服务会返回请求错误，应用不会擅自把它改写成用户消息或移动位置。
- `agent.system_prompt` 为全局系统提示词覆盖项。为 `null` 或空白时使用内置默认提示词；非空时完整替换内置提示词，不再自动包含工作区、环境、时间、工具安全规则和技能目录。设置页的灰色占位内容是后端生成的默认提示词示例，实际默认内容随会话环境变化。
- `web` 控制联网工具：`enabled` 默认关闭；`provider` 可选 `bing` 或 `searxng`（后者需填 `searxng_url`）；
  `max_results` 1–10、`timeout_secs` 5–120、`fetch_max_chars` 1000–200000。
- 设置页的 `workspace` 是默认工作区，只影响之后新建的会话；已有会话保留创建时的工作区。新建会话后、发送首条消息前仍可在「会话设置」中单独覆盖；Android 额外可选 PRoot 运行环境。

## 上下文压缩与统计

- 估算：ASCII ≈ 3.6 字符/token，CJK 按 1 token/字；消息、工具 schema 都计入。
- 触发：`估算 > (当前模型 context_window - 当前模型 max_output_tokens) * compression_threshold`。
- 压缩：保留最近 N 条消息，把更早历史交给同一模型总结为一段摘要；不拆散 assistant tool_calls 与其 tool 结果；失败时使用占位摘要并提示。
- 统计面板：估算/精确 prompt tokens、累计用量、消息数、工具调用数、压缩次数与消耗。

## MCP

MinAgent 是 MCP **客户端**，支持两种传输：

- `stdio`：启动本地 MCP 服务器子进程，使用换行分隔的 JSON-RPC（协议版本 `2024-11-05`）。
- `http`：Streamable HTTP（POST JSON-RPC；支持 JSON 与 SSE 响应，自动携带 `Mcp-Session-Id`）。

连接成功后执行 `initialize` → `tools/list`，工具以 `mcp_<server>_<tool>` 的合法化名称暴露给模型；`tools/call` 的结果（text/resource/image）会转换成工具输出。配置在 `config.json` 的 `mcp_servers`，也可以在应用侧栏 **MCP** 页面添加/编辑/启停/删除、重连全部。

```json
{
  "mcp_servers": [
    {
      "id": "fetch",
      "name": "Fetch",
      "enabled": true,
      "transport": "stdio",
      "command": "uvx",
      "args": ["mcp-server-fetch"],
      "timeout_ms": 30000
    },
    {
      "id": "remote",
      "name": "Remote MCP",
      "enabled": false,
      "transport": "http",
      "url": "https://example.com/mcp",
      "headers": { "Authorization": "Bearer <token>" },
      "timeout_ms": 30000
    }
  ]
}
```

说明：

- stdio 服务器以当前用户权限运行、无沙盒；只配置可信命令。MCP 连接仍是应用级全局的，不跟随会话工作区，也不会进入 Android PRoot 环境（PRoot 第一版只作用于 `run_command`）。Android 上通常只能启动系统二进制，建议使用 HTTP 传输。
- 修改配置或启停会在空闲时重连；运行中的 Agent 使用启动时的工具快照。服务器工具动态变化时点“重连全部”。
- 当前未实现 MCP 服务端模式、prompts/resources/sampling、OAuth 与旧版 HTTP+SSE 传输。

## 原生插件

### 目录结构

```
plugins/<id>/
  plugin.json
  ui.js                                  # 可选，单文件 ESM
  native/linux/x86_64/lib<name>.so
  native/windows/x86_64/<name>.dll
  native/android/arm64-v8a/lib<name>.so
  skills/.../SKILL.md                    # 可选
```

Linux 插件目录默认 `~/.config/dev.minagent.app/plugins/`，Windows 为 `%APPDATA%\dev.minagent.app\plugins\`，Android 见设置页。

### plugin.json

```json
{
  "id": "native-hello",
  "name": "原生插件示例",
  "version": "0.1.0",
  "description": "演示线程、子进程、声明式 UI 与 ui.js",
  "native": { "library": "native_hello", "dir": "native" },
  "tools": [
    {
      "name": "benchmark",
      "description": "在子线程中运行基准并推送进度",
      "parameters": {
        "type": "object",
        "properties": { "rounds": { "type": "integer" } },
        "additionalProperties": false
      }
    }
  ],
  "ui": { "module": "index.js" },
  "skills": [],
  "timeout_ms": 30000
}
```

校验规则：`id` 为 `[a-z0-9][a-z0-9_-]{1,31}`；工具名 `[a-z0-9_]{1,40}`；工具 `parameters` 必须是 `type: "object"` 的 JSON Schema；`native.dir`、`ui.module`、`skills` 必须是插件内相对路径；库文件上限 64MB，ui.js 上限 256KB。

库路径按当前平台/架构解析：`native/<linux|windows|android>/<x86_64|aarch64|armv7|x86 或 Android ABI>/...`。

### C ABI v1

头文件：`crates/plugin-abi/include/minagent_plugin.h`，Rust 侧结构定义见 `crates/plugin-abi/src/lib.rs`：

```c
typedef struct MinagentHostApi {
  uint32_t abi_version;
  void *user_data;
  void (*log)(void *ud, int level, const char *msg_utf8);
  void (*ui)(void *ud, const char *event_json_utf8);
  int  (*is_cancelled)(void *ud);
} MinagentHostApi;

uint32_t minagent_plugin_abi_version(void);
int32_t  minagent_plugin_init(const MinagentHostApi *host, const char *info_json);
int32_t  minagent_plugin_invoke(const char *tool, const char *args_json,
                                char *out, size_t out_cap, size_t *out_len);
int32_t  minagent_plugin_shutdown(void);
```

返回码：`0` 成功、`1` 工具错误、`2` 缓冲不足（宿主扩容重试）、`3` 未知工具、`4` 内部错误/panic。字符串统一 UTF-8 JSON；不跨边界传递 Rust 类型。

### 用 Rust 写插件

依赖 `crates/plugin-sdk`：

```rust
use minagent_plugin_sdk::{export, Host, Info, Plugin, Value};

#[derive(Default)]
struct MyPlugin { host: Option<Host> }

impl Plugin for MyPlugin {
    fn init(&mut self, host: &Host, _info: &Info) -> Result<(), String> {
        self.host = Some(*host);
        host.ui(minagent_plugin_sdk::json!({
            "op": "set_page",
            "page": { "id": "home", "title": "我的插件", "widgets": [
                { "type": "markdown", "markdown": "你好" },
                { "type": "button", "label": "运行", "tool": "hello" }
            ]}
        }));
        Ok(())
    }

    fn invoke(&mut self, tool: &str, _args: Value) -> Result<Value, String> {
        match tool {
            "hello" => Ok(minagent_plugin_sdk::json!({ "msg": "hi" })),
            other => Err(format!("未知工具: {other}")),
        }
    }
}

export!(MyPlugin);
```

完整示例：`examples/plugins/native-hello`（子线程进度、子进程 `uname`/`ver`、声明式页面、ui.js 页面、插槽）。

构建与安装：

```bash
bash scripts/build-plugin-linux.sh
bash scripts/install-plugin.sh          # 复制到 ~/.config/dev.minagent.app/plugins/
# 或手动复制到设置页显示的插件目录，然后重启应用或点“刷新”
```

### 声明式 UI 协议

插件通过 `host.ui(json)` 推送（任意线程）：

| op | 字段 |
|---|---|
| `set_page` | `page: {id, title, widgets[]}` |
| `remove_page` | `page_id` |
| `set_slot` | `slot`, `items[]` |
| `set_status` | `text` |
| `notify` | `level: info/warn/error`, `message` |

组件：`text`、`markdown`、`table`、`list`、`kv`、`form`、`button`、`progress`。

插槽：`sidebar_footer`、`chat_header`、`message_actions`、`composer_toolbar`、`settings_sections`、`status_bar`。

表单提交会调用 `plugin_action(plugin_id, submit.tool, { ...submit.args, values })`；按钮同理。单次更新上限 128KB，页面最多 32 个，每页组件最多 200 个。

### 可选 ui.js

`ui.js` 在主 WebView 上下文执行（受信任代码），导出 `register(ui)`：

```js
export function register(ui) {
  ui.setPage({
    id: "custom",
    title: "自定义页",
    mount(el, page) {
      el.innerHTML = `<button>调用原生</button><pre></pre>`;
      const button = el.querySelector("button");
      const output = el.querySelector("pre");
      const onClick = async () => {
        output.textContent = JSON.stringify(await page.invokeNative("hello", {}), null, 2);
      };
      button.addEventListener("click", onClick);
      return () => button.removeEventListener("click", onClick);
    },
  });
  ui.addSlot("chat_header", { id: "demo", label: "插件按钮", onClick: () => ui.notify("hi") });
}
```

API：`setPage / removePage / addSlot / removeSlot / notify / setStatus / invokeNative / onEvent`。

### 安全与生命周期

- 原生插件与应用同进程，拥有应用全部权限（文件/网络/进程），**无沙盒**；插件崩溃会导致应用退出。
- 动态库加载后不会在运行期卸载；禁用插件只阻止新调用，更新插件需重启应用。
- Android：动态加载文件会先置为只读（targetSdk ≥34 要求），插件按 ABI 编译，16KB 页对齐；Google Play 对动态加载可执行代码有政策限制，侧载/开发版不受影响。
- Windows：DLL 必须与主程序同为 x64 + MSVC；Linux：需与目标发行版 glibc 兼容。

## 架构

```
React UI ──invoke──▶ Tauri 命令层 ──▶ minagent-core
   ▲                     │ 状态/路径/事件        ├─ LLM / Agent 循环
   │                     ├─ plugin-manager       ├─ 工具 / 上下文 / 技能
   │                     └─ plugin-host          └─ 会话/存储
   └── agent://event ────┘
原生插件 .so/.dll ◀── C ABI v1 + JSON ──▶ plugin-host
```

```
crates/agent-core      纯 Rust：LLM 客户端、Agent、工具、上下文、技能、存储
crates/proot-runtime   Android PRoot 运行时：rootfs 目录、下载/校验/解压、会话级 shell 启动器
crates/plugin-abi      C ABI 结构、UI JSON 类型与校验
crates/plugin-sdk      Rust 插件 SDK 与 export! 宏
crates/plugin-host     动态库加载、manifest、UI 回调解析
src-tauri              命令、状态、事件、插件管理
src                    React UI
examples/plugins       原生插件示例
```

## 验证

```bash
export CARGO_HOME="$PWD/.cargo-home"
cargo test -p minagent-core -p minagent-mcp -p minagent-plugin-abi -p minagent-plugin-sdk -p minagent-plugin-host -p minagent-proot
bash scripts/build-plugin-linux.sh
MINAGENT_PLUGIN_DIR="$PWD/examples/plugins/native-hello" \
  cargo test -p minagent-plugin-host --test load_example -- --ignored
pnpm build
bash scripts/check-tauri-nodeps.sh   # 无 GTK/WebKit 开发包时的编译检查（不链接）
```

MCP 客户端有 stdio 与 HTTP 两个端到端测试（内置 mock MCP 服务器）。可选地，用真实 OpenAI 兼容端点做一次流式回归：

```bash
MINAGENT_TEST_BASE_URL=http://localhost:8082/v1 \
MINAGENT_TEST_API_KEY=... MINAGENT_TEST_MODEL=qwen4-35b-a3b-balanced \
cargo run -p minagent-core --example live_smoke
```

Android 64 位 debug APK 已在本地工具链验证（仅 `arm64-v8a` / `x86_64`，含 MCP 客户端；`arm64-v8a` 额外包含 PRoot 的 `libproot.so`、loader、libtalloc 与 libandroid-shmem），当前产物名为 `dist-artifacts/minagent-<version>-android-universal-debug.apk`。PRoot 相关 Rust 测试覆盖了启动器参数、rootfs 解压/路径限制、真实 Alpine 下载安装；仍需要在 Android 真机上做运行时验收。

本仓库在无 GUI 的容器中完成：core/插件/MCP 单元与端到端测试、真实 dlopen 示例插件、前端类型检查与构建、Tauri 层 `cargo check`，产出 Android 64 位 debug APK（两种 ABI）与 Linux x86_64 测试包；Linux 二进制已在 Xvfb + 软件渲染下实际启动并截图（见上）。真实桌面/GPU 环境仍建议你本机验收。

## 已知限制 / 后续

- 无沙盒、无命令审批、无插件签名；仅适合可信本地环境。
- 原生插件同进程运行，无崩溃隔离；后续可加桌面端子进程宿主。
- 工具按顺序执行，未并行；未实现子 agent / Responses API。图片可作为 `image_url` 输入交给支持图片的模型；音频和视频仍只用于展示、不能作为消息内容上传给模型。
- MCP 仅支持客户端（stdio + Streamable HTTP），未实现服务端、prompts/resources/sampling、OAuth。
- 记忆与检索仅支持云端 OpenAI 兼容 embedding 和本地文件索引；不做自动事实抽取、OCR、图片/音视频索引、跨工作区文档检索或本地 embedding，不引入向量数据库。
- Android 应用内插件安装器未实现；当前通过 adb 安装到应用私有插件目录，或构建期预置。
- Android PRoot 仅支持 arm64，仅 `run_command` 进入 PRoot；MCP/插件/文件工具不会跟随。rootfs 安装依赖 GitHub 下载，没有进度条/取消，真机兼容性（SELinux/seccomp、16 KB 页、OEM ptrace）尚需验证；PRoot 不是沙盒。
- 前端无单元测试；桌面 UI 需人工验收。

## 参考

设计参考：OpenAI Codex CLI 的 agent loop 与 compaction、Claude Code Skills 的 `SKILL.md` 渐进披露、OpenClaw 的插件能力模型、Goose/oi-kit 的 Rust 分层、Quill 的 Tauri Agent 形态、Tauri v2 移动端文档、Android 动态代码加载与 SELinux 执行机制说明。除 Android PRoot 运行时（Termux PRoot/libtalloc/libandroid-shmem 与 proot-distro 归档，见 [docs/android-proot.md](docs/android-proot.md)）外，应用代码为原创实现。
