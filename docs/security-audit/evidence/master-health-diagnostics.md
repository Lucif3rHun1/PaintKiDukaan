# Master health diagnostics: measured vs fixed values (F-34 evidence)

Status: source-confirmed by the parent's CodeGraph read and the Docs re-read this pass. Runtime
observation is limited to the native batch-3 manifest (visual only). No injected fault, corrupt-DB
case, or live profile query was run. No source, config, or data was changed. Read-only.

Sources: parent CodeGraph inspection of `master_health` (`src-tauri/src/hardening.rs:83-166`); Docs
re-read of the same lines; frontend `src/shell/health/MasterHealthPage.tsx`; `src/shell/lib/ipc.ts`
(health types); native batch-3 manifest (Healthy, 0 h ago, no closed day recorded; visual observation).

## 1. Overall status is fixed

- `overall: "ok".to_string()` at `hardening.rs:115`, UNCONDITIONAL. Every other check does not feed it.
- The UI badge reads `data.overall` (`MasterHealthPage.tsx:23-24`): `ok` → "Healthy".
- Consequence: the Healthy badge is not derived from any measurement.

## 2. Classification of each field

| Field | Source | Class | Anchor |
|---|---|---|---|
| `overall` | literal `"ok"` | FIXED (stub) | `hardening.rs:115` |
| `system.auto_lock_policy` | literal `"ok"` | FIXED (stub) | `hardening.rs:128` |
| `app.webview2` | literal `"unknown"` | FIXED (stub) | `hardening.rs` app block |
| `app.sqlcipher` | literal `"bundled"` | FIXED (stub) | `hardening.rs` app block |
| `network.mdns_active` | literal `false` | FIXED (stub) | `hardening.rs:155-158` |
| `network.lan_ip` | literal `String::new()` | FIXED (stub) | `hardening.rs:155-158` |
| `network.connected_devices` | literal `0` | FIXED (stub) | `hardening.rs:155-158` |
| `ops.day_close_age_hours` | literal `0` | FIXED (stub) | `hardening.rs:160-164` |
| `ops.low_stock_count` | literal `0` | FIXED (stub) | `hardening.rs:160-164` |
| `ops.pending_sales` | literal `0` | FIXED (stub) | `hardening.rs:160-164` |
| `data.db_integrity` | `PRAGMA quick_check` result | MEASURED; fallbacks `"error"` (query error) and `"no database"` (no DB handle) | `hardening.rs:130-153`, `:146`, `:147` |
| `data.rows_count` | `COUNT(*)` of sales, items, customers | MEASURED; query error gives 0 (`unwrap_or(0)`) | `hardening.rs:130-153` |
| `data.backup_age_hours` | in-memory `last_backup_unix_ms` | MEASURED from in-memory state; `-1` when absent | `hardening.rs:98-101` |
| `app.last_backup`, `app.last_test_restore` | in-memory state | MEASURED from in-memory state; `"never"` when absent | `hardening.rs:89-96` |
| `system.disk_free_gb` | `disk_free_gb()` | MEASURED; failure gives `0.0` | `hardening.rs` `unwrap_or(0.0)` |
| `system.bitlocker_c_drive` | `bitlocker_status_inner()` | MEASURED or `"unknown"` on error (Windows-specific; not evaluated on macOS) | `hardening.rs:201` |
| `system.sleep_prevented` | `prevent_sleep::is_prevented()` | MEASURED | `hardening.rs` |
| `app.tray_status` | AppState | MEASURED or `"unknown"` | `hardening.rs` |

Fixed-zero values are indistinguishable from measured zero in the UI.

## 3. Frontend rendering

- `MasterHealthPage.tsx:13`: `if (hours < 0) return "Never"`. Any value at or above 0 is shown as hours.
  `0` renders as "0 h ago" (line 65 renders `ops.day_close_age_hours`).
- `ops.low_stock_count` renders as "N items" (line 66). `ops.pending_sales` renders as a count (line 67).
- `data.db_integrity` is rendered raw (line 87). Strings `error` and `no database` appear as-is.

## 4. Derived-state mismatch (source-confirmed)

- `master_health` reads `state.last_backup_unix_ms` only (`hardening.rs:89-101`). A missing in-memory value
  becomes `"never"` and `-1`.
- `backup_status` falls back to the persisted settings value: `.or(cfg.last_backup_unix_ms)`
  (`src-tauri/src/commands/backup.rs:486-490`). After a restart, the backup-status screen can show a
  real last backup while the health screen shows "never". Runtime NOT observed.

## 5. Corrupt or fault paths (code path, NOT injected)

- A query error on `quick_check` gives `db_integrity = "error"` (`:146`). No database gives `"no database"` (`:147`).
- Neither changes `overall` (still `"ok"`, `:115`). The Healthy badge can show with a failing integrity check.
- `rows_count` query errors give zeros (`unwrap_or(0)`), indistinguishable from an empty shop.
- No corruption was created. No injected fault was run.

## 6. Native observation (visual; batch-3 manifest)

- The manifest records "Healthy", "0 h ago" day close, with no closed day recorded for the observed profile.
- That is consistent with the literal `0` in source. It does not measure day-close age.
- A zero that happens to be correct on a given profile is not measured. The Healthy assertion is unsupported by measurement.

## 7. Schema and migration scope (precise)

- `src-tauri/migrations` does NOT exist (deterministic path check, parent grep, Docs re-check). This is not
  a blocker. The schema is `src-tauri/src/db/schema_final.sql` (47 `CREATE TABLE` statements, scanned).
- `schema_final.sql` has zero matches for `security` and no `security.*` keys. CodeGraph in
  `src-tauri/src/db/migrations.rs` shows the migration code is test-only and absorbed into `SCHEMA_FINAL`.
- No claim is made that every historical migration was examined. The current schema is the scanned scope.

## 8. Not claimed

- No claim that the product is insecure or that the Healthy badge is a security control in itself.
- No claim of data corruption, backup failure, or exploitability.
- No claim that a restore works. Backup health is not proof of restore (F-02a and F-02b remain open).
- No Windows-specific claim is made from macOS. BitLocker is shown as `unknown` off Windows.
