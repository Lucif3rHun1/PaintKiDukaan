// Slice A — auth & security
pub mod auth;
pub mod recovery;

// Internal helpers shared across command modules
pub mod _stock_movements;
pub mod _util;
pub mod idempotency;

// Slice B — domain commands
pub mod brands;
pub mod categories;
pub mod customer_ledger;
pub mod customer_types;
pub mod customers;
pub mod formulas;
pub mod item_groups;
pub mod item_ledger;
pub mod items;
pub mod label_log;
pub mod locations;
pub mod sale_purchase_units;
pub mod sub_locations;
pub mod units;
pub mod vendor_ledger;
pub mod vendors;

// Slice C — POS commands
pub mod accounting;
pub mod day_close;
pub mod drafts;
pub mod purchases;
pub mod reports;
pub mod sales;
pub mod sequences;

// CSV import
pub mod import;

// Slice D — shell commands
pub mod backup;
pub mod discover_printers;
pub mod printers;
pub mod printing;
pub mod settings;

// Slice E — cross-cutting alerts feed
pub mod alerts;
pub mod analytics;

// Slice F — self-update commands over tauri-plugin-updater
pub mod updater;
