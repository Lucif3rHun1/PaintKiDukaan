//! Vendors CRUD + payments + outstanding balance.

use crate::commands::_util::{case_fold_lower, nullable, validate_phone};
use crate::commands::auth::AppState;
use crate::commands::purchases::db_error;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::State;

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
    /// Only an owner sees financial data. The physical receiving picker only
    /// needs the vendor's name and ID.
    pub fn strip_sensitive_for_role(&mut self, role: &Role) {
        if *role != Role::Owner {
            self.opening_balance = 0;
        }
        if !matches!(role, Role::Owner | Role::Cashier) {
            self.phone = None;
            self.notes = None;
        }
    }
}

/// What the shop owes a vendor, over alias `v`: opening + finalized purchases
/// − unreversed payments. The one vendor-balance rule: the list, its metrics, the
/// outstanding report and `vendor_ledger::compute_outstanding_tx` use it; the
/// ledger's closing balance adds up the same records.
pub(crate) const OUTSTANDING_SQL: &str = "(v.opening_balance_paise \
    + COALESCE((SELECT SUM(p.total_paise) FROM purchases p WHERE p.vendor_id=v.id AND p.status='finalized' AND p.receipt_kind='purchase'), 0) \
    - COALESCE((SELECT SUM(vp.amount_paise) FROM vendor_payments vp WHERE vp.vendor_id=v.id AND vp.reversed_at IS NULL), 0))";

// Bulk equivalent of the single-vendor ledger lookup above.
pub(crate) const WITH_BALANCES: &str = "(
    SELECT v.*, v.opening_balance_paise + COALESCE(b.total, 0) - COALESCE(p.paid, 0) AS outstanding_paise
    FROM vendors v
    LEFT JOIN (
        SELECT vendor_id, SUM(total_paise) AS total FROM purchases
        WHERE status='finalized' AND receipt_kind='purchase' GROUP BY vendor_id
    ) b ON b.vendor_id=v.id
    LEFT JOIN (
        SELECT vendor_id, SUM(amount_paise) AS paid FROM vendor_payments
        WHERE reversed_at IS NULL GROUP BY vendor_id
    ) p ON p.vendor_id=v.id
)";

#[derive(Debug, Serialize, Deserialize, Clone)]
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
    #[serde(default, deserialize_with = "nullable")]
    pub phone: Option<Option<String>>,
    pub opening_balance: Option<i64>,
    #[serde(default, deserialize_with = "nullable")]
    pub notes: Option<Option<String>>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct VendorPayment {
    pub vendor_id: i64,
    pub amount: i64,
    pub mode: String,
    /// Local YYYY-MM-DD; today or earlier.
    pub date: String,
    pub notes: Option<String>,
    /// Cheque no. or UTR.
    pub reference: Option<String>,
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
        let mut vendor = Vendor {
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
        };
        vendor.strip_sensitive_for_role(&user.role);
        Ok(vendor)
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
            sql.push_str(" AND (LOWER(name) LIKE ?1 OR LOWER(phone) LIKE ?1)");
            args.push(Box::new(format!("%{}%", case_fold_lower(q))));
        }
        sql.push_str(" ORDER BY name COLLATE NOCASE");
        let mut stmt = c.prepare(&sql)?;
        let dyn_args: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| &**b as &dyn rusqlite::ToSql).collect();
        let rows = stmt.query_map(dyn_args.as_slice(), |r| {
            let mut vendor = Vendor {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                opening_balance: r.get::<_, i64>(3)?,
                is_active: r.get::<_, i64>(4)? != 0,
                created_at: r.get::<_, i64>(5)?,
                updated_at: r.get::<_, i64>(6)?,
                notes: r.get(7)?,
            };
            vendor.strip_sensitive_for_role(&user.role);
            Ok(vendor)
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }).map_err(db_error)
}

#[derive(Debug, Serialize)]
pub struct InwardVendor {
    pub id: i64,
    pub name: String,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_inward_vendors(
    state: State<'_, AppState>,
    query: Option<String>,
) -> AppResult<Vec<InwardVendor>> {
    require_auth("cmd_list_inward_vendors", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let like = query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|q| format!("%{q}%"));
    db.with_raw(|c| {
        let mut stmt = c.prepare(
            "SELECT id,name FROM vendors WHERE is_active AND (?1 IS NULL OR name LIKE ?1)
             ORDER BY name COLLATE NOCASE,id",
        )?;
        let rows = stmt.query_map([like], |r| {
            Ok(InwardVendor {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .map_err(db_error)
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_vendor(state: State<'_, AppState>, id: i64) -> AppResult<Option<Vendor>> {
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
            let mut vendor = Vendor {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                opening_balance: r.get::<_, i64>(3)?,
                is_active: r.get::<_, i64>(4)? != 0,
                created_at: r.get::<_, i64>(5)?,
                updated_at: r.get::<_, i64>(6)?,
                notes: r.get(7)?,
            };
            vendor.strip_sensitive_for_role(&user.role);
            Ok(vendor)
        })?;
        rows.next().transpose().map_err(Into::into)
    }).map_err(db_error)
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
    use crate::commands::purchases::tests::{priced_paint, seeded_db};

    #[test]
    fn grouped_vendor_balances_match_ledger_with_voids_and_reversals() {
        let db = seeded_db();
        let today = crate::commands::sales::today();
        priced_paint(&db, 1, 5000, None, &today);
        priced_paint(&db, 1, 2000, None, &today);
        let cancelled = priced_paint(&db, 1, 9000, None, &today);
        db.with_raw(|c| {
            c.execute(
                "UPDATE purchases SET status='cancelled',voided_at=1,voided_by=1,void_reason='void' WHERE id=?1",
                [cancelled],
            )
            .unwrap();
            c.execute_batch(
                "INSERT INTO vendors(name,created_at,updated_at) VALUES ('Clear',0,0),('Advance',0,0);
                 INSERT INTO vendor_payments(vendor_id,mode,amount_paise,created_at)
                 VALUES (1,'upi',2000,0),(1,'cash',500,0),(3,'cash',100,0);
                 INSERT INTO vendor_payments(vendor_id,mode,amount_paise,created_at,reversed_at,reversed_by,reversal_reason)
                 VALUES (1,'cash',700,0,1,1,'reversed');",
            )
            .unwrap();
            let balances = c
                .prepare(&format!(
                    "SELECT v.outstanding_paise, {OUTSTANDING_SQL} FROM {WITH_BALANCES} v ORDER BY v.id"
                ))
                .unwrap()
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            assert_eq!(balances, [(4500, 4500), (0, 0), (-100, -100)]);
        });
    }

    #[test]
    fn create_and_outstanding() {
        let db = seeded_db();
        priced_paint(&db, 1, 5000, None, &crate::commands::sales::today());
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO vendor_payments(vendor_id,mode,amount_paise,created_at,created_by) VALUES (1,'upi',2000,0,1)",
                [],
            ).unwrap();
        });
        let owner = list_vendors_scoped(&db, Default::default(), true).unwrap();
        assert_eq!(owner.rows[0].outstanding_paise, 3000);
        let mut q = ListQuery {
            sort_field: Some("outstanding_paise".into()),
            ..Default::default()
        };
        q.filters.insert("has_balance".into(), true.into());
        let cashier = list_vendors_scoped(&db, q, false).unwrap();
        assert_eq!(cashier.rows[0].outstanding_paise, 0);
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
    fn update_null_clears_and_absent_keeps() {
        let clear: VendorUpdate = serde_json::from_str(r#"{"phone":null,"notes":null}"#).unwrap();
        assert_eq!((clear.phone, clear.notes), (Some(None), Some(None)));
        let keep: VendorUpdate = serde_json::from_str(r#"{"name":"V"}"#).unwrap();
        assert_eq!((keep.phone, keep.notes), (None, None));
        let set: VendorUpdate = serde_json::from_str(r#"{"phone":"9876543210"}"#).unwrap();
        assert_eq!(set.phone, Some(Some("9876543210".into())));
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

/// A vendor-list row: the vendor plus what the shop owes them now.
#[derive(Debug, Serialize)]
pub struct VendorListRow {
    #[serde(flatten)]
    pub vendor: Vendor,
    pub outstanding_paise: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_vendors_paged(
    state: State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<VendorListRow>> {
    let user = require_auth("cmd_list_vendors_paged", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_vendors_scoped(db, query, user.is_owner()).map_err(db_error)
}

#[cfg(test)]
pub(crate) fn list_vendors_paged(db: &Db, query: ListQuery) -> AppResult<ListPage<VendorListRow>> {
    list_vendors_scoped(db, query, true)
}

fn list_vendors_scoped(
    db: &Db,
    query: ListQuery,
    financial: bool,
) -> AppResult<ListPage<VendorListRow>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());
    let order_expr = if financial && query.sort_field.as_deref() == Some("outstanding_paise") {
        format!("v.outstanding_paise {sort_dir}, v.name COLLATE NOCASE ASC")
    } else {
        let field = sanitize_sort(
            query
                .sort_field
                .as_deref()
                .filter(|f| financial || *f != "opening_balance_paise"),
            VENDORS_SORT_WHITELIST,
            "name",
        );
        format!("v.{field} COLLATE NOCASE {sort_dir}")
    };

    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        let include_inactive = query
            .filters
            .get("include_inactive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !include_inactive {
            wheres.push("v.is_active = 1".to_string());
        }
        if let Some(q) = query.search.as_ref().filter(|s| !s.is_empty()) {
            let like = format!("%{}%", q);
            wheres.push("(v.name LIKE ? OR v.phone LIKE ?)".to_string());
            params.push(Box::new(like.clone()));
            params.push(Box::new(like));
        }
        let has_balance =
            financial && query.filters.get("has_balance").and_then(|v| v.as_bool()) == Some(true);
        if has_balance {
            wheres.push("v.outstanding_paise > 0".into());
        }

        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by = format!(" ORDER BY {order_expr} LIMIT ? OFFSET ?");
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let (opening, outstanding, source) = if financial {
            (
                "v.opening_balance_paise",
                "v.outstanding_paise",
                WITH_BALANCES,
            )
        } else {
            ("0", "0", "vendors")
        };
        let base_select = format!(
            "SELECT v.id,v.name,v.phone,{opening},v.notes,v.is_active,
                                   v.created_at,v.updated_at,{outstanding} FROM {source} v"
        );
        let count_source = if has_balance {
            WITH_BALANCES
        } else {
            "vendors"
        };

        let (rows, total) = paged_query(
            c,
            &base_select,
            &format!("SELECT COUNT(*) FROM {count_source} v"),
            &where_refs,
            &order_by,
            &params,
            |r| {
                Ok(VendorListRow {
                    vendor: Vendor {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        phone: r.get(2)?,
                        opening_balance: r.get::<_, i64>(3)?,
                        notes: r.get(4)?,
                        is_active: r.get::<_, i64>(5)? != 0,
                        created_at: r.get::<_, i64>(6)?,
                        updated_at: r.get::<_, i64>(7)?,
                    },
                    outstanding_paise: r.get(8)?,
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
    /// Owed to active vendors.
    pub payable_total: i64,
    pub with_dues_count: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_vendor_metrics(state: State<'_, AppState>) -> AppResult<VendorMetrics> {
    let user = require_auth("cmd_vendor_metrics", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    vendor_metrics(db).map_err(db_error)
}

pub(crate) fn vendor_metrics(db: &Db) -> AppResult<VendorMetrics> {
    db.with_raw(|c| {
        let (total, active, payable_total, with_dues_count): (i64, i64, i64, i64) = c.query_row(
            &format!(
                "SELECT COUNT(*), COALESCE(SUM(is_active), 0),
                        COALESCE(SUM(CASE WHEN is_active = 1 AND o > 0 THEN o END), 0),
                        COUNT(CASE WHEN is_active = 1 AND o > 0 THEN 1 END)
                 FROM (SELECT is_active, outstanding_paise AS o FROM {WITH_BALANCES})"
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        Ok(VendorMetrics {
            total,
            active,
            inactive: total - active,
            payable_total,
            with_dues_count,
        })
    })
}
