//! Bridge: tests authored under `src-tauri/tests/rust/` are surfaced as a
//! single Cargo integration-test binary so `cargo test --tests` finds them.
//! Each submodule is independent and shares the `common` fixture.
//!
//! `#[path]` is required because Cargo only auto-discovers `.rs` files at
//! the top of `tests/`; nested directories need an explicit pointer.

#[path = "rust/common.rs"]
mod common;

#[path = "rust/sales.rs"]
mod sales;

#[path = "rust/returns.rs"]
mod returns;

#[path = "rust/day_close.rs"]
mod day_close;

#[path = "rust/purchases.rs"]
mod purchases;

#[path = "rust/settings.rs"]
mod settings;

#[path = "rust/stock_movements.rs"]
mod stock_movements;

#[path = "rust/items.rs"]
mod items;

#[path = "rust/customer_ledger.rs"]
mod customer_ledger;

#[path = "rust/vendor_ledger.rs"]
mod vendor_ledger;

#[path = "rust/db_timestamp_migration.rs"]
mod db_timestamp_migration;

#[path = "rust/import_validation.rs"]
mod import_validation;

#[path = "rust/backup_scheduler.rs"]
mod backup_scheduler;

#[path = "rust/db_migration_roundtrip.rs"]
mod db_migration_roundtrip;

#[path = "rust/db_migrations_rebuild.rs"]
mod db_migrations_rebuild;

#[path = "rust/items_stock_regressions.rs"]
mod items_stock_regressions;

#[path = "rust/backup_snapshot_canary.rs"]
mod backup_snapshot_canary;

#[path = "rust/backup_command_audit.rs"]
mod backup_command_audit;

#[path = "rust/rbac_gates.rs"]
mod rbac_gates;

#[path = "rust/day_close_multiday.rs"]
mod day_close_multiday;

#[path = "rust/destructive_policy.rs"]
mod destructive_policy;
