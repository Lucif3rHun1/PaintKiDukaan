//! Production hardening: autostart, powercfg, single-instance, tray, BitLocker
//! check, master_health aggregator.
//!
//! All commands are best-effort: a failure surfaces a clear error string to
//! the frontend but does not crash the app. On non-Windows hosts the
//! Windows-specific calls (powercfg, BitLocker, LockWorkStation) are no-ops.

use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::process::{Command, Stdio};

use serde::Serialize;
use tauri_plugin_autostart::ManagerExt;

use crate::commands::auth::AppState;
use crate::security::ipc_auth;
use tauri::Manager;

pub mod prevent_sleep;
pub mod session_lock;
pub mod tray;

/// Aggregated Master Health snapshot returned to the Settings → Master
/// Health page. Matches §9.10 of the master plan.
#[derive(Clone, Debug, Serialize)]
pub struct MasterHealth {
    pub checked_at: String,
    pub overall: String,
    pub app: AppHealth,
    pub system: SystemHealth,
    pub data: DataHealth,
    pub network: NetworkHealth,
    pub ops: OpsHealth,
}

#[derive(Clone, Debug, Serialize)]
pub struct AppHealth {
    pub version: String,
    pub webview2: String,
    pub sqlcipher: String,
    pub last_backup: String,
    pub last_test_restore: String,
    /// audit(F8): "ok" | "unavailable" | "uninitialized". Frontend renders
    /// this as a row in Settings → Master Health.
    pub tray_status: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SystemHealth {
    pub bitlocker_c_drive: String,
    pub disk_free_gb: f64,
    pub sleep_prevented: bool,
    pub auto_lock_policy: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DataHealth {
    pub db_integrity: String,
    pub rows_count: RowsCount,
    pub backup_age_hours: i64,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct RowsCount {
    pub sales: i64,
    pub items: i64,
    pub customers: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct NetworkHealth {
    pub mdns_active: bool,
    pub lan_ip: String,
    pub connected_devices: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct OpsHealth {
    /// Hours since the last day close. `None` when it cannot be determined.
    pub day_close_age_hours: Option<i64>,
    /// Items at or below their reorder level. `None` when unknown.
    pub low_stock_count: Option<i64>,
    /// Held (parked) sales still waiting to be completed. `None` when unknown.
    pub pending_sales: Option<i64>,
}

/// Free disk below this (GiB) is worth a warning; below `DISK_FAIL_GB` the
/// shop cannot write reliably any more.
const DISK_WARN_GB: f64 = 2.0;
const DISK_FAIL_GB: f64 = 0.5;

/// A backup older than this many configured intervals is reported overdue.
const BACKUP_OVERDUE_INTERVALS: i64 = 2;

/// Facts read out of the shop database in one pass.
#[derive(Clone, Debug, Default)]
struct DbFacts {
    /// `PRAGMA quick_check` result, without internal database details.
    integrity: String,
    rows: RowsCount,
    low_stock: Option<i64>,
    pending_sales: Option<i64>,
    day_close_age_hours: Option<i64>,
    /// `settings.last_backup_unix_ms` — persists across restarts.
    last_backup_unix_ms: Option<i64>,
    /// `settings.backup_interval_hours`.
    backup_interval_hours: i64,
    /// SQLCipher library version, when the database could be opened.
    cipher_version: Option<String>,
    database_dir: Option<PathBuf>,
}

/// Master Health verdict: "fail" (something is broken), "warn" (something
/// needs attention) or "ok".
fn overall_status(
    db_integrity: &str,
    backup_overdue: bool,
    disk_free_gb: Option<f64>,
    bitlocker: &str,
) -> &'static str {
    let mut fail = false;
    let mut warn = false;

    match db_integrity {
        "ok" => {}
        // No database to check: the verdict cannot be confirmed.
        "no database" => warn = true,
        _ => fail = true,
    }

    if backup_overdue {
        warn = true;
    }

    if let Some(gb) = disk_free_gb {
        if gb < DISK_FAIL_GB {
            fail = true;
        } else if gb < DISK_WARN_GB {
            warn = true;
        }
    }

    // "unknown" means the probe could not run (non-Windows hosts) — that is
    // not a finding.
    if matches!(bitlocker, "off" | "suspended") {
        warn = true;
    }

    if fail {
        "fail"
    } else if warn {
        "warn"
    } else {
        "ok"
    }
}

/// Read every database-backed fact in a single connection.
fn read_db_facts(db: &crate::db::Db, now_ms: i64) -> DbFacts {
    use rusqlite::Connection;

    // Same rule the Items page uses for its "Reorder" filter, so the number
    // here matches the list the owner lands on when they click through.
    let reorder = crate::commands::reports::stock_reorder_sql("COALESCE(sb.qty, 0)", "i.min_stock");

    db.with_conn(|conn: &Connection| -> rusqlite::Result<DbFacts> {
        let integrity = match conn
            .query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
        {
            Ok(result) if result == "ok" => "ok",
            Ok(_) => "failed",
            Err(_) => "error",
        };
        let cipher_version: Option<String> = conn
            .query_row("PRAGMA cipher_version", [], |r| r.get(0))
            .ok()
            .flatten();

        let sales: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap_or(0);
        let items: i64 = conn
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
            .unwrap_or(0);
        let customers: i64 = conn
            .query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))
            .unwrap_or(0);

        let low_stock = conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM items i \
                     LEFT JOIN (SELECT item_id, SUM(qty) AS qty FROM stock_balances GROUP BY item_id) sb \
                       ON sb.item_id = i.id \
                     WHERE i.is_active = 1 AND {reorder}"
                ),
                [],
                |r| r.get(0),
            )
            .ok();

        let pending_sales = conn
            .query_row(
                "SELECT COUNT(*) FROM sales WHERE status = 'held'",
                [],
                |r| r.get(0),
            )
            .ok();

        let last_closed_at: Option<i64> = conn
            .query_row(
                "SELECT MAX(created_at) FROM day_close WHERE reopened_at IS NULL",
                [],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        let day_close_age_hours = last_closed_at
            .map(|closed_at| now_ms.saturating_sub(closed_at).max(0) / 3_600_000);

        let (last_backup_unix_ms, backup_interval_hours): (Option<i64>, i64) = conn
            .query_row(
                "SELECT last_backup_unix_ms, backup_interval_hours FROM settings WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or((None, crate::backup::scheduler::DEFAULT_INTERVAL_HOURS));

        Ok(DbFacts {
            integrity: integrity.into(),
            rows: RowsCount {
                sales,
                items,
                customers,
            },
            low_stock,
            pending_sales,
            day_close_age_hours,
            last_backup_unix_ms,
            backup_interval_hours,
            cipher_version,
            database_dir: conn.path().and_then(|p| Path::new(p).parent()).map(Path::to_path_buf),
        })
    })
    .unwrap_or_else(|_| {
        log::warn!("[health] database facts unreadable");
        DbFacts {
            integrity: "error".into(),
            ..Default::default()
        }
    })
}

/// Read the aggregated master health snapshot.
#[tauri::command(rename_all = "snake_case")]
pub fn master_health(state: tauri::State<'_, AppState>) -> Result<MasterHealth, String> {
    ipc_auth::authorize_err("master_health", state.inner())?;
    let last_test_unix_ms = *state
        .last_test_restore_unix_ms
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?;
    let now = now_unix_ms();

    let facts = {
        let guard = state.db.lock().map_err(|e| format!("lock poisoned: {e}"))?;
        match guard.as_ref() {
            Some(db) => read_db_facts(db, now),
            None => DbFacts {
                integrity: "no database".into(),
                ..Default::default()
            },
        }
    };

    // Read the open shop's persisted timestamp, not process-wide history.
    let last_backup_unix_ms = facts.last_backup_unix_ms;
    let last_backup = match last_backup_unix_ms {
        Some(t) => format_iso(t),
        None => "never".to_string(),
    };
    let last_test_restore = match last_test_unix_ms {
        Some(t) => format_iso(t),
        None => "never".to_string(),
    };
    let backup_age_hours = match last_backup_unix_ms {
        Some(t) => now.saturating_sub(t).max(0) / 3_600_000,
        None => -1,
    };
    let backup_overdue = match last_backup_unix_ms {
        None => true,
        Some(t) => {
            let interval = facts.backup_interval_hours.max(1);
            now.saturating_sub(t) > interval.saturating_mul(BACKUP_OVERDUE_INTERVALS * 3_600_000)
        }
    };

    let bitlocker = bitlocker_status_inner().unwrap_or_else(|_| "unknown".into());
    let sleep_prevented = prevent_sleep::is_prevented();
    let disk_free = disk_free_gb(facts.database_dir.as_deref());

    // audit(F8): read tray_status out of AppState so Settings shows it.
    let tray_status = state
        .tray_status
        .lock()
        .map(|s| (*s).to_string())
        .unwrap_or_else(|_| "unknown".into());

    let max_failed_attempts = crate::commands::settings::failed_attempts_lockout(state.inner());

    Ok(MasterHealth {
        checked_at: format_iso(now),
        overall: overall_status(&facts.integrity, backup_overdue, disk_free, &bitlocker)
            .to_string(),
        app: AppHealth {
            version: env!("CARGO_PKG_VERSION").to_string(),
            webview2: "unknown".to_string(),
            sqlcipher: match facts.cipher_version.as_deref() {
                Some(v) => format!("SQLCipher {v}"),
                None => "unavailable".to_string(),
            },
            last_backup,
            last_test_restore,
            tray_status,
        },
        system: SystemHealth {
            bitlocker_c_drive: bitlocker,
            disk_free_gb: disk_free.unwrap_or(0.0),
            sleep_prevented,
            auto_lock_policy: format!("lockout after {max_failed_attempts} failed attempts"),
        },
        data: DataHealth {
            db_integrity: facts.integrity,
            rows_count: facts.rows,
            backup_age_hours,
        },
        network: NetworkHealth {
            // No LAN discovery subsystem ships in this build: nothing
            // broadcasts, so there is no peer to report.
            mdns_active: false,
            lan_ip: String::new(),
            connected_devices: 0,
        },
        ops: OpsHealth {
            day_close_age_hours: facts.day_close_age_hours,
            low_stock_count: facts.low_stock,
            pending_sales: facts.pending_sales,
        },
    })
}

/// Enable auto-launch on boot via tauri-plugin-autostart.
#[tauri::command(rename_all = "snake_case")]
pub fn autostart_enable<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<bool, String> {
    ipc_auth::authorize_err("autostart_enable", app.state::<AppState>().inner())?;
    let manager = app.autolaunch();
    manager.enable().map_err(|e| e.to_string())?;
    manager.is_enabled().map_err(|e| e.to_string())
}

/// Disable auto-launch on boot.
#[tauri::command(rename_all = "snake_case")]
pub fn autostart_disable<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<bool, String> {
    ipc_auth::authorize_err("autostart_disable", app.state::<AppState>().inner())?;
    let manager = app.autolaunch();
    manager.disable().map_err(|e| e.to_string())?;
    manager.is_enabled().map_err(|e| e.to_string())
}

/// Return whether auto-launch is currently enabled.
#[tauri::command(rename_all = "snake_case")]
pub fn autostart_is_enabled<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<bool, String> {
    ipc_auth::authorize_err("autostart_is_enabled", app.state::<AppState>().inner())?;
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

/// Read the BitLocker status of the C: drive. Returns "on", "off",
/// "suspended", or "unknown".
#[tauri::command(rename_all = "snake_case")]
pub fn bitlocker_status(state: tauri::State<'_, AppState>) -> Result<String, String> {
    ipc_auth::authorize("bitlocker_status", state.inner()).map_err(|e| e.to_string())?;
    bitlocker_status_inner().map_err(|e| e.to_string())
}

#[cfg(not(target_os = "windows"))]
fn bitlocker_status_inner() -> Result<String, String> {
    Ok("unknown".into())
}

#[cfg(target_os = "windows")]
fn bitlocker_status_inner() -> Result<String, String> {
    use std::time::{Duration, Instant};

    let mut child = Command::new(crate::sys_tool::resolve("powershell"))
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-BitLockerVolume -MountPoint 'C:' | Select-Object -ExpandProperty ProtectionStatus",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not start BitLocker check".to_string())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok("unknown".into());
            }
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|_| "Could not read BitLocker status".to_string())?;
    if !output.status.success() {
        return Ok("unknown".into());
    }
    let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let normalized = s.to_ascii_lowercase();
    Ok(match normalized.as_str() {
        "on" | "1" | "protectionon" => "on".into(),
        "off" | "0" | "protectionoff" => "off".into(),
        "suspended" | "suspend" => "suspended".into(),
        _ => "unknown".into(),
    })
}

fn disk_free_gb(database_dir: Option<&Path>) -> Option<f64> {
    let path = database_dir
        .map(Path::to_path_buf)
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let bytes = fs2::available_space(&path).ok()?;
    Some(bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

fn format_iso(unix_ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(unix_ms)
        .map(|t| t.to_rfc3339())
        .unwrap_or_else(|| unix_ms.to_string())
}

fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_health_ipc_reports_missing_operational_data_as_null() {
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(crate::db::Db::open_in_memory().unwrap());
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 1,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![master_health])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let health = tauri::test::get_ipc_response(
            &webview,
            tauri::webview::InvokeRequest {
                cmd: "master_health".into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: if cfg!(windows) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: tauri::ipc::InvokeBody::default(),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        assert_eq!(health["data"]["db_integrity"], "ok");
        assert_eq!(health["app"]["last_backup"], "never");
        assert_eq!(
            health["ops"],
            serde_json::json!({
                "day_close_age_hours": null,
                "low_stock_count": 0,
                "pending_sales": 0,
            })
        );
    }

    #[test]
    fn health_verdict_distinguishes_warnings_from_failures() {
        assert_eq!(overall_status("ok", false, Some(4.0), "on"), "ok");
        assert_eq!(overall_status("ok", false, Some(4.0), "unknown"), "ok");
        assert_eq!(overall_status("ok", true, Some(4.0), "on"), "warn");
        assert_eq!(overall_status("ok", false, Some(1.0), "on"), "warn");
        assert_eq!(overall_status("ok", false, Some(4.0), "off"), "warn");
        assert_eq!(overall_status("ok", false, Some(4.0), "suspended"), "warn");
        assert_eq!(
            overall_status("no database", false, Some(4.0), "on"),
            "warn"
        );
        assert_eq!(overall_status("ok", true, Some(0.25), "off"), "fail");
        assert_eq!(overall_status("failed", false, Some(4.0), "on"), "fail");
    }

    #[test]
    fn db_facts_distinguish_live_records_from_unknown_queries() {
        let db = crate::db::Db::open_in_memory().unwrap();
        db.with_raw(|conn| conn.execute_batch(
            "INSERT INTO users (id, name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
             VALUES (1, 'Owner', 'owner', X'00', X'00', 6, 0, 0);
             INSERT INTO locations (id, name, created_at, updated_at) VALUES (1, 'Main', 0, 0);
             INSERT INTO item_groups
               (id, name, stock_unit_id, sell_unit_id, price_basis, whole_units_only, created_at, updated_at)
             SELECT 1, 'Active', id, id, 'per_unit', 1, 0, 0 FROM units WHERE code = 'pc'
             UNION ALL
             SELECT 2, 'Inactive', id, id, 'per_unit', 1, 0, 0 FROM units WHERE code = 'pc';
             INSERT INTO items (id, group_id, sku_code, variation_label, combination_key,
                is_default_variation, retail_price_paise, cost_paise, is_active, created_at, updated_at)
             VALUES (1, 1, '1', '', '[]', 1, 1, 1, 1, 0, 0),
                    (2, 2, '2', '', '[]', 1, 1, 1, 0, 0, 0);
             INSERT INTO sales (id, no, status, user_id, subtotal, total, paid_amount)
             VALUES (1, '1', 'held', 1, 0, 0, 0), (2, '2', 'quotation', 1, 1, 1, 1);
             INSERT INTO sale_items (sale_id, item_id, entered_qty, entered_unit_id, entered_unit_code,
                entered_unit_label, basis_unit_id, basis_unit_code, basis_unit_label, basis_qty, piece_qty,
                rate_milli_paise, rate_basis, rate_source, gross_paise, net_paise)
             SELECT 2, 1, 1, id, code, label, id, code, label, 1, 1, 1000, 'per_piece', 'variation', 1, 1
             FROM units WHERE code = 'pc';
             UPDATE sales SET status = 'final' WHERE id = 2;
             INSERT INTO day_close (day, location_id, created_at, updated_at, reopened_at)
             VALUES ('2026-01-01', 1, 3600000, 3600000, NULL),
                    ('2026-01-02', 1, 7200000, 7200000, 7200001);
             INSERT INTO settings (id, created_at, updated_at, last_backup_unix_ms, backup_interval_hours)
             VALUES (1, 0, 0, 3600000, 11);"
        )).unwrap();
        let facts = read_db_facts(&db, 10_800_000);
        assert_eq!(facts.integrity, "ok");
        assert_eq!(facts.rows.sales, 2);
        assert_eq!(facts.low_stock, Some(1));
        assert_eq!(facts.pending_sales, Some(1));
        assert_eq!(facts.day_close_age_hours, Some(2));
        assert_eq!(facts.last_backup_unix_ms, Some(3_600_000));
        assert_eq!(facts.backup_interval_hours, 11);

        db.with_raw(|conn| conn.execute_batch("ALTER TABLE sales RENAME TO offline_sales"))
            .unwrap();
        assert_eq!(read_db_facts(&db, 10_800_000).pending_sales, None);
    }

    #[test]
    fn disk_free_gb_is_positive() {
        // `dirs::data_local_dir()` follows HOME on macOS, and the backup
        // tests swap HOME for a temp dir. Take the same lock they use so
        // the probe does not run against a path that is about to vanish.
        let _guard = crate::commands::backup::HOME_SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let gb = disk_free_gb(None).expect("disk free probe should work");
        assert!(gb > 0.0, "expected positive free space, got {gb}");
    }

    #[test]
    fn bitlocker_status_on_non_windows_is_unknown() {
        if cfg!(not(target_os = "windows")) {
            assert_eq!(bitlocker_status_inner().unwrap(), "unknown");
        }
    }

    #[test]
    fn format_iso_roundtrips_timestamp() {
        let ts = 1_700_000_000_000i64;
        let iso = format_iso(ts);
        assert!(iso.starts_with("2023-11-14"));
    }
}
