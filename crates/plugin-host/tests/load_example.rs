use std::sync::{Arc, Mutex};

use minagent_plugin_host::{
    HostHooks, NativePlugin, PluginManifest, PluginRuntimeInfo, UiUpdate,
};

struct TestHooks {
    logs: Mutex<Vec<String>>,
    updates: Mutex<Vec<UiUpdate>>,
}

impl Default for TestHooks {
    fn default() -> Self {
        Self {
            logs: Mutex::new(Vec::new()),
            updates: Mutex::new(Vec::new()),
        }
    }
}

impl HostHooks for TestHooks {
    fn log(&self, _level: i32, message: &str) {
        self.logs.lock().unwrap().push(message.to_string());
    }

    fn ui(&self, update: UiUpdate) {
        self.updates.lock().unwrap().push(update);
    }
}

fn plugin_dir() -> std::path::PathBuf {
    std::env::var_os("MINAGENT_PLUGIN_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples/plugins/native-hello")
        })
}

#[test]
#[ignore = "requires a plugin built for the host platform (see scripts/build-plugin-linux.sh)"]
fn loads_example_plugin() {
    let dir = plugin_dir();
    let manifest = PluginManifest::load(&dir).expect("manifest");
    let hooks = Arc::new(TestHooks::default());
    let info = PluginRuntimeInfo {
        plugin_dir: dir.display().to_string(),
        config_dir: dir.display().to_string(),
        data_dir: dir.display().to_string(),
        workspace: dir.display().to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
    };
    let plugin = NativePlugin::load(&dir, &manifest, hooks.clone(), &info).expect("load");
    assert!(
        !hooks.updates.lock().unwrap().is_empty(),
        "plugin should push initial UI"
    );

    let info_result = plugin
        .invoke(
            "system_info",
            &serde_json::json!({}),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .expect("system_info");
    assert!(info_result.get("stdout").is_some());

    let benchmark = plugin
        .invoke(
            "benchmark",
            &serde_json::json!({"rounds": 1}),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .expect("benchmark");
    assert_eq!(benchmark["rounds"], 1);

    assert!(plugin
        .invoke(
            "missing_tool",
            &serde_json::json!({}),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .is_err());
    assert!(!hooks.logs.lock().unwrap().is_empty() || !hooks.updates.lock().unwrap().is_empty());
}
