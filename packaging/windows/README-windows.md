# MinAgent Windows (x86_64) 便携版

- 运行 `minagent.exe`。
- 需要 Windows 10/11 x64 与 Microsoft Edge WebView2 Runtime（Windows 11 通常自带；缺失时可安装微软官方 Evergreen Runtime，或使用 NSIS 安装包自动处理）。
- 当前为未签名构建，Windows 可能提示 SmartScreen 警告；开启智能应用控制（SAC）的系统需代码签名或临时关闭 SAC 才能运行。
- Android PRoot 环境不支持 Windows；shell 工具使用 `cmd /C`。
- 便携包不需要安装程序，但配置、会话和插件仍保存在系统的应用数据目录，不会跟随 `minagent.exe` 所在文件夹移动。
- 安装包与便携包文件名包含构建版本号；应用内「设置 → 应用信息」显示的版本与构建 tag/commit 一致。
