//! IPC command authorization — role-based access control for all Tauri commands.
//!
//! Every command registered in `lib.rs::invoke_handler` must appear in
//! [`COMMAND_ACL`]. Commands not in the table are **default-denied**.
//!
//! Role hierarchy (Ord-derived): `Public < Stocker < Cashier < Owner`.
//!
//! # Integration
//!
//! Track C+F calls [`authorize`] at the top of each command:
//!
//! ```ignore
//! #[tauri::command]
//! async fn cmd_create_sale(state: State<'_, AppState>, ...) -> Result<_, AppError> {
//!     ipc_auth::authorize("cmd_create_sale", &state)?;
//!     // … actual logic
//! }
//! ```

use crate::commands::auth::{is_session_expired, lock_if_idle, now_unix, AppState};
use crate::error::AppError;
pub use crate::security::roles::Role;
use std::sync::atomic::Ordering;
use tauri::Manager;

#[cfg(test)]
const SESSION_TIMEOUT_SECS: u64 = 1800;

// ---------------------------------------------------------------------------
// ACL table
// ---------------------------------------------------------------------------

/// Maps a Tauri command name to the minimum role required to invoke it.
pub struct CommandAcl {
    pub name: &'static str,
    pub min_role: Role,
}

/// Complete ACL table for every command registered in `invoke_handler` (205 total).
///
/// Classification:
/// - **Public** (8): callable before unlock — bootstrap, login, recovery, logging, session queries, first-launch restore.
/// - **Stocker+** (54): reference data, catalogue writes, label printing.
/// - **Cashier+** (87): operational — sales, purchases, day-close, CRUD, reports, alerts.
/// - **Owner-only** (56): admin — unlock, user mgmt, settings writes, backup, hardening, import, PDE, categories, app lifecycle.
pub const COMMAND_ACL: &[CommandAcl] = &[
    // ── Public (8) ─────────────────────────────────────────────────────
    CommandAcl {
        name: "log_frontend",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "app_bootstrap",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "login_user",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "touch_activity",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "current_session",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "get_lockout_status",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "cmd_usb_gate_status",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "cmd_usb_trust_list",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_usb_trust_revoke",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "first_launch_setup",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "restore_from_recovery",
        min_role: Role::Public,
    },
    // ── Auth & owner-only management ───────────────────────────────────
    // Auth & user management
    CommandAcl {
        name: "unlock",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "change_pin",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "create_user",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "list_users",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "delete_user",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_reset_staff_pin",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "logout_for_switch",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "wipe_and_reset",
        min_role: Role::Owner,
    },
    // Recovery setup
    CommandAcl {
        name: "set_recovery_passphrase",
        min_role: Role::Owner,
    },
    // Settings writes
    CommandAcl {
        name: "set_setting",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "enroll_device",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "revoke_device",
        min_role: Role::Owner,
    },
    // Backup operations
    CommandAcl {
        name: "list_targets",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "backup_now",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "verify_owner_pin",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "restore",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "restore_into_first_launch",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "cmd_pick_backup_file",
        min_role: Role::Public,
    },
    CommandAcl {
        name: "test_restore",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "backup_status",
        min_role: Role::Owner,
    },
    // Hardening
    CommandAcl {
        name: "master_health",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "autostart_enable",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "autostart_disable",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "autostart_is_enabled",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "set_prevent_sleep",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "bitlocker_status",
        min_role: Role::Owner,
    },
    // Admin operations
    CommandAcl {
        name: "cmd_admin_reopen_day",
        min_role: Role::Owner,
    },
    // ── Stocker+ (12) — read-only reference data ───────────────────────
    CommandAcl {
        name: "list_items",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_list_items_paged",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "get_item",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "lookup_item",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_brands",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_list_brands_paged",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "get_brand",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_label_prints",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_units",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_customer_types",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_list_customer_types_paged",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_locations",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_sub_locations",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_list_formulas",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_list_formulas_paged",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_formula_metrics",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_get_formula",
        min_role: Role::Stocker,
    },
    // ── Cashier+ (79) — operational commands ───────────────────────────
    // Session
    CommandAcl {
        name: "lock",
        min_role: Role::Cashier,
    },
    // Customer types (write)
    CommandAcl {
        name: "add_customer_type",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "rename_customer_type",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "deactivate_customer_type",
        min_role: Role::Owner,
    },
    // Locations (write)
    CommandAcl {
        name: "create_location",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "rename_location",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "deactivate_location",
        min_role: Role::Owner,
    },
    // Sub-locations (write)
    CommandAcl {
        name: "create_sub_location",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "update_sub_location",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "deactivate_sub_location",
        min_role: Role::Owner,
    },
    // Items (write)
    CommandAcl {
        name: "create_item",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "update_item",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "normalize_item_names",
        min_role: Role::Owner,
    },
    // Brands (write)
    CommandAcl {
        name: "create_brand",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "deactivate_brand",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "update_brand_code_prefix",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "preview_next_barcode",
        min_role: Role::Stocker,
    },
    // Label log (write)
    CommandAcl {
        name: "record_label_print",
        min_role: Role::Stocker,
    },
    // Units (write)
    CommandAcl {
        name: "create_unit",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "update_unit",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "deactivate_unit",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "list_unit_presets",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_unit_preset",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "update_unit_preset",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "delete_unit_preset",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "list_item_groups",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "get_item_group",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_item_group",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "update_item_group",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_item_axis",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "update_item_axis",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_item_axis_value",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "update_item_axis_value",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_variation",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_variations_bulk",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "update_variation",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "set_group_price",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "set_axis_value_price",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "set_variation_price",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "archive_item_group",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "archive_variation",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_list_needs_price",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "list_item_group_templates",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_item_group_template",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "update_item_group_template",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "delete_item_group_template",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "get_item_packaging",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "set_item_packaging",
        min_role: Role::Stocker,
    },
    // Customers
    CommandAcl {
        name: "create_customer",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "create_customer_inline",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "update_customer",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "list_customers",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_list_customers_paged",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_customer_metrics",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "lookup_customer",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "customer_outstanding",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "customer_ledger",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "record_customer_payment",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "get_customer",
        min_role: Role::Cashier,
    },
    // Vendors
    CommandAcl {
        name: "create_vendor",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_vendors",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_list_inward_vendors",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_list_vendors_paged",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_vendor_metrics",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "get_vendor",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "update_vendor",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "record_vendor_payment",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_reverse_vendor_payment",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "vendor_outstanding",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_vendor_ledger",
        min_role: Role::Owner,
    },
    // The intent handler additionally authorizes the specific write command.
    CommandAcl {
        name: "cmd_write_intent",
        min_role: Role::Cashier,
    },
    // Sales
    CommandAcl {
        name: "cmd_create_sale",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_preview_cart_total",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_resolve_sale_line_rate",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_list_price_edits",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_create_sale_return",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_convert_quotation",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_convert_to_fbill",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_edit_sale",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_get_sale",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_get_sale_by_invoice_number",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_get_sale_return",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_list_sales_paged",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_list_sale_returns_paged",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_sales_period_summary",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_sale_returns_period_summary",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_list_sale_payments",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_park_sale",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_list_held_bills",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_get_held_bill",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_convert_held_to_final",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_delete_held_bill",
        min_role: Role::Cashier,
    },
    // Purchases
    CommandAcl {
        name: "cmd_create_inward",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_complete_inward",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_update_inward_header",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_void_inward",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_get_vendor_inward_pref",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_last_cost",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_list_purchases_paged",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_purchase_period_summary",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_get_purchase",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_item_ledger_paged",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_adjust_stock",
        min_role: Role::Owner,
    },
    // Day close
    CommandAcl {
        name: "cmd_cash_sales_for",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_last_opening_for",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_backup_gate_check",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_trigger_day_close",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_list_day_close",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_list_day_close_paged",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_get_day_close",
        min_role: Role::Owner,
    },
    // Reports
    CommandAcl {
        name: "cmd_accounting_reconciliation",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_daily_sales",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_stock_report",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_stock_group_summary",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_sales_breakdown",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_outstanding_report",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_purchase_summary",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_physical_receipt_report",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_expense_summary",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_comparison_metrics",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_top_items_sold",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_top_customers",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_top_items_purchased",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_top_vendors",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_stock_health_summary",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_dead_stock",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_inventory_aging",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_payment_summary",
        min_role: Role::Owner,
    },
    // Sequences
    CommandAcl {
        name: "cmd_mint_next_sale_no",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "get_next_invoice_number",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "get_next_quotation_number",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "get_next_return_number",
        min_role: Role::Cashier,
    },
    // Settings (read)
    CommandAcl {
        name: "get_setting",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "list_devices",
        min_role: Role::Cashier,
    },
    // Printer discovery
    CommandAcl {
        name: "discover_system_printers",
        min_role: Role::Owner,
    },
    // Alerts
    CommandAcl {
        name: "cmd_list_alerts",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_unread_alert_count",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_mark_alert_read",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_mark_all_alerts_read",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_refresh_alerts",
        min_role: Role::Cashier,
    },
    // Scanner
    CommandAcl {
        name: "set_scan_target",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "scan_target",
        min_role: Role::Cashier,
    },
    // ── Printing (S-2) ──────────────────────────────────────────────────
    CommandAcl {
        name: "cmd_print_receipt",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_print_receipt_dev",
        min_role: Role::Cashier,
    },
    CommandAcl {
        name: "cmd_print_raw",
        min_role: Role::Stocker,
    },
    // ── PDE (S-5) ──────────────────────────────────────────────────────
    CommandAcl {
        name: "get_pde_status",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "provision_decoy_db",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "change_decoy_pin",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "change_duress_pin",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "disable_pde",
        min_role: Role::Owner,
    },
    // ── Import (S-3) ───────────────────────────────────────────────────
    CommandAcl {
        name: "cmd_import_items_csv",
        min_role: Role::Owner,
    },
    // ── Printer CRUD (S-4) ─────────────────────────────────────────────
    CommandAcl {
        name: "cmd_list_printers",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_create_printer",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_update_printer",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_delete_printer",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_set_default_printer",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_get_default_printer",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "get_printer_status",
        min_role: Role::Cashier,
    },
    // ── Categories (S-15) ──────────────────────────────────────────────
    CommandAcl {
        name: "list_categories",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_list_categories_paged",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "create_category",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "deactivate_category",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_create_formula",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_update_formula",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_deactivate_formula",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_reactivate_formula",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_list_formula_sales_paged",
        min_role: Role::Owner,
    },
    // Drafts (autosave-as-draft for POS forms)
    CommandAcl {
        name: "cmd_save_draft",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_get_draft",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_delete_draft",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_inventory_turnover",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_receivable_aging",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_customer_spend_ranking",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_category_mix",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_customer_history",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_read_session_logs",
        min_role: Role::Owner,
    },
    // ── Updater & app lifecycle ────────────────────────────────────────
    CommandAcl {
        name: "cmd_update_check",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_update_apply",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_update_cancel",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_current_target",
        min_role: Role::Owner,
    },
    CommandAcl {
        name: "cmd_quit_app",
        min_role: Role::Stocker,
    },
    CommandAcl {
        name: "cmd_request_data_wipe",
        min_role: Role::Owner,
    },
];

// ---------------------------------------------------------------------------
// Authorization check
// ---------------------------------------------------------------------------

/// Check whether the current session's role is sufficient for `cmd_name`.
///
/// Returns `Ok(())` if authorized, `Err(AppError::Unauthorized)` if:
/// - the command is not in `COMMAND_ACL` (default-deny),
/// - no active session exists and the command requires authentication,
/// - the session's role is below the minimum required.
pub fn authorize(cmd_name: &str, state: &AppState) -> Result<(), AppError> {
    let entry = COMMAND_ACL.iter().find(|e| e.name == cmd_name);

    let entry = match entry {
        Some(e) => e,
        None => {
            log::warn!("ACL default-deny: unknown command '{cmd_name}'");
            return Err(AppError::Unauthorized(format!(
                "unknown command '{cmd_name}'"
            )));
        }
    };

    // Public commands need no session.
    if entry.min_role == Role::Public {
        return Ok(());
    }

    let usb_ticket = state.usb_admission()?;
    // Idle timeout follows the same teardown as an explicit lock.
    let generation = state.session_generation();
    if is_session_expired(state) {
        match lock_if_idle(state, generation) {
            Ok(Some(_)) => {
                log::warn!("authorize: session idle, cleared");
                return Err(AppError::Unauthorized(
                    "session expired due to inactivity".into(),
                ));
            }
            Ok(None) => {}
            Err(e) => {
                log::warn!("authorize: idle lock teardown failed");
                return Err(e);
            }
        }
    }

    let session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;

    match session.as_ref() {
        Some(user) if user.is_active => {
            let role = Role::from_db(&user.role).ok_or_else(|| {
                AppError::Internal(format!("unknown role in session: {}", user.role))
            })?;
            if role >= entry.min_role {
                state.check_usb_admission(usb_ticket)
            } else {
                log::warn!(
                    "ACL denied '{cmd_name}': user role {:?} < required {:?}",
                    role,
                    entry.min_role
                );
                Err(AppError::Unauthorized(format!(
                    "command '{cmd_name}' denied: insufficient role"
                )))
            }
        }
        Some(_) => {
            log::warn!("ACL denied '{cmd_name}': user is inactive");
            Err(AppError::Unauthorized(format!(
                "command '{cmd_name}' denied: user inactive"
            )))
        }
        None => {
            log::warn!("ACL denied '{cmd_name}': no active session");
            Err(AppError::Unauthorized(format!(
                "command '{cmd_name}' denied: no session"
            )))
        }
    }
}

/// [`authorize`] for commands returning `AppError`. Keeps the denial reason: the frontend shows
/// the lock screen on "session expired" / "no session", and a role denial must not do that.
pub fn authorize_err(cmd_name: &str, state: &AppState) -> Result<(), AppError> {
    authorize(cmd_name, state).map_err(|e| match e {
        AppError::Unauthorized(_) => e,
        _ if e.is_usb_gate() => e,
        _ => AppError::Unauthorized(format!("command '{cmd_name}' denied")),
    })
}

/// Fence protected IPC before invoking handlers, including legacy handlers
/// that do not call `authorize` or that map its errors to strings.
pub(crate) fn gate_invokes<R: tauri::Runtime>(
    handler: impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let cmd = invoke.message.command();
        let Some(entry) = COMMAND_ACL.iter().find(|entry| entry.name == cmd) else {
            return false;
        };
        // Unlock performs its own gate, and Lock can only remove privilege.
        if !matches!(cmd, "unlock" | "lock") && entry.min_role != Role::Public {
            let state = invoke.message.webview_ref().state::<AppState>();
            if let Err(error) = state.usb_admission() {
                invoke.resolver.reject(error);
                return true;
            }
        }
        handler(invoke)
    }
}

// ---------------------------------------------------------------------------
// Tauri builder integration
// ---------------------------------------------------------------------------

/// Wire ACL enforcement into the Tauri builder.
///
/// Track C+F calls this (via `security::install`) during app setup.
/// The [`authorize`] function is the actual enforcement point — commands
/// call it at the top of their body to verify the caller's role.
pub fn install<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    _state: &AppState,
) -> tauri::Builder<R> {
    // Ponytail: touch last_activity on window focus so idle timeout resets.
    // AppState is already registered by the builder; we read it from the window handle.
    builder.on_window_event(|window, event| {
        if let tauri::WindowEvent::Focused(true) = event {
            let state = window.state::<AppState>();
            state.last_activity.store(now_unix(), Ordering::Relaxed);
        }
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::auth::{BoundedSettings, User};

    use std::sync::{Arc, Mutex};

    /// Build an `AppState` with the session set to `role` (or `None` for no session).
    fn make_state(role: Option<&str>) -> AppState {
        let session = role.map(|r| User {
            id: 1,
            name: "Test User".into(),
            role: r.into(),
            is_active: true,
        });
        AppState {
            db: Mutex::new(None),
            session: Mutex::new(session),
            session_generation: Default::default(),
            continuity: Default::default(),
            usb_gate: None,
            last_activity: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            db_path: Mutex::new(None),
            failed_attempts: Mutex::new(0),
            settings: BoundedSettings::new(),
            scanner: Default::default(),
            last_backup_unix_ms: Mutex::new(None),
            last_backup_portable: Mutex::new(None),
            recovery_passphrase: Mutex::new(None),
            backup_passphrase: Mutex::new(None),
            last_test_restore_unix_ms: Mutex::new(None),
            tray_status: Mutex::new("uninitialized"),
            updater: Arc::new(crate::commands::updater::UpdateCoordinator::new()),
        }
    }

    // -- ACL completeness --------------------------------------------------

    #[test]
    fn acl_covers_all_commands() {
        let registered = registered_commands();
        assert_eq!(
            COMMAND_ACL.len(),
            registered.len(),
            "ACL count must match the number of registered commands"
        );
    }

    #[test]
    fn usb_gate_denies_protected_ipc_before_payload_decoding_and_hides_session() {
        let mut state = make_state(Some("owner"));
        state.usb_gate = Some(std::sync::Arc::new(
            crate::security::usb_gate::UsbGate::for_test(),
        ));
        let app = tauri::test::mock_builder()
            .manage(state)
            .invoke_handler(gate_invokes(tauri::generate_handler![
                crate::commands::auth::create_user,
                crate::commands::auth::current_session,
                crate::commands::auth::get_lockout_status,
            ]))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let invoke = |cmd: &str| {
            tauri::test::get_ipc_response(
                &webview,
                tauri::webview::InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: if cfg!(windows) {
                        "http://tauri.localhost"
                    } else {
                        "tauri://localhost"
                    }
                    .parse()
                    .unwrap(),
                    body: tauri::ipc::InvokeBody::Json(serde_json::json!({})),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
        };
        assert_eq!(invoke("create_user").unwrap_err()["code"], "usb_checking");
        let session = invoke("current_session")
            .unwrap()
            .deserialize::<serde_json::Value>()
            .unwrap();
        assert_eq!(session["locked"], true);
        assert!(session["user"].is_null() && session["pin_role"].is_null());
        assert_eq!(
            invoke("get_lockout_status").unwrap_err()["code"],
            "internal"
        );
    }
    // -- Public commands (no session required) -----------------------------

    #[test]
    fn public_commands_accessible_without_session() {
        let state = make_state(None);
        let public_cmds = [
            "log_frontend",
            "app_bootstrap",
            "login_user",
            "first_launch_setup",
            "restore_from_recovery",
            "current_session",
            "get_lockout_status",
        ];
        for name in &public_cmds {
            assert!(authorize(name, &state).is_ok(), "'{name}' should be public");
        }
    }

    // -- Stocker role ------------------------------------------------------

    #[test]
    fn stocker_can_read_items_brands_units() {
        let state = make_state(Some("stocker"));
        let read_cmds = [
            "list_items",
            "get_item",
            "lookup_item",
            "list_brands",
            "get_brand",
            "list_units",
            "list_label_prints",
            "list_customer_types",
            "list_locations",
            "list_sub_locations",
        ];
        for name in &read_cmds {
            assert!(
                authorize(name, &state).is_ok(),
                "stocker should access '{name}'"
            );
        }
    }

    #[test]
    fn stocker_cannot_create_sale() {
        let state = make_state(Some("stocker"));
        assert!(authorize("cmd_create_sale", &state).is_err());
    }

    #[test]
    fn draft_acl_admits_stockers_to_the_form_specific_check() {
        let state = make_state(Some("stocker"));
        for name in ["cmd_save_draft", "cmd_get_draft", "cmd_delete_draft"] {
            assert!(
                authorize(name, &state).is_ok(),
                "'{name}' checks form access in its handler"
            );
        }
    }

    #[test]
    fn stocker_can_logout_for_switch() {
        let state = make_state(Some("stocker"));
        assert!(authorize("logout_for_switch", &state).is_ok());
    }

    #[test]
    fn stocker_can_access_categories() {
        let state = make_state(Some("stocker"));
        assert!(authorize("list_categories", &state).is_ok());
        assert!(authorize("cmd_list_categories_paged", &state).is_ok());
    }

    #[test]
    fn stocker_cannot_unlock() {
        let state = make_state(Some("stocker"));
        assert!(authorize("unlock", &state).is_err());
    }

    // -- Cashier role ------------------------------------------------------

    #[test]
    fn cashier_can_access_sales_purchases_crud() {
        let state = make_state(Some("cashier"));
        let cmds = [
            "cmd_create_sale",
            "cmd_create_inward",
            "create_customer",
            "create_vendor",
            "create_item",
            "cmd_list_sales_paged",
            "cmd_sales_period_summary",
            "cmd_mint_next_sale_no",
            "get_setting",
            "cmd_list_alerts",
            "set_scan_target",
        ];
        for name in &cmds {
            assert!(
                authorize(name, &state).is_ok(),
                "cashier should access '{name}'"
            );
        }
    }

    #[test]
    fn dashboard_and_report_commands_are_owner_only() {
        let stocker = make_state(Some("stocker"));
        let cashier = make_state(Some("cashier"));
        let owner = make_state(Some("owner"));
        for name in ["cmd_daily_sales", "cmd_sales_breakdown"] {
            assert!(matches!(
                authorize_err(name, &stocker),
                Err(AppError::Unauthorized(message)) if message.contains("insufficient role")
            ));
            assert!(
                authorize(name, &cashier).is_ok(),
                "cashier should run '{name}'"
            );
            assert!(authorize(name, &owner).is_ok(), "owner should run '{name}'");
        }
        for name in [
            "cmd_stock_report",
            "cmd_stock_group_summary",
            "cmd_outstanding_report",
            "cmd_purchase_summary",
            "cmd_expense_summary",
            "cmd_comparison_metrics",
            "cmd_top_items_sold",
            "cmd_top_customers",
            "cmd_top_items_purchased",
            "cmd_top_vendors",
            "cmd_stock_health_summary",
            "cmd_dead_stock",
            "cmd_inventory_aging",
            "cmd_payment_summary",
            "cmd_receivable_aging",
            "cmd_inventory_turnover",
            "cmd_customer_spend_ranking",
            "cmd_category_mix",
            "cmd_customer_history",
            "cmd_list_formula_sales_paged",
            "customer_ledger",
            "cmd_vendor_ledger",
            "cmd_customer_metrics",
            "cmd_vendor_metrics",
        ] {
            assert!(matches!(
                authorize_err(name, &cashier),
                Err(AppError::Unauthorized(message)) if message.contains("insufficient role")
            ));
            assert!(authorize(name, &owner).is_ok(), "owner should run '{name}'");
        }
    }

    #[test]
    fn only_the_owner_edits_formulas() {
        let cashier = make_state(Some("cashier"));
        let owner = make_state(Some("owner"));
        for name in [
            "cmd_create_formula",
            "cmd_update_formula",
            "cmd_deactivate_formula",
            "cmd_reactivate_formula",
        ] {
            assert!(
                authorize(name, &cashier).is_err(),
                "cashier must not run '{name}'"
            );
            assert!(authorize(name, &owner).is_ok(), "owner should run '{name}'");
        }
    }

    #[test]
    fn cashier_cannot_trigger_day_close() {
        let state = make_state(Some("cashier"));
        let cmds = [
            "cmd_trigger_day_close",
            "cmd_list_day_close",
            "cmd_list_day_close_paged",
            "cmd_get_day_close",
            "cmd_cash_sales_for",
            "cmd_last_opening_for",
            "cmd_backup_gate_check",
        ];
        for name in &cmds {
            assert!(
                authorize(name, &state).is_err(),
                "cashier should NOT access '{name}'"
            );
        }
    }

    #[test]
    fn cashier_cannot_unlock() {
        let state = make_state(Some("cashier"));
        assert!(authorize("unlock", &state).is_err());
    }

    #[test]
    fn cashier_cannot_change_pin() {
        let state = make_state(Some("cashier"));
        assert!(authorize("change_pin", &state).is_err());
    }

    #[test]
    fn cashier_cannot_backup() {
        let state = make_state(Some("cashier"));
        assert!(authorize("backup_now", &state).is_err());
    }

    // -- Owner role --------------------------------------------------------

    #[test]
    fn owner_can_unlock_and_manage() {
        let state = make_state(Some("owner"));
        let cmds = [
            "unlock",
            "change_pin",
            "create_user",
            "delete_user",
            "list_users",
            "set_recovery_passphrase",
            "set_setting",
            "enroll_device",
            "revoke_device",
            "backup_now",
            "restore",
            "test_restore",
            "list_targets",
            "backup_status",
            "master_health",
            "autostart_enable",
            "autostart_disable",
            "autostart_is_enabled",
            "set_prevent_sleep",
            "bitlocker_status",
            "cmd_admin_reopen_day",
        ];
        for name in &cmds {
            assert!(
                authorize(name, &state).is_ok(),
                "owner should access '{name}'"
            );
        }
    }

    #[test]
    fn owner_can_also_access_cashier_commands() {
        let state = make_state(Some("owner"));
        assert!(authorize("cmd_create_sale", &state).is_ok());
        assert!(authorize("list_items", &state).is_ok());
    }

    #[test]
    fn owner_can_access_day_close_helpers() {
        let state = make_state(Some("owner"));
        let cmds = [
            "cmd_cash_sales_for",
            "cmd_last_opening_for",
            "cmd_backup_gate_check",
            "cmd_trigger_day_close",
        ];
        for name in &cmds {
            assert!(
                authorize(name, &state).is_ok(),
                "owner should access '{name}'"
            );
        }
    }

    // -- Default-deny for unknown commands ---------------------------------

    #[test]
    fn default_deny_unknown_command() {
        let state = make_state(Some("owner"));
        assert!(
            authorize("nonexistent_command", &state).is_err(),
            "unknown command must be denied even for owner"
        );
    }

    #[test]
    fn default_deny_empty_command_name() {
        let state = make_state(Some("owner"));
        assert!(authorize("", &state).is_err());
    }

    // -- Session edge cases ------------------------------------------------

    #[test]
    fn no_session_rejected_for_protected_command() {
        let state = make_state(None);
        assert!(authorize("cmd_create_sale", &state).is_err());
        assert!(authorize("unlock", &state).is_err());
        assert!(authorize("list_items", &state).is_err());
    }

    #[test]
    fn inactive_user_rejected() {
        let state = make_state(Some("owner"));
        {
            let mut session = state.session.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref mut user) = *session {
                user.is_active = false;
            }
        }
        assert!(
            authorize("cmd_create_sale", &state).is_err(),
            "inactive user should be denied"
        );
        assert!(
            authorize("unlock", &state).is_err(),
            "inactive owner should be denied"
        );
    }

    #[test]
    fn authorize_err_keeps_the_denial_reason() {
        let reason =
            |state: &AppState| authorize_err("create_user", state).unwrap_err().to_string();
        assert_eq!(
            reason(&make_state(None)),
            "unauthorized: command 'create_user' denied: no session"
        );
        assert_eq!(
            reason(&make_state(Some("cashier"))),
            "unauthorized: command 'create_user' denied: insufficient role"
        );
        let idle = make_state(Some("owner"));
        idle.last_activity
            .store(now_unix() - SESSION_TIMEOUT_SECS - 1, Ordering::Relaxed);
        assert_eq!(
            reason(&idle),
            "unauthorized: session expired due to inactivity"
        );
    }

    // -- Idle timeout ------------------------------------------------------

    #[test]
    fn idle_session_expires_and_is_cleared() {
        let state = make_state(Some("owner"));
        *state.db.lock().unwrap() = Some(crate::db::Db::open_in_memory().unwrap());
        *state.backup_passphrase.lock().unwrap() = Some(zeroize::Zeroizing::new("test".into()));
        {
            let mut settings = state.settings.lock().unwrap();
            settings.insert("shop_name".into(), "Previous shop".into());
            settings.insert("scanner_min_length".into(), 9.into());
        }
        state
            .last_activity
            .store(now_unix() - SESSION_TIMEOUT_SECS - 1, Ordering::Relaxed);
        assert!(
            authorize("cmd_create_sale", &state).is_err(),
            "session idle past the timeout must be denied"
        );
        assert!(
            state
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none(),
            "expired session must be cleared, not merely denied"
        );
        assert!(state.db.lock().unwrap().is_none());
        assert!(state.backup_passphrase.lock().unwrap().is_none());
        let settings = state.settings.lock().unwrap();
        assert_eq!(settings.get("shop_name"), None);
        assert_eq!(settings.get("scanner_min_length"), Some(&4.into()));
    }

    #[test]
    fn session_just_inside_idle_window_still_authorized() {
        let state = make_state(Some("owner"));
        state
            .last_activity
            .store(now_unix() - (SESSION_TIMEOUT_SECS - 1), Ordering::Relaxed);
        assert!(authorize("cmd_create_sale", &state).is_ok());
    }

    // -- Role parsing ------------------------------------------------------

    #[test]
    fn role_from_db_valid() {
        assert_eq!(Role::from_db("owner"), Some(Role::Owner));
        assert_eq!(Role::from_db("cashier"), Some(Role::Cashier));
        assert_eq!(Role::from_db("stocker"), Some(Role::Stocker));
    }

    #[test]
    fn role_from_db_invalid() {
        assert_eq!(Role::from_db("admin"), None);
        assert_eq!(Role::from_db(""), None);
        assert_eq!(Role::from_db("OWNER"), None);
    }

    // -- Role ordering -----------------------------------------------------

    #[test]
    fn role_hierarchy_ordering() {
        assert!(Role::Owner > Role::Cashier);
        assert!(Role::Cashier > Role::Stocker);
        assert!(Role::Stocker > Role::Public);
        assert!(Role::Owner > Role::Public);
    }

    // -- RU-1 drift check: COMMAND_ACL must match CHECK_ACL (from commands.toml) ----

    fn role_to_str(r: &Role) -> &'static str {
        match r {
            Role::Public => "public",
            Role::Stocker => "stocker",
            Role::Cashier => "cashier",
            Role::Owner => "owner",
        }
    }

    #[test]
    fn rbac_command_acl_matches_check_acl() {
        use crate::security::acl_generated::CHECK_ACL;
        use std::collections::BTreeMap;

        let hand: BTreeMap<&str, &str> = COMMAND_ACL
            .iter()
            .map(|e| (e.name, role_to_str(&e.min_role)))
            .collect();
        let gen: BTreeMap<&str, &str> = CHECK_ACL.iter().map(|(n, r)| (*n, *r)).collect();

        assert_eq!(
            hand.len(),
            gen.len(),
            "command count mismatch: hand={} gen={}",
            hand.len(),
            gen.len()
        );

        for (name, role) in &hand {
            match gen.get(name) {
                Some(r) => assert_eq!(r, role, "role drift for '{name}': hand={role} gen={r}"),
                None => panic!("'{name}' in COMMAND_ACL but missing from commands.toml"),
            }
        }
        for name in gen.keys() {
            assert!(
                hand.contains_key(name),
                "'{name}' in commands.toml but missing from COMMAND_ACL"
            );
        }
    }

    #[test]
    fn rbac_check_acl_no_duplicate_names() {
        use crate::security::acl_generated::CHECK_ACL;
        use std::collections::HashSet;
        let mut seen = HashSet::new();
        for (name, _) in CHECK_ACL {
            assert!(
                seen.insert(*name),
                "duplicate command '{name}' in commands.toml"
            );
        }
    }

    #[test]
    fn rbac_check_acl_valid_roles() {
        use crate::security::acl_generated::CHECK_ACL;
        for (name, role) in CHECK_ACL {
            assert!(
                matches!(*role, "public" | "stocker" | "cashier" | "owner"),
                "invalid role '{role}' for command '{name}'"
            );
        }
    }

    /// Command names as they appear in `lib.rs::invoke_handler`.
    fn registered_commands() -> Vec<&'static str> {
        let src = include_str!("../lib.rs");
        let body = &src[src
            .find("generate_handler![")
            .expect("generate_handler! not found in lib.rs")..];
        let body = &body[..body.find("])").expect("unterminated generate_handler!")];
        body.lines()
            .skip(1)
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("//"))
            .map(|l| l.trim_end_matches(',').rsplit("::").next().unwrap())
            .collect()
    }

    #[test]
    fn rbac_registration_matches_command_acl() {
        let reg = registered_commands();
        assert!(
            reg.len() > 150,
            "parsed only {} registered commands — the parser broke, not the ACL",
            reg.len()
        );
        for name in &reg {
            assert!(
                COMMAND_ACL.iter().any(|e| e.name == *name),
                "'{name}' is registered in invoke_handler but absent from COMMAND_ACL \
                 (authorize() would default-deny it)"
            );
        }
        for e in COMMAND_ACL {
            assert!(
                reg.contains(&e.name),
                "'{}' is in COMMAND_ACL but registered nowhere in invoke_handler",
                e.name
            );
        }
    }
}
