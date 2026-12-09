use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::auth::AppState;
use crate::commands::item_groups::{read, write};
use crate::error::{AppError, AppResult};
use crate::session::require_auth;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelPrintRecord {
    pub id: i64,
    pub item_id: i64,
    pub item_name: String,
    pub barcode: String,
    pub qty: i64,
    pub format: String,
    pub line1: Option<String>,
    pub line2: Option<String>,
    pub created_at: i64,
    pub user_name: Option<String>,
    pub tspl_config: Option<String>,
    pub printer: Option<String>,
    pub label_size: Option<String>,
    pub labels_per_row: Option<i64>,
}

fn row_to_label_print_record(r: &rusqlite::Row) -> rusqlite::Result<LabelPrintRecord> {
    Ok(LabelPrintRecord {
        id: r.get(0)?,
        item_id: r.get(1)?,
        item_name: r.get(2)?,
        barcode: r.get(3)?,
        qty: r.get(4)?,
        format: r.get(5)?,
        line1: r.get(6)?,
        line2: r.get(7)?,
        created_at: r.get::<_, i64>(8)?,
        user_name: r.get(9)?,
        tspl_config: r.get(10)?,
        printer: r.get(11)?,
        label_size: r.get(12)?,
        labels_per_row: r.get(13)?,
    })
}

// Argument list is the Tauri IPC wire contract with the frontend.
#[allow(clippy::too_many_arguments)]
#[tauri::command(rename_all = "snake_case")]
pub fn record_label_print(
    state: State<'_, AppState>,
    item_id: i64,
    barcode: String,
    qty: i64,
    format: String,
    line1: Option<String>,
    line2: Option<String>,
    tspl_config: Option<String>,
    printer: Option<String>,
    label_size: Option<String>,
    labels_per_row: Option<i64>,
) -> AppResult<i64> {
    let user = require_auth("record_label_print", state.inner())?;
    if item_id <= 0 {
        return Err(AppError::Validation("item_id is required".into()));
    }
    if barcode.trim().is_empty() {
        return Err(AppError::Validation("barcode is required".into()));
    }
    if qty <= 0 {
        return Err(AppError::Validation("qty must be > 0".into()));
    }
    if format.trim().is_empty() {
        return Err(AppError::Validation("format is required".into()));
    }

    write(&state, |tx| {
        let barcode = current_label_barcode(tx, item_id, barcode.trim())?;
        tx.execute(
            "INSERT INTO label_print_log
                (item_id, barcode, qty, format, line1, line2, user_id, created_at,
                 tspl_config, printer, label_size, labels_per_row)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, (unixepoch('now') * 1000), ?8, ?9, ?10, ?11)",
            params![
                item_id,
                barcode,
                qty,
                format.trim(),
                line1.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                line2.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                user.id,
                tspl_config
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                printer.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                label_size
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                labels_per_row,
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
}

fn current_label_barcode(c: &Connection, item_id: i64, scanned: &str) -> AppResult<String> {
    let current: Option<String> = c
        .query_row("SELECT barcode FROM items WHERE id=?1", [item_id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| AppError::NotFound("Variation not found".into()))?;
    current
        .filter(|barcode| barcode == scanned)
        .ok_or_else(|| AppError::Validation("Barcode does not match this variation".into()))
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_label_prints(
    state: State<'_, AppState>,
    item_id: Option<i64>,
    limit: Option<i64>,
) -> AppResult<Vec<LabelPrintRecord>> {
    require_auth("list_label_prints", state.inner())?;
    let limit = limit.unwrap_or(50).clamp(1, 200);
    read(&state, |c| list_records(c, item_id, limit))
}

fn list_records(
    c: &Connection,
    item_id: Option<i64>,
    limit: i64,
) -> AppResult<Vec<LabelPrintRecord>> {
    let base = "SELECT l.id, l.item_id, COALESCE(b.name || ' · ', '') || g.name ||
                  CASE WHEN i.is_default_variation OR i.variation_label='' THEN ''
                       ELSE ' · ' || i.variation_label END,
                l.barcode, l.qty, l.format, l.line1, l.line2, l.created_at, u.name,
                l.tspl_config, l.printer, l.label_size, l.labels_per_row
                FROM label_print_log l
                JOIN items i ON i.id = l.item_id
                JOIN item_groups g ON g.id = i.group_id
                LEFT JOIN brands b ON b.id = g.brand_id
                LEFT JOIN users u ON u.id = l.user_id";
    let mut out = Vec::new();
    let suffix = "ORDER BY l.created_at DESC, l.id DESC";
    if let Some(id) = item_id {
        let mut stmt = c.prepare(&format!("{base} WHERE l.item_id=?1 {suffix} LIMIT ?2"))?;
        let rows = stmt.query_map(params![id, limit], row_to_label_print_record)?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let mut stmt = c.prepare(&format!("{base} {suffix} LIMIT ?1"))?;
        let rows = stmt.query_map(params![limit], row_to_label_print_record)?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::item_groups::{
        get_group, insert_variant, store_group, GroupData, VariationData,
    };
    use crate::commands::items::fetch_item_stripped;
    use crate::db::Db;
    use crate::session::{Role, User};
    use tauri::Manager;

    #[test]
    fn variation_label_history_keeps_printed_fields_and_rejects_foreign_barcode() {
        let db = Db::open_in_memory().unwrap();
        let owner = User {
            id: 1,
            name: "Owner".into(),
            role: Role::Owner,
        };
        let (item, group_id, barcode) = db.with_tx(|c| {
            c.execute_batch(
                "INSERT INTO users(id,name,role,pin_salt,pin_verifier,created_at,updated_at)
                   VALUES (1,'Owner','owner',x'01',x'02',0,0),(2,'Cashier','cashier',x'01',x'02',0,0);",
            )?;
            let pc = c.query_row("SELECT id FROM units WHERE code='pc'", [], |r| r.get(0))?;
            let brand = c.query_row("SELECT id FROM brands WHERE name='Berger Paints'", [], |r| r.get(0))?;
            let group = store_group(c, None, GroupData {
                name: Some("Silk".into()),
                brand_id: Some(Some(brand)),
                stock_unit_id: Some(pc),
                sell_unit_id: Some(pc),
                price_basis: Some("per_unit".into()),
                cost_rate_milli: Some(Some(123_000)),
                ..GroupData::default()
            }, &owner)?;
            c.execute(
                "INSERT INTO item_group_axes(id,group_id,position,name,created_at,updated_at)
                 VALUES (10,?1,1,'Pack',0,0)",
                [group.id],
            )?;
            c.execute(
                "INSERT INTO item_group_axis_values(id,axis_id,value,created_at,updated_at)
                 VALUES (20,10,'4 L',0,0)",
                [],
            )?;
            let item = insert_variant(c, &group, VariationData {
                axis_values: Some(vec![(10, 20)]),
                variation_label: Some("4 L".into()),
                ..VariationData::default()
            }, &owner)?;
            let label_item = fetch_item_stripped(c, item, &Role::Cashier)?;
            assert_eq!(label_item.name, "Silk · 4 L");
            assert!(!label_item.rates.has_catalogue_rate);
            assert_eq!(label_item.rates.catalogue_rate_milli, None);
            assert_eq!(label_item.rates.cost_rate_milli, None);
            Ok::<_, AppError>((item, group.id, label_item.barcode.unwrap()))
        }).unwrap();
        let app = tauri::test::mock_app();
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(super::super::auth::User {
            id: 2,
            name: "Cashier".into(),
            role: "cashier".into(),
            is_active: true,
        });
        app.manage(state);
        let state = app.state::<AppState>();
        let print = |code: String| {
            record_label_print(
                app.state(),
                item,
                code,
                3,
                "thermal".into(),
                Some("Shop".into()),
                Some("Silk · 4 L".into()),
                None,
                None,
                None,
                Some(1),
            )
        };
        assert!(matches!(
            print("manufacturer-code".into()),
            Err(AppError::Validation(_))
        ));
        assert!(list_label_prints(app.state(), Some(item), None)
            .unwrap()
            .is_empty());
        let id = print(barcode.clone()).unwrap();
        let rows = list_label_prints(app.state(), Some(item), None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id, rows[0].item_id, rows[0].qty), (id, item, 3));
        assert_eq!(rows[0].item_name, "Berger Paints · Silk · 4 L");
        assert_eq!(rows[0].barcode, barcode);
        assert_eq!(rows[0].line1.as_deref(), Some("Shop"));
        assert_eq!(rows[0].user_name.as_deref(), Some("Cashier"));

        write(&state, |c| {
            store_group(
                c,
                Some(get_group(c, group_id)?),
                GroupData {
                    name: Some("Silk Premium".into()),
                    retail_rate_milli: Some(Some(0)),
                    ..GroupData::default()
                },
                &owner,
            )?;
            let label_item = fetch_item_stripped(c, item, &Role::Cashier)?;
            assert!(label_item.rates.has_catalogue_rate);
            assert_eq!(label_item.rates.catalogue_rate_milli, Some(0));
            Ok(())
        })
        .unwrap();
        let rows = list_label_prints(app.state(), None, Some(1)).unwrap();
        assert_eq!(rows[0].item_name, "Berger Paints · Silk Premium · 4 L");
        assert_eq!(rows[0].line2.as_deref(), Some("Silk · 4 L"));
    }
}
