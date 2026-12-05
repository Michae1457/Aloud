//! Start the bundled file dual-deck process when the desktop app launches.
//!
//! The process only listens. It is not handed a deck and is not told to play.
//! A listener is reused only when the packaged webview can read its health
//! response. Anything else on that port is left alone, and the desk binds
//! another loopback port. The SQLite file lives in the app support directory.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

pub const DEFAULT_BIND_ADDR: &str = "127.0.0.1:8742";
pub const DEFAULT_NOLAN_BASE: &str = "http://127.0.0.1:8787";

pub const START_FAILED: &str = "本地双盘暂时没能启动，官方播放不受影响。";
pub const BIN_MISSING: &str = "本地双盘程序没有随应用准备好，官方播放不受影响。";
pub const DATA_DIR_FAILED: &str = "无法准备本地数据目录，官方播放不受影响。";

const READY: &str = "本地双盘已就绪。";
const ALREADY_RUNNING: &str = "本地双盘已在运行，直接使用。";
const PORT_BUSY: &str = "本机该端口已有服务，没有再启动一份。";
const PORT_FALLBACK: &str = "本机默认端口已有服务，练习台改用另一个本机端口。";

const ENGINE_FILE_STEM: &str = "aloud-file-engine";

pub struct LaunchPlan {
    pub binary: PathBuf,
    pub db_path: PathBuf,
    pub work_dir: PathBuf,
    pub bind_addr: String,
    pub core_url: Option<String>,
    pub nolan_base: String,
    pub log_file: Option<PathBuf>,
}

pub fn engine_db_path(app_support: &Path) -> PathBuf {
    app_support.join("file-engine.sqlite")
}

pub fn core_http_url(addr: SocketAddr) -> String {
    format!("http://{addr}")
}

pub fn normalize_bind_addr(raw: Option<&str>) -> String {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return DEFAULT_BIND_ADDR.to_string();
    };
    let without_scheme = raw
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let hostport = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(without_scheme)
        .trim();
    if hostport.is_empty() {
        DEFAULT_BIND_ADDR.to_string()
    } else {
        hostport.to_string()
    }
}

pub fn health_url(bind_addr: &str) -> String {
    format!("http://{bind_addr}/v1/health")
}

/// Page origin for the packaged macOS/Linux shell. The webview fetches
/// `http://localhost` rather than the numeric address.
pub const PACKAGED_WEBVIEW_ORIGIN: &str = "tauri://localhost";

/// URL the webview can fetch. `http://127.0.0.1` is mixed content from
/// `tauri://localhost` and WKWebView drops it before CORS runs.
pub fn webview_http_url(bind_addr: &str) -> String {
    let port = bind_addr
        .rsplit_once(':')
        .map(|(_, port)| port.trim())
        .filter(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
        .unwrap_or("8742");
    format!("http://localhost:{port}")
}

/// Prefer `preferred` when it is free or already a webview-readable engine.
/// A taken port that the page cannot use is left alone.
pub async fn select_bind_addr(preferred: &str) -> String {
    match probe(preferred).await {
        Probe::Occupied => {
            tracing::warn!("{PORT_FALLBACK}");
            free_bind_addr().unwrap_or_else(|| preferred.to_string())
        }
        Probe::Usable | Probe::Free => preferred.to_string(),
    }
}

fn free_bind_addr() -> Option<String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    drop(listener);
    Some(format!("127.0.0.1:{port}"))
}

/// Prefer an already configured listen-service base, otherwise the conventional one.
pub fn choose_nolan_base(configured: impl IntoIterator<Item = Option<String>>) -> String {
    for value in configured.into_iter().flatten() {
        if let Some(base) = canonical_http_base(&value) {
            return base;
        }
    }
    DEFAULT_NOLAN_BASE.to_string()
}

fn canonical_http_base(value: &str) -> Option<String> {
    let value = value.trim().trim_end_matches('/');
    if value.is_empty() {
        return None;
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        Some(value.to_string())
    } else if value.contains("://") {
        None
    } else {
        Some(format!("http://{value}"))
    }
}

pub fn locate_engine_binary(extra_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for dir in extra_dirs {
        candidates.push(dir.join(engine_file_name()));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(engine_file_name()));
            if dir.ends_with("deps") {
                if let Some(parent) = dir.parent() {
                    candidates.push(parent.join(engine_file_name()));
                }
            }
        }
    }
    candidates.push(staged_sidecar_path());
    candidates.into_iter().find(|path| path.is_file())
}

pub fn staged_sidecar_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("binaries")
        .join(staged_file_name())
}

fn engine_file_name() -> String {
    if cfg!(windows) {
        format!("{ENGINE_FILE_STEM}.exe")
    } else {
        ENGINE_FILE_STEM.to_string()
    }
}

fn staged_file_name() -> String {
    let mut name = format!("{ENGINE_FILE_STEM}-{}", env!("ALOUD_FILE_ENGINE_TRIPLE"));
    if cfg!(windows) {
        name.push_str(".exe");
    }
    name
}

enum Probe {
    /// HTTP health is ok and the packaged webview is allowed to read it.
    Usable,
    /// Something is bound here, but the page cannot use it as the practice desk.
    Occupied,
    Free,
}

pub async fn ensure_running(plan: &LaunchPlan, slot: &Mutex<Option<Child>>) -> Result<(), String> {
    if !plan.db_path.is_absolute() || !plan.work_dir.is_absolute() {
        return Err(DATA_DIR_FAILED.to_string());
    }
    if !plan.binary.is_file() {
        return Err(BIN_MISSING.to_string());
    }

    match probe(&plan.bind_addr).await {
        Probe::Usable => {
            tracing::info!("{ALREADY_RUNNING}");
            return Ok(());
        }
        Probe::Occupied => {
            tracing::warn!("{PORT_BUSY}");
            return Err(PORT_BUSY.to_string());
        }
        Probe::Free => {}
    }

    let child = spawn_child(plan)?;
    {
        let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
        *guard = Some(child);
    }

    if wait_until_healthy(&plan.bind_addr, slot).await {
        tracing::info!("{READY}");
        return Ok(());
    }

    reap(slot);
    if matches!(probe(&plan.bind_addr).await, Probe::Usable) {
        tracing::info!("{ALREADY_RUNNING}");
        return Ok(());
    }
    Err(START_FAILED.to_string())
}

pub fn stop_child(child: &mut Child) {
    match child.try_wait() {
        Ok(Some(_)) => {}
        _ => {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn reap(slot: &Mutex<Option<Child>>) {
    let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(mut child) = guard.take() {
        stop_child(&mut child);
    }
}

fn spawn_child(plan: &LaunchPlan) -> Result<Child, String> {
    let mut cmd = Command::new(&plan.binary);
    cmd.env("ALOUD_FILE_ENGINE_DB", &plan.db_path)
        .env("ALOUD_FILE_ENGINE_ADDR", &plan.bind_addr)
        .env("ALOUD_NOLAN_BASE", &plan.nolan_base)
        .current_dir(&plan.work_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr_for(plan));
    if let Some(core) = &plan.core_url {
        cmd.env("ALOUD_CORE_URL", core);
    } else {
        cmd.env_remove("ALOUD_CORE_URL");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|err| {
        tracing::debug!("spawn failed ({})", err.kind());
        START_FAILED.to_string()
    })
}

fn stderr_for(plan: &LaunchPlan) -> Stdio {
    let Some(path) = &plan.log_file else {
        return Stdio::null();
    };
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null())
}

async fn wait_until_healthy(bind_addr: &str, slot: &Mutex<Option<Child>>) -> bool {
    for _ in 0..50 {
        if matches!(probe(bind_addr).await, Probe::Usable) {
            return true;
        }
        let exited = {
            let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
            matches!(
                guard.as_mut().and_then(|child| child.try_wait().ok()),
                Some(Some(_))
            )
        };
        if exited {
            return matches!(probe(bind_addr).await, Probe::Usable);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

async fn probe(bind_addr: &str) -> Probe {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(400))
        .build()
    {
        Ok(client) => client,
        Err(_) => {
            return if tcp_open(bind_addr) {
                Probe::Occupied
            } else {
                Probe::Free
            }
        }
    };
    match client
        .get(health_url(bind_addr))
        .header("Origin", PACKAGED_WEBVIEW_ORIGIN)
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => {
            let readable = webview_can_read(response.headers());
            let ok_body = response
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|body| body.get("ok").and_then(|flag| flag.as_bool()))
                == Some(true);
            if readable && ok_body {
                Probe::Usable
            } else {
                Probe::Occupied
            }
        }
        _ if tcp_open(bind_addr) => Probe::Occupied,
        _ => Probe::Free,
    }
}

/// The packaged page can read the body only when the engine echoes its origin
/// and allows the loopback private-network preflight.
fn webview_can_read(headers: &reqwest::header::HeaderMap) -> bool {
    let origin = headers
        .get(reqwest::header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .and_then(|value| value.to_str().ok());
    let private_network = headers
        .get("access-control-allow-private-network")
        .and_then(|value| value.to_str().ok())
        == Some("true");
    private_network && matches!(origin, Some(PACKAGED_WEBVIEW_ORIGIN) | Some("*"))
}

fn tcp_open(bind_addr: &str) -> bool {
    let Some(addr) = to_socket(bind_addr) else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

fn to_socket(bind_addr: &str) -> Option<SocketAddr> {
    if let Ok(addr) = bind_addr.parse() {
        return Some(addr);
    }
    let (host, port) = bind_addr.rsplit_once(':')?;
    let port = port.parse().ok()?;
    let ip = if host.eq_ignore_ascii_case("localhost") {
        std::net::IpAddr::from([127, 0, 0, 1])
    } else {
        return None;
    };
    Some(SocketAddr::new(ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempTree {
        path: PathBuf,
    }

    impl TempTree {
        fn new() -> Self {
            let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "aloud-deck-{}-{}-{n}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    struct Running {
        slot: Mutex<Option<Child>>,
    }

    impl Drop for Running {
        fn drop(&mut self) {
            reap(&self.slot);
        }
    }

    fn bundled() -> PathBuf {
        locate_engine_binary(&[]).expect("bundled dual-deck binary")
    }

    fn plan(dir: &Path, port: u16, core: Option<&str>) -> LaunchPlan {
        LaunchPlan {
            binary: bundled(),
            db_path: engine_db_path(dir),
            work_dir: dir.to_path_buf(),
            bind_addr: format!("127.0.0.1:{port}"),
            core_url: core.map(str::to_string),
            nolan_base: DEFAULT_NOLAN_BASE.to_string(),
            log_file: Some(dir.join("engine.log")),
        }
    }

    fn free_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    fn write_wav(path: &Path) {
        let sample_rate = 44_100u32;
        let frames = sample_rate / 10;
        let mut bytes = Vec::with_capacity(44 + frames as usize * 2);
        let data_len = frames * 2;
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for index in 0..frames {
            let t = index as f32 / sample_rate as f32;
            let sample =
                (0.2 * (2.0 * std::f32::consts::PI * 440.0 * t).sin() * i16::MAX as f32) as i16;
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn seed_asset(db: &Path, id: &str, wav: &Path) {
        let body = serde_json::json!({
            "fileId": id,
            "path": wav.display().to_string(),
            "title": id,
            "artist": "Local",
            "sourceKind": "file",
            "isPlaceholder": false,
            "engineUsable": true,
            "container": "wav"
        })
        .to_string();
        let script = r#"
import sqlite3, sys
db, file_id, body = sys.argv[1:]
conn = sqlite3.connect(db)
conn.execute(
    "CREATE TABLE IF NOT EXISTS assets (file_id TEXT PRIMARY KEY, body_json TEXT NOT NULL, updated_at INTEGER NOT NULL)"
)
conn.execute(
    "INSERT OR REPLACE INTO assets(file_id, body_json, updated_at) VALUES (?,?,1)",
    (file_id, body),
)
conn.commit()
"#;
        let status = Command::new("python3")
            .arg("-c")
            .arg(script)
            .arg(db)
            .arg(id)
            .arg(body)
            .status()
            .expect("python3");
        assert!(status.success(), "seed asset");
    }

    async fn state_data(base: &str) -> serde_json::Value {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap();
        let value: serde_json::Value = client
            .get(format!("{base}/v1/engine/state"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        value.get("data").cloned().unwrap_or(value)
    }

    #[test]
    fn user_facing_text_is_chinese_without_process_name() {
        for text in [
            START_FAILED,
            BIN_MISSING,
            DATA_DIR_FAILED,
            READY,
            ALREADY_RUNNING,
            PORT_BUSY,
            PORT_FALLBACK,
        ] {
            assert!(!text.contains(ENGINE_FILE_STEM), "{text}");
            assert!(
                text.chars()
                    .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch)),
                "{text}"
            );
        }
    }

    #[test]
    fn urls_follow_the_shell_and_the_conventional_listen_service() {
        assert_eq!(normalize_bind_addr(None), DEFAULT_BIND_ADDR);
        assert_eq!(
            normalize_bind_addr(Some("  http://127.0.0.1:9000/health  ")),
            "127.0.0.1:9000"
        );
        assert_eq!(
            health_url("127.0.0.1:9000"),
            "http://127.0.0.1:9000/v1/health"
        );
        assert_eq!(webview_http_url("127.0.0.1:8742"), "http://localhost:8742");
        assert_eq!(
            webview_http_url("127.0.0.1:54021"),
            "http://localhost:54021"
        );
        let custom: SocketAddr = "127.0.0.1:21001".parse().unwrap();
        assert_eq!(core_http_url(custom), "http://127.0.0.1:21001");
        assert_eq!(choose_nolan_base([None, None]), DEFAULT_NOLAN_BASE);
        assert_eq!(
            choose_nolan_base([
                Some("http://127.0.0.1:9999/".into()),
                Some("http://127.0.0.1:1".into()),
            ]),
            "http://127.0.0.1:9999"
        );
        assert_eq!(
            choose_nolan_base([None, Some("10.0.0.8:8787".into())]),
            "http://10.0.0.8:8787"
        );
    }

    #[test]
    fn db_path_stays_beside_app_support() {
        let support = PathBuf::from("/tmp/com.aloud.app");
        let db = engine_db_path(&support);
        assert_eq!(db, PathBuf::from("/tmp/com.aloud.app/file-engine.sqlite"));
        assert!(db.is_absolute());
        assert!(!db.ends_with(ENGINE_FILE_STEM));
    }

    #[test]
    fn staged_sidecar_is_present() {
        let path = staged_sidecar_path();
        assert!(path.is_file(), "missing {}", path.display());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = path.metadata().unwrap().permissions().mode();
            assert!(mode & 0o111 != 0, "sidecar is not executable");
        }
    }

    #[tokio::test]
    async fn relative_database_is_refused() {
        let slot = Mutex::new(None);
        let dir = TempTree::new();
        let mut launch = plan(&dir.path, free_port(), None);
        let relative = PathBuf::from(format!("deck-data-{}.sqlite", std::process::id()));
        launch.db_path = relative.clone();
        let err = ensure_running(&launch, &slot).await.unwrap_err();
        assert_eq!(err, DATA_DIR_FAILED);
        assert!(slot.lock().unwrap().is_none());
        assert!(!relative.exists());
    }

    #[tokio::test]
    async fn occupied_port_is_not_stolen() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let dir = TempTree::new();
        let slot = Mutex::new(None);
        let err = ensure_running(&plan(&dir.path, port, None), &slot)
            .await
            .unwrap_err();
        assert_eq!(err, PORT_BUSY);
        assert!(slot.lock().unwrap().is_none());
        let selected = select_bind_addr(&format!("127.0.0.1:{port}")).await;
        assert_ne!(selected, format!("127.0.0.1:{port}"));
        assert!(selected.starts_with("127.0.0.1:"));
        assert!(std::net::TcpStream::connect_timeout(
            &listener.local_addr().unwrap(),
            Duration::from_millis(200)
        )
        .is_ok());
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(400))
            .build()
            .unwrap();
        assert!(client
            .get(health_url(&format!("127.0.0.1:{port}")))
            .send()
            .await
            .is_err());
    }

    #[tokio::test]
    async fn cold_start_answers_health_and_stays_quiet() {
        let dir = TempTree::new();
        let port = free_port();
        let launch = plan(&dir.path, port, Some("http://127.0.0.1:21011"));
        let running = Running {
            slot: Mutex::new(None),
        };
        ensure_running(&launch, &running.slot)
            .await
            .unwrap_or_else(|err| {
                let log = std::fs::read_to_string(dir.path.join("engine.log")).unwrap_or_default();
                panic!("{err}\n{log}");
            });

        let base = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::new();
        let health = client
            .get(format!("{base}/v1/health"))
            .header("Origin", PACKAGED_WEBVIEW_ORIGIN)
            .send()
            .await
            .unwrap();
        assert!(health.status().is_success());
        let allow_origin = health
            .headers()
            .get("access-control-allow-origin")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        let private_network = health
            .headers()
            .get("access-control-allow-private-network")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        let body: serde_json::Value = health.json().await.unwrap();
        assert_eq!(body["ok"], true, "{body}");
        assert_eq!(allow_origin, PACKAGED_WEBVIEW_ORIGIN);
        assert_eq!(private_network, "true");

        let state = state_data(&base).await;
        assert_eq!(state["fileSounding"], false);
        assert_eq!(state["officialSounding"], false);
        assert_eq!(state["audioDeviceOpen"], false);
        assert_eq!(state["started"], false);

        let pid = running
            .slot
            .lock()
            .unwrap()
            .as_ref()
            .map(|child| child.id())
            .unwrap();
        #[cfg(target_os = "linux")]
        {
            let environ =
                String::from_utf8_lossy(&std::fs::read(format!("/proc/{pid}/environ")).unwrap())
                    .replace('\0', "\n");
            assert!(environ.contains(&format!("ALOUD_CORE_URL=http://127.0.0.1:21011\n")));
            assert!(environ.contains(&format!("ALOUD_NOLAN_BASE={DEFAULT_NOLAN_BASE}\n")));
            let db = engine_db_path(&dir.path);
            assert!(environ.contains(&format!("ALOUD_FILE_ENGINE_DB={}\n", db.display())));
            assert!(db.is_absolute());
            assert!(!db.starts_with(env!("CARGO_MANIFEST_DIR")));
        }

        let again = Mutex::new(None);
        ensure_running(&launch, &again).await.unwrap();
        assert!(again.lock().unwrap().is_none());
        assert_eq!(
            running
                .slot
                .lock()
                .unwrap()
                .as_ref()
                .map(|child| child.id()),
            Some(pid)
        );

        reap(&running.slot);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(client
            .get(format!("{base}/v1/health"))
            .send()
            .await
            .is_err());
    }

    #[tokio::test]
    async fn local_files_can_enter_dual_deck_without_sounding() {
        let dir = TempTree::new();
        let a = dir.path.join("a.wav");
        let b = dir.path.join("b.wav");
        write_wav(&a);
        write_wav(&b);
        let db = engine_db_path(&dir.path);
        seed_asset(&db, "file-a", &a);
        seed_asset(&db, "file-b", &b);

        let port = free_port();
        let launch = plan(&dir.path, port, None);
        let running = Running {
            slot: Mutex::new(None),
        };
        ensure_running(&launch, &running.slot)
            .await
            .unwrap_or_else(|err| {
                let log = std::fs::read_to_string(dir.path.join("engine.log")).unwrap_or_default();
                panic!("{err}\n{log}");
            });

        let base = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap();
        let handoff = client
            .post(format!("{base}/v1/playback/hand-off/to-file"))
            .json(&serde_json::json!({ "fileId": "file-a" }))
            .send()
            .await
            .unwrap();
        let handoff_body: serde_json::Value = handoff.json().await.unwrap();
        assert_eq!(handoff_body["ok"], true, "{}", handoff_body);
        let loaded = client
            .post(format!("{base}/v1/engine/decks/B/load"))
            .json(&serde_json::json!({ "fileId": "file-b", "overwrite": true }))
            .send()
            .await
            .unwrap();
        let loaded_body: serde_json::Value = loaded.json().await.unwrap();
        assert_eq!(loaded_body["ok"], true, "{}", loaded_body);
        let data = loaded_body["data"].clone();
        assert_eq!(data["dualDeck"], true, "{data}");
        assert_eq!(data["fileSounding"], false, "{data}");
        assert_eq!(data["officialSounding"], false, "{data}");
        assert_eq!(data["decks"]["A"]["playing"], false, "{data}");
        assert_eq!(data["decks"]["B"]["playing"], false, "{data}");
    }
}
