//! Direct-IPC role gates: every sensitive command denied for the wrong role.
//!
//! These tests call the REAL [`authorize`] gate (the same function every Tauri
//! command body must call first) with an in-memory [`AppState`] — no Tauri
//! runtime, no profile HOME, no keyring. They prove that bypassing the UI and
//! invoking a command directly still fails for an unauthorized role.
//!
//! Findings covered: F-01 (`wipe_and_reset` owner-only), F-02c/F-32 (first-
//! launch restore stays public), F-28 (updater is stocker-level), day-close
//! owner-only, session expiry/epoch fencing.

use paintkiduakan_lib::commands::auth::{AppState, User};
use paintkiduakan_lib::security::ipc_auth::{self, Role};
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

/// Mirror of the private `SESSION_TIMEOUT_SECS` in `ipc_auth` (1800 s idle).
const SESSION_TIMEOUT_SECS: u64 = 1800;

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fresh in-memory session state for `role` (`None` = locked / no session).
/// `last_activity` is set to now so the idle fence does not interfere unless
/// a test moves it explicitly.
fn make_state(role: Option<&str>) -> AppState {
    let state: AppState = Default::default();
    if let Some(r) = role {
        let mut session = state.session.lock().unwrap_or_else(|e| e.into_inner());
        *session = Some(User {
            id: 1,
            name: "Test User".into(),
            role: r.into(),
            is_active: true,
        });
    }
    state.last_activity.store(now_unix(), Ordering::Relaxed);
    state
}

fn min_role(cmd: &str) -> Role {
    ipc_auth::COMMAND_ACL
        .iter()
        .find(|e| e.name == cmd)
        .unwrap_or_else(|| panic!("'{cmd}' missing from COMMAND_ACL (default-deny)"))
        .min_role
}

fn assert_denied(state: &AppState, cmd: &str) {
    assert!(
        ipc_auth::authorize(cmd, state).is_err(),
        "'{cmd}' must be denied for this session"
    );
}

fn assert_allowed(state: &AppState, cmd: &str) {
    assert!(
        ipc_auth::authorize(cmd, state).is_ok(),
        "'{cmd}' must be allowed for this session"
    );
}

// ---- ACL pins: the table itself is the contract ----------------------------

/// Owner-only management surface. F-01: `wipe_and_reset` must never be
/// reachable below owner; day-close writes money, so it stays owner-only.
#[test]
fn acl_pins_owner_only_commands() {
    for cmd in [
        "unlock",
        "change_pin",
        "create_user",
        "delete_user",
        "list_users",
        "wipe_and_reset",
        "set_recovery_passphrase",
        "set_setting",
        "backup_now",
        "restore",
        "test_restore",
        "backup_status",
        "master_health",
        "cmd_trigger_day_close",
        "cmd_outstanding_report",
        "cmd_cash_sales_for",
        "cmd_last_opening_for",
        "cmd_backup_gate_check",
        "cmd_list_day_close",
        "cmd_admin_reopen_day",
        "record_vendor_payment",
        "vendor_outstanding",
        "cmd_vendor_ledger",
        "cmd_last_cost",
        "cmd_complete_inward",
        "cmd_purchase_period_summary",
        "cmd_purchase_summary",
        "cmd_adjust_stock",
        "set_group_price",
        "set_variation_price",
        "cmd_create_formula",
        "cmd_update_formula",
        "cmd_deactivate_formula",
        "cmd_reactivate_formula",
        "cmd_import_items_csv",
        "cmd_request_data_wipe",
    ] {
        assert_eq!(min_role(cmd), Role::Owner, "'{cmd}' must be owner-only");
    }
}

/// Cashier operational surface: sales, returns, customers, vendors, reports.
#[test]
fn acl_pins_cashier_commands() {
    for cmd in [
        "cmd_create_sale",
        "cmd_create_sale_return",
        "cmd_convert_quotation",
        "cmd_park_sale",
        "cmd_list_held_bills",
        "cmd_get_held_bill",
        "cmd_convert_held_to_final",
        "cmd_delete_held_bill",
        "cmd_daily_sales",
        "cmd_sales_breakdown",
        "list_vendors",
        "create_customer",
        "update_customer",
        "customer_outstanding",
        "record_customer_payment",
        "cmd_mint_next_sale_no",
        "cmd_list_alerts",
        "cmd_print_receipt",
    ] {
        assert_eq!(
            min_role(cmd),
            Role::Cashier,
            "'{cmd}' must be cashier-level"
        );
    }
}

/// Stocker reference surface, plus F-28: the updater check/apply stays
/// stocker-level (LOW finding, pinned so a silent escalation is caught).
#[test]
fn acl_pins_stocker_commands() {
    for cmd in [
        "list_items",
        "get_item",
        "lookup_item",
        "list_brands",
        "list_units",
        "list_locations",
        "create_item",
        "update_item",
        "create_vendor",
        "update_vendor",
        "cmd_create_inward",
        "cmd_get_purchase",
        "cmd_list_purchases_paged",
        "cmd_list_inward_vendors",
        "cmd_item_ledger_paged",
        "get_setting",
        "cmd_update_check",
        "cmd_update_apply",
        "cmd_quit_app",
    ] {
        assert_eq!(
            min_role(cmd),
            Role::Stocker,
            "'{cmd}' must be stocker-level"
        );
    }
}

/// F-02c / F-32: first-launch restore is intentionally public (no session can
/// exist yet). Pinned so a silent owner-gating does not break fresh setup —
/// and so a silent widening of the public set is caught.
#[test]
fn acl_pins_public_first_launch_surface() {
    for cmd in [
        "app_bootstrap",
        "login_user",
        "first_launch_setup",
        "restore_from_recovery",
        "restore_into_first_launch",
        "current_session",
    ] {
        assert_eq!(min_role(cmd), Role::Public, "'{cmd}' must stay public");
    }
}

// ---- Direct IPC: wrong role must fail --------------------------------------

#[test]
fn stocker_direct_ipc_denied_for_cashier_and_owner_commands() {
    let state = make_state(Some("stocker"));
    // Cashier money movement.
    for cmd in [
        "cmd_create_sale",
        "cmd_create_sale_return",
        "cmd_park_sale",
        "cmd_list_held_bills",
        "cmd_get_held_bill",
        "cmd_convert_held_to_final",
        "cmd_delete_held_bill",
        "cmd_daily_sales",
        "cmd_sales_breakdown",
        "list_vendors",
        "create_customer",
        "record_customer_payment",
    ] {
        assert_denied(&state, cmd);
    }
    // Owner administration and financial writes and reads.
    for cmd in [
        "unlock",
        "change_pin",
        "create_user",
        "backup_now",
        "restore",
        "cmd_trigger_day_close",
        "cmd_cash_sales_for",
        "cmd_complete_inward",
        "cmd_purchase_period_summary",
        "cmd_purchase_summary",
        "cmd_adjust_stock",
        "vendor_outstanding",
        "cmd_last_cost",
        "set_variation_price",
        "record_vendor_payment",
    ] {
        assert_denied(&state, cmd);
    }
}

#[test]
fn stocker_direct_ipc_allowed_for_reference_reads_and_writes() {
    let state = make_state(Some("stocker"));
    for cmd in [
        "list_items",
        "get_item",
        "lookup_item",
        "create_item",
        "update_item",
        "cmd_create_inward",
        "cmd_get_purchase",
        "cmd_list_purchases_paged",
        "cmd_list_inward_vendors",
        "get_setting",
        "logout_for_switch",
    ] {
        assert_allowed(&state, cmd);
    }
}

#[test]
fn cashier_direct_ipc_denied_for_owner_commands() {
    let state = make_state(Some("cashier"));
    for cmd in [
        "unlock",
        "change_pin",
        "create_user",
        "delete_user",
        "wipe_and_reset",
        "set_recovery_passphrase",
        "backup_now",
        "restore",
        "cmd_trigger_day_close",
        "cmd_cash_sales_for",
        "cmd_last_opening_for",
        "cmd_list_day_close",
        "cmd_admin_reopen_day",
        "record_vendor_payment",
        "cmd_last_cost",
        "cmd_complete_inward",
        "cmd_purchase_period_summary",
        "cmd_purchase_summary",
        "cmd_adjust_stock",
        "vendor_outstanding",
        "set_group_price",
        "cmd_create_formula",
    ] {
        assert_denied(&state, cmd);
    }
}

#[test]
fn cashier_direct_ipc_allowed_for_operational_commands() {
    let state = make_state(Some("cashier"));
    for cmd in [
        "cmd_create_sale",
        "cmd_create_sale_return",
        "cmd_park_sale",
        "cmd_list_held_bills",
        "cmd_get_held_bill",
        "cmd_convert_held_to_final",
        "cmd_delete_held_bill",
        "cmd_create_inward",
        "cmd_daily_sales",
        "cmd_sales_breakdown",
        "list_vendors",
        "create_customer",
        "create_vendor",
        "customer_outstanding",
        "lock",
        "logout_for_switch",
    ] {
        assert_allowed(&state, cmd);
    }
}

#[test]
fn owner_direct_ipc_allowed_for_sampled_surface() {
    let state = make_state(Some("owner"));
    for cmd in [
        "unlock",
        "wipe_and_reset",
        "cmd_trigger_day_close",
        "cmd_daily_sales",
        "backup_now",
        "restore",
        "cmd_create_sale",
        "cmd_create_sale_return",
        "list_items",
        "create_item",
        "record_vendor_payment",
        "cmd_update_check",
    ] {
        assert_allowed(&state, cmd);
    }
}

// ---- No session / unknown command ------------------------------------------

#[test]
fn no_session_denied_for_everything_but_public() {
    let state = make_state(None);
    for cmd in [
        "cmd_create_sale",
        "list_items",
        "get_setting",
        "unlock",
        "cmd_trigger_day_close",
        "logout_for_switch",
    ] {
        assert_denied(&state, cmd);
    }
    for cmd in [
        "app_bootstrap",
        "login_user",
        "first_launch_setup",
        "restore_from_recovery",
        "restore_into_first_launch",
        "current_session",
        "log_frontend",
    ] {
        assert_allowed(&state, cmd);
    }
}

#[test]
fn unknown_command_default_denied_even_for_owner() {
    let state = make_state(Some("owner"));
    assert_denied(&state, "cmd_does_not_exist");
    assert_denied(&state, "");
}

#[test]
fn inactive_user_denied_even_as_owner() {
    let state = make_state(Some("owner"));
    {
        let mut session = state.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut user) = *session {
            user.is_active = false;
        }
    }
    assert_denied(&state, "cmd_create_sale");
    assert_denied(&state, "unlock");
}

// ---- Session expiry / epoch fencing ----------------------------------------

/// Stale `last_activity` must deny AND clear the session (fencing, not just a
/// denial). This is the backend half of the idle-lock contract.
#[test]
fn idle_session_expires_and_is_cleared() {
    let state = make_state(Some("owner"));
    state.last_activity.store(
        now_unix().saturating_sub(SESSION_TIMEOUT_SECS + 1),
        Ordering::Relaxed,
    );
    let err = ipc_auth::authorize("cmd_create_sale", &state).unwrap_err();
    assert!(
        err.to_string().contains("session expired"),
        "expected expiry error, got: {err}"
    );
    assert!(
        state
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none(),
        "expired session must be cleared, not merely denied"
    );
}

#[test]
fn session_just_inside_idle_window_still_authorized() {
    let state = make_state(Some("owner"));
    state.last_activity.store(
        now_unix().saturating_sub(SESSION_TIMEOUT_SECS - 1),
        Ordering::Relaxed,
    );
    assert_allowed(&state, "cmd_create_sale");
}

#[test]
fn denial_reasons_distinguish_no_session_from_role() {
    let no_session_err = ipc_auth::authorize("create_user", &make_state(None)).unwrap_err();
    assert!(
        no_session_err.to_string().contains("no session"),
        "got: {no_session_err}"
    );
    let role_err = ipc_auth::authorize("create_user", &make_state(Some("cashier"))).unwrap_err();
    assert!(
        role_err.to_string().contains("insufficient role"),
        "got: {role_err}"
    );
}

// ---- Role hierarchy ---------------------------------------------------------

#[test]
fn role_hierarchy_ordering() {
    assert!(Role::Owner > Role::Cashier);
    assert!(Role::Cashier > Role::Stocker);
    assert!(Role::Stocker > Role::Public);
}
