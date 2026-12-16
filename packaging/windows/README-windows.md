# MinAgent Windows (x86_64) 便携版

- 运行 `minagent.exe`。
- 需要 Windows 10/11 x64 与 Microsoft Edge WebView2 Runtime（Windows 11 通常自带；缺失时可安装微软官方 Evergreen Runtime，或使用 NSIS 安装包自动处理）。
- 当前为未签名构建，Windows 可能提示 SmartScreen 警告；开启智能应用控制（SAC）的系统需代码签名或临时关闭 SAC 才能运行。
- Android PRoot 环境不支持 Windows；shell 工具使用 `cmd /C`。
