# MinAgent Linux 测试包

## 运行

```bash
tar -xzf minagent-*-linux-x86_64-*.tar.gz
cd minagent-linux-x86_64
./minagent
```

压缩包文件名包含构建版本号与 profile（`debug` 或 `release`）；应用内「设置 → 应用信息」显示的版本与构建 tag/commit 一致。

需要桌面会话（X11 或 Wayland）与 WebKitGTK 运行时。Fedora 44 上可安装：

```bash
sudo dnf install webkit2gtk4.1 gtk3 libsoup3 javascriptcoregtk4.1 \
  librsvg2 dbus-libs libxkbcommon
```

Debian/Ubuntu 对应：`libwebkit2gtk-4.1-0 libgtk-3-0 libsoup-3.0-0 libjavascriptcoregtk-4.1-0 librsvg2-2 libdbus-1-3 libxkbcommon0`。

如果遇到 WebKit 渲染/黑屏问题，可尝试：

```bash
WEBKIT_DISABLE_COMPOSITING_MODE=1 ./minagent
```

## 首次使用

1. 打开侧栏 **设置**，填写 OpenAI 兼容的 `Base URL`、`API Key`、模型，保存。
2. 在 **聊天** 里发一条任务，例如“列出当前工作区的文件”。
3. 技能、插件、MCP 分别在侧栏对应页面管理。

数据位置：

- 配置：`~/.config/dev.minagent.app/config.json`
- 会话/工作区：`~/.local/share/dev.minagent.app/`

## 注意

- 这是 debug 签名构建的可执行测试包，不是发行版安装包。
- Agent 的 shell/文件工具与 MCP stdio 子进程以当前用户权限运行，**没有沙盒**；只让它执行可信任务。
- 未内置 API Key；不配置 Key 时无法发起 LLM 请求。
- 二进制动态链接系统 WebKitGTK/GTK；换发行版可能需要对应运行时库。
