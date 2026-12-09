//! Sales / POS commands.
//!
//! Per master plan §7.3. All writes happen in a BEGIN IMMEDIATE transaction so
//! stock movements, sale rows, and the sequence bump are atomic (E31–E35).
//!
//! Credit rules (E36–E40):
//!   - walk-in customer (None): paid_amount MUST equal total (else blocked)
//!   - attached customer (Some): paid_amount ∈ [0, total] (partial payments OK)
//!   - any case: paid_amount < 0 or paid_amount > total → blocked
//!
//! Flagged customer (E41–E42b):
//!   - caller (frontend) must call `is_flagged` first and surface the ⚠️ banner.
//!     This command never blocks based on flag; it only records the fact that
//!     the operator tapped Proceed by including `acknowledge_flag` in the
//!     request (an audit field). Backend rejects if flagged+final without ack.

pub mod edit;
pub mod fbill;
pub mod final_sale;
pub mod held;
pub mod helpers;
pub mod list;
pub mod pricing;
pub mod quotation;
pub mod return_sale;
pub mod snapshot;

// Re-export everything so existing `sales::*` paths still work.
pub use edit::*;
pub use fbill::*;
pub use final_sale::*;
pub use held::*;
pub use helpers::*;
pub use list::*;
pub use pricing::cmd_resolve_sale_line_rate;
pub use quotation::*;
pub use return_sale::*;
pub use snapshot::cmd_list_price_edits;

#[cfg(test)]
pub(in crate::commands) mod test_fixtures {
    use rusqlite::{params, Connection};

    pub fn item(
        c: &Connection,
        id: i64,
        sku: &str,
        name: &str,
        retail: i64,
    ) -> rusqlite::Result<()> {
        c.execute("INSERT INTO item_groups(id,name,stock_unit_id,sell_unit_id,price_basis,retail_rate_milli,created_at,updated_at)
            SELECT ?1,?2,id,id,'per_unit',?3,0,0 FROM units WHERE code='pc'",params![id,name,retail*1000])?;
        c.execute("INSERT INTO items(id,group_id,sku_code,variation_label,combination_key,is_default_variation,
            retail_price_paise,cost_paise,created_at,updated_at) VALUES (?1,?1,?2,'','[]',1,?3,0,0,0)",
            params![id,sku,retail])?;
        Ok(())
    }

    pub fn seal_fixture(c: &Connection, sale: i64) -> rusqlite::Result<()> {
        fixture_line(c, sale)?;
        c.execute("UPDATE sales SET status='final' WHERE id=?1", [sale])?;
        Ok(())
    }

    pub fn fixture_line(c: &Connection, sale: i64) -> rusqlite::Result<()> {
        c.execute("INSERT INTO sale_items(sale_id,display_name,entered_qty,entered_unit_id,entered_unit_code,entered_unit_label,
            basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,rate_milli_paise,rate_basis,rate_source,
            gross_paise,bill_discount_paise,net_paise)
            SELECT s.id,'Fixture line',1,u.id,u.code,u.label,u.id,u.code,u.label,1,1,s.subtotal*1000,'per_piece','custom',
                   s.subtotal,s.bill_discount,s.total FROM sales s CROSS JOIN units u WHERE s.id=?1 AND u.code='pc'
                   AND NOT EXISTS(SELECT 1 FROM sale_items si WHERE si.sale_id=s.id)",[sale])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc};
    fn parse_test_ts(s: &str) -> i64 {
        if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
            Utc.from_utc_datetime(&dt).timestamp_millis()
        } else if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
            Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
                .timestamp_millis()
        } else {
            0
        }
    }
    use super::*;
    use crate::commands::customers;
    use crate::db::Db;

    fn line(qty: f64, price: i64, disc: i64) -> CartLine {
        CartLine {
            kind: "item".into(),
            item_id: Some(1),
            formula_id: None,
            display_name: None,
            qty,
            price,
            unit_type: "pc".into(),
            line_discount: disc,
            shade_note: None,
            explicit_rate: true,
            rate_basis: Some("per_piece".into()),
            rate_milli_paise: Some(price * 1000),
            ..CartLine::default()
        }
    }

    #[test]
    fn line_value_basic() {
        let v = line_value(&line(2.0, 1500, 100));
        assert_eq!(v, 2900);
    }

    #[test]
    fn line_value_does_not_go_negative() {
        let v = line_value(&line(1.0, 100, 200));
        assert_eq!(v, 0);
    }

    #[test]
    fn subtotal_and_total_with_bill_discount() {
        let lines = vec![line(1.0, 1000, 0), line(2.0, 500, 0)];
        assert_eq!(cart_subtotal(&lines), 2000);
        assert_eq!(cart_total(&lines, 200), 1800);
    }

    #[test]
    fn line_value_rounds_fractional_qty_to_the_nearest_paise() {
        // A bare truncation here loses up to 99 paise on every fractional
        // line; every other case in this file is an exact integer product.
        assert_eq!(line_value(&line(1.5, 3333, 0)), 5000);
        assert_eq!(line_value(&line(0.333, 10_000, 0)), 3330);
        assert_eq!(line_value(&line(2.5, 999, 0)), 2498);
    }

    #[test]
    fn walkin_must_pay_full() {
        let err = validate_paid(900, 1000, None).unwrap_err();
        assert!(matches!(
            err,
            SaleError::WalkinMustPayFull {
                paid: 900,
                total: 1000
            }
        ));
        assert!(validate_paid(1000, 1000, None).is_ok());
    }

    #[test]
    fn attached_customer_allows_partial() {
        let c = customers::Customer {
            id: 1,
            name: "C".into(),
            phone: "9999000001".into(),
            customer_type_id: None,
            type_name: None,
            is_flagged: false,
            opening_balance_paise: 0,
            notes: None,
            is_active: true,
            created_at: parse_test_ts("2026-01-01 00:00:00"),
            updated_at: parse_test_ts("2026-01-01 00:00:00"),
        };
        assert!(validate_paid(0, 1000, Some(&c)).is_ok());
        assert!(validate_paid(500, 1000, Some(&c)).is_ok());
        assert!(validate_paid(1000, 1000, Some(&c)).is_ok());
    }

    #[test]
    fn paid_over_total_blocked() {
        let err = validate_paid(2000, 1000, None).unwrap_err();
        assert!(matches!(
            err,
            SaleError::PaidExceedsTotal {
                paid: 2000,
                total: 1000
            }
        ));
    }

    /// Only the sum itself — the modes-vs-paid comparison is driven end to end
    /// by `finalize_sale_rejects_modes_sum_mismatch` in tests/rust/sales.rs.
    #[test]
    fn modes_sum_totals_the_splits() {
        let modes = vec![
            PaymentSplit {
                mode: "cash".into(),
                amount: 500,
            },
            PaymentSplit {
                mode: "upi".into(),
                amount: 500,
            },
        ];
        assert_eq!(modes_sum(&modes), 1000);
        assert_eq!(modes_sum(&[]), 0);
    }

    fn ret_line(sale_item_id: i64, qty: f64, refund_paise: i64) -> CreateSaleReturnLine {
        CreateSaleReturnLine {
            sale_item_id,
            item_id: None,
            qty,
            refund_paise,
            refund_line_paise: None,
            shade_note: None,
            entered_unit_id: None,
        }
    }

    #[test]
    fn sale_return_rejects_empty_lines() {
        let db = Db::open_in_memory().unwrap();
        let payload = CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 0,
            }],
            owner_pin: String::new(),
            lines: vec![],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        assert!(matches!(err, ReturnError::EmptyLines));
    }

    #[test]
    fn sale_return_rejects_zero_or_negative_qty() {
        let db = Db::open_in_memory().unwrap();
        let payload = CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![],
            owner_pin: String::new(),
            lines: vec![ret_line(10, 0.0, 100)],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        assert!(matches!(err, ReturnError::BadLineQty(0)));
    }

    #[test]
    fn sale_return_rejects_negative_refund() {
        let db = Db::open_in_memory().unwrap();
        let payload = CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![],
            owner_pin: String::new(),
            lines: vec![ret_line(10, 1.0, -10)],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        assert!(matches!(err, ReturnError::BadRefund(0)));
    }

    #[test]
    fn sale_return_rejects_zero_or_negative_payment_amount() {
        let db = Db::open_in_memory().unwrap();
        // Two-mode split where one row is 0 — should fail before any DB write
        // (regression: previously accepted and INSERTed a phantom payment row).
        let payload = CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![
                PaymentSplit {
                    mode: "cash".into(),
                    amount: 100,
                },
                PaymentSplit {
                    mode: "upi".into(),
                    amount: 0,
                },
            ],
            owner_pin: String::new(),
            lines: vec![ret_line(10, 1.0, 100)],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        assert!(matches!(err, ReturnError::BadPaymentAmount(1)));
    }

    /// Regression: edit_fbill (sales/edit.rs) must also reject zero/negative
    /// payment modes BEFORE writing to sale_payments. Previously missing the
    /// guard that create_final_bill already had — a negative-amount row would
    /// INSERT into the ledger on every edit.
    #[test]
    fn edit_fbill_rejects_zero_or_negative_payment_amount() {
        let db = Db::open_in_memory().unwrap();
        seed_standalone_returns_env(&db);
        let original = create_fbill(
            &db,
            1,
            NewSale {
                kind: "fbill".into(),
                lines: vec![line(1.0, 100, 0)],
                paid_amount: 100,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 100,
                }],
                customer_id: None,
                date: None,
                bill_discount: 0,
                validity_days: None,
                acknowledge_flag: false,
            },
        )
        .unwrap();
        let payload = EditFbillPayload {
            sale_id: original,
            lines: vec![CartLine {
                kind: "item".into(),
                item_id: Some(1),
                formula_id: None,
                display_name: Some("x".into()),
                qty: 1.0,
                price: 100,
                unit_type: "pc".into(),
                line_discount: 0,
                shade_note: None,
                ..CartLine::default()
            }],
            bill_discount: 0,
            customer_id: None,
            paid_amount: 100,
            payment_modes: vec![
                PaymentSplit {
                    mode: "cash".into(),
                    amount: 100,
                },
                PaymentSplit {
                    mode: "upi".into(),
                    amount: -10,
                },
            ],
        };
        let err = edit_fbill(&db, 1, payload).unwrap_err();
        assert!(
            matches!(err,SaleError::Input(crate::error::AppError::Validation(ref m))
            if m=="Payment split amounts must be positive")
        );
        assert_eq!(
            get(&db, original).unwrap().unwrap().payment_modes[0].amount,
            100
        );
    }

    #[test]
    fn sale_return_rejects_missing_sale() {
        let db = Db::open_in_memory().unwrap();
        let payload = CreateSaleReturnPayload {
            sale_id: 999,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 100,
            }],
            owner_pin: String::new(),
            lines: vec![ret_line(1, 1.0, 100)],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        assert!(matches!(err, ReturnError::SaleNotFound(999)));
    }

    #[test]
    fn sale_return_rejects_non_final_sale() {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) \
                 VALUES ('test', 'owner', X'00', X'00', 6, 0, 0)", [],
            ).unwrap();
        });
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO sales (no, status, date, subtotal, bill_discount, total, paid_amount, user_id) \
                 VALUES ('QTN-X', 'quotation', 1735689600000, 100, 0, 100, 0, 1)", [],
            ).unwrap();
        });
        let payload = CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![],
            owner_pin: String::new(),
            lines: vec![ret_line(1, 1.0, 100)],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        assert!(matches!(err, ReturnError::NotAFinalSale(1, s) if s == "quotation"));
    }

    #[test]
    fn sale_return_rejects_modes_sum_mismatch() {
        let db = Db::open_in_memory().unwrap();
        seed_refundable_sale(&db, 10.0, 10, 0);
        let payload = CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 10,
            }],
            owner_pin: String::new(),
            lines: vec![ret_line(1, 2.0, 10)],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        match err {
            ReturnError::ModesSumMismatch { got, want } => {
                assert_eq!(got, 10);
                assert_eq!(want, 20);
            }
            other => panic!("expected ModesSumMismatch, got {other:?}"),
        }
    }

    fn seed_standalone_returns_env(db: &Db) {
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) \
                 VALUES ('test', 'owner', X'00', X'00', 6, 0, 0)", [],
            ).unwrap();
            test_fixtures::item(c,1,"SK001","Test Item",100).unwrap();
            c.execute(
                "INSERT INTO locations (name, is_active, created_at, updated_at) \
                 VALUES ('Main Shop', 1, 0, 0)", [],
            ).unwrap();
        });
    }

    fn seed_refundable_sale(db: &Db, qty: f64, price: i64, discount: i64) {
        seed_standalone_returns_env(db);
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO stock_balances(item_id,location_id,qty,updated_at) VALUES(1,1,100,0)",
                [],
            )
        })
        .unwrap();
        let mut sale = unit_sale("final", "pc", qty);
        sale.lines = vec![line(qty, price, discount)];
        sale.paid_amount = line_value(&sale.lines[0]);
        sale.payment_modes[0].amount = sale.paid_amount;
        assert_eq!(create_final_bill(db, 1, sale).unwrap(), 1);
    }

    #[test]
    fn sale_return_rejects_sale_item_id_not_in_sale() {
        let db = Db::open_in_memory().unwrap();
        seed_refundable_sale(&db, 10.0, 10, 0);
        let payload = CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 100,
            }],
            owner_pin: String::new(),
            lines: vec![ret_line(999, 1.0, 100)],
        };
        let err = create_sale_return(&db, 1, payload).unwrap_err();
        assert!(
            matches!(err, ReturnError::SaleItemMismatch(line_idx, 999, expected) if expected == 1 && line_idx == 0)
        );
    }

    #[test]
    fn sale_return_caps_qty_across_multiple_returns() {
        let db = Db::open_in_memory().unwrap();
        seed_refundable_sale(&db, 10.0, 10, 0);
        let make = |qty: f64| CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: (qty * 10.0) as i64,
            }],
            owner_pin: String::new(),
            lines: vec![ret_line(1, qty, 10)],
        };
        create_sale_return(&db, 1, make(7.0)).unwrap();
        let err = create_sale_return(&db, 1, make(5.0)).unwrap_err();
        assert!(
            matches!(err, ReturnError::QtyExceedsSold { requested, already, sold, .. } if requested == 5.0 && already == 7.0 && sold == 10.0)
        );
    }

    fn ret_payload(refund_paise: i64, qty: f64, tender: i64) -> CreateSaleReturnPayload {
        CreateSaleReturnPayload {
            sale_id: 1,
            date: None,
            customer_id: None,
            reason: None,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: tender,
            }],
            owner_pin: String::new(),
            lines: vec![ret_line(1, qty, refund_paise)],
        }
    }

    /// `sale_items.price` is the GROSS unit price. A line sold at ₹100/unit
    /// with a ₹500 whole-line discount brought in ₹500, not ₹1000 — refunding
    /// at the gross price handed back money that never reached the drawer.
    #[test]
    fn sale_return_caps_refund_at_the_net_line_value() {
        let db = Db::open_in_memory().unwrap();
        seed_refundable_sale(&db, 10.0, 10_000, 50_000);
        let err = create_sale_return(&db, 1, ret_payload(10_000, 10.0, 100_000)).unwrap_err();
        assert!(matches!(
            err,
            ReturnError::RefundExceedsPrice {
                refund: 100_000,
                allowed: 50_000,
                ..
            }
        ));
        // The net per-unit price refunds exactly what was paid, and is accepted.
        create_sale_return(&db, 1, ret_payload(5_000, 10.0, 50_000)).unwrap();
    }

    /// A 'pcs' SKU returned at 2.5 wrote a fractional `stock_balances` row that
    /// no physical count can reconcile. Only 'mtr'/'kg' are continuous.
    #[test]
    fn sale_return_rejects_fractional_qty_on_whole_unit_items() {
        let db = Db::open_in_memory().unwrap();
        seed_refundable_sale(&db, 5.0, 10_000, 0);
        let err = create_sale_return(&db, 1, ret_payload(10_000, 2.5, 25_000)).unwrap_err();
        assert!(matches!(err, ReturnError::FractionalQty { line: 0, .. }));
    }

    fn item_stock(db: &Db, location_id: i64) -> f64 {
        db.with_raw(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(qty), 0.0) FROM stock_balances \
                 WHERE item_id = 1 AND (?1 = 0 OR location_id = ?1)",
                rusqlite::params![location_id],
                |r| r.get(0),
            )
            .unwrap_or(0.0)
        })
    }

    fn seed_custom_sale_units(db: &Db) {
        seed_standalone_returns_env(db);
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO units(code,label,dimension_class,base_code,factor_to_base,quantity_precision,created_at,updated_at)
                 VALUES ('unit','Custom Unit','length','m',1,3,0,0);
                 UPDATE item_groups SET sell_unit_id=(SELECT id FROM units WHERE code='unit'),
                    stock_unit_id=(SELECT id FROM units WHERE code='m'),price_basis='metre' WHERE id=1;
                 UPDATE items SET measure=1 WHERE id=1;
                 INSERT INTO stock_balances (item_id, location_id, qty, updated_at)
                 VALUES (1, 1, 100, 0);",
            )
            .unwrap();
        });
    }

    fn unit_sale(kind: &str, code: &str, qty: f64) -> NewSale {
        let mut item = line(qty, 1000, 0);
        item.unit_type = code.into();
        let paid = if matches!(kind, "final" | "fbill") {
            line_value(&item)
        } else {
            0
        };
        NewSale {
            customer_id: None,
            kind: kind.into(),
            date: None,
            bill_discount: 0,
            paid_amount: paid,
            payment_modes: if paid > 0 {
                vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: paid,
                }]
            } else {
                vec![]
            },
            validity_days: None,
            acknowledge_flag: false,
            lines: vec![item],
        }
    }

    fn fbill_edit(sale_id: i64, sale: NewSale) -> EditFbillPayload {
        EditFbillPayload {
            sale_id,
            lines: sale.lines,
            bill_discount: sale.bill_discount,
            customer_id: sale.customer_id,
            paid_amount: sale.paid_amount,
            payment_modes: sale.payment_modes,
        }
    }

    #[test]
    fn custom_sale_units_survive_creates_edits_and_copies() {
        let db = Db::open_in_memory().unwrap();
        seed_custom_sale_units(&db);
        let final_id = create_final_bill(&db, 1, unit_sale("final", "unit", 1.234)).unwrap();
        let qid = create_quotation(&db, 1, unit_sale("quotation", "unit", 1.234)).unwrap();
        let hid = park_sale(&db, 1, unit_sale("held", "unit", 1.234)).unwrap();
        let fid = create_fbill(&db, 1, unit_sale("fbill", "unit", 1.234)).unwrap();
        let edit = fbill_edit(fid, unit_sale("fbill", "unit", 2.345));
        assert_eq!(edit_fbill(&db, 1, edit).unwrap(), fid);
        assert!((item_stock(&db, 1) - 98.766).abs() < 1e-9);

        let change_measure = |measure| {
            db.with_raw(|c| {
                c.execute("UPDATE items SET measure=?1 WHERE id=1", [measure])
                    .unwrap();
            })
        };
        let quote_req = || ConvertQuotation {
            quotation_id: qid,
            paid_amount: 1234,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 1234,
            }],
            acknowledge_flag: false,
        };
        let held_req = || ConvertHeld {
            held_id: hid,
            paid_amount: 1234,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 1234,
            }],
            acknowledge_flag: false,
        };
        change_measure(2.0);
        assert!(matches!(
            convert_quotation(&db, 1, quote_req()),
            Err(SaleError::Input(crate::error::AppError::Validation(_)))
        ));
        assert!(matches!(
            convert_held_to_final(&db, 1, held_req()),
            Err(SaleError::Input(crate::error::AppError::Validation(_)))
        ));
        let copy = convert_to_fbill(&db, 1, final_id).unwrap();
        assert!((item_stock(&db, 1) - 98.766).abs() < 1e-9);

        change_measure(1.0);
        let quote_final = convert_quotation(&db, 1, quote_req()).unwrap();
        let held_final = convert_held_to_final(&db, 1, held_req()).unwrap();
        assert!((item_stock(&db, 1) - 96.298).abs() < 1e-9);
        for id in [final_id, qid, fid, copy, quote_final, held_final] {
            let row = get(&db, id).unwrap().unwrap();
            assert_eq!(row.items[0].unit_type, "unit");
            assert_eq!(row.items[0].qty, if id == fid { 2.345 } else { 1.234 });
        }
        assert!(get_held_bill(&db, hid).unwrap().is_none());
    }

    #[test]
    fn new_sales_reject_unknown_mismatched_and_overprecise_units() {
        let db = Db::open_in_memory().unwrap();
        seed_custom_sale_units(&db);
        let fid = create_fbill(&db, 1, unit_sale("fbill", "unit", 1.234)).unwrap();
        assert!(matches!(
            create_final_bill(&db, 1, unit_sale("final", "unit", 1.2345)),
            Err(SaleError::Input(crate::error::AppError::Validation(_)))
        ));
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO formulas (id_code, with_base, base_item_id, retail_price_paise)
                 VALUES ('F-1', 1, 1, 1000);",
            )
            .unwrap();
        });
        for (kind, create) in [
            (
                "final",
                create_final_bill as fn(&Db, i64, NewSale) -> Result<i64, SaleError>,
            ),
            ("quotation", create_quotation),
            ("held", park_sale),
            ("fbill", create_fbill),
        ] {
            assert!(matches!(
                create(&db, 1, unit_sale(kind, "unit", 1.2345)),
                Err(SaleError::Input(crate::error::AppError::Validation(_)))
            ));
            assert!(matches!(
                create(&db, 1, unit_sale(kind, "kg", 1.5)),
                Err(SaleError::Input(crate::error::AppError::Validation(_)))
            ));
        }
        let edit = fbill_edit(fid, unit_sale("fbill", "unit", 1.2345));
        assert!(matches!(
            edit_fbill(&db, 1, edit),
            Err(SaleError::Input(crate::error::AppError::Validation(_)))
        ));
        let mut custom = unit_sale("fbill", "unknown", 1.0);
        custom.lines[0].item_id = None;
        assert!(matches!(
            create_fbill(&db, 1, custom),
            Err(SaleError::Input(crate::error::AppError::Validation(_)))
        ));
        let mut formula = unit_sale("final", "unit", 1.2345);
        formula.lines[0].kind = "formula".into();
        formula.lines[0].item_id = None;
        formula.lines[0].formula_id = Some(1);
        assert!(matches!(
            create_final_bill(&db, 1, formula),
            Err(SaleError::Input(crate::error::AppError::Validation(_)))
        ));
        assert_eq!(get(&db, fid).unwrap().unwrap().items[0].qty, 1.234);
        assert_eq!(item_stock(&db, 1), 100.0);
    }

    /// Availability was summed across every bin but the movement always landed
    /// on the lowest-id active location, driving that bin permanently negative
    /// while the bin holding the goods kept phantom stock.
    #[test]
    fn sale_deducts_from_the_bin_that_actually_holds_the_stock() {
        let db = Db::open_in_memory().unwrap();
        seed_standalone_returns_env(&db);
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO locations (name, is_active, created_at, updated_at) \
                 VALUES ('Godown', 1, 0, 0)",
                [],
            )
            .unwrap();
            // Every unit sits in Godown (id 2); 'Main Shop' (id 1) is empty.
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, updated_at) \
                 VALUES (1, 2, 100, 0)",
                [],
            )
            .unwrap();
        });
        create_final_bill(
            &db,
            1,
            NewSale {
                customer_id: None,
                kind: "final".into(),
                date: None,
                bill_discount: 0,
                paid_amount: 100_000,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 100_000,
                }],
                validity_days: None,
                acknowledge_flag: false,
                lines: vec![line(10.0, 10_000, 0)],
            },
        )
        .unwrap();
        assert_eq!(
            item_stock(&db, 1),
            0.0,
            "the empty bin must not go negative"
        );
        assert_eq!(item_stock(&db, 2), 90.0);
    }

    /// One quotation → one invoice. The source row's status never changes, so
    /// the invoice's back-link is the guard; without it a re-click minted a
    /// second bill, a second tender and a second stock deduction. The tender
    /// must also land in `sale_payments` — the only table day close reads.
    #[test]
    fn convert_quotation_is_single_use_and_records_the_tender() {
        let db = Db::open_in_memory().unwrap();
        seed_standalone_returns_env(&db);
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, updated_at) \
                 VALUES (1, 1, 100, 0)",
                [],
            )
            .unwrap();
        });
        let q_id = create_quotation(
            &db,
            1,
            NewSale {
                customer_id: None,
                kind: "quotation".into(),
                date: None,
                bill_discount: 0,
                paid_amount: 0,
                payment_modes: vec![],
                validity_days: None,
                acknowledge_flag: false,
                lines: vec![line(5.0, 10_000, 0)],
            },
        )
        .unwrap();
        let req = || ConvertQuotation {
            quotation_id: q_id,
            paid_amount: 50_000,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 50_000,
            }],
            acknowledge_flag: false,
        };

        let inv_id = convert_quotation(&db, 1, req()).unwrap();
        let tender: i64 = db.with_raw(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(amount_paise), 0) FROM sale_payments WHERE sale_id = ?1",
                rusqlite::params![inv_id],
                |r| r.get(0),
            )
            .unwrap()
        });
        assert_eq!(
            tender, 50_000,
            "day close reads tenders from sale_payments only"
        );
        assert_eq!(item_stock(&db, 0), 95.0);

        let err = convert_quotation(&db, 1, req()).unwrap_err();
        assert!(matches!(err, SaleError::AlreadyConverted { sale_id, .. } if sale_id == inv_id));
        assert_eq!(
            item_stock(&db, 0),
            95.0,
            "a refused convert must not deduct again"
        );
    }

    /// `convert_to_fbill` copies the whole money row by position — a
    /// transposed param would silently move `subtotal` into `total` and leave
    /// the customer showing an outstanding balance on a settled bill.
    #[test]
    fn convert_to_fbill_copies_the_money_exactly() {
        let db = Db::open_in_memory().unwrap();
        seed_standalone_returns_env(&db);
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO sales (no, status, date, subtotal, bill_discount, total, \
                                    paid_amount, payment_modes_json, user_id) \
                 VALUES ('INV-M', 'held', '2026-01-01', 500000, 50000, 450000, 450000, \
                         '[{\"mode\":\"cash\",\"amount\":450000}]', 1)",
                [],
            )
            .unwrap();
            test_fixtures::seal_fixture(c,1).unwrap();
            c.execute("INSERT INTO sale_payments(sale_id,mode,amount_paise,created_at) VALUES(1,'cash',450000,0)",[]).unwrap();
        });
        let new_id = convert_to_fbill(&db, 1, 1).unwrap();
        let money: (i64, i64, i64, i64) = db.with_raw(|c| {
            c.query_row(
                "SELECT subtotal, bill_discount, total, paid_amount FROM sales WHERE id = ?1",
                rusqlite::params![new_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
        });
        assert_eq!(money, (500_000, 50_000, 450_000, 450_000));
    }
}
