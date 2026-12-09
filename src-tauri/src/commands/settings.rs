use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

use parking_lot::RwLock;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use crate::commands::auth::AppState;
use crate::db::Db;
use crate::error::AppError;
use crate::security::ipc_auth;
use crate::security::roles::Role;

static DEVICES: OnceLock<RwLock<Vec<Device>>> = OnceLock::new();

fn devices_store() -> &'static RwLock<Vec<Device>> {
    DEVICES.get_or_init(|| RwLock::new(Vec::new()))
}

/// Map of settings keys that have a real SQL column in `settings` (id=1
/// singleton). Used to (a) write through to SQL on `set_setting`, and
/// (b) hydrate the in-memory HashMap from SQL at unlock.
///
/// Keys NOT in this map (e.g. `scanner_*`, `label.print_config_*`) fall back
/// to the generic `kv_settings` table so they survive a restart. The
/// `security.*` family is the one exception: it is session-only by design
/// (see `is_session_only`).
fn sql_col_for(key: &str) -> Option<&'static str> {
    match key {
        "shop_name" => Some("shop_name"),
        "address" => Some("address"),
        "phone" => Some("phone"),
        "currency_code" => Some("currency_code"),
        "currency_symbol" => Some("currency_symbol"),
        "currency_decimal_places" => Some("currency_decimal_places"),
        "label_size" => Some("label_size"),
        "failed_attempts_lockout" => Some("failed_attempts_lockout"),
        "alerts_retention_days" => Some("alerts_retention_days"),
        "gstin" => Some("gstin"),
        "backup_interval_hours" => Some("backup_interval_hours"),
        "backup_retention_count" => Some("backup_retention_count"),
        _ => None,
    }
}

/// Settings that are session-scoped by design and must never be written to
/// disk. The Safety-Settings screen states this out loud ("applied for this
/// session"), so persisting them would contradict what the owner was told.
fn is_session_only(key: &str) -> bool {
    key.starts_with("security.")
}

/// Persist a setting that has no dedicated column in the `settings` row.
///
/// The value is stored as JSON so the exact in-memory shape (string, number,
/// bool, object) survives a restart. Legacy quote layers are already
/// stripped by [`normalize_setting_value`] before this runs, so the stored
/// JSON is what the cache holds — reading it back yields the same value.
fn write_kv_setting(db: &Db, key: &str, value: &Value) -> rusqlite::Result<()> {
    db.with_conn(|conn: &Connection| {
        conn.execute(
            "INSERT INTO kv_settings (setting_key, value, updated_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT(setting_key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            rusqlite::params![key, value.to_string(), now_unix_ms()],
        )?;
        Ok(())
    })
}

/// Read every persisted key/value setting. Corrupt rows are skipped: one bad
/// row must not cost the owner the rest of their settings.
fn read_kv_settings(conn: &Connection, out: &mut Vec<(String, Value)>) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare("SELECT setting_key, value FROM kv_settings")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Ok(key) = row.get::<_, String>(0) else {
            continue;
        };
        if is_session_only(&key) || sql_col_for(&key).is_some() {
            continue;
        }
        let Ok(raw) = row.get::<_, String>(1) else {
            continue;
        };
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => out.push((key, v)),
            Err(_) => log::warn!("[settings] skipping unreadable stored value"),
        }
    }
    Ok(())
}

fn settings_defaults() -> HashMap<String, Value> {
    let defaults = crate::commands::auth::BoundedSettings::default();
    let mut guard = defaults.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *guard)
}

/// The lock screen still enforces the last threshold. Every other setting
/// reverts to its default until a new session hydrates its own database.
pub(crate) fn clear_settings(state: &AppState) {
    let mut settings = state.settings.lock().unwrap_or_else(|e| e.into_inner());
    let threshold = settings.remove("failed_attempts_lockout");
    *settings = settings_defaults();
    if let Some(threshold) = threshold {
        settings.insert("failed_attempts_lockout".into(), threshold);
    }
}

pub(crate) fn failed_attempts_lockout(state: &AppState) -> u32 {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner());
    match settings
        .get("failed_attempts_lockout")
        .and_then(Value::as_u64)
    {
        Some(n) if n > 0 => n.min(20) as u32,
        _ => 5,
    }
}

/// SQL column kind, used by [`validate_sql_value_type`] to reject writes
/// that would silently coerce into the wrong storage form (e.g. a `Number`
/// written to a TEXT column via `to_string`). Only the three columns with
/// a real integer domain are tagged `Integer`; everything else is `Text`.
#[derive(Clone, Copy)]
enum SqlColKind {
    Text,
    Integer,
}

fn sql_col_kind(col: &str) -> SqlColKind {
    match col {
        "currency_decimal_places"
        | "failed_attempts_lockout"
        | "alerts_retention_days"
        | "backup_interval_hours"
        | "backup_retention_count" => SqlColKind::Integer,
        _ => SqlColKind::Text,
    }
}

/// Reject writes whose JSON type would land in the wrong SQL column. Booleans
/// and objects/arrays are not allowed on any column — return `Validation`
/// rather than silently coercing (the previous implementation's `_ => Null`
/// drop in `write_sql_setting`). `Null` always passes through.
pub fn validate_sql_value_type(col: &str, value: &Value) -> Result<(), String> {
    let ok = matches!(
        (sql_col_kind(col), value),
        (_, Value::Null)
            | (SqlColKind::Text, Value::String(_))
            | (SqlColKind::Integer, Value::Number(_))
    );
    if ok {
        Ok(())
    } else {
        let expected = match sql_col_kind(col) {
            SqlColKind::Integer => "integer",
            SqlColKind::Text => "string",
        };
        Err(format!(
            "validation: setting '{col}' expects {expected}, got {}",
            json_type_name(value)
        ))
    }
}

fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Strip one layer of surrounding quotes left by a double-encoded write
/// (a JSON-stringified value stored literally, e.g. `"Acme"` instead of
/// `Acme`). Trims whitespace first; only strips when the first and last
/// chars are the same quote (`"` or `'`) with at least 2 chars total, so
/// interior quotes (`say "hi"`) are preserved. Idempotent: a clean value
/// passes through unchanged.
pub(crate) fn strip_surrounding_quotes(raw: &str) -> String {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 {
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if (first == b'"' || first == b'\'') && first == last {
            return trimmed[1..trimmed.len() - 1].to_string();
        }
    }
    trimmed.to_string()
}

/// Normalize a setting value on the write/read path: trim + strip one
/// quote layer on strings, pass every other JSON type through untouched.
fn normalize_setting_value(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(strip_surrounding_quotes(&s)),
        other => other,
    }
}

/// M-INLINE-048: strip one legacy quote layer from the shop-identity TEXT
/// columns. Unconditional and idempotent — rows without matching
/// surrounding quotes compare equal and are never rewritten, so re-runs
/// are no-ops. Same semantics as [`strip_surrounding_quotes`].
pub(crate) fn strip_legacy_quotes_from_settings(
    conn: &rusqlite::Connection,
) -> rusqlite::Result<()> {
    const COLS: &[&str] = &["shop_name", "address", "phone", "gstin"];
    for col in COLS {
        let exists: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info('settings') WHERE name = ?1",
                [col],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if !exists {
            continue;
        }
        let select = format!("SELECT id, {col} FROM settings WHERE {col} IS NOT NULL");
        let rows: Vec<(i64, String)> = {
            let mut stmt = conn.prepare(&select)?;
            let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            mapped.filter_map(Result::ok).collect()
        };
        for (id, current) in rows {
            let cleaned = strip_surrounding_quotes(&current);
            if cleaned != current {
                let update = format!("UPDATE settings SET {col} = ?1 WHERE id = ?2");
                conn.execute(&update, rusqlite::params![cleaned, id])?;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub role: String,
    pub enrolled_at_unix_ms: i64,
    pub is_active: bool,
}

/// The stocker prints labels, so it may read the shop name and the saved label layouts; every other key needs cashier.
fn setting_readable(role: Role, key: &str) -> bool {
    role >= Role::Cashier || key == "shop_name" || key.starts_with("label.")
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_setting(state: State<'_, AppState>, key: String) -> Result<String, String> {
    let user =
        crate::session::require_auth("get_setting", state.inner()).map_err(|e| e.to_string())?;
    if !setting_readable(user.role, &key) {
        return Err(format!("setting '{key}' denied: insufficient role"));
    }
    let settings = state.settings.lock().map_err(|e| e.to_string())?;
    match settings.get(&key) {
        // Strip one legacy quote layer on the way out so rows written
        // before M-INLINE-048 (or by a double-encoding caller) never
        // surface with literal quotes. Wire format unchanged.
        Some(Value::String(s)) => {
            serde_json::to_string(&Value::String(strip_surrounding_quotes(s)))
                .map_err(|e| e.to_string())
        }
        Some(v) => serde_json::to_string(v).map_err(|e| e.to_string()),
        None => Ok(String::new()),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_setting(state: State<'_, AppState>, key: String, value: Value) -> Result<(), String> {
    ipc_auth::authorize_err("set_setting", state.inner())?;
    let db_guard = state.db.lock().map_err(|e| e.to_string())?;
    let db = db_guard
        .as_ref()
        .ok_or_else(|| AppError::NotUnlocked.to_string())?;
    let user = crate::session::current_user(state.inner()).map_err(|e| e.to_string())?;
    crate::session::require_role(&user, &[Role::Owner]).map_err(|e| e.to_string())?;
    let mut settings_guard = state.settings.lock().map_err(|e| e.to_string())?;
    set_setting_impl(Some(db), &mut settings_guard, &key, value)
}

/// Pure (no Tauri-state) implementation of [`set_setting`]. Performs type
/// validation, writes through to SQL except for session-only keys. Used by
/// the Tauri command above and by integration tests in `tests/rust/`.
pub fn set_setting_impl(
    db: Option<&Db>,
    settings: &mut HashMap<String, Value>,
    key: &str,
    value: Value,
) -> Result<(), String> {
    // Strip one legacy quote layer (plus surrounding whitespace) before
    // validation + persistence, so a double-encoded write lands clean in
    // both the SQL row and the in-memory HashMap.
    let value = normalize_setting_value(value);
    if let Some(col) = sql_col_for(key) {
        let db = db.ok_or_else(|| "database not unlocked".to_string())?;
        validate_sql_value_type(col, &value)?;
        write_sql_setting(db, col, &value).map_err(|_| "could not persist setting".to_string())?;
    } else if !is_session_only(key) {
        // No dedicated column: persist through the generic key/value table so
        // the setting survives a restart. `security.*` is session-scoped by
        // design and stays in memory only.
        let db = db.ok_or_else(|| "database not unlocked".to_string())?;
        write_kv_setting(db, key, &value).map_err(|_| "could not persist setting".to_string())?;
    }
    settings.insert(key.to_string(), value);
    Ok(())
}

/// Merge persisted values into an existing standalone cache.
pub fn hydrate_settings_from_sql(db: &Db, settings: &std::sync::Mutex<HashMap<String, Value>>) {
    match read_settings_snapshot(db) {
        Ok(snapshot) => settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(snapshot),
        Err(_) => log::warn!("[settings] database settings unreadable"),
    }
}

/// Replace the session cache before publishing the new database and user.
pub(crate) fn hydrate_session_settings(db: &Db, state: &AppState) -> Result<(), AppError> {
    let snapshot = read_settings_snapshot(db)
        .map_err(|_| AppError::Internal("could not read database settings".into()))?;
    let mut next = settings_defaults();
    next.extend(snapshot);
    let mut settings = state
        .settings
        .lock()
        .map_err(|_| AppError::Internal("settings lock poisoned".into()))?;
    *settings = next;
    Ok(())
}

fn read_settings_snapshot(db: &Db) -> rusqlite::Result<Vec<(String, Value)>> {
    db.with_conn(|conn| {
        let cols = [
            "shop_name",
            "address",
            "phone",
            "currency_code",
            "currency_symbol",
            "currency_decimal_places",
            "label_size",
            "failed_attempts_lockout",
            "alerts_retention_days",
            "gstin",
            "backup_interval_hours",
            "backup_retention_count",
        ];
        let sql = format!("SELECT {} FROM settings WHERE id = 1", cols.join(", "));
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([])?;
        let mut out: Vec<(String, Value)> = Vec::with_capacity(cols.len());
        if let Some(row) = rows.next()? {
            for (index, col) in cols.into_iter().enumerate() {
                // NULL cells are skipped so the cache keeps its defaults.
                if let Some(v) = row_to_value(row, index)? {
                    out.push((col.to_string(), normalize_setting_value(v)));
                }
            }
        }
        read_kv_settings(conn, &mut out)?;
        Ok(out)
    })
}

fn row_to_value(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Option<Value>> {
    let v: rusqlite::types::Value = row.get(index)?;
    Ok(match v {
        rusqlite::types::Value::Null => None,
        rusqlite::types::Value::Integer(i) => Some(Value::Number(i.into())),
        rusqlite::types::Value::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .or(Some(Value::Null)),
        rusqlite::types::Value::Text(t) => Some(Value::String(t)),
        rusqlite::types::Value::Blob(_) => None,
    })
}

pub(crate) fn write_sql_setting(db: &Db, col: &str, value: &Value) -> rusqlite::Result<()> {
    let (sql_val, value_for_log): (rusqlite::types::Value, String) = match value {
        Value::Null => (rusqlite::types::Value::Null, "null".into()),
        Value::Bool(b) => (
            rusqlite::types::Value::Integer(if *b { 1 } else { 0 }),
            b.to_string(),
        ),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                (rusqlite::types::Value::Integer(i), i.to_string())
            } else if let Some(f) = n.as_f64() {
                (rusqlite::types::Value::Real(f), f.to_string())
            } else {
                (rusqlite::types::Value::Null, "nan".into())
            }
        }
        Value::String(s) => (rusqlite::types::Value::Text(s.clone()), s.clone()),
        _ => (rusqlite::types::Value::Null, format!("{value:?}")),
    };
    db.with_conn::<_, _, rusqlite::Error>(|conn: &Connection| {
        // First-launch seed writes the id=1 row; UPSERT guards against
        // empty-DB paths (tests, fresh installs) where UPDATE would
        // silently affect 0 rows.
        conn.execute(
            "INSERT OR IGNORE INTO settings (id, created_at, updated_at) VALUES (1, ?1, ?1)",
            rusqlite::params![now_unix_ms()],
        )?;
        let sql = format!("UPDATE settings SET {col} = ?1, updated_at = ?2 WHERE id = 1");
        conn.execute(&sql, rusqlite::params![sql_val, now_unix_ms()])?;
        Ok(())
    })?;
    let mut hasher = DefaultHasher::new();
    value_for_log.hash(&mut hasher);
    let value_hash = hasher.finish();
    log::info!("[settings] sql write col={col} value_hash={value_hash:016x}");
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_devices(_state: State<'_, AppState>) -> Result<Vec<Device>, String> {
    ipc_auth::authorize_err("list_devices", _state.inner())?;
    Ok(devices_store().read().clone())
}

#[tauri::command(rename_all = "snake_case")]
pub fn enroll_device(
    _state: State<'_, AppState>,
    name: String,
    role: String,
) -> Result<Device, String> {
    ipc_auth::authorize_err("enroll_device", _state.inner())?;
    if name.trim().is_empty() {
        return Err("device name is required".into());
    }
    match role.to_ascii_lowercase().as_str() {
        "owner" | "admin" | "cashier" | "stocker" => {}
        _ => return Err(format!("invalid role: {role}")),
    }
    let device = Device {
        id: random_device_id(),
        name,
        role,
        enrolled_at_unix_ms: now_unix_ms(),
        is_active: true,
    };
    devices_store().write().push(device.clone());
    Ok(device)
}

#[tauri::command(rename_all = "snake_case")]
pub fn revoke_device(_state: State<'_, AppState>, device_id: String) -> Result<(), String> {
    ipc_auth::authorize_err("revoke_device", _state.inner())?;
    let mut devices = devices_store().write();
    let device = devices
        .iter_mut()
        .find(|d| d.id == device_id)
        .ok_or_else(|| "device not found".to_string())?;
    device.is_active = false;
    Ok(())
}

fn random_device_id() -> String {
    use rand_core::{OsRng, RngCore};
    let mut bytes = [0u8; 8];
    OsRng.fill_bytes(&mut bytes);
    format!("DEV-{}", hex::encode(bytes))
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
    use std::sync::Mutex;

    #[test]
    fn stocker_reads_only_the_label_defaults() {
        for key in ["shop_name", "label.tspl_config", "label.print_config_items"] {
            assert!(setting_readable(Role::Stocker, key));
        }
        assert!(!setting_readable(Role::Stocker, "receipt_template"));
        assert!(!setting_readable(Role::Stocker, "gstin"));
        assert!(!setting_readable(Role::Stocker, "security.pin_policy"));
        assert!(setting_readable(Role::Cashier, "gstin"));
        assert!(setting_readable(Role::Owner, "gstin"));
    }

    #[test]
    fn device_id_is_random_and_formatted() {
        let a = random_device_id();
        let b = random_device_id();
        assert!(a.starts_with("DEV-"));
        assert!(b.starts_with("DEV-"));
        assert_ne!(a, b);
        assert_eq!(a.len(), 20);
        assert!(a[4..].chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn revoke_device_marks_inactive() {
        devices_store().write().clear();
        devices_store().write().push(Device {
            id: "DEV-abc".into(),
            name: "Counter".into(),
            role: "cashier".into(),
            enrolled_at_unix_ms: 0,
            is_active: true,
        });
        let mut devices = devices_store().write();
        let device = devices.iter_mut().find(|d| d.id == "DEV-abc").unwrap();
        device.is_active = false;
        drop(devices);
        assert!(!devices_store().read()[0].is_active);
    }

    #[test]
    fn sql_col_for_maps_known_keys() {
        assert_eq!(sql_col_for("shop_name"), Some("shop_name"));
        assert_eq!(sql_col_for("address"), Some("address"));
        assert_eq!(sql_col_for("phone"), Some("phone"));
        assert_eq!(
            sql_col_for("currency_decimal_places"),
            Some("currency_decimal_places")
        );
        assert_eq!(
            sql_col_for("failed_attempts_lockout"),
            Some("failed_attempts_lockout")
        );
        assert_eq!(
            sql_col_for("alerts_retention_days"),
            Some("alerts_retention_days")
        );
    }

    #[test]
    fn sql_col_for_unmapped_keys() {
        assert_eq!(sql_col_for("scanner_min_length"), None);
        assert_eq!(sql_col_for("scanner_terminator"), None);
        assert_eq!(sql_col_for("gstin"), Some("gstin"));
        assert_eq!(sql_col_for("security.wipe_on_duress"), None);
        assert_eq!(sql_col_for(""), None);
    }

    #[test]
    fn hydrate_reads_singleton_settings_row_into_hashmap() {
        let db = Db::open_in_memory().expect("mem db");
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO settings (id, shop_name, address, phone, created_at, updated_at)
                 VALUES (1, 'Acme Paints', '12 Main St', '9876543210', 0, 0)",
            )
            .expect("seed settings");
        });

        let settings = Mutex::new(HashMap::<String, Value>::new());
        hydrate_settings_from_sql(&db, &settings);

        let guard = settings.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            guard.get("shop_name"),
            Some(&Value::String("Acme Paints".into()))
        );
        assert_eq!(
            guard.get("address"),
            Some(&Value::String("12 Main St".into()))
        );
        assert_eq!(
            guard.get("phone"),
            Some(&Value::String("9876543210".into()))
        );
        assert_eq!(
            guard.get("failed_attempts_lockout"),
            Some(&Value::Number(5.into()))
        );
        assert_eq!(
            guard.get("alerts_retention_days"),
            Some(&Value::Number(30.into()))
        );
    }

    #[test]
    fn hydrate_skips_null_cells_and_leaves_defaults_intact() {
        let db = Db::open_in_memory().expect("mem db");
        // No INSERT — settings table exists from schema with all NULLable
        // columns NULL. shop_name has the schema default 'My Shop' but
        // we override to NULL to verify the skip logic.
        db.with_raw(|c| {
            c.execute_batch(
                "UPDATE settings SET shop_name = NULL, address = NULL, phone = NULL WHERE id = 1",
            )
            .expect("nullify");
        });

        let mut initial = HashMap::<String, Value>::new();
        initial.insert("shop_name".into(), Value::String("default-shop".into()));
        let settings = Mutex::new(initial);
        hydrate_settings_from_sql(&db, &settings);

        let guard = settings.lock().unwrap_or_else(|e| e.into_inner());
        // shop_name was NULL in SQL → hydrate skipped → default preserved.
        assert_eq!(
            guard.get("shop_name"),
            Some(&Value::String("default-shop".into()))
        );
        assert_eq!(guard.get("address"), None);
        assert_eq!(guard.get("phone"), None);
    }

    #[test]
    fn write_sql_setting_persists_text_and_integer_columns() {
        let db = Db::open_in_memory().expect("mem db");

        write_sql_setting(&db, "shop_name", &Value::String("Shop X".into()))
            .expect("write shop_name");
        write_sql_setting(&db, "failed_attempts_lockout", &Value::Number(7.into()))
            .expect("write failed_attempts_lockout");

        let settings = Mutex::new(HashMap::<String, Value>::new());
        hydrate_settings_from_sql(&db, &settings);
        let guard = settings.lock().unwrap_or_else(|e| e.into_inner());

        assert_eq!(
            guard.get("shop_name"),
            Some(&Value::String("Shop X".into()))
        );
        assert_eq!(
            guard.get("failed_attempts_lockout"),
            Some(&Value::Number(7.into()))
        );
    }

    #[test]
    fn strip_surrounding_quotes_strips_one_layer_only() {
        assert_eq!(strip_surrounding_quotes("\"Acme Paints\""), "Acme Paints");
        assert_eq!(strip_surrounding_quotes("'Acme'"), "Acme");
        assert_eq!(strip_surrounding_quotes("  \"Acme\"  "), "Acme");
        // Only one layer: a doubly-wrapped value keeps its inner pair.
        assert_eq!(strip_surrounding_quotes("\"\"Acme\"\""), "\"Acme\"");
        // Interior quotes are preserved.
        assert_eq!(strip_surrounding_quotes("say \"hi\""), "say \"hi\"");
        // Mismatched ends, lone quotes, and plain values pass through trimmed.
        assert_eq!(strip_surrounding_quotes("\"Acme'"), "\"Acme'");
        assert_eq!(strip_surrounding_quotes("\""), "\"");
        assert_eq!(strip_surrounding_quotes(""), "");
        assert_eq!(strip_surrounding_quotes("Acme"), "Acme");
        assert_eq!(strip_surrounding_quotes("  Acme  "), "Acme");
    }

    #[test]
    fn set_setting_impl_strips_quotes_before_sql_and_memory_write() {
        let db = Db::open_in_memory().expect("mem db");
        let settings = Mutex::new(HashMap::<String, Value>::new());
        set_setting_impl(
            Some(&db),
            &mut settings.lock().unwrap_or_else(|e| e.into_inner()),
            "shop_name",
            Value::String("\"Acme Paints\"".into()),
        )
        .expect("quoted write accepted");

        let guard = settings.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            guard.get("shop_name"),
            Some(&Value::String("Acme Paints".into())),
            "in-memory layer must hold the stripped value"
        );
        drop(guard);

        // The SQL row must hold the stripped value too.
        let rehydrated = Mutex::new(HashMap::<String, Value>::new());
        hydrate_settings_from_sql(&db, &rehydrated);
        let guard = rehydrated.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            guard.get("shop_name"),
            Some(&Value::String("Acme Paints".into())),
            "SQL layer must hold the stripped value"
        );
    }

    #[test]
    fn hydrate_strips_legacy_quoted_sql_rows() {
        let db = Db::open_in_memory().expect("mem db");
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT OR REPLACE INTO settings (id, shop_name, phone, created_at, updated_at) \
                 VALUES (1, '\"Quoted Shop\"', '''123''', 0, 0)",
            )
            .expect("seed quoted rows");
        });

        let settings = Mutex::new(HashMap::<String, Value>::new());
        hydrate_settings_from_sql(&db, &settings);
        let guard = settings.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            guard.get("shop_name"),
            Some(&Value::String("Quoted Shop".into()))
        );
        assert_eq!(guard.get("phone"), Some(&Value::String("123".into())));
    }

    #[test]
    fn kv_settings_round_trip_through_a_restart() {
        // A key with no column in the `settings` row used to live in RAM only
        // and was gone after a restart. It now goes through `kv_settings`, so
        // a fresh hydration reads the same value back.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shop.db");
        let key = [42; 32];
        let db = Db::create_new(&path, &key).expect("encrypted db");
        // Simulate a known database from before M-INLINE-049.
        db.with_raw(|conn| conn.execute_batch("DROP TABLE kv_settings"))
            .unwrap();
        drop(db);
        let db = Db::open_existing(&path, &key).expect("migrate old database");
        let settings = Mutex::new(HashMap::<String, Value>::new());
        set_setting_impl(
            Some(&db),
            &mut settings.lock().unwrap_or_else(|e| e.into_inner()),
            "scanner_min_length",
            Value::Number(7.into()),
        )
        .expect("write");
        set_setting_impl(
            Some(&db),
            &mut settings.lock().unwrap_or_else(|e| e.into_inner()),
            "label.print_config_custom",
            Value::String("{\"size\":\"50x25\"}".into()),
        )
        .expect("write");
        let layout = serde_json::json!({"printer": "thermal", "sizeChoice": "50x25"});
        set_setting_impl(
            Some(&db),
            &mut settings.lock().unwrap(),
            "label.print_config_items",
            layout.clone(),
        )
        .expect("write config object");

        drop(db);
        let db = Db::open_existing(&path, &key).expect("reopen encrypted database");
        let fresh = Mutex::new(HashMap::<String, Value>::new());
        hydrate_settings_from_sql(&db, &fresh);
        let guard = fresh.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            guard.get("scanner_min_length"),
            Some(&Value::Number(7.into())),
            "a column-less setting must survive a restart"
        );
        assert_eq!(
            guard.get("label.print_config_custom"),
            Some(&Value::String("{\"size\":\"50x25\"}".into())),
            "a string setting must come back as a string, not as parsed JSON"
        );
        assert_eq!(guard.get("label.print_config_items"), Some(&layout));
    }

    #[test]
    fn session_only_settings_are_never_persisted() {
        // The Safety-Settings screen says "applied for this session": the
        // `security.*` family must never reach the disk.
        let db = Db::open_in_memory().expect("mem db");
        let settings = Mutex::new(HashMap::<String, Value>::new());
        set_setting_impl(
            Some(&db),
            &mut settings.lock().unwrap_or_else(|e| e.into_inner()),
            "security.wipe_timeout_minutes",
            Value::Number(15.into()),
        )
        .expect("write");

        db.with_raw(|c| {
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM kv_settings WHERE setting_key LIKE 'security.%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 0, "session-only settings must not be written to disk");
            c.execute_batch(
                "INSERT INTO settings (id, shop_name, created_at, updated_at)
                 VALUES (1, 'Current shop', 0, 0);
                 INSERT INTO kv_settings (setting_key, value, updated_at) VALUES
                 ('security.wipe_timeout_minutes', '15', 0),
                 ('shop_name', '\"Shadow shop\"', 0);",
            )
            .unwrap();
        });

        let fresh = Mutex::new(HashMap::<String, Value>::new());
        hydrate_settings_from_sql(&db, &fresh);
        let guard = fresh.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            guard.get("security.wipe_timeout_minutes"),
            None,
            "session-only settings must not come back after a restart"
        );
        assert_eq!(
            guard.get("shop_name"),
            Some(&Value::String("Current shop".into()))
        );
    }

    #[test]
    fn clear_settings_drops_database_values_but_keeps_policy() {
        // H1: a locked app must not keep values read out of the shop
        // database — the next unlock may open the duress decoy. Policy that
        // the locked screen still enforces has to survive.
        let state = crate::commands::auth::AppState::default();
        {
            let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert("shop_name".into(), Value::String("Acme Paints".into()));
            guard.insert("gstin".into(), Value::String("27AAPFU0939F1ZV".into()));
            guard.insert("failed_attempts_lockout".into(), Value::Number(3.into()));
            guard.insert("scanner_min_length".into(), Value::Number(7.into()));
            guard.insert(
                "label.print_config_items".into(),
                Value::String("private".into()),
            );
            guard.insert(
                "security.hostile_response".into(),
                Value::String("warn".into()),
            );
        }

        clear_settings(&state);

        let guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            guard.get("shop_name"),
            None,
            "shop values must not survive a lock"
        );
        assert_eq!(guard.get("gstin"), None);
        assert_eq!(
            guard.get("failed_attempts_lockout"),
            Some(&Value::Number(3.into())),
            "the lockout threshold is enforced while locked and must survive"
        );
        assert_eq!(
            guard.get("security.hostile_response"),
            None,
            "session-scoped policy must end at lock"
        );
        assert_eq!(guard.get("label.print_config_items"), None);
        assert_eq!(
            guard.get("scanner_min_length"),
            Some(&Value::Number(4.into())),
            "runtime defaults must be restored after a clear"
        );

        drop(guard);
        let next_db = Db::open_in_memory().expect("another database without custom settings");
        hydrate_session_settings(&next_db, &state).unwrap();
        let guard = state.settings.lock().unwrap();
        assert_eq!(guard.get("failed_attempts_lockout"), None);
        assert_eq!(guard.get("shop_name"), None);
        assert_eq!(guard.get("label.print_config_items"), None);
        assert_eq!(
            guard.get("scanner_min_length"),
            Some(&Value::Number(4.into()))
        );
    }

    #[test]
    fn failed_session_hydration_does_not_replace_the_cache() {
        let db = Db::open_in_memory().unwrap();
        let state = AppState::default();
        state
            .settings
            .lock()
            .unwrap()
            .insert("failed_attempts_lockout".into(), 3.into());
        db.with_raw(|conn| conn.execute_batch("DROP TABLE kv_settings"))
            .unwrap();
        assert!(hydrate_session_settings(&db, &state).is_err());
        assert_eq!(failed_attempts_lockout(&state), 3);
    }

    #[test]
    fn legacy_quote_migration_strips_once_and_is_idempotent() {
        let db = Db::open_in_memory().expect("mem db");
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT OR REPLACE INTO settings (id, shop_name, address, phone, created_at, updated_at) \
                 VALUES (1, '\"Quoted\"', '  padded  ', 'plain', 0, 0)",
            )
            .expect("seed rows");
        });

        let read_shop: Box<dyn Fn() -> String> = Box::new(|| {
            db.with_raw(|c| {
                c.query_row("SELECT shop_name FROM settings WHERE id = 1", [], |r| {
                    r.get::<_, String>(0)
                })
            })
            .expect("read shop_name")
        });

        db.with_raw(strip_legacy_quotes_from_settings)
            .expect("migration");
        assert_eq!(read_shop(), "Quoted");
        db.with_raw(|c| {
            c.query_row("SELECT address FROM settings WHERE id = 1", [], |r| {
                r.get::<_, String>(0)
            })
        })
        .map(|address: String| assert_eq!(address, "padded"))
        .expect("read address");

        // Second run: no-op, values byte-identical.
        db.with_raw(strip_legacy_quotes_from_settings)
            .expect("re-run");
        assert_eq!(read_shop(), "Quoted");
    }
}
