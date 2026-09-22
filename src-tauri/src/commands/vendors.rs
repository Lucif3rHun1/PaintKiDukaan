//! Vendors CRUD + payments + outstanding balance.

use crate::commands::_util::case_fold_lower;
use crate::commands::auth::AppState;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::State;

/// Validate Indian mobile number: 10 digits starting with 6-9.
/// Mirrors `customers::validate_phone`.
fn validate_phone(phone: &str) -> AppResult<()> {
    if phone.len() != 10 {
        return Err(AppError::Validation("phone must be 10 digits".into()));
    }
    let bytes = phone.as_bytes();
    let first = bytes[0] as char;
    if !('6'..='9').contains(&first) {
        return Err(AppError::Validation("phone must start with 6-9".into()));
    }
    if !bytes.iter().all(|b| b.is_ascii_digit()) {
        return Err(AppError::Validation("phone must be digits only".into()));
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Vendor {
    pub id: i64,
    pub name: String,
    pub phone: Option<String>,
    pub opening_balance: i64,
    pub notes: Option<String>,
    pub is_active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Vendor {
    /// `get_vendor` and `list_vendors` are owner+cashier only, so the stocker-
    /// writable `update_vendor` must not echo the payable and contact details
    /// straight back. Mirrors `items::Item::strip_sensitive_for_role`.
    pub fn strip_sensitive_for_role(&mut self, role: &Role) {
        if !matches!(role, Role::Owner | Role::Cashier) {
            self.opening_balance = 0;
            self.phone = None;
            self.notes = None;
        }
    }
}

#[derive(Debug, Serialize, Clone)]
pub struct VendorOutstanding {
    pub vendor_id: i64,
    pub opening_balance: i64,
    pub total_purchases: i64,
    pub total_payments: i64,
    /// opening + total_purchases - total_payments
    pub outstanding: i64,
}

#[derive(Debug, Deserialize)]
pub struct NewVendor {
    pub name: String,
    pub phone: Option<String>,
    pub opening_balance: Option<i64>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct VendorUpdate {
    pub name: Option<String>,
    pub phone: Option<Option<String>>,
    pub opening_balance: Option<i64>,
    pub notes: Option<Option<String>>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct VendorPayment {
    pub vendor_id: i64,
    pub amount: i64,
    pub mode: String,
    pub date: String,
    pub notes: Option<String>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_vendor(state: State<'_, AppState>, payload: NewVendor) -> AppResult<Vendor> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("create_vendor", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Stocker])?;
    if payload.opening_balance.unwrap_or(0) != 0 {
        require_role(&user, &[Role::Owner])?;
    }
    if payload.name.trim().is_empty() {
        return Err(AppError::Validation("name is required".into()));
    }
    if let Some(ref phone) = payload.phone {
        validate_phone(phone)?;
    }
    let now = chrono::Utc::now().timestamp_millis();
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO vendors (name, phone, opening_balance_paise, notes, is_active, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
            params![
                payload.name,
                payload.phone,
                payload.opening_balance.unwrap_or(0),
                payload.notes,
                now,
            ],
        )?;
        let id = tx.last_insert_rowid();
        Ok(Vendor {
            id,
            name: payload.name,
            phone: payload.phone,
            opening_balance: payload.opening_balance.unwrap_or(0),
            notes: payload.notes,
            is_active: true,
            created_at: tx.query_row(
                "SELECT created_at FROM vendors WHERE id = ?1",
                params![id], |r| r.get::<_, i64>(0),
            )?,
            updated_at: tx.query_row(
                "SELECT updated_at FROM vendors WHERE id = ?1",
                params![id], |r| r.get::<_, i64>(0),
            )?,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_vendors(
    state: State<'_, AppState>,
    query: Option<String>,
    include_inactive: bool,
) -> AppResult<Vec<Vendor>> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("list_vendors", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    db.with_raw(|c| {
        let mut sql = String::from("SELECT id, name, phone, opening_balance_paise, is_active, created_at, updated_at, notes FROM vendors WHERE 1=1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if !include_inactive { sql.push_str(" AND is_active = 1"); }
        if let Some(q) = &query {
            sql.push_str(&format!(" AND (LOWER(name) LIKE ?{} OR LOWER(phone) LIKE ?{})", args.len() + 1, args.len() + 1));
            args.push(Box::new(format!("%{}%", case_fold_lower(q))));
        }
        sql.push_str(" ORDER BY name COLLATE NOCASE");
        let mut stmt = c.prepare(&sql)?;
        let dyn_args: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| &**b as &dyn rusqlite::ToSql).collect();
        let rows = stmt.query_map(dyn_args.as_slice(), |r| {
            Ok(Vendor {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                opening_balance: r.get::<_, i64>(3)?,
                is_active: r.get::<_, i64>(4)? != 0,
                created_at: r.get::<_, i64>(5)?,
                updated_at: r.get::<_, i64>(6)?,
                notes: r.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_vendor(state: State<'_, AppState>, id: i64) -> AppResult<Vendor> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("get_vendor", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    db.with_raw(|c| {
        let mut stmt = c.prepare(
            "SELECT id, name, phone, opening_balance_paise, is_active, created_at, updated_at, notes FROM vendors WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], |r| {
            Ok(Vendor {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                opening_balance: r.get::<_, i64>(3)?,
                is_active: r.get::<_, i64>(4)? != 0,
                created_at: r.get::<_, i64>(5)?,
                updated_at: r.get::<_, i64>(6)?,
                notes: r.get(7)?,
            })
        })?;
        rows.next()
            .ok_or_else(|| AppError::NotFound(format!("vendor {id}")))?
            .map_err(Into::into)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_vendor(
    state: State<'_, AppState>,
    id: i64,
    patch: VendorUpdate,
) -> AppResult<Vendor> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("update_vendor", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Stocker])?;
    if let Some(Some(ref phone)) = &patch.phone {
        validate_phone(phone)?;
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut vendor = db.with_tx(|tx| {
        let mut sets: Vec<&'static str> = Vec::new();
        let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        macro_rules! add {
            ($col:literal, $val:expr) => {{
                sets.push(concat!($col, " ?"));
                values.push(Box::new($val));
            }};
        }
        if let Some(v) = &patch.name { add!("name =", v.clone()) }
        if let Some(v) = &patch.phone { add!("phone =", v.clone()) }
        if let Some(v) = &patch.notes { add!("notes =", v.clone()) }
        if patch.opening_balance.is_some() {
            require_role(&user, &[Role::Owner])?;
        }
        if let Some(v) = patch.opening_balance { add!("opening_balance_paise =", v) }
        if let Some(v) = patch.is_active { add!("is_active =", if v { 1_i64 } else { 0_i64 }) }
        if sets.is_empty() {
            return Err(AppError::Validation("no fields to update".into()));
        }
        sets.push("updated_at = ?");
        values.push(Box::new(now));
        let sql = format!("UPDATE vendors SET {} WHERE id = ?", sets.join(", "));
        let mut pvec: Vec<&dyn rusqlite::ToSql> = values.iter().map(|b| &**b as &dyn rusqlite::ToSql).collect();
        pvec.push(&id);
        let n = tx.execute(&sql, pvec.as_slice())?;
        if n == 0 {
            return Err(AppError::NotFound(format!("vendor {id}")));
        }
        let mut stmt = tx.prepare(
            "SELECT id, name, phone, opening_balance_paise, is_active, created_at, updated_at, notes FROM vendors WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], |r| {
            Ok(Vendor {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                opening_balance: r.get::<_, i64>(3)?,
                is_active: r.get::<_, i64>(4)? != 0,
                created_at: r.get::<_, i64>(5)?,
                updated_at: r.get::<_, i64>(6)?,
                notes: r.get(7)?,
            })
        })?;
        rows.next()
            .ok_or_else(|| AppError::NotFound(format!("vendor {id}")))?
            .map_err(Into::into)
    })?;
    vendor.strip_sensitive_for_role(&user.role);
    Ok(vendor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn create_and_outstanding() {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute("INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('S', 'stocker', X'00', X'00', 6, 1, 0, 0)", []).unwrap();
        });
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Main',NULL,1,1,0,0)",
                [],
            ).unwrap();
        });
        let id = db.with_raw(|c| {
            c.execute(
                "INSERT INTO vendors (name, opening_balance_paise, is_active, created_at, updated_at) VALUES ('Acme Paints', 0, 1, 0, 0)",
                [],
            ).unwrap();
            c.last_insert_rowid()
        });
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO purchases (purchase_number, vendor_id, location_id, total_paise, created_by, created_at, updated_at) VALUES ('PINV-0001', ?1, 1, 5000, 1, 0, 0)",
                [id],
            ).unwrap();
            c.execute(
                "INSERT INTO vendor_payments (vendor_id, purchase_id, mode, amount_paise, reference, note, created_at, created_by) VALUES (?1, NULL, 'upi', 2000, NULL, NULL, 0, 1)",
                [id],
            ).unwrap();
        });
        let out = db.with_raw(|c| {
            let tp: i64 = c.query_row(
                "SELECT COALESCE(SUM(total_paise), 0) FROM purchases WHERE vendor_id = ?1", [id], |r| r.get(0),
            ).unwrap();
            let tpay: i64 = c.query_row(
                "SELECT COALESCE(SUM(amount_paise), 0) FROM vendor_payments WHERE vendor_id = ?1", [id], |r| r.get(0),
            ).unwrap();
            tp - tpay
        });
        assert_eq!(out, 3000, "got {out}");
    }

    #[test]
    fn update_vendor_strips_payable_for_stocker() {
        let mut v = Vendor {
            id: 1,
            name: "Berger".into(),
            phone: Some("9876543210".into()),
            opening_balance: 4_000_000,
            notes: Some("credit terms".into()),
            is_active: true,
            created_at: 0,
            updated_at: 0,
        };
        let mut owner_view = v.clone();
        owner_view.strip_sensitive_for_role(&Role::Owner);
        assert_eq!(owner_view.opening_balance, 4_000_000);
        assert!(owner_view.phone.is_some());

        v.strip_sensitive_for_role(&Role::Stocker);
        assert_eq!(v.opening_balance, 0);
        assert!(v.phone.is_none());
        assert!(v.notes.is_none());
    }

    #[test]
    fn validate_phone_rejects_invalid_numbers() {
        assert!(validate_phone("12345").is_err());
        assert!(validate_phone("1234567890").is_err());
        assert!(validate_phone("987654321a").is_err());
        assert!(validate_phone("9876543210").is_ok());
    }
}

// ---- Unified List Display System (PR-1, Wave 2) ----

const VENDORS_SORT_WHITELIST: &[&str] = &["name", "phone", "opening_balance_paise", "created_at"];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_vendors_paged(
    state: State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<Vendor>> {
    let user = require_auth("cmd_list_vendors_paged", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field = sanitize_sort(query.sort_field.as_deref(), VENDORS_SORT_WHITELIST, "name");
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        let include_inactive = query
            .filters
            .get("include_inactive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !include_inactive {
            wheres.push("is_active = 1".to_string());
        }
        if let Some(q) = query.search.as_ref().filter(|s| !s.is_empty()) {
            let like = format!("%{}%", q);
            wheres.push("(name LIKE ? OR phone LIKE ?)".to_string());
            params.push(Box::new(like.clone()));
            params.push(Box::new(like));
        }

        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by = format!(
            " ORDER BY {} COLLATE NOCASE {} LIMIT ? OFFSET ?",
            sort_field, sort_dir
        );
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let base_select =
            "SELECT id, name, phone, opening_balance_paise, notes, is_active, created_at, updated_at FROM vendors";
        let count_select = "SELECT COUNT(*) FROM vendors";

        let (rows, total) = paged_query(
            c,
            base_select,
            count_select,
            &where_refs,
            &order_by,
            &params,
            |r| {
                Ok(Vendor {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    phone: r.get(2)?,
                    opening_balance: r.get::<_, i64>(3)?,
                    notes: r.get(4)?,
                    is_active: r.get::<_, i64>(5)? != 0,
                    created_at: r.get::<_, i64>(6)?,
                    updated_at: r.get::<_, i64>(7)?,
                })
            },
        )?;
        Ok(ListPage { rows, total })
    })
}

#[derive(Debug, Serialize)]
pub struct VendorMetrics {
    pub total: i64,
    pub active: i64,
    pub inactive: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_vendor_metrics(state: State<'_, AppState>) -> AppResult<VendorMetrics> {
    let user = require_auth("cmd_vendor_metrics", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_raw(|c| {
        let total: i64 = c.query_row("SELECT COUNT(*) FROM vendors", [], |r| r.get(0))?;
        let active: i64 = c.query_row(
            "SELECT COUNT(*) FROM vendors WHERE is_active = 1",
            [],
            |r| r.get(0),
        )?;
        let inactive: i64 = c.query_row(
            "SELECT COUNT(*) FROM vendors WHERE is_active = 0",
            [],
            |r| r.get(0),
        )?;
        Ok(VendorMetrics {
            total,
            active,
            inactive,
        })
    })
}
