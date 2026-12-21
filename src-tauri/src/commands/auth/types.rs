//! Auth slice — top-level state types (User, Session, AppState, settings cache,
//! bootstrap enum). These are the data shapes other slices read via
//! `State<AppState>` / `current_user` / `current_session`.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::commands::updater::UpdateCoordinator;
use crate::db;
use crate::db::keywrap::PinRole;
use crate::error::AppError;

use super::continuity::Continuity;

// ---------------------------------------------------------------------------
// Session & AppState
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub role: String,
    pub is_active: bool,
}

/// Spec slice plan §1 cross-slice contract:
/// `interface Session { user: User | null; locked: boolean }`
#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub user: Option<User>,
    pub locked: bool,
    pub generation: String,
    pub pin_role: Option<PinRole>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LockNotice {
    pub source_generation: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct UnlockResult {
    pub user: Option<User>,
    pub locked: bool,
    pub pin_role: PinRole,
    pub wipe_triggered: bool,
    pub generation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_from_generation: Option<String>,
}

const SETTINGS_LRU_CAP: usize = 1024;

/// Bounded in-memory settings cache with naive insertion-order eviction.
// ponytail: VecDeque FIFO is enough; real settings are <100 keys.
#[derive(Debug)]
pub struct BoundedSettings {
    map: Mutex<HashMap<String, Value>>,
    order: Mutex<VecDeque<String>>,
}

pub struct BoundedSettingsGuard<'a> {
    guard: std::sync::MutexGuard<'a, HashMap<String, Value>>,
    parent: &'a BoundedSettings,
}

impl BoundedSettings {
    pub fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
            order: Mutex::new(VecDeque::new()),
        }
    }

    pub fn lock(&self) -> std::sync::LockResult<BoundedSettingsGuard<'_>> {
        match self.map.lock() {
            Ok(g) => Ok(BoundedSettingsGuard {
                guard: g,
                parent: self,
            }),
            Err(e) => {
                let inner = e.into_inner();
                let guard = BoundedSettingsGuard {
                    guard: inner,
                    parent: self,
                };
                Err(std::sync::PoisonError::new(guard))
            }
        }
    }
}

impl Default for BoundedSettings {
    fn default() -> Self {
        let s = Self::new();
        {
            let mut guard = s.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert("scanner_min_length".into(), Value::Number(4.into()));
            guard.insert("scanner_avg_ms_per_char".into(), Value::Number(25.into()));
            guard.insert("scanner_terminator".into(), Value::String("enter".into()));
            guard.insert("scanner_timeout_ms".into(), Value::Number(200.into()));
            guard.insert(
                "scanner_max_sd_ms".into(),
                Value::Number(serde_json::Number::from_f64(8.0).unwrap()),
            );
        }
        s
    }
}

impl std::ops::Deref for BoundedSettings {
    type Target = Mutex<HashMap<String, Value>>;
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl std::ops::Deref for BoundedSettingsGuard<'_> {
    type Target = HashMap<String, Value>;
    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl std::ops::DerefMut for BoundedSettingsGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

impl Drop for BoundedSettingsGuard<'_> {
    fn drop(&mut self) {
        let Ok(mut order) = self.parent.order.lock() else {
            return;
        };
        // ponytail: O(n) reconcile; cap is tiny.
        let keys: Vec<String> = self.guard.keys().cloned().collect();
        for key in keys {
            if !order.contains(&key) {
                order.push_back(key);
            }
        }
        while self.guard.len() > SETTINGS_LRU_CAP {
            let Some(key) = order.pop_front() else {
                break;
            };
            if self.guard.remove(&key).is_some() {
                crate::obs::audit_event("AUDIT", &format!("[settings] LRU evicted key={key}"));
            }
        }
    }
}

pub struct AppState {
    pub db: Mutex<Option<db::Db>>,
    pub session: Mutex<Option<User>>,
    #[doc(hidden)]
    pub session_generation: AtomicU64,
    #[doc(hidden)]
    pub continuity: parking_lot::Mutex<Continuity>,
    #[doc(hidden)]
    pub usb_gate: Option<Arc<crate::security::usb_gate::UsbGate>>,
    pub last_activity: Arc<std::sync::atomic::AtomicU64>,
    pub db_path: Mutex<Option<PathBuf>>,
    pub failed_attempts: Mutex<u32>,
    /// Runtime settings (scanner params, theme, etc.).
    pub settings: BoundedSettings,
    /// Routing and partial scans are revoked together on every session transition.
    pub scanner: parking_lot::Mutex<crate::scan::Scanner>,
    /// Timestamp of last successful backup (unix ms).
    pub last_backup_unix_ms: Mutex<Option<i64>>,
    /// Whether the last backup taken this session was keyed with the recovery
    /// passphrase (portable) rather than the SQLCipher DEK (machine-bound).
    pub last_backup_portable: Mutex<Option<bool>>,
    pub recovery_passphrase: Mutex<Option<Zeroizing<String>>>,
    /// RAM-only typed BACKUP phrase (D1: separate from the owner RECOVERY
    /// secret — never copied into `recovery_passphrase`). Set by a successful
    /// manual `backup_now` so the scheduler can seal later archives without a
    /// fresh human phrase; cleared on Lock/restart. Backs status booleans only,
    /// never exposed.
    pub backup_passphrase: Mutex<Option<Zeroizing<String>>>,
    /// Timestamp of last successful test-restore (unix ms).
    pub last_test_restore_unix_ms: Mutex<Option<i64>>,
    /// audit(F8): Tray icon init outcome. Values: "uninitialized" | "ok" |
    /// "unavailable". Surfaced via `master_health` so Settings → Master Health
    /// can show "Tray: unavailable" instead of a silent drop on platforms
    /// where the tray subsystem fails to register.
    pub tray_status: Mutex<&'static str>,
    /// Session-bound update and quit coordinator. Driven by
    /// `cmd_update_check` and `cmd_update_apply`.
    pub updater: Arc<UpdateCoordinator>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState").finish_non_exhaustive()
    }
}

impl AppState {
    pub(crate) fn locked_session(&self) -> Session {
        Session {
            user: None,
            locked: true,
            generation: self.session_generation().to_string(),
            pin_role: None,
        }
    }

    pub(crate) fn usb_admission(&self) -> Result<Option<u64>, AppError> {
        use crate::security::usb_gate::UsbGateState;
        let Some(gate) = self.usb_gate.as_ref() else {
            return Ok(None);
        };
        if let Some(ticket) = gate.admission() {
            return Ok(Some(ticket));
        }
        Err(match gate.snapshot().state {
            UsbGateState::Checking | UsbGateState::Ready => AppError::UsbChecking,
            UsbGateState::ApprovalRequired => AppError::UsbApprovalRequired,
            UsbGateState::Unavailable | UsbGateState::Unsupported => AppError::UsbUnavailable,
        })
    }

    pub(crate) fn check_usb_admission(&self, ticket: Option<u64>) -> Result<(), AppError> {
        match self.usb_admission() {
            Ok(current) if current == ticket => Ok(()),
            Ok(_) => Err(AppError::UsbSnapshotStale),
            Err(e) => Err(e),
        }
    }

    pub(crate) fn session_generation(&self) -> u64 {
        self.session_generation.load(Ordering::SeqCst)
    }

    pub(crate) fn auth_transition(&self) -> parking_lot::MutexGuard<'_, Continuity> {
        self.continuity.lock()
    }

    pub(crate) fn auth_before_replacement(
        &self,
    ) -> Result<parking_lot::MutexGuard<'_, Continuity>, AppError> {
        let continuity = self.auth_transition();
        if continuity.replacing_database() {
            return Err(AppError::Conflict("Database restore is in progress".into()));
        }
        Ok(continuity)
    }

    /// Change the session and invalidate its old generation before releasing the guard.
    pub(crate) fn replace_session(
        &self,
        session: &mut MutexGuard<'_, Option<User>>,
        next: Option<User>,
    ) {
        let mut scanner = self.scanner.lock();
        scanner.disable();
        **session = next;
        self.session_generation.fetch_add(1, Ordering::SeqCst);
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            db: Mutex::new(None),
            session: Mutex::new(None),
            session_generation: AtomicU64::new(0),
            continuity: parking_lot::Mutex::default(),
            usb_gate: None,
            last_activity: Arc::new(std::sync::atomic::AtomicU64::new(now_unix())),
            db_path: Mutex::new(None),
            failed_attempts: Mutex::new(0),
            settings: BoundedSettings::default(),
            scanner: Default::default(),
            last_backup_unix_ms: Mutex::new(None),
            last_backup_portable: Mutex::new(None),
            last_test_restore_unix_ms: Mutex::new(None),
            recovery_passphrase: Mutex::new(None),
            backup_passphrase: Mutex::new(None),
            tray_status: Mutex::new("uninitialized"),
            updater: Arc::new(UpdateCoordinator::new()),
        }
    }
}

// ---------------------------------------------------------------------------
// Bootstrap enum
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Bootstrap {
    FirstLaunch,
    Locked,
    Unlocked {
        user_id: i64,
        user: String,
        role: String,
        generation: String,
        pin_role: PinRole,
    },
    /// Keystore file exists but could not be decrypted (DPAPI/keychain mismatch).
    /// The DB is intact — do NOT auto-wipe. Let the user confirm an explicit wipe
    /// or restore from recovery. Serialises as { kind: "keystore_error", reason: "..." }.
    KeystoreError {
        reason: String,
    },
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
