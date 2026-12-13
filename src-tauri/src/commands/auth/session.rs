//! Auth slice — session orchestration.
//!
//! Exposes `current_session` (the spec-shaped `{ user, locked }` view),
//! `current_user` (the `AppHandle`-bound slice-A reader), and `verify_owner_pin`
//! (used by privileged operations like backdated returns).

use std::path::PathBuf;
use std::{collections::BTreeSet, path::Path};

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tauri::{AppHandle, Emitter, Manager, State};
use zeroize::Zeroizing;

use crate::error::AppError;
use crate::security::usb_gate::{
    Fingerprint, GateError, RememberScope, UsbGateFault, UsbGateState, UsbGateStatus,
};

use super::continuity::Continuity;
use super::keystore::{
    commit_usb_store, open_usb_store, read_keywrap_from_keystore, read_lockout_from_keystore,
    verify_usb_store_current,
};
use super::lockout::{
    check_lockout, clear_lockout, is_session_expired, record_pin_failure, record_usb_pin_failure,
    validate_owner_pin,
};
use super::types::{AppState, Session, User};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsbApproval {
    revision: String,
    devices: Vec<UsbApprovalDevice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UsbApprovalDevice {
    attachment_id: String,
    remember: bool,
}

#[derive(Serialize)]
pub struct UsbTrustEntry {
    enrollment_id: uuid::Uuid,
    scope: keywrap::UsbTrustScope,
    label: &'static str,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_usb_gate_status(state: State<'_, AppState>) -> UsbGateStatus {
    state
        .usb_gate
        .as_ref()
        .map(|gate| gate.snapshot())
        .unwrap_or(UsbGateStatus {
            state: UsbGateState::Unsupported,
            revision: "unsupported".into(),
            fault: None,
            pending: Vec::new(),
            incident_review_required: false,
        })
}

fn fingerprints(entries: &[keywrap::UsbEnrollment]) -> BTreeSet<Fingerprint> {
    entries
        .iter()
        .filter_map(|entry| {
            let mut fingerprint = [0; 32];
            hex::decode_to_slice(&entry.fingerprint, &mut fingerprint).ok()?;
            Some(fingerprint)
        })
        .collect()
}

fn usb_error(error: GateError) -> AppError {
    match error {
        GateError::Stale => {
            log::warn!(
                "[USB] stage=approval_snapshot stale: the device list changed during sign-in"
            );
            AppError::UsbSnapshotStale
        }
        GateError::InvalidSelection => {
            log::warn!(
                "[USB] stage=approval_selection invalid: the approved list no longer matches the pending devices"
            );
            AppError::UsbSnapshotStale
        }
        GateError::Unavailable => {
            log::warn!("[USB] stage=gate_unavailable: the USB trust store could not be read");
            AppError::UsbUnavailable
        }
    }
}

fn usb_store_error(error: AppError) -> AppError {
    if error.is_usb_gate() {
        error
    } else {
        AppError::UsbUnavailable
    }
}

fn usb_pin_error(error: AppError) -> AppError {
    match error {
        AppError::WrongPin
        | AppError::LockedOut { .. }
        | AppError::InvalidPinFormat
        | AppError::Unauthorized(_) => error,
        _ => usb_store_error(error),
    }
}

fn usb_store(
    gate: Option<&crate::security::usb_gate::UsbGate>,
    path: &Path,
) -> Result<(super::keystore::KeystoreConn, Vec<keywrap::UsbEnrollment>), AppError> {
    let read = open_usb_store(path).and_then(|conn| {
        let entries = keywrap::read_usb_trust(&conn)?;
        Ok((conn, entries))
    });
    read.map_err(|error| {
        log::warn!("[USB] stage=keystore_read: the USB trust store could not be read: {error}");
        if let Some(gate) = gate {
            gate.set_durable_trust(Err(UsbGateFault::Keystore));
        }
        AppError::UsbUnavailable
    })
}

/// Refresh the native filter from the sealed store, never the shop database.
pub(crate) fn refresh_usb_trust(state: &AppState, db_path: Option<&Path>) -> Result<(), AppError> {
    let Some(gate) = state.usb_gate.as_ref() else {
        return Ok(());
    };
    if gate.snapshot().state == UsbGateState::Unsupported {
        return Ok(());
    }
    let trust = match db_path {
        Some(path) => open_usb_store(path)
            .and_then(|conn| keywrap::read_usb_trust(&conn))
            .map(|entries| fingerprints(&entries))
            .map_err(|_| UsbGateFault::Keystore),
        None => Ok(BTreeSet::new()),
    };
    let available = trust.is_ok();
    gate.set_durable_trust(trust);
    available.then_some(()).ok_or(AppError::UsbUnavailable)
}

type UsbApprovedSession = (crate::db::Db, User, Option<String>);

/// Bounded wait for an in-flight native scan, below the monitor's 5 s deadline.
const USB_SCAN_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

pub(crate) fn authorize_usb_unlock(
    state: &AppState,
    db_path: &Path,
    pin: &str,
    staff_pin: Option<&str>,
    approval: Option<UsbApproval>,
    continuity: &mut Continuity,
) -> Result<(Option<u64>, Option<UsbApprovedSession>), AppError> {
    let Some(approval) = approval else {
        refresh_usb_trust(state, Some(db_path))?;
        return Ok((state.usb_admission()?, None));
    };
    let gate = state.usb_gate.as_ref().ok_or(AppError::UsbUnavailable)?;
    if approval.revision.len() > 128
        || approval.devices.len() > crate::security::usb_gate::MAX_DEVICES
        || approval.devices.iter().any(|d| d.attachment_id.len() > 128)
        || state
            .db
            .lock()
            .map_err(|_| AppError::UsbUnavailable)?
            .is_some()
    {
        return Err(AppError::UsbSnapshotStale);
    }
    let generation = state.session_generation();
    let ids: Vec<_> = approval
        .devices
        .iter()
        .map(|d| d.attachment_id.clone())
        .collect();
    gate.wait_for_scan(USB_SCAN_WAIT);
    let stage = gate
        .stage_approval(&approval.revision, &ids)
        .map_err(usb_error)?;
    // The trust store must exist under one of its two names. An install that
    // only carries the migrated `<db>.<ks_ext>` file is readable and must not
    // become a permanent blocker.
    if super::keystore::usb_store_path(db_path).is_err() {
        gate.set_durable_trust(Err(UsbGateFault::Keystore));
        log::warn!("[USB] stage=keystore_missing: no USB trust store next to the shop database");
        return Err(AppError::UsbUnavailable);
    }
    let (conn, mut entries) = usb_store(Some(gate), db_path)?;
    gate.set_durable_trust(Ok(fingerprints(&entries)));
    // The approval is bound to the pending-set revision, not the native epoch:
    // an event that leaves the pending set unchanged keeps the stage valid.
    let check_stage = || {
        gate.wait_for_scan(USB_SCAN_WAIT);
        if state.session_generation() != generation || !gate.validate_stage(&stage) {
            log::warn!(
                "[USB] stage=approval_recheck: the USB state moved while the PIN was verified"
            );
            return Err(AppError::UsbSnapshotStale);
        }
        Ok(())
    };
    check_stage()?;
    let mut remembered = false;
    for device in approval.devices.iter().filter(|device| device.remember) {
        let candidate = stage
            .remembered_candidate(&device.attachment_id)
            .ok_or(AppError::UsbSnapshotStale)?;
        let fingerprint = hex::encode(candidate.fingerprint);
        if !entries.iter().any(|entry| entry.fingerprint == fingerprint) {
            if entries.len() == keywrap::MAX_USB_ENROLLMENTS {
                return Err(AppError::UsbUnavailable);
            }
            entries.push(keywrap::UsbEnrollment {
                enrollment_id: uuid::Uuid::new_v4(),
                scope: match candidate.scope {
                    RememberScope::Device => keywrap::UsbTrustScope::Device,
                },
                fingerprint,
            });
            remembered = true;
        }
    }
    let now = super::types::now_unix();
    let locked_until = keywrap::read_lockout(&conn, 1)
        .optional()
        .map_err(|_| AppError::UsbUnavailable)?
        .and_then(|row| row.locked_until)
        .and_then(|until| u64::try_from(until).ok());
    if let Some(until) = locked_until.filter(|until| *until > now) {
        return Err(AppError::LockedOut {
            until: until.saturating_mul(1000),
        });
    }
    validate_owner_pin(pin)?;
    if let Some(staff_pin) = staff_pin {
        validate_owner_pin(staff_pin)?;
    }
    let result = crate::security::pin_entry::classify_pin(&conn, pin);
    check_stage()?;
    let matched = match result {
        Ok(matched) if matched.is_real_owner() => matched,
        Ok(_) | Err(AppError::WrongPin) => {
            drop(conn);
            return record_usb_pin_failure(db_path, state, continuity, locked_until.is_some())
                .map_err(usb_pin_error);
        }
        Err(_) => return Err(AppError::UsbUnavailable),
    };
    let db = crate::db::Db::open_existing(db_path, &matched.dek)
        .map_err(|_| AppError::UsbUnavailable)?;
    let identity =
        super::commands::prepare_unlock_user(&db, continuity, keywrap::PinRole::Real, staff_pin);
    check_stage()?;
    let (user, _) = match identity {
        Ok(identity) => identity,
        Err(AppError::WrongPin) => {
            drop(conn);
            return record_usb_pin_failure(db_path, state, continuity, locked_until.is_some())
                .map_err(usb_pin_error);
        }
        Err(error) => return Err(error),
    };
    let mut durable = None;
    if remembered {
        durable = Some(Ok(fingerprints(&entries)));
        commit_usb_store(db_path, conn, entries, check_stage).map_err(usb_store_error)?;
    } else {
        verify_usb_store_current(db_path, &conn).map_err(usb_store_error)?;
    }
    if state.session_generation() != generation {
        return Err(AppError::UsbSnapshotStale);
    }
    gate.wait_for_scan(USB_SCAN_WAIT);
    let ticket = gate.approve(stage, durable).map_err(usb_error)?;
    // Any event after the commit closes admission until its scan; fail closed.
    match state.check_usb_admission(Some(ticket)) {
        Err(AppError::UsbUnavailable) => return Err(AppError::UsbUnavailable),
        Err(_) => return Err(AppError::UsbSnapshotStale),
        Ok(()) => {}
    }
    Ok((Some(ticket), Some((db, user, None))))
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_usb_trust_list(state: State<'_, AppState>) -> Result<Vec<UsbTrustEntry>, AppError> {
    let generation = state.session_generation();
    let ticket = state.usb_admission()?;
    crate::security::ipc_auth::authorize("cmd_usb_trust_list", &state)?;
    let continuity = state.auth_before_replacement()?;
    real_owner_id(&state, &continuity, generation)?;
    let gate = state.usb_gate.as_deref().ok_or(AppError::UsbUnavailable)?;
    if gate.snapshot().state == UsbGateState::Unsupported {
        return Err(AppError::UsbUnavailable);
    }
    let path = state
        .db_path
        .lock()
        .map_err(|_| AppError::UsbUnavailable)?
        .clone()
        .ok_or(AppError::NoDb)?;
    let (_, entries) = usb_store(Some(gate), &path)?;
    state.check_usb_admission(ticket)?;
    Ok(entries
        .into_iter()
        .map(|entry| UsbTrustEntry {
            enrollment_id: entry.enrollment_id,
            scope: entry.scope,
            label: match entry.scope {
                keywrap::UsbTrustScope::Device => "Remembered USB device",
                keywrap::UsbTrustScope::Port => "Remembered USB port",
            },
        })
        .collect())
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_usb_trust_revoke<R: tauri::Runtime>(
    state: State<'_, AppState>,
    app: AppHandle<R>,
    enrollment_id: uuid::Uuid,
    owner_pin: String,
) -> Result<(), AppError> {
    let pin = Zeroizing::new(owner_pin);
    let generation = state.session_generation();
    let ticket = state.usb_admission()?;
    crate::security::ipc_auth::authorize("cmd_usb_trust_revoke", &state)?;
    {
        let mut continuity = state.auth_before_replacement()?;
        let gate = state.usb_gate.as_ref().ok_or(AppError::UsbUnavailable)?;
        if gate.snapshot().state == UsbGateState::Unsupported {
            return Err(AppError::UsbUnavailable);
        }
        real_owner_with_pin(&state, &mut continuity, generation, &pin).map_err(usb_pin_error)?;
        let verified =
            verify_owner_keywrap(&state, &pin, &mut continuity).map_err(usb_pin_error)?;
        let (conn, mut entries) = usb_store(Some(gate), &verified.db_path)?;
        let index = entries
            .iter()
            .position(|entry| entry.enrollment_id == enrollment_id)
            .ok_or_else(|| AppError::NotFound("USB enrollment".into()))?;
        let removed = entries.remove(index);
        let mut key = [0; 32];
        hex::decode_to_slice(&removed.fingerprint, &mut key)
            .map_err(|_| AppError::UsbUnavailable)?;
        let trust = fingerprints(&entries);
        commit_usb_store(&verified.db_path, conn, entries, || {
            state.check_usb_admission(ticket)
        })
        .map_err(usb_store_error)?;
        let _ = gate.revoke(&key);
        gate.set_durable_trust(Ok(trust));
    }
    if state.usb_admission().is_err() {
        if let Some(notice) = super::commands::lock_for_usb(&state)? {
            let _ = app.emit("app://session-locked", notice);
        }
    }
    let _ = app.emit("app://usb-gate-changed", ());
    Ok(())
}

/// Return the current session (spec-shaped: `{ user, locked }`).
///
/// ACL: `public` per commands.toml — intentionally unauthenticated; it reports
/// whether a session exists and never returns privileged data.
#[tauri::command(rename_all = "snake_case")]
pub fn current_session(state: State<AppState>) -> Result<Session, AppError> {
    super::lockout::build_session(&state)
}

/// Verify an owner PIN without unlocking or mutating session state.
/// Used by privileged operations (e.g., backdated sales returns) that need
/// an extra owner approval step.
pub fn verify_owner_pin(state: &AppState, pin: &str) -> Result<(), AppError> {
    let mut continuity = state.auth_before_replacement()?;
    verify_owner_keywrap(state, pin, &mut continuity).map(|_| ())
}

/// Caller holds the continuity guard, but no DB, session or path mutex.
pub(crate) fn real_owner_id(
    state: &AppState,
    continuity: &Continuity,
    generation: u64,
) -> Result<i64, AppError> {
    if state.session_generation() != generation
        || is_session_expired(state)
        || continuity.pin_role() != Some(keywrap::PinRole::Real)
    {
        return Err(AppError::Unauthorized("owner verification failed".into()));
    }
    state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?
        .as_ref()
        .filter(|user| user.is_active && user.role == "owner")
        .map(|user| user.id)
        .ok_or_else(|| AppError::Unauthorized("owner verification failed".into()))
}

/// [`real_owner_id`] for a command that also takes the owner PIN. A decoy or
/// duress session is refused through [`verify_owner_keywrap`], so it looks
/// and counts exactly like a wrong owner PIN in a real session.
pub(crate) fn real_owner_with_pin(
    state: &AppState,
    continuity: &mut Continuity,
    generation: u64,
    pin: &str,
) -> Result<i64, AppError> {
    real_owner_id(state, continuity, generation).or_else(|refused| {
        if matches!(
            continuity.pin_role(),
            Some(keywrap::PinRole::Decoy | keywrap::PinRole::Duress)
        ) {
            verify_owner_keywrap(state, pin, continuity)?;
        }
        Err(refused)
    })
}

pub(crate) struct VerifiedOwnerKeywrap {
    pub db_path: PathBuf,
    pub row: keywrap::KeywrapRow,
    pub dek: Zeroizing<[u8; 32]>,
}

/// Verify credentials against the live store under the caller's auth guard.
/// Failed PIN handling may need to take the database and session locks.
pub(crate) fn verify_owner_keywrap(
    state: &AppState,
    pin: &str,
    continuity: &mut Continuity,
) -> Result<VerifiedOwnerKeywrap, AppError> {
    let deceptive = matches!(
        continuity.pin_role(),
        Some(keywrap::PinRole::Decoy | keywrap::PinRole::Duress)
    );
    validate_owner_pin(pin)?;

    let db_path = state
        .db_path
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?
        .clone()
        .ok_or(AppError::NoDb)?;

    check_lockout(&db_path, state)?;
    let pending_failures = match read_lockout_from_keystore(&db_path) {
        Ok(row) if row.deception_mode != 0 => return Err(AppError::WrongPin),
        Ok(row) => row.failed_attempts != 0,
        Err(AppError::Db(rusqlite::Error::QueryReturnedNoRows)) => false,
        Err(e) => return Err(e),
    };

    let row = read_keywrap_from_keystore(&db_path)?;
    if deceptive {
        // A decoy or duress session refuses every owner PIN exactly as a real
        // session refuses a wrong one: same KDF cost, same failure counter,
        // same lockout. The real key is never unwrapped here.
        if let Ok(params) = serde_json::from_slice(&row.pin_params) {
            if let Ok(mut burn) =
                crate::crypto::kdf::derive_pin_kek(pin, &crate::crypto::kdf::random_salt(), &params)
            {
                crate::crypto::kdf::zeroize_key(&mut burn);
            }
        }
        return record_pin_failure(&db_path, state, continuity, AppError::WrongPin);
    }
    if row.role != keywrap::PinRole::Real {
        return Err(AppError::Unauthorized("owner verification failed".into()));
    }
    let dek = match keywrap::unwrap_with_pin(&row, pin) {
        Ok(dek) => dek,
        Err(AppError::WrongPin) => {
            return record_pin_failure(&db_path, state, continuity, AppError::WrongPin)
        }
        Err(e) => return Err(e),
    };
    let matches_live = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("database lock poisoned".into()))?
        .as_ref()
        .is_some_and(|db| bool::from(db.dek().ct_eq(&*dek)));
    if !matches_live {
        return Err(AppError::Unauthorized("owner verification failed".into()));
    }
    let memory_failures = *state
        .failed_attempts
        .lock()
        .map_err(|_| AppError::Internal("failed attempts lock poisoned".into()))?;
    if pending_failures || memory_failures != 0 {
        clear_lockout(&db_path, state)?;
    }
    Ok(VerifiedOwnerKeywrap { db_path, row, dek })
}

/// Free function for cross-slice middleware (slice plan §1 contract):
/// `pub fn current_user(ctx: &AppHandle) -> Result<User>`.
///
/// Slice B/C/D call this from axum middleware/extractors to enforce role gates.
pub fn current_user(ctx: &AppHandle) -> Result<User, AppError> {
    let state = ctx.state::<AppState>();
    let ticket = state.usb_admission()?;
    let session = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    state.check_usb_admission(ticket)?;
    session.clone().ok_or(AppError::NotUnlocked)
}

// Re-export keywrap so verify_owner_pin can use it via this module's import.
use crate::db::keywrap;

#[cfg(test)]
mod usb_tests {
    use super::*;
    use crate::security::usb_gate::{Inventory, Observation, UsbGate};
    use std::sync::Arc;

    #[cfg(not(windows))]
    #[test]
    fn first_launch_with_usb_approval_pending_seals_owner_and_stays_locked() {
        use crate::commands::recovery::usb_test_support::{
            app_with_usb_gate, assert_locked_then_approve, attach_unknown_usb,
        };

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shop.db");
        let (app, gate) = app_with_usb_gate();
        let state = app.state::<AppState>();
        attach_unknown_usb(&state, &gate);

        let pin = "123456";
        let phrase = "test recovery phrase";
        let setup = crate::commands::recovery::first_launch_setup_at_path(
            &state,
            &path,
            pin.into(),
            phrase.into(),
            "Test Shop".into(),
            "".into(),
            "".into(),
            None,
        )
        .unwrap();
        assert!(setup.locked && setup.user.is_none() && setup.pin_role.is_none());
        let row = read_keywrap_from_keystore(&path).unwrap();
        assert_eq!(row.role, keywrap::PinRole::Real);
        let dek = keywrap::unwrap_with_pin(&row, pin).unwrap();
        assert_eq!(*dek, *keywrap::unwrap_with_recovery(&row, phrase).unwrap());
        assert!(keywrap::read_usb_trust(&open_usb_store(&path).unwrap())
            .unwrap()
            .is_empty());
        assert_locked_then_approve(state, &gate, pin);
    }

    /// An event still being scanned when the owner submits is waited for: a
    /// keyboard keeps the approval, a reviewed device makes it stale.
    #[cfg(not(windows))]
    #[test]
    fn in_flight_usb_event_is_classified_before_approval_commits() {
        use crate::commands::recovery::usb_test_support::{app_with_usb_gate, attach_unknown_usb};
        use crate::security::usb_classify::{UsbDeviceClass, UsbDeviceDescriptor};

        for benign in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("shop.db");
            let (app, gate) = app_with_usb_gate();
            let state = app.state::<AppState>();
            attach_unknown_usb(&state, &gate);
            crate::commands::recovery::first_launch_setup_at_path(
                &state,
                &path,
                "123456".into(),
                "test recovery phrase".into(),
                "Test Shop".into(),
                "".into(),
                "".into(),
                None,
            )
            .unwrap();
            let status = gate.snapshot();
            let approval = UsbApproval {
                revision: status.revision.clone(),
                devices: vec![UsbApprovalDevice {
                    attachment_id: status.pending[0].attachment_id.clone(),
                    remember: false,
                }],
            };
            let mut second =
                crate::security::usb_gate::reviewed_device(None, BTreeSet::from([[5; 32]]));
            if benign {
                second.descriptor = UsbDeviceDescriptor {
                    name: "USB Keyboard".into(),
                    class: UsbDeviceClass::Keyboard,
                    auto_allowed: true,
                };
            }
            let inventory = Inventory::from([
                (
                    [1; 32],
                    crate::security::usb_gate::reviewed_device(None, BTreeSet::from([[1; 32]])),
                ),
                ([5; 32], second),
            ]);
            let epoch = gate.interrupt().unwrap();
            let monitor = gate.clone();
            let worker = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                monitor
                    .reconcile(epoch, inventory, &[Observation::Arrival([5; 32])], false)
                    .unwrap()
                    .unwrap();
                monitor.finish_incident_notification(epoch);
            });
            let result = super::super::commands::unlock(
                state.clone(),
                "123456".into(),
                None,
                Some(approval),
            );
            worker.join().unwrap();
            if benign {
                assert!(!result.unwrap().locked);
                assert_eq!(gate.snapshot().state, UsbGateState::Ready);
            } else {
                assert!(matches!(result, Err(AppError::UsbSnapshotStale)));
                assert!(state.session.lock().unwrap().is_none());
                assert_eq!(gate.snapshot().state, UsbGateState::ApprovalRequired);
            }
        }
    }

    #[test]
    fn only_real_locked_pin_approves_exact_usb_snapshot_and_revoke_locks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shop.db");
        let gate = Arc::new(UsbGate::for_test());
        let app = tauri::test::mock_app();
        app.manage(AppState {
            usb_gate: Some(gate.clone()),
            ..AppState::default()
        });
        let state = app.state::<AppState>();
        let setup = crate::commands::recovery::first_launch_setup_at_path(
            &state,
            &path,
            "123456".into(),
            "test recovery phrase".into(),
            "Test Shop".into(),
            "".into(),
            "".into(),
            None,
        )
        .unwrap();
        assert!(setup.locked && setup.user.is_none());
        assert!(state.db.lock().unwrap().is_none());
        let conn = super::super::keystore::open_keystore_for_db_write(&path).unwrap();
        let real = keywrap::read(&conn).unwrap();
        for (role, pin) in [
            (keywrap::PinRole::Decoy, "234567"),
            (keywrap::PinRole::Duress, "345678"),
        ] {
            let mut row = real.clone();
            row.id = role.row_id();
            row.role = role;
            keywrap::rewrap_pin(&mut row, &[77; 32], pin).unwrap();
            keywrap::upsert(&conn, &row).unwrap();
        }
        conn.close().unwrap();

        assert_eq!(
            gate.reconcile(gate.native_epoch(), Inventory::new(), &[], false)
                .unwrap(),
            Some(false)
        );
        super::super::commands::unlock(state.clone(), "123456".into(), None, None).unwrap();
        super::super::commands::create_user(
            state.clone(),
            "Cashier".into(),
            "cashier".into(),
            "456789".into(),
        )
        .unwrap();
        super::super::commands::logout_for_switch(state.clone()).unwrap();
        super::super::commands::login_user(state.clone(), "Cashier".into(), "456789".into())
            .unwrap();

        let inventory = Inventory::from([
            (
                [1; 32],
                crate::security::usb_gate::reviewed_device(
                    Some([3; 32]),
                    BTreeSet::from([[1; 32]]),
                ),
            ),
            (
                [2; 32],
                crate::security::usb_gate::reviewed_device(
                    Some([4; 32]),
                    BTreeSet::from([[2; 32]]),
                ),
            ),
        ]);
        let epoch = gate.interrupt().unwrap();
        let projected = current_session(state.clone()).unwrap();
        assert!(projected.locked && projected.user.is_none());
        assert_eq!(
            gate.reconcile(
                epoch,
                inventory,
                &[Observation::Arrival([1; 32]), Observation::Arrival([2; 32])],
                false,
            )
            .unwrap(),
            Some(true)
        );
        super::super::commands::lock_for_usb(&state)
            .unwrap()
            .unwrap();
        gate.finish_incident_notification(epoch);
        let status = gate.snapshot();
        assert_eq!(status.state, UsbGateState::ApprovalRequired);
        let pick = |devices| UsbApproval {
            revision: status.revision.clone(),
            devices,
        };
        let ids: Vec<_> = status
            .pending
            .iter()
            .map(|device| device.attachment_id.clone())
            .collect();
        let approval = || {
            pick(vec![
                UsbApprovalDevice {
                    attachment_id: ids[0].clone(),
                    remember: true,
                },
                UsbApprovalDevice {
                    attachment_id: ids[1].clone(),
                    remember: false,
                },
            ])
        };
        let before = std::fs::read(super::super::keystore::keystore_path(&path)).unwrap();
        let unlock = |pin: &str, approval| {
            super::super::commands::unlock(state.clone(), pin.into(), None, approval)
        };
        assert!(matches!(
            unlock("123456", None),
            Err(AppError::UsbApprovalRequired)
        ));
        assert!(matches!(
            unlock("123456", Some(pick(Vec::new()))),
            Err(AppError::UsbSnapshotStale)
        ));
        assert_eq!(
            std::fs::read(super::super::keystore::keystore_path(&path)).unwrap(),
            before
        );
        for (n, pin) in ["000000", "234567", "345678"].into_iter().enumerate() {
            assert!(matches!(
                unlock(pin, Some(approval())),
                Err(AppError::WrongPin)
            ));
            assert_eq!(
                read_lockout_from_keystore(&path).unwrap().failed_attempts,
                (n + 1) as i64
            );
            assert!(keywrap::read_usb_trust(&open_usb_store(&path).unwrap())
                .unwrap()
                .is_empty());
            assert!(state.session.lock().unwrap().is_none());
        }
        assert!(matches!(
            super::super::commands::unlock(
                state.clone(),
                "123456".into(),
                Some("000000".into()),
                Some(approval())
            ),
            Err(AppError::WrongPin)
        ));
        assert_eq!(
            read_lockout_from_keystore(&path).unwrap().failed_attempts,
            4
        );
        assert!(keywrap::read_usb_trust(&open_usb_store(&path).unwrap())
            .unwrap()
            .is_empty());
        let staff = super::super::commands::unlock(
            state.clone(),
            "123456".into(),
            Some("456789".into()),
            Some(approval()),
        )
        .unwrap();
        assert_eq!(staff.user.unwrap().role, "cashier");
        assert!(staff.resume_from_generation.is_none());
        assert!(matches!(
            cmd_usb_trust_list(state.clone()),
            Err(AppError::Unauthorized(_))
        ));
        super::super::commands::lock_for_usb(&state)
            .unwrap()
            .unwrap();
        super::super::commands::unlock(state.clone(), "123456".into(), None, None).unwrap();
        let list = cmd_usb_trust_list(state.clone()).unwrap();
        assert_eq!(list.len(), 1);
        let json = serde_json::to_value(&list[0]).unwrap();
        assert_eq!(json["scope"], "device");
        assert!(json.get("fingerprint").is_none());
        cmd_usb_trust_revoke(
            state.clone(),
            app.handle().clone(),
            list[0].enrollment_id,
            "123456".into(),
        )
        .unwrap();
        assert_eq!(gate.snapshot().state, UsbGateState::ApprovalRequired);
        assert!(current_session(state.clone()).unwrap().locked);
        assert!(state.db.lock().unwrap().is_none());
        assert!(keywrap::read_usb_trust(&open_usb_store(&path).unwrap())
            .unwrap()
            .is_empty());
    }
}
