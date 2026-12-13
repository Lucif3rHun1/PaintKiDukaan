//! Consent-bound updates and exact native quit continuations.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use reqwest::header::{HeaderValue, ACCEPT, ACCEPT_ENCODING, CONTENT_LENGTH};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::watch;

use crate::commands::auth::{is_session_expired, AppState};
use crate::error::AppError;
use crate::security::ipc_auth::{self, Role};

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
// Idle deadline, reset by every network step: slow links still finish, a
// stalled peer fails. Cancel, lease loss and PACKAGE_LIMIT bound the total.
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const PACKAGE_LIMIT: usize = 256 * 1024 * 1024;
const POLL_LEASE: Duration = Duration::from_millis(150);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);
const MAX_IPC_ID_LEN: usize = 128;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UpdatePromptKind {
    Unavailable,
    UpToDate,
    UpdateAvailable {
        offer_id: String,
        version: String,
        notes: Option<String>,
    },
    CheckFailed {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApplyMode {
    RestartNow,
    InstallOnExit,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "phase",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UpdateProgress {
    Downloading {
        operation_id: String,
        received_bytes: u64,
        total_bytes: Option<u64>,
    },
    Verifying {
        operation_id: String,
    },
    Installing {
        operation_id: String,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ApplyResult {
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum QuitSource {
    User,
    Maintenance,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct QuitRequest {
    pub(crate) generation: String,
    source: QuitSource,
}

struct PendingQuit {
    request: QuitRequest,
    held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lease {
    generation: u64,
    usb_ticket: Option<u64>,
}

impl Lease {
    fn capture(state: &AppState, command: &str) -> Result<Self, AppError> {
        let lease = Self {
            generation: state.session_generation(),
            usb_ticket: state.usb_admission()?,
        };
        ipc_auth::authorize(command, state)?;
        lease.check(state)?;
        Ok(lease)
    }

    fn check(self, state: &AppState) -> Result<(), AppError> {
        let _continuity = state.auth_before_replacement()?;
        self.check_held(state)
    }

    // Callers already hold auth continuity. `authorize` can auto-lock and
    // would reacquire it; use the same stocker floor and pure idle check.
    fn check_held(self, state: &AppState) -> Result<(), AppError> {
        if self.generation != state.session_generation() || is_session_expired(state) {
            return Err(stale_session());
        }
        let session = state.session.lock().map_err(|_| stale_session())?;
        if !session.as_ref().is_some_and(|user| {
            user.is_active && Role::from_db(&user.role).is_some_and(|role| role >= Role::Stocker)
        }) {
            return Err(stale_session());
        }
        state.check_usb_admission(self.usb_ticket)
    }

    async fn lost(self, state: &AppState) -> AppError {
        loop {
            if let Err(error) = self.check(state) {
                return error;
            }
            tokio::time::sleep(POLL_LEASE).await;
        }
    }
}

fn stale_session() -> AppError {
    AppError::Unauthorized("Update session has changed".into())
}

fn busy() -> AppError {
    AppError::Conflict("Another update or quit operation is in progress".into())
}

fn stale_quit() -> AppError {
    AppError::Conflict("Quit request is no longer current".into())
}

struct Offer<T> {
    id: String,
    lease: Lease,
    update: T,
}

struct Attempt {
    id: String,
    quit_generation: Option<String>,
    cancelled: watch::Sender<bool>,
}

impl Attempt {
    fn cancel(&self) {
        self.cancelled.send_replace(true);
    }

    fn is_cancelled(&self) -> bool {
        *self.cancelled.borrow()
    }

    async fn cancellation(&self) {
        let mut watch = self.cancelled.subscribe();
        let _ = watch.wait_for(|cancelled| *cancelled).await;
    }
}

struct Applying {
    attempt: Arc<Attempt>,
    committed: bool,
}

struct UpdateState<T> {
    checking: bool,
    offer: Option<Offer<T>>,
    applying: Option<Applying>,
    quit: Option<PendingQuit>,
    exiting: bool,
}

impl<T> UpdateState<T> {
    fn terminal(&self) -> bool {
        self.exiting || self.applying.as_ref().is_some_and(|apply| apply.committed)
    }

    fn hold_user_quit(&self, generation: &str) -> bool {
        self.quit.as_ref().is_some_and(|quit| {
            quit.held
                && quit.request.source == QuitSource::User
                && quit.request.generation == generation
        })
    }

    fn cancel_apply(&self) {
        if let Some(apply) = self.applying.as_ref().filter(|apply| !apply.committed) {
            apply.attempt.cancel();
        }
    }
}

pub struct UpdateCoordinator<T = Update> {
    state: Mutex<UpdateState<T>>,
    quit_delivery: Mutex<()>,
}

impl<T> Default for UpdateCoordinator<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> UpdateCoordinator<T> {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(UpdateState {
                checking: false,
                offer: None,
                applying: None,
                quit: None,
                exiting: false,
            }),
            quit_delivery: Mutex::new(()),
        }
    }

    fn begin_check(&self) -> Result<CheckGuard<'_, T>, AppError> {
        let mut state = self.state.lock();
        if state.checking || state.applying.is_some() || state.quit.is_some() || state.terminal() {
            return Err(busy());
        }
        state.checking = true;
        state.offer = None;
        Ok(CheckGuard(self))
    }

    fn begin_apply(
        self: &Arc<Self>,
        offer_id: &str,
        operation_id: String,
        lease: Lease,
        mode: ApplyMode,
        quit_generation: Option<String>,
    ) -> Result<(T, ApplyGuard<T>), AppError>
    where
        T: Clone,
    {
        let mut state = self.state.lock();
        if state.checking || state.applying.is_some() || state.terminal() {
            return Err(busy());
        }
        match (mode, quit_generation.as_deref()) {
            (ApplyMode::RestartNow, None) if state.quit.is_none() => {}
            (ApplyMode::InstallOnExit, Some(generation)) if state.hold_user_quit(generation) => {}
            _ => return Err(stale_quit()),
        }
        let offer = state
            .offer
            .as_ref()
            .filter(|offer| offer.id == offer_id && offer.lease == lease)
            .ok_or_else(|| {
                AppError::Conflict("Update offer is no longer current. Check again.".into())
            })?;
        let update = offer.update.clone();
        let attempt = Arc::new(Attempt {
            id: operation_id,
            quit_generation,
            cancelled: watch::Sender::new(false),
        });
        state.applying = Some(Applying {
            attempt: attempt.clone(),
            committed: false,
        });
        Ok((
            update,
            ApplyGuard {
                coordinator: self.clone(),
                attempt,
            },
        ))
    }

    fn cancel(&self, id: &str) {
        let state = self.state.lock();
        if let Some(apply) = state
            .applying
            .as_ref()
            .filter(|apply| !apply.committed && apply.attempt.id == id)
        {
            apply.attempt.cancel();
        }
    }

    pub(crate) fn request_quit(&self, source: QuitSource) -> Option<QuitRequest> {
        let mut state = self.state.lock();
        if state.terminal()
            || state.quit.as_ref().is_some_and(|quit| {
                source == QuitSource::User || quit.request.source == QuitSource::Maintenance
            })
            || (source == QuitSource::User && state.applying.is_some())
        {
            return None;
        }
        if source == QuitSource::Maintenance {
            state.cancel_apply();
        }
        let request = QuitRequest {
            generation: uuid::Uuid::new_v4().to_string(),
            source,
        };
        state.quit = Some(PendingQuit {
            request: request.clone(),
            held: false,
        });
        Some(request)
    }

    pub(crate) fn acknowledge_quit(&self, generation: &str, hold: bool) -> bool {
        self.transition_quit(generation, false, hold)
    }

    pub(crate) fn fallback_quit(&self, generation: &str) -> bool {
        self.transition_quit(generation, false, false)
    }

    pub(crate) fn emit_quit_if_current(&self, generation: &str, emit: impl FnOnce()) {
        // Serialize emitters so a superseded user event cannot arrive after
        // the maintenance event. No coordinator-state lock during delivery.
        let _delivery = self.quit_delivery.lock();
        let current = self
            .state
            .lock()
            .quit
            .as_ref()
            .is_some_and(|quit| !quit.held && quit.request.generation == generation);
        if current {
            emit();
        }
    }

    fn transition_quit(&self, generation: &str, held: bool, hold: bool) -> bool {
        let mut state = self.state.lock();
        if state.terminal() {
            return false;
        }
        let Some(quit) = state
            .quit
            .as_mut()
            .filter(|quit| quit.request.generation == generation && quit.held == held)
        else {
            return false;
        };
        if hold {
            quit.held = true;
            return false;
        }
        state.cancel_apply();
        state.quit = None;
        state.exiting = true;
        true
    }

    pub(crate) fn cancel_quit(&self, generation: &str) {
        let mut state = self.state.lock();
        if !state.terminal()
            && state
                .quit
                .as_ref()
                .is_some_and(|quit| quit.held && quit.request.generation == generation)
        {
            state.cancel_apply();
            state.quit = None;
        }
    }
}

struct CheckGuard<'a, T>(&'a UpdateCoordinator<T>);

impl<T> CheckGuard<'_, T> {
    fn publish(&self, offer: Option<Offer<T>>) -> Result<(), AppError> {
        let mut state = self.0.state.lock();
        if state.terminal() || state.quit.is_some() {
            return Err(busy());
        }
        state.offer = offer;
        Ok(())
    }
}

impl<T> Drop for CheckGuard<'_, T> {
    fn drop(&mut self) {
        self.0.state.lock().checking = false;
    }
}

struct ApplyGuard<T> {
    coordinator: Arc<UpdateCoordinator<T>>,
    attempt: Arc<Attempt>,
}

impl<T> ApplyGuard<T> {
    /// The coordinator serializes quit/cancel; `fresh` runs at the commit
    /// point while the caller also holds auth continuity.
    fn commit(&self, fresh: impl FnOnce() -> Result<(), AppError>) -> Result<bool, AppError> {
        let mut state = self.coordinator.state.lock();
        if self.attempt.is_cancelled() {
            return Ok(false);
        }
        if state.terminal()
            || !state
                .applying
                .as_ref()
                .is_some_and(|apply| Arc::ptr_eq(&apply.attempt, &self.attempt))
        {
            return Err(busy());
        }
        if match self.attempt.quit_generation.as_deref() {
            Some(generation) => !state.hold_user_quit(generation),
            None => state.quit.is_some(),
        } {
            return Err(stale_quit());
        }
        fresh()?;
        if let Some(apply) = state.applying.as_mut() {
            apply.committed = true;
        }
        Ok(true)
    }
}

impl<T> Drop for ApplyGuard<T> {
    fn drop(&mut self) {
        let mut state = self.coordinator.state.lock();
        if state
            .applying
            .as_ref()
            .is_some_and(|apply| Arc::ptr_eq(&apply.attempt, &self.attempt))
        {
            state.applying = None;
        }
    }
}

fn secure_transport(client: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    client.https_only(true)
}

async fn check_update<T, F>(
    key: &str,
    check: impl FnOnce() -> F,
) -> Result<Option<T>, UpdatePromptKind>
where
    F: std::future::Future<Output = Result<Option<T>, ()>>,
{
    if key.trim().is_empty() {
        return Err(UpdatePromptKind::Unavailable);
    }
    match tokio::time::timeout(CHECK_TIMEOUT, check()).await {
        Ok(Ok(update)) => Ok(update),
        _ => Err(UpdatePromptKind::CheckFailed {
            reason: "Could not check for updates. Try again.".into(),
        }),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cmd_update_check(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<UpdatePromptKind, AppError> {
    let lease = Lease::capture(&state, "cmd_update_check")?;
    let coordinator = &state.updater;
    let check = coordinator.begin_check()?;
    let checked = tokio::select! {
        biased;
        error = lease.lost(&state) => return Err(error),
        checked = check_update(env!("TAURI_UPDATER_PUBKEY"), || async {
            app.updater_builder()
                .configure_client(secure_transport)
                // The plugin calls this before the fallible ShellExecute.
                .on_before_exit(|| {})
                .build()
                .map_err(|_| ())?
                .check().await.map_err(|_| ())
        }) => checked,
    };
    let _continuity = state.auth_before_replacement()?;
    lease.check_held(&state)?;
    let (offer, result) = match checked {
        Ok(Some(update)) => {
            let offer_id = uuid::Uuid::new_v4().to_string();
            let result = UpdatePromptKind::UpdateAvailable {
                offer_id: offer_id.clone(),
                version: update.version.clone(),
                notes: update.body.clone(),
            };
            (
                Some(Offer {
                    id: offer_id,
                    lease,
                    update,
                }),
                result,
            )
        }
        Ok(None) => (None, UpdatePromptKind::UpToDate),
        Err(result) => (None, result),
    };
    check.publish(offer)?;
    Ok(result)
}

struct PackageBuffer {
    bytes: Vec<u8>,
    limit: usize,
}

impl PackageBuffer {
    fn new(total: Option<u64>, limit: usize) -> Result<Self, AppError> {
        if total.is_some_and(|total| total > limit as u64) {
            return Err(package_too_large());
        }
        Ok(Self {
            bytes: Vec::new(),
            limit,
        })
    }

    fn push(&mut self, chunk: &[u8]) -> Result<(), AppError> {
        let required = self
            .bytes
            .len()
            .checked_add(chunk.len())
            .filter(|&len| len <= self.limit)
            .ok_or_else(package_too_large)?;
        if required > self.bytes.capacity() {
            let capacity = required
                .max(self.bytes.capacity().saturating_mul(2))
                .min(self.limit);
            self.bytes
                .try_reserve_exact(capacity - self.bytes.len())
                .map_err(|_| download_error())?;
        }
        self.bytes.extend_from_slice(chunk);
        Ok(())
    }
}

fn package_too_large() -> AppError {
    AppError::Validation("Update package exceeds the download size limit".into())
}

fn download_error() -> AppError {
    AppError::Validation("Could not download the update. Try again.".into())
}

async fn within<T>(
    stall: Duration,
    step: impl std::future::Future<Output = Result<T, AppError>>,
) -> Result<T, AppError> {
    tokio::time::timeout(stall, step)
        .await
        .map_err(|_| AppError::Validation("Update download timed out. Try again.".into()))?
}

async fn download(
    update: &Update,
    operation_id: &str,
    progress: &Channel<UpdateProgress>,
) -> Result<Vec<u8>, AppError> {
    let mut client = secure_transport(reqwest::Client::builder())
        .user_agent("tauri-plugin-updater/2.14.1")
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd();
    if update.no_proxy {
        client = client.no_proxy();
    } else if let Some(proxy) = &update.proxy {
        client = client.proxy(reqwest::Proxy::all(proxy.as_str()).map_err(|_| download_error())?);
    }
    let mut headers = update.headers.clone();
    headers
        .entry(ACCEPT)
        .or_insert(HeaderValue::from_static("application/octet-stream"));
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    let request = client
        .build()
        .map_err(|_| download_error())?
        .get(update.download_url.clone())
        .headers(headers);
    let mut response = within(STALL_TIMEOUT, async {
        request.send().await.map_err(|_| download_error())
    })
    .await?;
    if !response.status().is_success() {
        return Err(download_error());
    }
    let total = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse::<u64>().ok());
    let mut body = PackageBuffer::new(total, PACKAGE_LIMIT)?;
    let report = |received_bytes| {
        let _ = progress.send(UpdateProgress::Downloading {
            operation_id: operation_id.to_owned(),
            received_bytes,
            total_bytes: total,
        });
    };
    report(0);
    let mut last = Instant::now();
    while let Some(chunk) = within(STALL_TIMEOUT, async {
        response.chunk().await.map_err(|_| download_error())
    })
    .await?
    {
        body.push(&chunk)?;
        if last.elapsed() >= PROGRESS_INTERVAL {
            report(body.bytes.len() as u64);
            last = Instant::now();
        }
    }
    Ok(body.bytes)
}

async fn transfer<T>(
    attempt: &Attempt,
    lease_lost: impl std::future::Future<Output = AppError>,
    download: impl std::future::Future<Output = Result<T, AppError>>,
) -> Result<Option<T>, AppError> {
    tokio::select! {
        biased;
        () = attempt.cancellation() => Ok(None),
        error = lease_lost => Err(error),
        result = download => result.map(Some),
    }
}

fn verify_update(bytes: Vec<u8>, verify: impl FnOnce(&[u8]) -> bool) -> Result<Vec<u8>, AppError> {
    if verify(&bytes) {
        Ok(bytes)
    } else {
        Err(AppError::Validation(
            "Update signature verification failed".into(),
        ))
    }
}

#[cfg(any(windows, test))]
fn windows_install(
    mode: ApplyMode,
    mut set_job: impl FnMut(bool) -> Result<(), AppError>,
    install: impl FnOnce(bool) -> Result<(), AppError>,
) -> Result<(), AppError> {
    set_job(false)?;
    let result = install(mode == ApplyMode::RestartNow);
    if result.is_err() {
        set_job(true)?;
    }
    result
}

fn install_error() -> AppError {
    AppError::Validation("Could not install the update. The app is still open.".into())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cmd_update_apply(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    offer_id: String,
    operation_id: String,
    mode: ApplyMode,
    quit_generation: Option<String>,
    progress: Channel<UpdateProgress>,
) -> Result<ApplyResult, AppError> {
    let lease = Lease::capture(&state, "cmd_update_apply")?;
    if operation_id.is_empty() || operation_id.len() > MAX_IPC_ID_LEN {
        return Err(AppError::Validation("Invalid update operation ID".into()));
    }
    let (update, apply) =
        state
            .updater
            .begin_apply(&offer_id, operation_id, lease, mode, quit_generation)?;
    let Some(bytes) = transfer(
        &apply.attempt,
        lease.lost(&state),
        download(&update, &apply.attempt.id, &progress),
    )
    .await?
    else {
        return Ok(ApplyResult::Cancelled);
    };
    if apply.attempt.is_cancelled() {
        return Ok(ApplyResult::Cancelled);
    }
    lease.check(&state)?;
    let _ = progress.send(UpdateProgress::Verifying {
        operation_id: apply.attempt.id.clone(),
    });
    let verified = tokio::task::spawn_blocking(move || {
        let verified = verify_update(bytes, |bytes| update.verify(bytes).is_ok());
        (apply, update, verified)
    })
    .await
    .map_err(|_| install_error())?;
    let (apply, update, bytes) = verified;
    if apply.attempt.is_cancelled() {
        return Ok(ApplyResult::Cancelled);
    }
    let bytes = bytes?;
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        {
            let _continuity = state.auth_before_replacement()?;
            if !apply.commit(|| lease.check_held(&state))? {
                return Ok(ApplyResult::Cancelled);
            }
        }
        let _ = progress.send(UpdateProgress::Installing {
            operation_id: apply.attempt.id.clone(),
        });
        log::logger().flush();
        #[cfg(windows)]
        windows_install(mode, crate::set_job_kill_on_close, |restart| {
            update
                .restart_after_install(restart)
                .install(&bytes)
                .map_err(|_| install_error())
        })?;
        #[cfg(not(windows))]
        update.install(&bytes).map_err(|_| install_error())?;
        match mode {
            ApplyMode::RestartNow => app.restart(),
            ApplyMode::InstallOnExit => crate::graceful_shutdown(&app),
        }
    })
    .await
    .map_err(|_| install_error())?
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_update_cancel(
    state: tauri::State<'_, AppState>,
    operation_id: String,
) -> Result<(), AppError> {
    ipc_auth::authorize("cmd_update_cancel", &state)?;
    state.updater.cancel(&operation_id);
    Ok(())
}

/// ACL note: commands.toml lists this as `owner` but the return type is a
/// bare `&'static str`, so there is no channel to report a denial without a
/// breaking signature change. The value is the compile-time target triple
/// (e.g. "windows-x86_64") — a build constant, not user or session data — so
/// the over-strict ACL entry is left as-is rather than churning the frontend.
#[tauri::command]
pub fn cmd_current_target() -> &'static str {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE
        .get_or_init(|| tauri_plugin_updater::target().unwrap_or_else(|| "unknown".to_string()))
        .as_str()
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_quit_app(app: tauri::AppHandle, quit_generation: String) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let lease = Lease::capture(&state, "cmd_quit_app")?;
    {
        let _continuity = state.auth_before_replacement()?;
        lease.check_held(&state)?;
        if !state.updater.transition_quit(&quit_generation, true, false) {
            return Err(stale_quit());
        }
    }
    crate::graceful_shutdown(&app);
}

// Keep the filename in sync with the installer hook's legacy and current probes.
pub(crate) const WIPE_MARKER_FILENAME: &str = "pkb-wipe-on-uninstall.marker";
pub(crate) const WIPE_MARKER_CONTENT: &[u8] = b"pkb-wipe-on-uninstall=1\n";

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_request_data_wipe(app: tauri::AppHandle, reason: String) -> Result<(), String> {
    ipc_auth::authorize("cmd_request_data_wipe", app.state::<AppState>().inner())?;
    // Keep the IPC argument for existing callers; consent does not need free text on disk.
    let _ = reason;
    let error = || "Could not record consent to erase app data on uninstall".to_string();
    let dir = app.path().app_data_dir().map_err(|_| error())?;

    #[cfg(target_os = "windows")]
    crate::security::uninstall_data::write_marker(&dir).map_err(|_| error())?;

    #[cfg(not(target_os = "windows"))]
    {
        std::fs::create_dir_all(&dir).map_err(|_| error())?;
        std::fs::write(dir.join(WIPE_MARKER_FILENAME), WIPE_MARKER_CONTENT).map_err(|_| error())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEASE: Lease = Lease {
        generation: 7,
        usb_ticket: None,
    };

    fn publish(coordinator: &UpdateCoordinator<u32>, offer: &str, payload: u32, lease: Lease) {
        coordinator
            .begin_check()
            .unwrap()
            .publish(Some(Offer {
                id: offer.into(),
                lease,
                update: payload,
            }))
            .unwrap();
    }

    #[test]
    fn consent_and_progress_wire_names_are_exact() {
        use serde_json::{json, to_value};

        assert_eq!(
            to_value(UpdatePromptKind::UpdateAvailable {
                offer_id: "offer".into(),
                version: "9.9.9".into(),
                notes: None,
            })
            .unwrap(),
            json!({"kind":"updateAvailable","offerId":"offer","version":"9.9.9","notes":null})
        );
        assert_eq!(
            to_value(UpdateProgress::Downloading {
                operation_id: "op".into(),
                received_bytes: 7,
                total_bytes: None,
            })
            .unwrap(),
            json!({"phase":"downloading","operationId":"op","receivedBytes":7,"totalBytes":null})
        );
        assert_eq!(
            to_value(ApplyResult::Cancelled).unwrap(),
            json!({"kind":"cancelled"})
        );
        assert_eq!(
            to_value(QuitRequest {
                generation: "quit".into(),
                source: QuitSource::Maintenance,
            })
            .unwrap(),
            json!({"generation":"quit","source":"maintenance"})
        );
    }

    #[test]
    fn exact_offer_replacement_and_single_flight() {
        let coordinator = Arc::new(UpdateCoordinator::new());
        publish(&coordinator, "old", 10, LEASE);
        let check = coordinator.begin_check().unwrap();
        assert!(coordinator.begin_check().is_err());
        assert!(coordinator
            .begin_apply("old", "a".into(), LEASE, ApplyMode::RestartNow, None)
            .is_err());
        check.publish(None).unwrap();
        drop(check);
        assert!(coordinator
            .begin_apply("old", "a".into(), LEASE, ApplyMode::RestartNow, None)
            .is_err());
        publish(&coordinator, "new", 20, LEASE);
        assert!(coordinator
            .begin_apply("old", "a".into(), LEASE, ApplyMode::RestartNow, None)
            .is_err());
        let (selected, operation) = coordinator
            .begin_apply("new", "a".into(), LEASE, ApplyMode::RestartNow, None)
            .unwrap();
        assert_eq!(selected, 20);
        assert!(coordinator.begin_check().is_err());
        assert!(coordinator
            .begin_apply("new", "b".into(), LEASE, ApplyMode::RestartNow, None)
            .is_err());
        drop(operation);
        assert!(coordinator.begin_check().is_ok());
    }

    #[test]
    fn stale_cancel_or_old_cleanup_never_clears_new_operation() {
        let coordinator = Arc::new(UpdateCoordinator::new());
        publish(&coordinator, "offer", 1, LEASE);
        let start = |id: &str| {
            coordinator
                .begin_apply("offer", id.into(), LEASE, ApplyMode::RestartNow, None)
                .unwrap()
                .1
        };
        let old = start("old");
        let late_cleanup = ApplyGuard {
            coordinator: coordinator.clone(),
            attempt: old.attempt.clone(),
        };
        coordinator.cancel("old");
        assert!(old.attempt.is_cancelled());
        assert!(!old
            .commit(|| panic!("cancelled operation must not check install admission"))
            .unwrap());
        drop(old);
        let new = start("new");
        coordinator.cancel("old");
        drop(late_cleanup);
        assert!(!new.attempt.is_cancelled());
        assert!(new.commit(|| Ok(())).unwrap());
        coordinator.cancel("new");
        assert!(!new.attempt.is_cancelled());
        assert!(
            new.commit(|| Ok(())).is_err(),
            "only one terminal install wins"
        );
        assert!(coordinator.request_quit(QuitSource::Maintenance).is_none());
    }

    #[tokio::test]
    async fn missing_key_never_starts_check() {
        let result = check_update(" ", || -> std::future::Ready<Result<Option<()>, ()>> {
            panic!("missing key must skip updater I/O")
        })
        .await;
        assert_eq!(result, Err(UpdatePromptKind::Unavailable));
    }

    #[tokio::test]
    async fn stall_deadline_resets_per_step_and_exact_cancel_interrupts_pending_chunk() {
        let stall = Duration::from_millis(200);
        let error = within::<()>(stall, std::future::pending())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("timed out"));
        // A slow but progressing download outlives one stall window in total.
        let started = Instant::now();
        for _ in 0..5 {
            within(stall, async {
                tokio::time::sleep(Duration::from_millis(60)).await;
                Ok(())
            })
            .await
            .unwrap();
        }
        assert!(started.elapsed() > stall);

        let coordinator = Arc::new(UpdateCoordinator::new());
        publish(&coordinator, "offer", 1, LEASE);
        let (_, operation) = coordinator
            .begin_apply("offer", "op".into(), LEASE, ApplyMode::RestartNow, None)
            .unwrap();
        let delayed = || {
            transfer::<()>(
                &operation.attempt,
                std::future::pending(),
                std::future::pending(),
            )
        };
        let (result, ()) = tokio::join!(delayed(), async {
            tokio::task::yield_now().await;
            coordinator.cancel("stale-op");
            assert!(!operation.attempt.is_cancelled());
            coordinator.cancel("op");
        });
        assert!(result.unwrap().is_none());
    }

    #[test]
    fn package_bounds_reject_known_length_and_chunked_overflow_before_append() {
        assert!(PackageBuffer::new(Some(9), 8).is_err());
        let mut body = PackageBuffer::new(None, 8).unwrap();
        body.push(b"123").unwrap();
        body.push(b"45678").unwrap();
        assert!(body.push(b"9").is_err());
        assert_eq!(body.bytes, b"12345678");
    }

    #[test]
    fn failed_signature_never_reaches_fake_installer() {
        let result = verify_update(vec![1, 2, 3], |bytes| {
            assert_eq!(bytes, [1, 2, 3]);
            false
        })
        .and_then(|_| {
            windows_install(
                ApplyMode::RestartNow,
                |_| panic!("unverified data must not change the job"),
                |_| panic!("unverified data must not install"),
            )
        });
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("signature verification failed"));
    }

    #[test]
    fn install_commit_requires_same_active_role_session_and_usb_ticket() {
        use crate::commands::auth::User;
        use crate::security::usb_gate::{Inventory, UsbGate};

        let gate = Arc::new(UsbGate::for_test());
        gate.set_durable_trust(Ok(Default::default()));
        gate.reconcile(gate.native_epoch(), Inventory::new(), &[], false)
            .unwrap();
        let state = AppState {
            usb_gate: Some(gate.clone()),
            ..AppState::default()
        };
        *state.session.lock().unwrap() = Some(User {
            id: 1,
            name: "Stocker".into(),
            role: "stocker".into(),
            is_active: true,
        });
        let lease = Lease::capture(&state, "cmd_update_apply").unwrap();
        let coordinator = Arc::new(UpdateCoordinator::new());
        publish(&coordinator, "offer", 1, lease);
        let (_, guard) = coordinator
            .begin_apply("offer", "op".into(), lease, ApplyMode::RestartNow, None)
            .unwrap();
        let commit = || {
            let _auth = state.auth_before_replacement().unwrap();
            guard.commit(|| lease.check_held(&state))
        };
        state.session.lock().unwrap().as_mut().unwrap().is_active = false;
        assert!(matches!(commit(), Err(AppError::Unauthorized(_))));
        state.session.lock().unwrap().as_mut().unwrap().is_active = true;
        let epoch = gate.interrupt().unwrap();
        gate.reconcile(epoch, Inventory::new(), &[], false).unwrap();
        assert!(matches!(commit(), Err(AppError::UsbSnapshotStale)));
        state
            .session_generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert!(matches!(commit(), Err(AppError::Unauthorized(_))));
        assert!(!coordinator.state.lock().terminal());
    }

    #[test]
    fn windows_failed_launch_restores_job_and_mode_is_exact() {
        for (mode, expected_restart) in [
            (ApplyMode::RestartNow, true),
            (ApplyMode::InstallOnExit, false),
        ] {
            let mut changes = Vec::new();
            let result = windows_install(
                mode,
                |flag| {
                    changes.push(flag);
                    Ok(())
                },
                |restart| {
                    assert_eq!(restart, expected_restart);
                    Err(install_error())
                },
            );
            assert!(result.is_err());
            assert_eq!(changes, [false, true]);
        }
        assert!(windows_install(
            ApplyMode::RestartNow,
            |_| Err(install_error()),
            |_| { panic!("cannot launch if job flag could not be cleared") }
        )
        .is_err());
    }

    #[test]
    fn native_quit_ack_cancel_and_fallback_are_generation_exact() {
        let coordinator = Arc::new(UpdateCoordinator::new());
        publish(&coordinator, "offer", 1, LEASE);
        let user = coordinator.request_quit(QuitSource::User).unwrap();
        let install_on_exit = |generation: &str| {
            coordinator.begin_apply(
                "offer",
                "op".into(),
                LEASE,
                ApplyMode::InstallOnExit,
                Some(generation.into()),
            )
        };
        assert!(
            install_on_exit(&user.generation).is_err(),
            "must hold an acknowledged quit first"
        );
        assert!(!coordinator.acknowledge_quit(&user.generation, true));
        assert!(!coordinator.fallback_quit(&user.generation));
        let (_, old) = install_on_exit(&user.generation).unwrap();
        let maintenance = coordinator.request_quit(QuitSource::Maintenance).unwrap();
        assert!(old.attempt.is_cancelled());
        assert_ne!(user.generation, maintenance.generation);
        coordinator.cancel_quit(&user.generation);
        assert!(!coordinator.acknowledge_quit(&user.generation, false));
        assert!(!coordinator.fallback_quit(&user.generation));
        coordinator.emit_quit_if_current(&user.generation, || panic!("stale quit emitted"));
        let mut emitted = false;
        coordinator.emit_quit_if_current(&maintenance.generation, || emitted = true);
        assert!(emitted);
        assert!(!coordinator.acknowledge_quit(&maintenance.generation, true));
        drop(old);
        assert!(
            install_on_exit(&maintenance.generation).is_err(),
            "maintenance cannot install"
        );
        assert!(!coordinator.fallback_quit(&maintenance.generation));
        assert!(coordinator.transition_quit(&maintenance.generation, true, false));
        assert!(!coordinator.transition_quit(&maintenance.generation, true, false));
    }

    #[test]
    fn native_clean_ack_and_unacknowledged_fallback_only_claim_plain_exit() {
        for clean_ack in [false, true] {
            let coordinator = UpdateCoordinator::<u32>::new();
            let first = coordinator.request_quit(QuitSource::User).unwrap();
            assert!(!coordinator.acknowledge_quit(&first.generation, true));
            coordinator.cancel_quit(&first.generation);
            let current = coordinator.request_quit(QuitSource::User).unwrap();
            coordinator.cancel_quit(&first.generation);
            assert!(!coordinator.fallback_quit(&first.generation));
            assert!(if clean_ack {
                coordinator.acknowledge_quit(&current.generation, false)
            } else {
                coordinator.fallback_quit(&current.generation)
            });
            assert!(coordinator.state.lock().exiting);
            assert!(!coordinator.fallback_quit(&current.generation));
        }
    }
}
