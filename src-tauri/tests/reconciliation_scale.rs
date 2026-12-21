//! Run the larger history explicitly:
//! cargo test --offline --locked -j2 --test reconciliation_scale -- --include-ignored --nocapture --test-threads=1

#[path = "rust/common.rs"]
mod common;

use common::*;
use paintkiduakan_lib::commands::{
    accounting::{accounting_reconciliation, AccountingReconciliation},
    customer_ledger::{record_customer_payment_impl, RecordCustomerPayment},
    purchases, sales,
};
use std::collections::BTreeMap;
use std::time::Instant;

fn fixture() -> Fixture {
    let fx = setup();
    // Close the fixture's two unrelated opening receipts at known zero cost.
    for item in [ITEM_RED_ID, ITEM_BLUE_ID] {
        let id = fx.db.with_raw(|c| {
            c.query_row(
                "SELECT purchase_id FROM purchase_items WHERE item_id=?1",
                [item],
                |r| r.get(0),
            )
            .unwrap()
        });
        complete_receipt(&fx.db, id, &[Some((0, "per_piece"))]).unwrap();
    }
    fx
}

// Each batch adds one vendor, one SKU, ten customers and 100 split-tender bills.
fn post_batch(fx: &Fixture, batch: i64) {
    let db = &fx.db;
    let vendor = db.with_raw(|c| {
        c.execute(
            "INSERT INTO vendors(name,created_at,updated_at) VALUES (?1,0,0)",
            [format!("Vendor {batch}")],
        )
        .unwrap();
        c.last_insert_rowid()
    });
    let item = seed_stock_item(db, &format!("SCALE-{batch}"), "pc", "per_unit");
    let line = inward_line(db, item, 100.0, "pc");
    let purchase =
        purchases::create_inward(db, OWNER_ID, receipt(Some(vendor), LOCATION_ID, vec![line]))
            .unwrap();
    complete_receipt(db, purchase.id, &[Some((5_000_000, "per_piece"))]).unwrap();
    record_vendor_payment_impl(
        db,
        &fx.owner,
        vendor_payment(vendor, 125_000, "bank", TEST_DAY),
    )
    .unwrap();

    for n in 0..10 {
        let customer = db.with_raw(|c| {
            c.execute(
                "INSERT INTO customers(name,phone) VALUES (?1,?2)",
                [
                    format!("Customer {batch}-{n}"),
                    format!("900000{batch:03}{n}"),
                ],
            )
            .unwrap();
            c.last_insert_rowid()
        });
        for i in 0..10 {
            let price = if i % 2 == 0 { 210_001 } else { 230_001 };
            let sale = final_sale(
                Some(customer),
                TEST_DAY,
                110_000,
                vec![pay("cash", 80_000), pay("upi", 30_000)],
                vec![item_line(item, 1.0, price)],
            );
            sales::create_final_bill(db, OWNER_ID, sale).unwrap();
        }
        record_customer_payment_impl(
            db,
            &fx.owner,
            RecordCustomerPayment {
                customer_id: customer,
                sale_id: None,
                amount: 10_000,
                mode: "bank".into(),
                date: TEST_DAY.into(),
                note: None,
                reference: None,
            },
        )
        .unwrap();
    }
    assert_eq!(stock_qty(db, item, LOCATION_ID), 0.0);
}

fn check_totals(report: &AccountingReconciliation, bills: i64) {
    assert!(report.issues.is_empty(), "{:?}", report.issues.first());
    assert_eq!(report.unknown_cost_lines, 0);
    // Per bill: mean price 220,001, cost 5,000, settlement 1,000 and supplier
    // payment 1,250. At 10,000 bills even sales alone exceed signed 32-bit paise.
    let expected = BTreeMap::from([
        ("sales", (0, 220_001 * bills)),
        ("cash", (80_000 * bills, 0)),
        ("upi", (30_000 * bills, 0)),
        ("receivable", (110_001 * bills, 1_000 * bills)),
        ("bank", (1_000 * bills, 1_250 * bills)),
        ("payable", (1_250 * bills, 5_000 * bills)),
        ("inventory", (5_000 * bills, 5_000 * bills)),
        ("cogs", (5_000 * bills, 0)),
    ]);
    let actual: BTreeMap<_, _> = report
        .account_totals
        .iter()
        .map(|row| (row.account, (row.debit_paise, row.credit_paise)))
        .collect();
    assert_eq!(report.account_totals.len(), expected.len());
    assert_eq!(actual, expected);
    assert_eq!(report.debit_paise, 232_251 * bills);
    assert_eq!(report.credit_paise, 232_251 * bills);
}

#[test]
fn mixed_party_batch_reconciles() {
    let fx = fixture();
    post_batch(&fx, 1);
    check_totals(&accounting_reconciliation(&fx.db).unwrap(), 100);
}

#[test]
#[ignore = "opt-in 10,000-bill history; reports timings without a machine-specific threshold"]
fn reconciliation_as_history_grows() {
    let fx = fixture();
    let cipher: String = fx
        .db
        .with_raw(|c| c.query_row("PRAGMA cipher_version", [], |r| r.get(0)))
        .unwrap();
    eprintln!(
        "in-memory SQLCipher {cipher}, SQLite {}",
        rusqlite::version()
    );
    for batch in 1..=100 {
        post_batch(&fx, batch);
        if batch == 10 || batch == 100 {
            let bills = batch * 100;
            let mut times = [0.0; 3];
            for ms in &mut times {
                let start = Instant::now();
                let report = accounting_reconciliation(&fx.db).unwrap();
                *ms = start.elapsed().as_secs_f64() * 1_000.0;
                check_totals(&report, bills);
            }
            times.sort_by(f64::total_cmp);
            eprintln!(
                "{bills} bills, {} customers, {batch} vendors: median {:.2} ms; samples {times:.2?} ms",
                batch * 10,
                times[1]
            );
        }
    }
}

#[test]
#[ignore = "opt-in single-sale timing with a long movement history in one bin"]
fn post_sale_as_bin_history_grows() {
    for movements in [1_000, 10_000] {
        let db = fixture().db;
        let item = seed_stock_item(&db, "HOT-SKU", "pc", "per_unit");
        let picks = movements - 1; // One inbound movement plus the historical picks.
        let line = inward_line(&db, item, f64::from(picks + 3), "pc");
        let purchase = purchases::create_inward(
            &db,
            OWNER_ID,
            receipt(Some(VENDOR_ID), LOCATION_ID, vec![line]),
        )
        .unwrap();
        complete_receipt(&db, purchase.id, &[Some((5_000_000, "per_piece"))]).unwrap();

        // Split one historical credit sale into unit picks. This exercises the
        // stock triggers without replaying an ever-longer bin scan per pick.
        let history = final_sale(
            Some(CUSTOMER_ID),
            TEST_DAY,
            0,
            vec![],
            vec![item_line(item, f64::from(picks), 10_000)],
        );
        db.with_raw(|c| {
            let id = seed_sale_without_movements(c, "HISTORY", history, 0);
            let inserted = c
                .execute(
                    "WITH RECURSIVE picks(n) AS (
                   SELECT 1 UNION ALL SELECT n+1 FROM picks WHERE n<?1
                 )
                 INSERT INTO stock_movements(item_id,location_id,kind_id,qty,basis_unit_id,
                                             ref_kind,ref_id,note,created_at)
                 SELECT i.item_id,?2,k.id,-1,i.basis_unit_id,'sale',i.sale_id,'sale_item:'||i.id,n
                   FROM picks, sale_items i, stock_movement_kinds k
                  WHERE i.sale_id=?3 AND k.code='sale'",
                    rusqlite::params![picks, LOCATION_ID, id],
                )
                .unwrap();
            assert_eq!(inserted, picks as usize);
        });
        assert_eq!(stock_qty(&db, item, LOCATION_ID), 3.0);
        let mut times = [0.0; 3];
        for ms in &mut times {
            let sale = final_sale(
                None,
                TEST_DAY,
                10_000,
                vec![pay("cash", 10_000)],
                vec![item_line(item, 1.0, 10_000)],
            );
            let start = Instant::now();
            sales::create_final_bill(&db, OWNER_ID, sale).unwrap();
            *ms = start.elapsed().as_secs_f64() * 1_000.0;
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "one sale, starting at {movements} bin movements: median {:.2} ms; samples {times:.2?} ms",
            times[1]
        );
        let report = accounting_reconciliation(&db).unwrap();
        assert!(report.issues.is_empty(), "{:?}", report.issues.first());
        assert_eq!(report.unknown_cost_lines, 1); // Only the synthetic historical line.
        let cogs = report
            .account_totals
            .iter()
            .find(|r| r.account == "cogs")
            .unwrap();
        assert_eq!((cogs.debit_paise, cogs.credit_paise), (15_000, 0));
        assert_eq!(stock_qty(&db, item, LOCATION_ID), 0.0);
    }
}
