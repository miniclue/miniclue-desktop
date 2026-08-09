//! Lifecycle manager for the bundled `llama-server` sidecar.
//!
//! Two server instances are managed:
//!  - **Embed server** (port 28881) — always-on, starts in background after window opens.
//!  - **Chat server**  (port 28882) — on-demand, started/stopped as needed.
//!
//! Uses `tauri-plugin-shell` to spawn the sidecar binary so Tauri tracks and
//! kills child processes when the app exits.

use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_shell::{process::CommandChild, ShellExt};
use tokio::sync::Mutex;
use tokio::time::sleep;

pub const EMBED_PORT: u16 = 28881;
pub const CHAT_PORT: u16 = 28882;

// ---------------------------------------------------------------------------
// Server state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerStatus {
    /// Not yet started (or intentionally stopped).
    Stopped,
    /// Spawned but health-check not yet passed.
    Starting,
    /// Health-check passed — accepting requests.
    Running,
    /// Process exited unexpectedly or failed to start.
    Failed,
}

struct ServerInstance {
    status: ServerStatus,
    /// PID of the running process (for logging only; Tauri owns the kill).
    pid: Option<u32>,
    /// Handle to the running child process so we can stop it on model switches.
    child: Option<CommandChild>,
    /// Path of the model currently loaded in this server instance.
    loaded_model_path: Option<String>,
    /// Monotonic counter used to ignore stale readiness/termination events.
    generation: u64,
}

impl ServerInstance {
    fn new() -> Self {
        Self {
            status: ServerStatus::Stopped,
            pid: None,
            child: None,
            loaded_model_path: None,
            generation: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Manager
// ---------------------------------------------------------------------------

pub struct LlamaServerManager {
    embed: Arc<Mutex<ServerInstance>>,
    chat: Arc<Mutex<ServerInstance>>,
    /// Serializes chat prepare → kill previous → spawn → store child.
    /// Prevents overlapping model switches from racing on CHAT_PORT before the
    /// in-flight spawn has a killable child handle.
    chat_launch: Arc<Mutex<()>>,
}

impl LlamaServerManager {
    pub fn new() -> Self {
        Self {
            embed: Arc::new(Mutex::new(ServerInstance::new())),
            chat: Arc::new(Mutex::new(ServerInstance::new())),
            chat_launch: Arc::new(Mutex::new(())),
        }
    }

    // -----------------------------------------------------------------------
    // Embed server
    // -----------------------------------------------------------------------

    /// Start the embed server in the background (non-blocking).
    ///
    /// Returns immediately; the server warms up asynchronously.  It is safe to
    /// call this multiple times — subsequent calls are no-ops if the server is
    /// already starting or running.
    pub fn start_embed_server_background(&self, app_handle: AppHandle) {
        let embed = Arc::clone(&self.embed);
        tauri::async_runtime::spawn(async move {
            let (generation, previous_child) = {
                let mut guard = embed.lock().await;
                if matches!(guard.status, ServerStatus::Starting | ServerStatus::Running) {
                    return;
                }
                let previous_child = guard.child.take();
                guard.generation += 1;
                guard.status = ServerStatus::Starting;
                guard.pid = None;
                (guard.generation, previous_child)
            };

            // A previous child may still be alive and holding EMBED_PORT — e.g. it
            // spawned fine but the health check timed out (`Failed` with a live
            // process), so this is a restart rather than a fresh start after a
            // crash. Kill it and wait for the port to free before spawning a
            // replacement, otherwise the new process can fail to bind and this
            // instance gets stuck in `Failed` despite a live server on the port.
            if let Some(child) = previous_child {
                let _ = child.kill();
                if let Err(e) = wait_for_port_free(EMBED_PORT, 15).await {
                    let mut guard = embed.lock().await;
                    if guard.generation == generation {
                        guard.status = ServerStatus::Failed;
                    }
                    log::error!("Failed to free embed server port before restart: {e}");
                    return;
                }
            }

            match spawn_embed_server(&app_handle, Arc::clone(&embed), generation).await {
                Ok(child) => {
                    let pid = child.pid();
                    let mut guard = embed.lock().await;
                    if guard.generation != generation {
                        let _ = child.kill();
                        return;
                    }
                    guard.pid = Some(pid);
                    guard.child = Some(child);
                    drop(guard);

                    log::info!("llama embed server spawned (pid={pid}), waiting for readiness…");
                    match wait_for_server(EMBED_PORT, 60).await {
                        Ok(()) => {
                            let mut guard = embed.lock().await;
                            if guard.generation == generation {
                                guard.status = ServerStatus::Running;
                            }
                            log::info!("llama embed server ready on port {EMBED_PORT}");
                        }
                        Err(e) => {
                            let mut guard = embed.lock().await;
                            if guard.generation == generation {
                                guard.status = ServerStatus::Failed;
                            }
                            log::error!("llama embed server failed to become ready: {e}");
                        }
                    }
                }
                Err(e) => {
                    let mut guard = embed.lock().await;
                    if guard.generation == generation {
                        guard.status = ServerStatus::Failed;
                    }
                    log::error!("Failed to spawn llama embed server: {e}");
                }
            }
        });
    }

    // -----------------------------------------------------------------------
    // Chat server
    // -----------------------------------------------------------------------

    /// Start the chat server for the given model path in the background (non-blocking).
    ///
    /// Returns immediately; the server warms up asynchronously.  It is safe to
    /// call this multiple times — subsequent calls are no-ops if the server is
    /// already starting or running.
    pub fn start_chat_server_background(
        &self,
        app_handle: AppHandle,
        model_path: String,
        mmproj_path: Option<String>,
    ) {
        let chat = Arc::clone(&self.chat);
        let chat_launch = Arc::clone(&self.chat_launch);
        let app_handle_clone = app_handle.clone();
        tauri::async_runtime::spawn(async move {
            let generation = {
                let _launch_guard = chat_launch.lock().await;
                let (generation, previous_child) =
                    match prepare_chat_server_launch(&chat, &model_path).await {
                        Some(values) => values,
                        None => return,
                    };

                if let Some(child) = previous_child {
                    if let Err(e) = stop_previous_chat_server(child, CHAT_PORT).await {
                        let mut guard = chat.lock().await;
                        if guard.generation == generation {
                            guard.status = ServerStatus::Failed;
                        }
                        log::error!("Failed to stop previous llama chat server: {e}");
                        return;
                    }
                }

                match spawn_chat_server(
                    &app_handle_clone,
                    &model_path,
                    mmproj_path.as_deref(),
                    Arc::clone(&chat),
                    generation,
                )
                .await
                {
                    Ok(child) => {
                        let pid = child.pid();
                        let mut guard = chat.lock().await;
                        if guard.generation != generation {
                            let _ = child.kill();
                            return;
                        }
                        guard.pid = Some(pid);
                        guard.child = Some(child);
                        log::info!("llama chat server spawned (pid={pid}), waiting for readiness…");
                        generation
                    }
                    Err(e) => {
                        let mut guard = chat.lock().await;
                        if guard.generation == generation {
                            guard.status = ServerStatus::Failed;
                        }
                        log::error!("Failed to spawn llama chat server: {e}");
                        return;
                    }
                }
                // `_launch_guard` drops here so readiness wait does not block other launches.
            };

            match wait_for_server(CHAT_PORT, 120).await {
                Ok(()) => {
                    let mut guard = chat.lock().await;
                    if guard.generation == generation {
                        guard.status = ServerStatus::Running;
                    }
                    log::info!("llama chat server ready on port {CHAT_PORT}");
                }
                Err(e) => {
                    let mut guard = chat.lock().await;
                    if guard.generation == generation {
                        guard.status = ServerStatus::Failed;
                    }
                    log::error!("llama chat server failed to become ready: {e}");
                }
            }
        });
    }

    /// Start the chat server for the given model path (blocking — waits up to 120 s).
    pub async fn start_chat_server(
        &self,
        app_handle: &AppHandle,
        model_path: &str,
        mmproj_path: Option<&str>,
    ) -> Result<(), String> {
        let generation = {
            let _launch_guard = self.chat_launch.lock().await;

            {
                let guard = self.chat.lock().await;
                let same_model = guard.loaded_model_path.as_deref() == Some(model_path);
                if same_model && matches!(guard.status, ServerStatus::Running) {
                    return Ok(());
                }
                if same_model && matches!(guard.status, ServerStatus::Starting) {
                    let generation = guard.generation;
                    drop(guard);
                    drop(_launch_guard);
                    if let Err(e) = wait_for_server(CHAT_PORT, 120).await {
                        let mut chat = self.chat.lock().await;
                        if chat.generation == generation {
                            chat.status = ServerStatus::Failed;
                        }
                        return Err(e);
                    }
                    return finalize_chat_server_ready(&self.chat, generation, model_path).await;
                }
            }

            let (generation, previous_child) = prepare_chat_server_launch(&self.chat, model_path)
                .await
                .ok_or_else(|| "chat server launch was skipped unexpectedly".to_string())?;

            if let Some(child) = previous_child {
                if let Err(e) = stop_previous_chat_server(child, CHAT_PORT).await {
                    let mut chat = self.chat.lock().await;
                    if chat.generation == generation {
                        chat.status = ServerStatus::Failed;
                    }
                    return Err(e);
                }
            }

            match spawn_chat_server(
                app_handle,
                model_path,
                mmproj_path,
                Arc::clone(&self.chat),
                generation,
            )
            .await
            {
                Ok(child) => {
                    let pid = child.pid();
                    let mut guard = self.chat.lock().await;
                    if guard.generation != generation {
                        let _ = child.kill();
                        return Err(
                            "local chat server was superseded by another model launch".to_string()
                        );
                    }
                    guard.pid = Some(pid);
                    guard.child = Some(child);
                    log::info!("llama chat server spawned (pid={pid}), waiting for readiness…");
                    generation
                }
                Err(e) => {
                    let mut chat = self.chat.lock().await;
                    if chat.generation == generation {
                        chat.status = ServerStatus::Failed;
                    }
                    return Err(e);
                }
            }
            // `_launch_guard` drops here so readiness wait does not block other launches.
        };

        if let Err(e) = wait_for_server(CHAT_PORT, 120).await {
            let mut chat = self.chat.lock().await;
            if chat.generation == generation {
                chat.status = ServerStatus::Failed;
            }
            return Err(e);
        }
        finalize_chat_server_ready(&self.chat, generation, model_path).await
    }

    /// Returns the current status of the chat server.
    #[allow(dead_code)]
    pub async fn chat_status(&self) -> ServerStatus {
        self.chat.lock().await.status
    }

    /// Block until the embed server is ready to accept requests, or timeout.
    ///
    /// The embed server starts warming up in the background as soon as the app
    /// launches (see `start_embed_server_background`), but model load can take
    /// anywhere from ~1s to tens of seconds depending on hardware. Document
    /// processing must not attempt to call `/v1/embeddings` before that warmup
    /// completes — a document imported in the first few seconds after launch
    /// would otherwise hit "connection refused" and fail permanently with no
    /// retry (embed request errors only retry on HTTP 503/429, not on
    /// connection-refused/timeout).
    ///
    /// If the server was never started (e.g. it crashed and reset to `Stopped`),
    /// this kicks off a fresh start attempt rather than waiting forever.
    ///
    /// If the server is already `Failed` (initial health check timed out, or
    /// spawning failed), this retries the start exactly once — enough to
    /// recover from a slow-hardware timeout or a transient spawn error —
    /// rather than retrying on every poll tick, which would hammer the
    /// spawn path for the whole timeout window on a permanent failure (e.g.
    /// a missing bundled model file). The sidecar can also transition back
    /// to `Stopped` mid-wait if it crashes shortly after spawning (see the
    /// termination watcher in `spawn_embed_server`), not just before this
    /// method is called — that case gets the same single bounded retry.
    pub async fn wait_for_embed_ready(
        &self,
        app_handle: &AppHandle,
        timeout_secs: u64,
    ) -> Result<(), String> {
        // Track whether we've already spent our one bounded retry (see the
        // `Failed`/`Stopped` loop branches below). This must NOT be set here
        // just because we kick off a restart — `start_embed_server_background`
        // returns immediately and the spawned task hasn't necessarily flipped
        // the status away from `Failed` yet, so the loop's first observation
        // could still be `Failed`. If we'd already marked `retried = true` at
        // that point, the loop would treat that stale reading as "already
        // retried" and fail the document immediately, defeating the retry.
        // Calling `start_embed_server_background` twice in a row (once here,
        // once from the loop) is harmless — the second call is a no-op once
        // the first has set status to `Starting`.
        let mut retried = false;
        {
            let status = self.embed.lock().await.status;
            if matches!(status, ServerStatus::Stopped | ServerStatus::Failed) {
                self.start_embed_server_background(app_handle.clone());
            }
        }

        let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            let status = self.embed.lock().await.status;
            match status {
                ServerStatus::Running => return Ok(()),
                ServerStatus::Failed => {
                    if !retried {
                        retried = true;
                        self.start_embed_server_background(app_handle.clone());
                    } else {
                        return Err(
                            "embed server failed to start (see logs for details)".to_string()
                        );
                    }
                }
                ServerStatus::Stopped => {
                    if !retried {
                        retried = true;
                        self.start_embed_server_background(app_handle.clone());
                    }
                }
                ServerStatus::Starting => {}
            }

            if tokio::time::Instant::now() >= deadline {
                return Err(format!(
                    "embed server did not become ready within {timeout_secs}s"
                ));
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    /// Returns a combined status string suitable for the frontend.
    pub async fn status_summary(&self) -> LlamaStatus {
        LlamaStatus {
            embed: format!("{:?}", self.embed.lock().await.status),
            chat: format!("{:?}", self.chat.lock().await.status),
        }
    }
}

async fn prepare_chat_server_launch(
    chat: &Arc<Mutex<ServerInstance>>,
    model_path: &str,
) -> Option<(u64, Option<CommandChild>)> {
    let mut guard = chat.lock().await;
    let same_model = guard.loaded_model_path.as_deref() == Some(model_path);
    if same_model && matches!(guard.status, ServerStatus::Starting | ServerStatus::Running) {
        return None;
    }

    let previous_child = guard.child.take();
    guard.generation += 1;
    guard.status = ServerStatus::Starting;
    guard.pid = None;
    guard.loaded_model_path = Some(model_path.to_string());

    Some((guard.generation, previous_child))
}

/// Mark the chat server Running only if this launch still owns the instance.
///
/// A successful `/health` check alone is not enough: another model switch may have
/// replaced the process on CHAT_PORT while we were waiting.
async fn finalize_chat_server_ready(
    chat: &Arc<Mutex<ServerInstance>>,
    generation: u64,
    model_path: &str,
) -> Result<(), String> {
    let mut guard = chat.lock().await;
    if guard.generation != generation || guard.loaded_model_path.as_deref() != Some(model_path) {
        return Err("local chat server was superseded by another model launch".to_string());
    }
    guard.status = ServerStatus::Running;
    log::info!("llama chat server ready on port {CHAT_PORT}");
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LlamaStatus {
    pub embed: String,
    pub chat: String,
}

// ---------------------------------------------------------------------------
// Spawn helpers
// ---------------------------------------------------------------------------

/// Compute the number of GPU layers to offload based on detected hardware.
///
/// Returns 99 (offload all layers) if a capable GPU is detected, otherwise 0 (CPU-only).
/// This prevents wasting GPU memory on integrated GPUs or CPU-only systems.
async fn compute_ngl() -> (String, String) {
    use crate::hardware::{detect_hardware, GpuClass};

    // Detect hardware - we only need GPU info, but detect_hardware returns full profile
    let app_data_dir = std::env::temp_dir(); // Placeholder path (disk space not needed here)
    let hw = detect_hardware(&app_data_dir).await;

    let gpu_name = hw.gpu_name.clone();
    let ngl = match hw.gpu_class {
        // Offload to GPU for capable hardware
        GpuClass::AppleSilicon | GpuClass::NvidiaDiscrete | GpuClass::AmdDiscrete => {
            "99".to_string()
        }
        // CPU-only for integrated GPUs or software renderers
        _ => "0".to_string(),
    };

    (ngl, gpu_name)
}

async fn spawn_embed_server(
    app_handle: &AppHandle,
    instance: Arc<Mutex<ServerInstance>>,
    generation: u64,
) -> Result<CommandChild, String> {
    let model_path = resolve_embed_model_path(app_handle)?;
    log::debug!("[embed_server] resolved model path: {}", model_path);

    let (ngl, gpu_name) = compute_ngl().await;
    log::info!(
        "[embed_server] GPU: {}, ngl={} ({})",
        gpu_name,
        ngl,
        if ngl == "99" {
            "GPU acceleration enabled"
        } else {
            "CPU-only mode"
        }
    );

    let args = vec![
        "--model".to_string(),
        model_path,
        "--port".to_string(),
        EMBED_PORT.to_string(),
        "--embedding".to_string(),
        "--ctx-size".to_string(),
        "8192".to_string(),
        "--batch-size".to_string(),
        "2048".to_string(),
        "--ubatch-size".to_string(),
        "2048".to_string(),
        "--rope-scaling".to_string(),
        "yarn".to_string(),
        "--rope-freq-scale".to_string(),
        "0.75".to_string(),
        "-ngl".to_string(),
        ngl,
        // Single-user desktop flow: keep one slot for stable prompt-cache reuse.
        "--parallel".to_string(),
        "1".to_string(),
        "--cache-prompt".to_string(),
        "--cache-reuse".to_string(),
        "256".to_string(),
    ];

    spawn_sidecar(app_handle, &args, instance, generation).await
}

async fn spawn_chat_server(
    app_handle: &AppHandle,
    model_path: &str,
    mmproj_path: Option<&str>,
    instance: Arc<Mutex<ServerInstance>>,
    generation: u64,
) -> Result<CommandChild, String> {
    log::debug!("[chat_server] spawning with model path: {}", model_path);

    let (ngl, gpu_name) = compute_ngl().await;
    log::info!(
        "[chat_server] GPU: {}, ngl={} ({})",
        gpu_name,
        ngl,
        if ngl == "99" {
            "GPU acceleration enabled"
        } else {
            "CPU-only mode"
        }
    );

    let mut args = vec![
        "--model".to_string(),
        model_path.to_string(),
        "--port".to_string(),
        CHAT_PORT.to_string(),
        "--ctx-size".to_string(),
        "8192".to_string(),
        "-ngl".to_string(),
        ngl,
        "--batch-size".to_string(),
        "512".to_string(),
        // Keep a single slot for desktop single-user usage so consecutive turns
        // hit the same KV cache and maximize prompt reuse.
        "--parallel".to_string(),
        "1".to_string(),
        // Explicitly enable prompt caching and KV shifting reuse for repeated
        // prompt prefixes (system prompt + document context + recent history).
        "--cache-prompt".to_string(),
        "--cache-reuse".to_string(),
        "256".to_string(),
    ];

    if let Some(mmproj) = mmproj_path {
        log::info!("[chat_server] using mmproj: {}", mmproj);
        args.push("--mmproj".to_string());
        args.push(mmproj.to_string());
    }

    spawn_sidecar(app_handle, &args, instance, generation).await
}

async fn spawn_sidecar(
    app_handle: &AppHandle,
    args: &[String],
    instance: Arc<Mutex<ServerInstance>>,
    generation: u64,
) -> Result<CommandChild, String> {
    let shell = app_handle.shell();
    let sidecar_cmd = shell
        .sidecar("llama-server")
        .map_err(|e| format!("Failed to create llama-server sidecar command: {e}"))?;

    // On Linux, set LD_LIBRARY_PATH to the directory containing the sidecar so
    // the companion shared libraries (libllama.so, libggml*.so) can be found.
    // Tauri resolves sidecars relative to the binary's own directory in production,
    // or src-tauri/binaries/ in dev mode.
    #[cfg(target_os = "linux")]
    let cmd = {
        let lib_dir = resolve_sidecar_lib_dir(app_handle);
        log::debug!("[spawn_sidecar] LD_LIBRARY_PATH={:?}", lib_dir);
        match lib_dir {
            Some(dir) => sidecar_cmd.args(args).env("LD_LIBRARY_PATH", dir),
            None => sidecar_cmd.args(args),
        }
    };

    // On macOS, dylibs now use @loader_path (fixed in build.rs via install_name_tool).
    // On Windows, DLLs are resolved from the same directory as the executable.
    // No environment variables needed.
    #[cfg(target_os = "macos")]
    let cmd = {
        let lib_dir = resolve_sidecar_lib_dir_macos(app_handle);
        log::debug!("[spawn_sidecar] DYLD_LIBRARY_PATH={:?}", lib_dir);
        match lib_dir {
            Some(dir) => sidecar_cmd.args(args).env("DYLD_LIBRARY_PATH", dir),
            None => sidecar_cmd.args(args),
        }
    };

    #[cfg(all(not(target_os = "linux"), not(target_os = "macos")))]
    let cmd = sidecar_cmd.args(args);

    let (rx, child) = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn llama-server: {e}"))?;

    // Drain stdout/stderr and watch for process termination.
    // When the process exits, reset the instance status to Stopped so the next
    // start_chat_server / start_embed_server call will re-spawn it.
    tauri::async_runtime::spawn(async move {
        use tauri_plugin_shell::process::CommandEvent;
        let mut rx = rx;
        while let Some(event) = rx.recv().await {
            match event {
                CommandEvent::Stdout(line) => {
                    if let Ok(s) = String::from_utf8(line) {
                        log::debug!("[llama-server stdout] {}", s.trim_end());
                    }
                }
                CommandEvent::Stderr(line) => {
                    if let Ok(s) = String::from_utf8(line) {
                        log::warn!("[llama-server stderr] {}", s.trim_end());
                    }
                }
                CommandEvent::Error(e) => {
                    log::error!("[llama-server error] {}", e);
                }
                CommandEvent::Terminated(status) => {
                    log::warn!(
                        "[llama-server] process terminated: code={:?} signal={:?}",
                        status.code,
                        status.signal
                    );
                    // Reset status so the server can be restarted on the next request.
                    let mut guard = instance.lock().await;
                    if guard.generation == generation {
                        guard.status = ServerStatus::Stopped;
                        guard.pid = None;
                        guard.child = None;
                        guard.loaded_model_path = None;
                    }
                    break;
                }
                _ => {}
            }
        }
    });

    Ok(child)
}

/// On Linux, return the directory that contains the llama-server companion .so files.
///
/// In dev mode Tauri resolves sidecars from `{CARGO_MANIFEST_DIR}/binaries/`.
/// In a production bundle the sidecar sits next to the main binary.
/// We use `std::env::current_exe()` as the anchor: the sidecar is in the same
/// directory as the app binary in production, or we fall back to the source tree.
#[cfg(target_os = "linux")]
fn resolve_sidecar_lib_dir(app_handle: &AppHandle) -> Option<String> {
    // Production: sidecar lives in the same dir as the app binary
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("libllama.so");
            if candidate.exists() {
                return Some(dir.to_string_lossy().into_owned());
            }
        }
    }

    // Dev mode: sidecar lives in src-tauri/binaries/ inside the source tree.
    // Tauri stores the resource dir near the source tree during dev.
    let _ = app_handle; // unused in this branch but keep signature consistent
    let dev_binaries = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries");
    if dev_binaries.join("libllama.so").exists() {
        return Some(dev_binaries.to_string_lossy().into_owned());
    }

    log::warn!("[spawn_sidecar] could not locate libllama.so — llama-server may fail to start");
    None
}

#[cfg(target_os = "macos")]
fn resolve_sidecar_lib_dir_macos(app_handle: &AppHandle) -> Option<String> {
    // Bundled app: dylibs are resources under Contents/Resources/binaries.
    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        let path = resource_dir.join("binaries");
        if path.join("libllama.dylib").exists() {
            return Some(path.to_string_lossy().into_owned());
        }
    }

    // Dev fallback.
    let dev_binaries = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries");
    if dev_binaries.join("libllama.dylib").exists() {
        return Some(dev_binaries.to_string_lossy().into_owned());
    }

    None
}

/// Resolve the path to the bundled nomic-embed-text model.
fn resolve_embed_model_path(app_handle: &AppHandle) -> Result<String, String> {
    let resource_dir = app_handle
        .path()
        .resource_dir()
        .map_err(|e| format!("Failed to get resource dir: {e}"))?;

    let model_path = resource_dir
        .join("resources")
        .join("models")
        .join("nomic-embed-text-v1.5.Q5_K_M.gguf");

    // In dev mode, try the source tree path as a fallback
    if !model_path.exists() {
        let dev_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("models")
            .join("nomic-embed-text-v1.5.Q5_K_M.gguf");
        if dev_path.exists() {
            return Ok(dev_path.to_string_lossy().into_owned());
        }
        return Err(format!(
            "nomic-embed model not found at {} (run `cargo build` to download it)",
            model_path.display()
        ));
    }

    Ok(model_path.to_string_lossy().into_owned())
}

// ---------------------------------------------------------------------------
// Health check
// ---------------------------------------------------------------------------

/// Kill a previous chat sidecar and wait until CHAT_PORT is no longer accepting
/// connections, so a replacement spawn cannot race the dying process.
async fn stop_previous_chat_server(child: CommandChild, port: u16) -> Result<(), String> {
    let _ = child.kill();
    wait_for_port_free(port, 15).await
}

/// Poll until nothing is accepting TCP connections on `port`, or timeout.
async fn wait_for_port_free(port: u16, timeout_secs: u64) -> Result<(), String> {
    let addr = format!("127.0.0.1:{port}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);

    loop {
        match tokio::net::TcpStream::connect(&addr).await {
            Err(_) => return Ok(()),
            Ok(_stream) => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(format!(
                        "port {port} still occupied after killing previous llama-server ({timeout_secs}s)"
                    ));
                }
                sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// Poll `http://127.0.0.1:{port}/health` until it returns 200 or timeout.
async fn wait_for_server(port: u16, timeout_secs: u64) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{port}/health");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| e.to_string())?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);

    loop {
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "llama-server on port {port} did not become ready within {timeout_secs}s"
            ));
        }

        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => return Ok(()),
            _ => {}
        }

        sleep(Duration::from_millis(500)).await;
    }
}
