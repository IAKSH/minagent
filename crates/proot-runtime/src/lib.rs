//! Optional Android PRoot userland support.
//!
//! The rootfs is installed into app-private storage by downloading a pinned
//! rootfs archive. Project files stay in the host workspace; PRoot only
//! replaces the shell runtime for sessions that opt in.

use std::fs::{self, File};
use std::io::BufReader;
#[cfg(target_os = "android")]
use std::net::IpAddr;
use std::path::{Path, PathBuf};
#[cfg(target_os = "android")]
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures_util::StreamExt;
use minagent_core::runtime::{SessionRuntime, ShellCommand, ShellLauncher};
use minagent_core::SessionEnvironment;
use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex as AsyncMutex;
use xz2::read::XzDecoder;

#[derive(Clone, Copy, Debug)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub download_size: u64,
}

/// Pinned aarch64 rootfs archives from the Termux proot-distro project.
pub const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: "debian",
        name: "Debian 13 (trixie)",
        description: "完整 Linux 用户态，包含 apt、dpkg 和 bash",
        url: "https://github.com/termux/proot-distro/releases/download/v4.29.0/debian-trixie-aarch64-pd-v4.29.0.tar.xz",
        sha256: "3834a11cbc6496935760bdc20cca7e2c25724d0cd8f5e4926da8fd5ca1857918",
        download_size: 35_409_704,
    },
    CatalogEntry {
        id: "alpine",
        name: "Alpine Linux 3.22",
        description: "体积小，使用 apk 包管理，适合快速安装",
        url: "https://github.com/termux/proot-distro/releases/download/v4.29.0/alpine-aarch64-pd-v4.29.0.tar.xz",
        sha256: "5a2e255bbf3c5a8213211b09fc2cb6aed30152a5652a6952a2802810f2eac7c3",
        download_size: 3_435_056,
    },
];

pub fn catalog_entry(id: &str) -> Option<&'static CatalogEntry> {
    CATALOG.iter().find(|entry| entry.id == id)
}

#[derive(Clone, Debug, Serialize)]
pub struct ProotEnvironmentInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub download_size: u64,
    pub installed: bool,
    pub rootfs_path: Option<String>,
}

#[derive(Debug, Error)]
pub enum ProotError {
    #[error("未知的 PRoot 环境: {0}")]
    UnknownEnvironment(String),
    #[error("PRoot 环境已安装: {0}")]
    AlreadyInstalled(String),
    #[error("PRoot 环境未安装: {0}")]
    NotInstalled(String),
    #[error("下载失败: {0}")]
    Http(String),
    #[error("下载内容校验失败")]
    Checksum,
    #[error("处理 rootfs 失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("rootfs 归档无效: {0}")]
    Archive(String),
}

pub type Result<T> = std::result::Result<T, ProotError>;

pub struct ProotRuntime {
    root: PathBuf,
    native_lib_dir: Mutex<Option<PathBuf>>,
    operation: AsyncMutex<()>,
    http: reqwest::Client,
    dns: OnceLock<Vec<String>>,
}

impl ProotRuntime {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .read_timeout(Duration::from_secs(60))
            .user_agent(concat!("MinAgent/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            root: root.into(),
            native_lib_dir: Mutex::new(None),
            operation: AsyncMutex::new(()),
            http,
            dns: OnceLock::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn set_native_lib_dir(&self, dir: impl Into<PathBuf>) {
        if let Ok(mut current) = self.native_lib_dir.lock() {
            *current = Some(dir.into());
        }
    }

    pub fn libraries_ready(&self) -> bool {
        let dir = match self.native_lib_dir.lock() {
            Ok(current) => current.clone(),
            Err(_) => None,
        };
        dir.map(|dir| libraries_ready_in(&dir)).unwrap_or(false)
    }

    pub fn is_installed(&self, id: &str) -> bool {
        self.rootfs_path(id).is_some()
    }

    pub fn rootfs_path(&self, id: &str) -> Option<PathBuf> {
        catalog_entry(id)?;
        let env_dir = self.root.join(id);
        let rootfs = env_dir.join("rootfs");
        if env_dir.join(".installed").is_file() && rootfs.is_dir() {
            Some(rootfs)
        } else {
            None
        }
    }

    pub fn list(&self) -> Vec<ProotEnvironmentInfo> {
        CATALOG
            .iter()
            .map(|entry| {
                let rootfs = self.rootfs_path(entry.id);
                ProotEnvironmentInfo {
                    id: entry.id.to_string(),
                    name: entry.name.to_string(),
                    description: entry.description.to_string(),
                    download_size: entry.download_size,
                    installed: rootfs.is_some(),
                    rootfs_path: rootfs.map(|path| path.display().to_string()),
                }
            })
            .collect()
    }

    pub async fn install(&self, id: &str) -> Result<()> {
        let entry = catalog_entry(id).ok_or_else(|| ProotError::UnknownEnvironment(id.into()))?;
        let _guard = self.operation.lock().await;
        if self.is_installed(entry.id) {
            return Err(ProotError::AlreadyInstalled(entry.id.to_string()));
        }

        fs::create_dir_all(&self.root)?;
        let env_dir = self.root.join(entry.id);
        if env_dir.exists() {
            fs::remove_dir_all(&env_dir)?;
        }
        let partial = self.root.join(format!(".{}.tar.xz.part", entry.id));
        let _ = fs::remove_file(&partial);

        let result = self.install_locked(entry, &partial, &env_dir).await;
        let _ = fs::remove_file(&partial);
        if result.is_err() {
            let _ = fs::remove_dir_all(&env_dir);
        }
        result
    }

    async fn install_locked(
        &self,
        entry: &'static CatalogEntry,
        partial: &Path,
        env_dir: &Path,
    ) -> Result<()> {
        self.download(entry, partial).await?;

        let archive_path = partial.to_path_buf();
        let extract_dir = env_dir.to_path_buf();
        let result = tokio::task::spawn_blocking(move || {
            fs::create_dir_all(&extract_dir)?;
            extract_rootfs(&archive_path, &extract_dir)
        })
        .await
        .map_err(|error| ProotError::Archive(format!("解压任务失败: {error}")))?;
        result?;
        fs::write(env_dir.join(".installed"), format!("{}\n", entry.id))?;
        Ok(())
    }

    async fn download(&self, entry: &CatalogEntry, destination: &Path) -> Result<()> {
        let response = self
            .http
            .get(entry.url)
            .send()
            .await
            .map_err(|error| ProotError::Http(error.to_string()))?
            .error_for_status()
            .map_err(|error| ProotError::Http(error.to_string()))?;
        let mut file = tokio::fs::File::create(destination).await?;
        let mut hasher = Sha256::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| ProotError::Http(error.to_string()))?;
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);

        let digest = format!("{:x}", hasher.finalize());
        if digest != entry.sha256 {
            let _ = fs::remove_file(destination);
            return Err(ProotError::Checksum);
        }
        Ok(())
    }

    pub async fn remove(&self, id: &str) -> Result<()> {
        let _guard = self.operation.lock().await;
        catalog_entry(id).ok_or_else(|| ProotError::UnknownEnvironment(id.to_string()))?;
        let env_dir = self.root.join(id);
        if !env_dir.join(".installed").is_file() {
            return Err(ProotError::NotInstalled(id.to_string()));
        }
        fs::remove_dir_all(env_dir)?;
        Ok(())
    }

    fn dns_servers(&self) -> &[String] {
        self.dns.get_or_init(detect_dns_servers)
    }

    fn write_resolv_conf(&self) -> Result<PathBuf> {
        fs::create_dir_all(&self.root)?;
        let path = self.root.join("resolv.conf");
        let mut text = String::from("# Generated by MinAgent for PRoot sessions.\n");
        for server in self.dns_servers() {
            text.push_str("nameserver ");
            text.push_str(server);
            text.push('\n');
        }
        text.push_str("options timeout:2 attempts:2\n");
        // 多个会话可同时进入 PRoot，临时文件名必须避免互相同步覆盖。
        static NEXT_TMP: AtomicU64 = AtomicU64::new(0);
        let tmp = self.root.join(format!(
            "resolv.conf.{}.{}.tmp",
            std::process::id(),
            NEXT_TMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &path)?;
        Ok(path)
    }

    fn build_launcher(
        &self,
        environment: &SessionEnvironment,
        workspace: &Path,
    ) -> std::result::Result<Option<Arc<dyn ShellLauncher>>, String> {
        let SessionEnvironment::Proot { id } = environment else {
            return Ok(None);
        };
        let rootfs = self
            .rootfs_path(id)
            .ok_or_else(|| format!("PRoot 环境 `{id}` 未安装或已损坏"))?;
        let lib_dir = match self.native_lib_dir.lock() {
            Ok(current) => current.clone(),
            Err(_) => None,
        }
        .ok_or_else(|| "Android 原生库目录尚未初始化，无法启动 PRoot".to_string())?;
        if !libraries_ready_in(&lib_dir) {
            return Err("当前 APK 缺少 PRoot 运行时（libproot.so / loader）".to_string());
        }
        fs::create_dir_all(self.root.join("tmp"))
            .map_err(|error| format!("无法创建 PRoot 临时目录: {error}"))?;
        fs::create_dir_all(self.root.join("shm"))
            .map_err(|error| format!("无法创建 PRoot 共享内存目录: {error}"))?;
        let dns_file = self
            .write_resolv_conf()
            .map_err(|error| format!("无法生成 PRoot DNS 配置: {error}"))?;
        Ok(Some(Arc::new(ProotLauncher {
            program: lib_dir.join("libproot.so"),
            loader: lib_dir.join("libproot-loader.so"),
            rootfs,
            workspace: workspace.to_path_buf(),
            tmp_dir: self.root.join("tmp"),
            shm_dir: self.root.join("shm"),
            dns_file,
        })))
    }
}

impl SessionRuntime for ProotRuntime {
    fn shell_launcher(
        &self,
        environment: &SessionEnvironment,
        workspace: &Path,
    ) -> std::result::Result<Option<Arc<dyn ShellLauncher>>, String> {
        self.build_launcher(environment, workspace)
    }
}

fn libraries_ready_in(dir: &Path) -> bool {
    [
        "libproot.so",
        "libproot-loader.so",
        "libtalloc.so",
        "libandroid-shmem.so",
    ]
    .iter()
    .all(|name| dir.join(name).is_file())
}

fn detect_dns_servers() -> Vec<String> {
    let mut servers = Vec::new();
    #[cfg(target_os = "android")]
    {
        for prop in ["net.dns1", "net.dns2", "net.dns3", "net.dns4"] {
            let Ok(output) = Command::new("/system/bin/getprop").arg(prop).output() else {
                continue;
            };
            let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if value.parse::<IpAddr>().is_ok() && !servers.contains(&value) {
                servers.push(value);
            }
        }
    }
    for fallback in ["223.5.5.5", "1.1.1.1"] {
        if !servers.iter().any(|value| value == fallback) {
            servers.push(fallback.to_string());
        }
    }
    servers
}

fn extract_rootfs(archive_path: &Path, env_dir: &Path) -> Result<()> {
    let extract = env_dir.join(".extract");
    if extract.exists() {
        fs::remove_dir_all(&extract)?;
    }
    fs::create_dir_all(&extract)?;

    let file = File::open(archive_path)?;
    let decoder = XzDecoder::new(BufReader::new(file));
    let mut archive = tar::Archive::new(decoder);
    archive.set_preserve_permissions(true);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_block_special()
            || entry_type.is_character_special()
            || entry_type.is_fifo()
        {
            continue;
        }
        let unpacked = entry
            .unpack_in(&extract)
            .map_err(|error| ProotError::Archive(error.to_string()))?;
        if !unpacked {
            return Err(ProotError::Archive(
                "归档包含不安全的路径或不支持的条目".to_string(),
            ));
        }
    }

    let mut top_level = Vec::new();
    for entry in fs::read_dir(&extract)? {
        top_level.push(entry?);
    }
    let rootfs = env_dir.join("rootfs");
    let wrapper = if top_level.len() == 1 && top_level[0].file_type()?.is_dir() {
        let candidate = top_level[0].path();
        if candidate.join("etc").is_dir() || candidate.join("usr").is_dir() {
            Some(candidate)
        } else {
            None
        }
    } else {
        None
    };
    match wrapper {
        Some(candidate) => fs::rename(candidate, &rootfs)?,
        None => fs::rename(&extract, &rootfs)?,
    }
    if extract.exists() {
        fs::remove_dir_all(&extract)?;
    }
    if !rootfs.join("etc").is_dir() {
        return Err(ProotError::Archive(
            "归档解压后不是有效的 Linux rootfs（缺少 /etc）".to_string(),
        ));
    }
    Ok(())
}

struct ProotLauncher {
    program: PathBuf,
    loader: PathBuf,
    rootfs: PathBuf,
    workspace: PathBuf,
    tmp_dir: PathBuf,
    shm_dir: PathBuf,
    dns_file: PathBuf,
}

impl ShellLauncher for ProotLauncher {
    fn command(&self, command: &str, cwd: &Path) -> std::result::Result<ShellCommand, String> {
        let workspace = fs::canonicalize(&self.workspace)
            .map_err(|error| format!("无法解析工作区 {}: {error}", self.workspace.display()))?;
        let cwd = fs::canonicalize(cwd)
            .map_err(|error| format!("无法解析工作目录 {}: {error}", cwd.display()))?;
        if !cwd.starts_with(&workspace) {
            return Err(format!(
                "PRoot 会话的命令 cwd 必须位于工作区内: {}",
                cwd.display()
            ));
        }
        let workspace_text = workspace.display().to_string();
        let cwd_text = cwd.display().to_string();
        let dns = self.dns_file.display();
        let shm = self.shm_dir.display();
        let rootfs = self.rootfs.display();

        let args = vec![
            "--kill-on-exit".to_string(),
            "--link2symlink".to_string(),
            "--sysvipc".to_string(),
            "-L".to_string(),
            "-0".to_string(),
            "-r".to_string(),
            rootfs.to_string(),
            "-w".to_string(),
            cwd_text,
            "--bind=/dev".to_string(),
            "--bind=/proc".to_string(),
            "--bind=/sys".to_string(),
            "--bind=/dev/urandom:/dev/random".to_string(),
            "--bind=/proc/self/fd:/dev/fd".to_string(),
            "--bind=/proc/self/fd/0:/dev/stdin".to_string(),
            "--bind=/proc/self/fd/1:/dev/stdout".to_string(),
            "--bind=/proc/self/fd/2:/dev/stderr".to_string(),
            format!("--bind={dns}:/etc/resolv.conf"),
            format!("--bind={shm}:/dev/shm"),
            format!("--bind={workspace_text}:{workspace_text}"),
            "/bin/sh".to_string(),
            "-c".to_string(),
            command.to_string(),
        ];
        Ok(ShellCommand {
            program: self.program.display().to_string(),
            args,
            env: vec![
                ("PROOT_LOADER".to_string(), self.loader.display().to_string()),
                (
                    "PROOT_TMP_DIR".to_string(),
                    self.tmp_dir.display().to_string(),
                ),
                ("HOME".to_string(), "/root".to_string()),
                ("USER".to_string(), "root".to_string()),
                ("LOGNAME".to_string(), "root".to_string()),
                ("SHELL".to_string(), "/bin/sh".to_string()),
                (
                    "PATH".to_string(),
                    "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/root/.local/bin:/root/.cargo/bin".to_string(),
                ),
                ("TERM".to_string(), "xterm-256color".to_string()),
                ("LANG".to_string(), "C.UTF-8".to_string()),
                ("TMPDIR".to_string(), "/tmp".to_string()),
                ("DEBIAN_FRONTEND".to_string(), "noninteractive".to_string()),
            ],
            clear_env: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use xz2::write::XzEncoder;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "minagent-proot-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn build_rootfs_archive(member_name: &str) -> PathBuf {
        let dir = temp_dir("archive");
        let path = dir.join("rootfs.tar.xz");
        let file = File::create(&path).unwrap();
        let encoder = XzEncoder::new(file, 1);
        let mut builder = tar::Builder::new(encoder);

        let mut root = tar::Header::new_gnu();
        root.set_entry_type(tar::EntryType::Directory);
        root.set_mode(0o755);
        root.set_size(0);
        root.set_cksum();
        builder
            .append_data(&mut root, member_name, std::io::empty())
            .unwrap();

        let mut etc = tar::Header::new_gnu();
        etc.set_entry_type(tar::EntryType::Directory);
        etc.set_mode(0o755);
        etc.set_size(0);
        etc.set_cksum();
        builder
            .append_data(&mut etc, format!("{member_name}/etc"), std::io::empty())
            .unwrap();

        let content = b"ID=test\n";
        let mut release = tar::Header::new_gnu();
        release.set_entry_type(tar::EntryType::Regular);
        release.set_mode(0o644);
        release.set_size(content.len() as u64);
        release.set_cksum();
        builder
            .append_data(
                &mut release,
                format!("{member_name}/etc/os-release"),
                &content[..],
            )
            .unwrap();

        let mut device = tar::Header::new_gnu();
        device.set_entry_type(tar::EntryType::Char);
        device.set_mode(0o666);
        device.set_size(0);
        device.set_device_major(1).unwrap();
        device.set_device_minor(3).unwrap();
        device.set_cksum();
        builder
            .append_data(
                &mut device,
                format!("{member_name}/dev/null"),
                std::io::empty(),
            )
            .unwrap();

        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Symlink);
        link.set_mode(0o777);
        link.set_size(0);
        link.set_link_name("/bin/busybox").unwrap();
        link.set_cksum();
        builder
            .append_data(&mut link, format!("{member_name}/bin/sh"), std::io::empty())
            .unwrap();

        let encoder = builder.into_inner().unwrap();
        let mut file = encoder.finish().unwrap();
        file.flush().unwrap();
        path
    }

    #[test]
    fn extracts_wrapped_rootfs_and_skips_devices() {
        let archive = build_rootfs_archive("test-rootfs");
        let env_dir = temp_dir("env");
        extract_rootfs(&archive, &env_dir).unwrap();
        let rootfs = env_dir.join("rootfs");
        assert!(rootfs.join("etc/os-release").is_file());
        assert_eq!(
            fs::read_to_string(rootfs.join("etc/os-release")).unwrap(),
            "ID=test\n"
        );
        assert_eq!(
            fs::read_link(rootfs.join("bin/sh")).unwrap(),
            PathBuf::from("/bin/busybox")
        );
        assert!(!rootfs.join("dev/null").exists());
        fs::remove_dir_all(env_dir).ok();
        fs::remove_dir_all(archive.parent().unwrap()).ok();
    }

    #[test]
    fn native_environment_uses_the_host_shell() {
        let base = temp_dir("native");
        let runtime = ProotRuntime::new(base.join("proot"));
        let launcher = runtime
            .shell_launcher(&SessionEnvironment::Native, &base)
            .unwrap();
        assert!(launcher.is_none());
        fs::remove_dir_all(base).ok();
    }

    #[test]
    fn launcher_binds_workspace_and_rejects_outside_cwd() {
        let base = temp_dir("launcher");
        let native = base.join("lib");
        fs::create_dir_all(&native).unwrap();
        for name in [
            "libproot.so",
            "libproot-loader.so",
            "libtalloc.so",
            "libandroid-shmem.so",
        ] {
            fs::write(native.join(name), b"test").unwrap();
        }
        let workspace = base.join("workspace");
        fs::create_dir_all(workspace.join("sub")).unwrap();
        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();

        let runtime = ProotRuntime::new(base.join("proot"));
        runtime.set_native_lib_dir(&native);
        let env_dir = runtime.root().join("debian");
        fs::create_dir_all(env_dir.join("rootfs/etc")).unwrap();
        fs::write(env_dir.join(".installed"), "debian\n").unwrap();

        let env = SessionEnvironment::Proot {
            id: "debian".to_string(),
        };
        let launcher = runtime.shell_launcher(&env, &workspace).unwrap().unwrap();
        let command = launcher.command("echo hi", &workspace.join("sub")).unwrap();
        let rootfs = env_dir.join("rootfs");
        let rootfs_text = rootfs.display().to_string();
        let workspace_text = fs::canonicalize(&workspace).unwrap().display().to_string();
        assert!(command.program.ends_with("libproot.so"));
        assert!(command.clear_env);
        assert!(command.args.contains(&rootfs_text));
        assert!(command
            .args
            .contains(&format!("--bind={workspace_text}:{workspace_text}")));
        assert!(command
            .args
            .windows(2)
            .any(|pair| pair[0] == "/bin/sh" && pair[1] == "-c"));
        assert!(command.env.iter().any(|(key, _)| key == "PROOT_LOADER"));
        assert!(launcher.command("echo hi", &outside).is_err());
        fs::remove_dir_all(base).ok();
    }

    /// Manual smoke test for the real archives:
    /// `MINAGENT_PROOT_TEST_ARCHIVE=... cargo test -p minagent-proot -- --ignored`
    #[test]
    #[ignore = "requires MINAGENT_PROOT_TEST_ARCHIVE pointing to a rootfs tar.xz"]
    fn extracts_real_rootfs_when_archive_env_is_set() {
        let Ok(archive) = std::env::var("MINAGENT_PROOT_TEST_ARCHIVE") else {
            eprintln!("skip: MINAGENT_PROOT_TEST_ARCHIVE is not set");
            return;
        };
        let archive = PathBuf::from(archive);
        let env_dir = temp_dir("real");
        extract_rootfs(&archive, &env_dir).unwrap();
        let rootfs = env_dir.join("rootfs");
        assert!(rootfs.join("etc/os-release").is_file());
        assert!(fs::symlink_metadata(rootfs.join("bin/sh")).is_ok());
        assert!(rootfs.join("usr").is_dir());
        fs::remove_dir_all(env_dir).ok();
    }

    #[test]
    fn environment_ids_are_limited_to_the_catalog() {
        let base = temp_dir("ids");
        let runtime = ProotRuntime::new(base.join("proot"));
        let outside = base.join("evil");
        fs::create_dir_all(outside.join("rootfs")).unwrap();
        fs::write(outside.join(".installed"), "x\n").unwrap();
        assert!(!runtime.is_installed("../evil"));
        assert!(runtime.rootfs_path("../evil").is_none());
        fs::remove_dir_all(base).ok();
    }

    #[tokio::test]
    #[ignore = "downloads the Alpine rootfs over the network"]
    async fn installs_and_removes_alpine() {
        let base = temp_dir("install");
        let runtime = ProotRuntime::new(base.join("proot"));
        runtime.install("alpine").await.unwrap();
        assert!(runtime.is_installed("alpine"));
        let alpine = runtime
            .list()
            .into_iter()
            .find(|item| item.id == "alpine")
            .unwrap();
        assert!(alpine.installed);
        assert!(alpine.rootfs_path.is_some());
        assert!(runtime
            .rootfs_path("alpine")
            .unwrap()
            .join("etc/os-release")
            .is_file());
        runtime.remove("alpine").await.unwrap();
        assert!(!runtime.is_installed("alpine"));
        fs::remove_dir_all(base).ok();
    }
}
