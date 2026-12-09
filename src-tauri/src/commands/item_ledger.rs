//! Item stock ledger: every movement of one item (sales, returns, inward,
//! adjustments), newest first. The balance after each row is anchored to
//! `stock_balances`, so the newest row always shows the stock the POS sells
//! from, even when a balance was seeded without movements.

use rusqlite::params;
use serde::Serialize;
use tauri::State;

use crate::commands::auth::AppState;
use crate::commands::sales::today;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, Role};

#[derive(Debug, Serialize)]
pub struct ItemLedgerRow {
    pub id: i64,
    pub created_at: i64,
    pub location_id: i64,
    pub location_name: Option<String>,
    /// `stock_movement_kinds.code`: sale | purchase | return | adjustment.
    pub kind: String,
    /// Signed base units: in > 0, out < 0.
    pub qty: f64,
    pub ref_kind: Option<String>,
    pub ref_id: Option<i64>,
    pub ref_no: Option<String>,
    /// Customer (sale, return) or vendor (inward). Never sent to a stocker.
    pub party_name: Option<String>,
    pub note: Option<String>,
    pub user_name: Option<String>,
    pub balance_after: f64,
}

#[derive(Debug, Serialize)]
pub struct LocationQty {
    pub location_id: i64,
    pub location_name: String,
    pub qty: f64,
}

#[derive(Debug, Serialize)]
pub struct ItemLedgerPage {
    pub rows: Vec<ItemLedgerRow>,
    pub total: i64,
    /// Stock per location now, whatever the location filter.
    pub balances: Vec<LocationQty>,
}

// balance_after = stock now in scope − Σ qty of the rows shown above this one.
const LEDGER_SQL: &str = "
    SELECT sm.id, sm.created_at, sm.location_id, l.name, k.code, sm.qty, sm.ref_kind, sm.ref_id,
           CASE sm.ref_kind WHEN 'sale' THEN s.no WHEN 'return' THEN sr.no WHEN 'purchase' THEN p.purchase_number END,
           CASE sm.ref_kind WHEN 'sale' THEN sc.name WHEN 'return' THEN rc.name WHEN 'purchase' THEN v.name END,
           CASE WHEN sm.ref_kind IN ('sale','return') AND sm.note GLOB 'sale_item:[0-9]*' THEN NULL ELSE sm.note END, u.name,
           ?3 - SUM(sm.qty) OVER (ORDER BY sm.created_at DESC, sm.id DESC ROWS UNBOUNDED PRECEDING) + sm.qty,
           CASE sm.ref_kind
               WHEN 'sale' THEN s.date
               WHEN 'return' THEN sr.date
               WHEN 'purchase' THEN date(sm.created_at / 1000.0, 'unixepoch', 'localtime')
           END
    FROM stock_movements sm
    JOIN stock_movement_kinds k ON k.id = sm.kind_id
    LEFT JOIN locations l ON l.id = sm.location_id
    LEFT JOIN sales s ON sm.ref_kind = 'sale' AND s.id = sm.ref_id
    LEFT JOIN customers sc ON sc.id = s.customer_id
    LEFT JOIN sale_returns sr ON sm.ref_kind = 'return' AND sr.id = sm.ref_id
    LEFT JOIN sales rs ON rs.id = sr.sale_id
    LEFT JOIN customers rc ON rc.id = rs.customer_id
    LEFT JOIN purchases p ON sm.ref_kind = 'purchase' AND p.id = sm.ref_id
    LEFT JOIN vendors v ON v.id = p.vendor_id
    LEFT JOIN users u ON u.id = sm.created_by
    WHERE sm.item_id = ?1 AND (?2 IS NULL OR sm.location_id = ?2)
    ORDER BY sm.created_at DESC, sm.id DESC
    LIMIT ?4 OFFSET ?5";

pub fn item_ledger(
    db: &Db,
    item_id: i64,
    location_id: Option<i64>,
    with_parties: bool,
    limit: i64,
    offset: i64,
) -> AppResult<ItemLedgerPage> {
    item_ledger_with_scope(db, item_id, location_id, with_parties, limit, offset, None)
}

fn item_ledger_with_scope(
    db: &Db,
    item_id: i64,
    location_id: Option<i64>,
    with_parties: bool,
    limit: i64,
    offset: i64,
    allowed_day: Option<&str>,
) -> AppResult<ItemLedgerPage> {
    db.with_raw(|c| {
        let balances = c
            .prepare(
                "SELECT sb.location_id, l.name, sb.qty FROM stock_balances sb
                 JOIN locations l ON l.id = sb.location_id
                 WHERE sb.item_id = ?1 ORDER BY l.name COLLATE NOCASE",
            )?
            .query_map(params![item_id], |r| {
                Ok(LocationQty { location_id: r.get(0)?, location_name: r.get(1)?, qty: r.get(2)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let current: f64 = c.query_row(
            "SELECT COALESCE(SUM(qty), 0) FROM stock_balances WHERE item_id = ?1 AND (?2 IS NULL OR location_id = ?2)",
            params![item_id, location_id],
            |r| r.get(0),
        )?;
        let total: i64 = c.query_row(
            "SELECT COUNT(*) FROM stock_movements WHERE item_id = ?1 AND (?2 IS NULL OR location_id = ?2)",
            params![item_id, location_id],
            |r| r.get(0),
        )?;
        let rows = c
            .prepare(LEDGER_SQL)?
            .query_map(params![item_id, location_id, current, limit, offset], |r| {
                let ref_kind: Option<String> = r.get(6)?;
                let show_ref = match (allowed_day, ref_kind.as_deref()) {
                    (Some(day), Some("sale" | "return" | "purchase")) => {
                        r.get::<_, Option<String>>(13)?.as_deref() == Some(day)
                    }
                    _ => true,
                };
                Ok(ItemLedgerRow {
                    id: r.get(0)?,
                    created_at: r.get(1)?,
                    location_id: r.get(2)?,
                    location_name: r.get(3)?,
                    kind: r.get(4)?,
                    qty: r.get(5)?,
                    ref_kind,
                    ref_id: if show_ref { r.get(7)? } else { None },
                    ref_no: if show_ref { r.get(8)? } else { None },
                    party_name: if show_ref && with_parties { r.get(9)? } else { None },
                    note: r.get(10)?,
                    user_name: r.get(11)?,
                    balance_after: r.get(12)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ItemLedgerPage { rows, total, balances })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_item_ledger_paged(
    state: State<'_, AppState>,
    item_id: i64,
    location_id: Option<i64>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> AppResult<ItemLedgerPage> {
    let user = require_auth("cmd_item_ledger_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    item_ledger_with_scope(
        db,
        item_id,
        location_id,
        user.role != Role::Stocker,
        limit.unwrap_or(50).clamp(1, 200),
        offset.unwrap_or(0).max(0),
        day.as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
    use serde_json::Value;
    use tauri::Manager;

    fn seeded() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute("INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('Ravi', 'owner', X'00', X'00', 6, 1, 0, 0)", []).unwrap();
            c.execute("INSERT INTO locations (id, name, zone, is_default, is_active, created_at, updated_at) VALUES (1, 'Shop', NULL, 1, 1, 0, 0), (2, 'Godown', NULL, 0, 1, 0, 0)", []).unwrap();
            c.execute_batch("INSERT INTO item_groups(name,stock_unit_id,sell_unit_id,price_basis,created_at,updated_at)
                 SELECT 'Paint',id,id,'per_unit',0,0 FROM units WHERE code='pc';
                 INSERT INTO items(group_id,sku_code,variation_label,combination_key,retail_price_paise,cost_paise,created_at,updated_at)
                 VALUES (1,'AP-1','Red 4L','[]',100,80,0,0);").unwrap();
            c.execute("INSERT INTO vendors (name, opening_balance_paise, is_active, created_at, updated_at) VALUES ('Berger', 0, 1, 0, 0)", []).unwrap();
            c.execute("INSERT INTO purchases (purchase_number,vendor_id,location_id,receipt_kind,received_at,created_by,created_at,updated_at)
                       VALUES ('PINV-0001',1,1,'purchase',0,1,0,0)", []).unwrap();
            // Stock that never had a movement (e.g. an import).
            c.execute("INSERT INTO stock_balances (item_id, location_id, qty, updated_at) VALUES (1, 1, 5, 0)", []).unwrap();
            insert_stock_movement(c, 1, 1, 3.0, StockMovementKind::Purchase, Some(1), None, 10, 1).unwrap();
            insert_stock_movement(c, 1, 1, -1.0, StockMovementKind::Adjustment, None, Some("Damaged"), 20, 1).unwrap();
            insert_stock_movement(c, 1, 2, 2.0, StockMovementKind::Adjustment, None, None, 30, 1).unwrap();
        });
        db
    }

    #[test]
    fn item_ledger_redacts_past_and_unresolved_refs_without_hiding_stock() {
        let db = seeded();
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO customers (name, created_at, updated_at) VALUES ('Test customer', 0, 0)",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO sales (no,status,customer_id,user_id,date)
                 VALUES ('INV-OLD','held',1,1,'2000-01-01'),('INV-TODAY','held',1,1,?1)",
                [today()],
            )
            .unwrap();
            c.execute_batch("INSERT INTO sale_items(sale_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
                   entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,
                   rate_milli_paise,rate_basis,rate_source,gross_paise,net_paise)
                 SELECT s.id,1,1,u.id,u.code,u.label,u.id,u.code,u.label,1,1,0,'per_basis','group',0,0
                 FROM sales s CROSS JOIN units u WHERE u.code='pc';
                 UPDATE sales SET status='final';").unwrap();
            c.execute(
                "INSERT INTO sale_returns (sale_id, no, date, refund_total_paise, created_at, created_by)
                 VALUES (1, 'RET-OLD', '2000-01-01', 100, 0, 1), (1, 'RET-TODAY', ?1, 100, 0, 1)",
                [today()],
            )
            .unwrap();
            c.execute(
                "INSERT INTO purchases (purchase_number,vendor_id,location_id,receipt_kind,received_at,created_by,created_at,updated_at)
                 VALUES ('PINV-TODAY',1,1,'purchase',?1,1,?1,?1)",
                [chrono::Utc::now().timestamp_millis()],
            )
            .unwrap();
            for (kind, ref_id, qty, ts) in [
                (StockMovementKind::Sale, 1, -2.0, 101),
                (StockMovementKind::Sale, 2, -3.0, 102),
                (StockMovementKind::Return, 1, 2.0, 103),
                (StockMovementKind::Return, 2, 3.0, 104),
                (StockMovementKind::Return, 99, 1.0, 105),
                (StockMovementKind::Purchase, 2, 4.0, 106),
            ] {
                let time=if ts==106 {chrono::Utc::now().timestamp_millis()} else {ts};
                insert_stock_movement(c, 1, 1, qty, kind, Some(ref_id), None, time, 1).unwrap();
            }
        });
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        for role in ["cashier", "stocker", "owner"] {
            *state.session.lock().unwrap() = Some(crate::commands::auth::User {
                id: 1,
                name: "Test user".into(),
                role: role.into(),
                is_active: true,
            });
            let page = serde_json::to_value(
                cmd_item_ledger_paged(state.clone(), 1, None, None, None).unwrap(),
            )
            .unwrap();
            assert_eq!(page["total"], 9);
            let balances = page["balances"].as_array().unwrap();
            for (location_id, qty) in [(1, 12.0), (2, 2.0)] {
                let balance = balances
                    .iter()
                    .find(|balance| balance["location_id"] == location_id)
                    .unwrap();
                assert_eq!(balance["qty"], qty);
            }
            let rows = page["rows"].as_array().unwrap();
            let row = |ts| rows.iter().find(|row| row["created_at"] == ts).unwrap();
            for (ts, id, no, qty) in [
                (101, 1, "INV-OLD", -2.0),
                (102, 2, "INV-TODAY", -3.0),
                (103, 1, "RET-OLD", 2.0),
                (104, 2, "RET-TODAY", 3.0),
            ] {
                let row = row(ts);
                assert_eq!(row["qty"], qty);
                if role == "owner" || matches!(ts, 102 | 104) {
                    assert_eq!(row["ref_id"], id);
                    assert_eq!(row["ref_no"], no);
                    if role == "stocker" {
                        assert_eq!(row["party_name"], Value::Null);
                    } else {
                        assert_eq!(row["party_name"], "Test customer");
                    }
                } else {
                    for field in ["ref_id", "ref_no", "party_name"] {
                        assert_eq!(row[field], Value::Null);
                    }
                }
            }
            if role != "owner" {
                assert_eq!(row(105)["ref_id"], Value::Null);
                for field in ["ref_id", "ref_no", "party_name"] {
                    assert_eq!(row(10)[field], Value::Null);
                }
            } else {
                assert_eq!(row(10)["ref_id"], 1);
                assert_eq!(row(10)["ref_no"], "PINV-0001");
                assert_eq!(row(10)["party_name"], "Berger");
            }
            assert_eq!(row(10)["qty"], 3.0);
            assert!(rows.iter().any(|row| row["ref_no"] == "PINV-TODAY"));
        }
    }

    #[test]
    fn newest_balance_matches_stock_balances_even_when_seeded() {
        let db = seeded();
        let all = item_ledger(&db, 1, None, true, 50, 0).unwrap();
        assert_eq!(all.total, 3);
        let bal: Vec<f64> = all.rows.iter().map(|r| r.balance_after).collect();
        assert_eq!(
            bal,
            vec![9.0, 7.0, 8.0],
            "newest first, ending at 5 seeded + 3 + 2 - 1"
        );
        let inward = &all.rows[2];
        assert_eq!(
            (
                inward.kind.as_str(),
                inward.ref_no.as_deref(),
                inward.party_name.as_deref()
            ),
            ("purchase", Some("PINV-0001"), Some("Berger"))
        );
        assert_eq!(inward.user_name.as_deref(), Some("Ravi"));
        assert_eq!(all.rows[1].note.as_deref(), Some("Damaged"));
        let by_loc: Vec<(&str, f64)> = all
            .balances
            .iter()
            .map(|b| (b.location_name.as_str(), b.qty))
            .collect();
        assert_eq!(by_loc, vec![("Godown", 2.0), ("Shop", 7.0)]);

        let shop = item_ledger(&db, 1, Some(1), false, 50, 0).unwrap();
        assert_eq!(shop.total, 2);
        assert_eq!(shop.rows[0].balance_after, 7.0);
        assert_eq!(
            shop.rows[1].party_name, None,
            "a stocker never gets party names"
        );

        let page2 = item_ledger(&db, 1, None, true, 1, 1).unwrap();
        assert_eq!(
            page2.rows[0].balance_after, 7.0,
            "balance is computed before paging"
        );
    }

    #[test]
    fn a_counted_qty_adjustment_shows_in_the_ledger() {
        use crate::commands::purchases::{adjust_stock, AdjustStockRequest};
        let db = seeded();
        // Shop holds 7; the shelf count says 4, so the dialog sends -3.
        let req = AdjustStockRequest {
            item_id: 1,
            qty: -3.0,
            location_id: 1,
            notes: Some("Physical count: shelf".into()),
        };
        assert_eq!(adjust_stock(&db, 1, req).unwrap().new_qty, 6.0);
        let page = item_ledger(&db, 1, None, true, 50, 0).unwrap();
        let top = &page.rows[0];
        assert_eq!(
            (top.kind.as_str(), top.qty, top.note.as_deref()),
            ("adjustment", -3.0, Some("Physical count: shelf"))
        );
        assert_eq!(top.balance_after, 6.0);

        let too_many = AdjustStockRequest {
            item_id: 1,
            qty: -5.0,
            location_id: 1,
            notes: Some("Physical count follow-up".into()),
        };
        let err = adjust_stock(&db, 1, too_many).unwrap_err();
        assert_eq!(err.user_message(), "Only 4 in stock at this location");
    }
}
