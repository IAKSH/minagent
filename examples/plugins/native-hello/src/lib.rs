use std::process::Command;
use std::thread;
use std::time::Duration;

use minagent_plugin_sdk::{export, json, Host, Info, Plugin, Value};

#[derive(Default)]
struct NativeHello {
    host: Option<Host>,
}

fn dashboard(rounds: u64, progress: f32, status: &str) -> Value {
    json!({
        "op": "set_page",
        "page": {
            "id": "dashboard",
            "title": "原生示例",
            "widgets": [
                { "type": "markdown", "markdown": "这个页面由 **Rust 原生插件**通过 C ABI 推送声明式 UI。工具运行在插件的子线程中，进度实时回传。" },
                { "type": "kv", "items": [
                    { "k": "ABI", "v": "1" },
                    { "k": "状态", "v": status }
                ]},
                { "type": "progress", "value": progress, "label": format!("{progress:.0}%") },
                { "type": "button", "label": "运行 benchmark", "tool": "benchmark", "args": { "rounds": rounds } },
                { "type": "button", "label": "查看系统信息", "tool": "system_info" }
            ]
        }
    })
}

impl Plugin for NativeHello {
    fn init(&mut self, host: &Host, info: &Info) -> Result<(), String> {
        self.host = Some(*host);
        host.log(0, &format!("native-hello 初始化，插件目录 {}", info.plugin_dir));
        host.ui(dashboard(3, 0.0, "就绪"));
        host.ui(json!({
            "op": "set_slot",
            "slot": "chat_header",
            "items": [
                { "id": "hello-status", "label": "插件: 系统信息", "tool": "system_info" }
            ]
        }));
        host.set_status("原生插件已就绪");
        Ok(())
    }

    fn invoke(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        match tool {
            "benchmark" => {
                let host = self.host.ok_or_else(|| "插件未初始化".to_string())?;
                let rounds = args
                    .get("rounds")
                    .and_then(Value::as_u64)
                    .unwrap_or(3)
                    .clamp(1, 10);
                let worker = thread::spawn(move || -> Result<u64, String> {
                    for round in 1..=rounds {
                        if host.is_cancelled() {
                            return Err("已取消".to_string());
                        }
                        let progress = (round as f32 / rounds as f32) * 100.0;
                        host.ui(dashboard(rounds, progress, "运行中"));
                        host.set_status(&format!("benchmark {round}/{rounds}"));
                        thread::sleep(Duration::from_millis(200));
                    }
                    host.ui(dashboard(rounds, 100.0, "完成"));
                    host.set_status("benchmark 完成");
                    host.notify("info", "benchmark 完成");
                    Ok(rounds)
                });
                let rounds = worker
                    .join()
                    .map_err(|_| "工作线程崩溃".to_string())??;
                Ok(json!({ "rounds": rounds, "message": "benchmark 完成" }))
            }
            "system_info" => {
                let (program, arguments): (&str, Vec<&str>) = if cfg!(windows) {
                    ("cmd", vec!["/C", "ver"])
                } else {
                    ("sh", vec!["-c", "uname -a"])
                };
                let output = Command::new(program)
                    .args(&arguments)
                    .output()
                    .map_err(|error| format!("无法启动子进程: {error}"))?;
                Ok(json!({
                    "stdout": String::from_utf8_lossy(&output.stdout).trim().to_string(),
                    "stderr": String::from_utf8_lossy(&output.stderr).trim().to_string(),
                    "exit_code": output.status.code().unwrap_or(-1),
                }))
            }
            other => Err(format!("未知工具: {other}")),
        }
    }
}

export!(NativeHello);

