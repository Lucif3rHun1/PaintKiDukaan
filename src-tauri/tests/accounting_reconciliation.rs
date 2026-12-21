//! Reconcile real postings against independently calculated amounts in paise.

#[path = "rust/common.rs"]
mod common;

use common::*;
use paintkiduakan_lib::commands::{
    accounting::{accounting_reconciliation, AccountingReconciliation},
    auth::AppState,
    customer_ledger::{
        customer_outstanding_impl, record_customer_payment_impl, RecordCustomerPayment,
    },
    day_close, purchases, sales, vendor_ledger,
};
use paintkiduakan_lib::db::Db;
use serde_json::json;
use tauri::Manager;

fn cost_opening(db: &Db, item: i64, paise: Option<i64>) -> i64 {
    // setup() receives 100 units of each item, but does not finalize their costs.
    let id = db.with_raw(|c| {
        c.query_row(
            "SELECT purchase_id FROM purchase_items WHERE item_id=?1",
            [item],
            |r| r.get(0),
        )
        .unwrap()
    });
    let receipt = complete_receipt(db, id, &[paise.map(|n| (n * 1000, "per_piece"))]).unwrap();
    receipt.items[0].id
}

fn costed_stock() -> Fixture {
    let fx = setup();
    cost_opening(&fx.db, ITEM_RED_ID, Some(37));
    cost_opening(&fx.db, ITEM_BLUE_ID, Some(0));
    fx
}

fn account(report: &AccountingReconciliation, name: &str) -> (i64, i64) {
    let mut rows = report.account_totals.iter().filter(|r| r.account == name);
    let amounts = rows
        .next()
        .map_or((0, 0), |r| (r.debit_paise, r.credit_paise));
    assert!(rows.next().is_none(), "duplicate {name} total");
    amounts
}

fn clean(db: &Db) -> AccountingReconciliation {
    let report = accounting_reconciliation(db).unwrap();
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    assert_eq!(report.unknown_cost_lines, 0);
    assert_eq!(report.debit_paise, report.credit_paise);
    report
}

fn assert_issue(
    report: &AccountingReconciliation,
    kind: &str,
    id: i64,
    code: &str,
    expected: i64,
    actual: i64,
) {
    assert!(
        report.issues.iter().any(|i| {
            (i.source_kind, i.source_id, i.code, i.expected, i.actual)
                == (kind, id, code, expected, actual)
        }),
        "missing {kind} {id} {code} ({expected}, {actual}): {:?}",
        report.issues
    );
}

fn sell_three(db: &Db, modes: Vec<sales::PaymentSplit>) -> i64 {
    let sale = final_sale(
        Some(CUSTOMER_ID),
        TEST_DAY,
        196,
        modes,
        vec![item_line(ITEM_RED_ID, 3.0, 98)],
    );
    sales::create_final_bill(db, OWNER_ID, sale).unwrap()
}

fn return_one(db: &Db, sale_id: i64, modes: Vec<sales::PaymentSplit>) -> i64 {
    let bill = sales::get(db, sale_id).unwrap().unwrap();
    sales::create_sale_return(
        db,
        OWNER_ID,
        sales::CreateSaleReturnPayload {
            sale_id,
            customer_id: Some(CUSTOMER_ID),
            date: Some(TEST_DAY.into()),
            reason: None,
            owner_pin: String::new(),
            payment_modes: modes,
            lines: vec![sales::CreateSaleReturnLine {
                sale_item_id: bill.items[0].id,
                item_id: Some(ITEM_RED_ID),
                qty: 1.0,
                entered_unit_id: None,
                refund_paise: 98,
                refund_line_paise: None,
                shade_note: None,
            }],
        },
    )
    .unwrap()
}

fn settle(fx: &Fixture, sale_id: i64, mode: &str, amount: i64) -> i64 {
    record_customer_payment_impl(
        &fx.db,
        &fx.owner,
        RecordCustomerPayment {
            customer_id: CUSTOMER_ID,
            sale_id: Some(sale_id),
            amount,
            mode: mode.into(),
            date: TEST_DAY.into(),
            note: None,
            reference: None,
        },
    )
    .unwrap()
    .outstanding
}

#[test]
fn mixed_refund_reverses_one_unit_and_only_the_cash_share_reduces_counter_paid() {
    let fx = costed_stock();
    let db = &fx.db;
    let id = sell_three(db, vec![pay("cash", 196)]);
    return_one(db, id, vec![pay("cash", 49), pay("balance", 49)]);

    let bill = sales::get(db, id).unwrap().unwrap();
    assert_eq!(
        (bill.total, bill.net_total_paise, bill.paid_amount),
        (294, 196, 147)
    );
    assert_eq!(stock_qty(db, ITEM_RED_ID, LOCATION_ID), 98.0);
    let customer = customer_outstanding_impl(db, CUSTOMER_ID).unwrap();
    assert_eq!(customer.outstanding, 49);

    let report = clean(db);
    assert_eq!(account(&report, "sales"), (98, 294));
    assert_eq!(account(&report, "cash"), (196, 49));
    assert_eq!(account(&report, "receivable"), (98, 49));
    assert_eq!(account(&report, "cogs"), (111, 37));
    assert_eq!(account(&report, "inventory"), (3737, 111));
    assert_eq!(account(&report, "opening_equity"), (0, 3700));
    assert_eq!(report.debit_paise, 4240);

    assert_eq!(settle(&fx, id, "cash", 49), 0);
    let settled = clean(db);
    assert_eq!(account(&settled, "receivable"), (98, 98));
    assert_eq!(account(&settled, "cash"), (245, 49));
    assert_eq!(account(&settled, "sales"), (98, 294));
    assert_eq!(settled.debit_paise, 4289);
}

#[test]
fn unknown_cost_counts_original_final_lines_not_returns_or_known_zero() {
    let db = setup().db;
    let unknown = cost_opening(&db, ITEM_RED_ID, None);
    cost_opening(&db, ITEM_BLUE_ID, Some(0));
    let blue = final_sale(
        None,
        TEST_DAY,
        50,
        vec![pay("cash", 50)],
        vec![item_line(ITEM_BLUE_ID, 1.0, 50)],
    );
    sales::create_final_bill(&db, OWNER_ID, blue).unwrap();
    let mut quote = final_sale(
        None,
        TEST_DAY,
        0,
        vec![],
        vec![item_line(ITEM_RED_ID, 1.0, 98)],
    );
    quote.kind = "quotation".into();
    sales::create_quotation(&db, OWNER_ID, quote).unwrap();
    let before = accounting_reconciliation(&db).unwrap();
    assert_eq!(before.unknown_cost_lines, 0);
    assert_eq!(account(&before, "sales"), (0, 50));
    assert_eq!(before.issues.len(), 1);
    assert_issue(
        &before,
        "purchase_item",
        unknown,
        "uncosted_receipt_count",
        0,
        1,
    );

    let id = sell_three(&db, vec![pay("cash", 196)]);
    return_one(&db, id, vec![pay("balance", 98)]);
    return_one(&db, id, vec![pay("cash", 98)]);
    let report = accounting_reconciliation(&db).unwrap();
    assert_eq!(report.unknown_cost_lines, 1);
    assert_eq!(account(&report, "cogs"), (0, 0));
    assert_eq!(account(&report, "inventory"), (0, 0));
    assert_eq!(account(&report, "sales"), (196, 344));
}

#[test]
fn offsetting_paid_amount_errors_are_reported_per_invoice_even_when_balanced() {
    let db = costed_stock().db;
    let first = sell_three(&db, vec![pay("cash", 196)]);
    let second = sell_three(&db, vec![pay("cash", 196)]);
    clean(&db);
    db.with_raw(|c| {
        for (id, wrong) in [(first, 195), (second, 197)] {
            c.execute("UPDATE sales SET paid_amount=?2 WHERE id=?1", [id, wrong])
                .unwrap();
        }
    });
    let report = accounting_reconciliation(&db).unwrap();
    assert_eq!(report.debit_paise, report.credit_paise);
    assert_eq!(account(&report, "cash"), (392, 0));
    assert_issue(&report, "sale", first, "paid_paise", 196, 195);
    assert_issue(&report, "sale", second, "paid_paise", 196, 197);
}

#[test]
fn short_refund_tender_is_not_silently_topped_up() {
    let db = costed_stock().db;
    let id = sell_three(&db, vec![pay("cash", 196)]);
    let refund = return_one(&db, id, vec![pay("cash", 49), pay("balance", 49)]);
    db.with_raw(|c| {
        c.execute(
            "UPDATE sale_return_payments SET amount_paise=48 WHERE sale_return_id=?1 AND mode='balance'",
            [refund],
        ).unwrap();
    });
    let report = accounting_reconciliation(&db).unwrap();
    assert_eq!(account(&report, "receivable"), (98, 48));
    assert_eq!(account(&report, "sales"), (98, 294));
    assert_eq!((report.debit_paise, report.credit_paise), (4240, 4239));
    assert_issue(
        &report,
        "sale_return",
        refund,
        "entry_balance_paise",
        98,
        97,
    );
    assert_issue(&report, "book", 0, "trial_balance_paise", 4240, 4239);
}

#[test]
fn stock_cache_drift_is_visible_without_any_money_difference() {
    let db = costed_stock().db;
    let id = sell_three(&db, vec![pay("cash", 196)]);
    return_one(&db, id, vec![pay("balance", 98)]);
    db.with_raw(|c| {
        c.execute(
            "UPDATE stock_balances SET qty=97 WHERE item_id=?1 AND location_id=?2",
            [ITEM_RED_ID, LOCATION_ID],
        )
        .unwrap();
    });
    let report = accounting_reconciliation(&db).unwrap();
    assert_eq!(report.debit_paise, report.credit_paise);
    assert_issue(
        &report,
        "stock_balance",
        ITEM_RED_ID,
        "stock_balance_milli",
        98_000,
        97_000,
    );
    assert_eq!(
        stock_qty(&db, ITEM_RED_ID, LOCATION_ID),
        97.0,
        "report must not repair the bin"
    );
}

#[test]
fn linked_cheque_reversal_then_inward_void_leave_only_openings_and_standalone_payment() {
    let fx = costed_stock();
    let db = &fx.db;
    db.with_raw(|c| {
        c.execute(
            "UPDATE vendors SET opening_balance_paise=100 WHERE id=?1",
            [VENDOR_ID],
        )
        .unwrap();
        c.execute(
            "UPDATE customers SET opening_balance_paise=20 WHERE id=?1",
            [CUSTOMER_ID],
        )
        .unwrap();
    });
    let line = inward_line(db, ITEM_RED_ID, 2.0, "pc");
    let id = purchases::create_inward(
        db,
        OWNER_ID,
        receipt(Some(VENDOR_ID), LOCATION_ID, vec![line]),
    )
    .unwrap()
    .id;
    let received = purchases::get(db, id).unwrap().unwrap();
    let req = serde_json::from_value(json!({
        "purchase_id": id,
        "lines": [{
            "line_id": received.items[0].id, "entered_qty": 2.0,
            "cost": {"rate_milli": 150000, "rate_basis": "per_piece"},
            "line_discount_paise": 10
        }],
        "discount_paise": 7, "freight_paise": 5, "tax_paise": 8,
        "paid_now": {"amount_paise": 90, "mode": "cheque"}
    }))
    .unwrap();
    let receipt = purchases::complete_inward(db, OWNER_ID, req).unwrap();
    let payment = receipt.payments.unwrap()[0].id;
    let due = record_vendor_payment_impl(
        db,
        &fx.owner,
        vendor_payment(VENDOR_ID, 67, "bank", TEST_DAY),
    )
    .unwrap();
    // 300 - 10 - 7 + 5 + 8 = 296. The linked payment must not post twice.
    assert_eq!(due, 239);
    let report = clean(db);
    assert_eq!(account(&report, "payable"), (157, 396));
    assert_eq!(account(&report, "bank"), (0, 67));
    assert_eq!(account(&report, "cheque"), (0, 90));
    assert_eq!(account(&report, "inventory"), (3996, 0));
    assert_eq!(account(&report, "opening_equity"), (100, 3720));
    assert_eq!(account(&report, "receivable"), (20, 0));

    let app = app_with_db(fx.db, OWNER_ID, "owner");
    let state = app.state::<AppState>();
    let reversal = request_id();
    let reverse = || {
        vendor_ledger::cmd_reverse_vendor_payment(
            state.clone(),
            payment,
            "Cheque cancelled".into(),
            reversal.clone(),
        )
        .unwrap()
    };
    assert_eq!(reverse().outstanding, 329);
    assert_eq!(reverse().outstanding, 329);
    let void_id = request_id();
    let void = || {
        purchases::cmd_void_inward(
            state.clone(),
            id,
            "Duplicate delivery".into(),
            void_id.clone(),
        )
        .unwrap()
    };
    void();
    void();
    let db = state.db.lock().unwrap().take().unwrap();
    assert_eq!(stock_qty(&db, ITEM_RED_ID, LOCATION_ID), 100.0);
    let report = clean(&db);
    assert_eq!(account(&report, "payable"), (67, 100));
    assert_eq!(account(&report, "cheque"), (0, 0));
    assert_eq!(account(&report, "inventory"), (3700, 0));

    // A duplicate reversal keeps the trigger-maintained cache in sync, but not the receipt.
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO stock_movements(item_id,location_id,kind_id,qty,basis_unit_id,ref_kind,ref_id,created_at)
             SELECT item_id,location_id,kind_id,qty,basis_unit_id,ref_kind,ref_id,created_at
             FROM stock_movements WHERE ref_kind='purchase' AND ref_id=?1 AND qty<0",
            [id],
        ).unwrap();
    });
    let report = accounting_reconciliation(&db).unwrap();
    assert_issue(
        &report,
        "purchase_void",
        id,
        "stock_movement_milli",
        -2000,
        -4000,
    );
}

#[test]
fn shop_close_counts_cash_settlements_but_only_counter_card_and_upi_until_reopened() {
    let fx = costed_stock();
    let db = &fx.db;
    let id = sell_three(db, vec![pay("cash", 116), pay("card", 60), pay("upi", 20)]);
    return_one(
        db,
        id,
        vec![
            pay("cash", 49),
            pay("card", 12),
            pay("upi", 8),
            pay("balance", 29),
        ],
    );
    settle(&fx, id, "cash", 39);
    settle(&fx, id, "card", 10);
    assert_eq!(settle(&fx, id, "upi", 20), 0);
    seed_paid_receipt(db, 1.0, 55, TEST_DAY);
    record_vendor_payment_impl(
        db,
        &fx.owner,
        vendor_payment(VENDOR_ID, 10, "cash", TEST_DAY),
    )
    .unwrap();

    let mut request = close_day(TEST_DAY, 100, 210);
    request.cash_in = 7;
    request.cash_out = 3;
    let close = day_close::trigger_day_close_shop(db, request).unwrap();
    let row = day_close::get(db, close).unwrap().unwrap();
    assert_eq!(
        (
            row.cash_sales_paise,
            row.card_sales_paise,
            row.upi_sales_paise
        ),
        (106, 48, 12)
    );
    let report = clean(db);
    assert_eq!(account(&report, "cash"), (155, 59));
    assert_eq!(account(&report, "card"), (70, 12));
    assert_eq!(account(&report, "upi"), (40, 8));

    db.with_raw(|c| {
        c.execute(
            "UPDATE day_close SET cash_sales_paise=96, card_sales_paise=58, upi_sales_paise=32 WHERE id=?1",
            [close],
        ).unwrap();
    });
    let report = accounting_reconciliation(db).unwrap();
    assert_issue(&report, "day_close", close, "cash_sales_paise", 106, 96);
    assert_issue(&report, "day_close", close, "card_sales_paise", 48, 58);
    assert_issue(&report, "day_close", close, "upi_sales_paise", 12, 32);
    assert!(day_close::admin_reopen(db, close, OWNER_ID, "Correct tender totals").unwrap());
    clean(db);
}
