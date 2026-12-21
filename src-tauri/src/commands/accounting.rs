//! Current books derived from immutable snapshots, not a second persisted ledger.
//! Keep both sides of discrepant entries visible; never plug a difference.

use super::auth::AppState;
use super::sales::{pricing::qty_milli, return_sale::prorate, PaymentSplit};
use super::{customers, purchases, vendors};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};
use crate::units::pricing::{price_line, RateBasis, SAFE_MAX};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct AccountingReconciliation {
    pub account_totals: Vec<AccountTotal>,
    pub debit_paise: i64,
    pub credit_paise: i64,
    /// Distinct original sale lines, not a second count for their returns.
    pub unknown_cost_lines: i64,
    pub issues: Vec<ReconciliationIssue>,
}

#[derive(Debug, Serialize)]
pub struct AccountTotal {
    pub account: &'static str,
    pub debit_paise: i64,
    pub credit_paise: i64,
}

#[derive(Debug, Serialize)]
pub struct ReconciliationIssue {
    pub source_kind: &'static str,
    pub source_id: i64,
    pub code: &'static str,
    pub expected: i64,
    pub actual: i64,
}

type Source = (&'static str, i64);
type Posting = (&'static str, i64);

#[derive(Default)]
struct Book {
    accounts: BTreeMap<&'static str, AccountTotal>,
    parties: BTreeMap<Source, i64>,
    unknown_cost_lines: i64,
    issues: Vec<ReconciliationIssue>,
}

fn overflow() -> AppError {
    AppError::Validation("Accounting amount is outside the supported range".into())
}

fn add(a: i64, b: i64) -> AppResult<i64> {
    a.checked_add(b)
        .filter(|n| n.unsigned_abs() < SAFE_MAX as u64)
        .ok_or_else(overflow)
}

fn sub(a: i64, b: i64) -> AppResult<i64> {
    add(a, b.checked_neg().ok_or_else(overflow)?)
}

impl Book {
    fn check(&mut self, source: Source, code: &'static str, expected: i64, actual: i64) {
        if expected != actual {
            self.issues.push(ReconciliationIssue {
                source_kind: source.0,
                source_id: source.1,
                code,
                expected,
                actual,
            });
        }
    }

    fn entry(
        &mut self,
        source: Source,
        party_id: Option<i64>,
        debits: &[Posting],
        credits: &[Posting],
    ) -> AppResult<()> {
        let mut sides = [0, 0];
        for (side, postings) in [debits, credits].into_iter().enumerate() {
            for &(account, amount) in postings {
                if amount == 0 {
                    continue;
                }
                if amount < 0 {
                    return Err(overflow());
                }
                sides[side] = add(sides[side], amount)?;
                let total = self.accounts.entry(account).or_insert(AccountTotal {
                    account,
                    debit_paise: 0,
                    credit_paise: 0,
                });
                let debit = side == 0;
                if debit {
                    total.debit_paise = add(total.debit_paise, amount)?;
                } else {
                    total.credit_paise = add(total.credit_paise, amount)?;
                }
                let party = match account {
                    "receivable" => "customer",
                    "payable" => "vendor",
                    _ => continue,
                };
                if let Some(id) = party_id {
                    let balance = self.parties.entry((party, id)).or_default();
                    let increase = debit == (party == "customer");
                    *balance = add(*balance, if increase { amount } else { -amount })?;
                } else {
                    self.check(source, "missing_party_count", 1, 0);
                }
            }
        }
        self.check(source, "entry_balance_paise", sides[0], sides[1]);
        Ok(())
    }

    fn tender(&mut self, source: Source, mode: &str) -> &'static str {
        match mode {
            "cash" => "cash",
            "card" => "card",
            "upi" => "upi",
            "bank" => "bank",
            "cheque" => "cheque",
            "balance" if source.0 == "sale_return_payment" => "receivable",
            _ => {
                self.check(source, "unsupported_mode_count", 0, 1);
                "other"
            }
        }
    }

    fn finish(mut self) -> AppResult<AccountingReconciliation> {
        let mut debit = 0;
        let mut credit = 0;
        for account in self.accounts.values() {
            debit = add(debit, account.debit_paise)?;
            credit = add(credit, account.credit_paise)?;
        }
        self.check(("book", 0), "trial_balance_paise", debit, credit);
        for issue in &self.issues {
            for n in [issue.source_id, issue.expected, issue.actual] {
                add(0, n)?;
            }
        }
        Ok(AccountingReconciliation {
            account_totals: self.accounts.into_values().collect(),
            debit_paise: debit,
            credit_paise: credit,
            unknown_cost_lines: self.unknown_cost_lines,
            issues: self.issues,
        })
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_accounting_reconciliation(
    state: tauri::State<'_, AppState>,
) -> AppResult<AccountingReconciliation> {
    let user = require_auth("cmd_accounting_reconciliation", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("Database unavailable".into()))?;
    accounting_reconciliation(guard.as_ref().ok_or(AppError::NotUnlocked)?)
}

pub fn accounting_reconciliation(db: &Db) -> AppResult<AccountingReconciliation> {
    db.with_conn(|c| {
        let mut book = Book::default();
        sales_and_returns(c, &mut book)?;
        line_costs(c, &mut book)?;
        purchases_and_payments(c, &mut book)?;
        party_balances(c, &mut book)?;
        stock(c, &mut book)?;
        day_closes(c, &mut book)?;
        book.finish()
    })
    .map_err(|err| match err {
        AppError::Db(_) => AppError::Internal("Could not reconcile accounting records".into()),
        other => other,
    })
}

fn sales_and_returns(c: &Connection, book: &mut Book) -> AppResult<()> {
    let mut splits = BTreeMap::<Source, Vec<Posting>>::new();
    let mut stmt = c.prepare(
        "SELECT 0, p.id, p.sale_id, p.mode, p.amount_paise FROM sale_payments p
           LEFT JOIN sales s ON s.id=p.sale_id WHERE s.status IS NOT 'fbill'
         UNION ALL
         SELECT 1, id, sale_return_id, mode, amount_paise FROM sale_return_payments
         ORDER BY 1, 2",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let (doc, payment) = if r.get::<_, bool>(0)? {
            ("sale_return", "sale_return_payment")
        } else {
            ("sale", "sale_payment")
        };
        let account = book.tender((payment, r.get(1)?), &r.get::<_, String>(3)?);
        splits
            .entry((doc, r.get(2)?))
            .or_default()
            .push((account, r.get(4)?));
    }

    // paid_amount is net counter money. Khata settlements never update it.
    let mut stmt = c.prepare(
        "WITH lines AS (
           SELECT sale_id, SUM(MAX(0,gross_paise-line_discount_paise)) subtotal,
                  SUM(bill_discount_paise) discount, SUM(net_paise) net
             FROM sale_items i JOIN sales s ON s.id=i.sale_id WHERE s.status='final' GROUP BY sale_id
         ), payouts AS (
           SELECT sr.sale_id, SUM(p.amount_paise) paid FROM sale_return_payments p
             JOIN sale_returns sr ON sr.id=p.sale_return_id WHERE p.mode<>'balance' GROUP BY sr.sale_id
         )
         SELECT s.id,s.customer_id,s.subtotal,s.bill_discount,s.total,s.paid_amount,
                s.payment_modes_json,l.subtotal,l.discount,l.net,COALESCE(p.paid,0)
           FROM sales s LEFT JOIN lines l ON l.sale_id=s.id LEFT JOIN payouts p ON p.sale_id=s.id
          WHERE s.status='final' ORDER BY s.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("sale", r.get(0)?);
        let customer = r.get::<_, Option<i64>>(1)?;
        let net = r.get::<_, Option<i64>>(9)?;
        book.check(source, "lines_present_count", 1, i64::from(net.is_some()));
        let net = net.unwrap_or_default();
        book.check(
            source,
            "subtotal_paise",
            r.get::<_, Option<i64>>(7)?.unwrap_or_default(),
            r.get(2)?,
        );
        book.check(
            source,
            "discount_paise",
            r.get::<_, Option<i64>>(8)?.unwrap_or_default(),
            r.get(3)?,
        );
        book.check(source, "total_paise", net, r.get(4)?);
        let mut debits = splits.remove(&source).unwrap_or_default();
        let tender = debits.iter().try_fold(0, |sum, &(_, n)| add(sum, n))?;
        let paid = sub(tender, r.get(10)?)?;
        book.check(source, "paid_paise", paid, r.get(5)?);
        let snapshot = serde_json::from_str::<Vec<PaymentSplit>>(&r.get::<_, String>(6)?);
        let matches = snapshot.is_ok_and(|saved| {
            saved
                .iter()
                .map(|p| (p.mode.as_str(), p.amount))
                .eq(debits.iter().copied())
        });
        book.check(source, "payment_snapshot_count", 1, i64::from(matches));
        if customer.is_some() && net > tender {
            debits.push(("receivable", sub(net, tender)?));
        }
        book.entry(source, customer, &debits, &[("sales", net)])?;
    }

    let mut stmt = c.prepare(
        "SELECT sr.id,s.customer_id,s.status IS 'final',sr.refund_total_paise,l.refund,
                sr.date IS NOT NULL AND date(sr.date) IS sr.date
           FROM sale_returns sr LEFT JOIN sales s ON s.id=sr.sale_id
           LEFT JOIN (SELECT sale_return_id,SUM(refund_total_paise) refund
                       FROM sale_return_lines GROUP BY sale_return_id) l ON l.sale_return_id=sr.id
          ORDER BY sr.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("sale_return", r.get(0)?);
        let credits = splits.remove(&source).unwrap_or_default();
        if !r.get::<_, bool>(2)? {
            book.check(source, "final_sale_count", 1, 0);
            continue;
        }
        let refund = r.get::<_, Option<i64>>(4)?;
        book.check(
            source,
            "lines_present_count",
            1,
            i64::from(refund.is_some()),
        );
        let refund = refund.unwrap_or_default();
        book.check(source, "refund_paise", refund, r.get(3)?);
        book.check(source, "posting_day_count", 1, r.get(5)?);
        book.entry(source, r.get(1)?, &[("sales", refund)], &credits)?;
    }
    for (source, payments) in splits {
        book.check(source, "unposted_payment_count", 0, payments.len() as i64);
    }
    Ok(())
}

fn snapshot_price(pieces: f64, basis: f64, mode: String, rate: i64) -> AppResult<i64> {
    let mode = match mode.as_str() {
        "per_piece" => RateBasis::PerPiece,
        "per_basis" => RateBasis::PerBasis,
        _ => {
            return Err(AppError::Validation(
                "Unsupported accounting rate basis".into(),
            ))
        }
    };
    price_line(mode, pieces, basis, rate)
}

fn line_costs(c: &Connection, book: &mut Book) -> AppResult<()> {
    let mut stmt = c.prepare(
        "SELECT i.id,i.piece_qty,i.basis_qty,i.rate_basis,i.rate_milli_paise,i.gross_paise,
                i.line_discount_paise,i.bill_discount_paise,i.tax_paise,i.net_paise,
                i.cost_known,i.cost_basis,i.cost_rate_milli,i.cost_total_paise,i.kind='formula'
           FROM sale_items i JOIN sales s ON s.id=i.sale_id WHERE s.status='final' ORDER BY i.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("sale_item", r.get(0)?);
        // A formula can change its base after sale; no base FK was snapshotted.
        if r.get::<_, bool>(14)? {
            book.check(source, "unverifiable_formula_base_count", 0, 1);
        }
        let pieces = r.get(1)?;
        let basis = r.get(2)?;
        let gross = snapshot_price(pieces, basis, r.get(3)?, r.get(4)?)?;
        book.check(source, "gross_paise", gross, r.get(5)?);
        let net = add(sub(sub(gross, r.get(6)?)?.max(0), r.get(7)?)?, r.get(8)?)?;
        book.check(source, "net_paise", net, r.get(9)?);
        if r.get::<_, bool>(10)? {
            let cost = r.get(13)?;
            let expected = snapshot_price(pieces, basis, r.get(11)?, r.get(12)?)?;
            book.check(source, "cost_paise", expected, cost);
            book.entry(source, None, &[("cogs", cost)], &[("inventory", cost)])?;
        } else {
            book.unknown_cost_lines = add(book.unknown_cost_lines, 1)?;
        }
    }

    // Allocate cumulative integer fractions, so the last return releases the remainder.
    let mut stmt = c.prepare(
        "SELECT l.id,i.id,i.basis_qty,l.basis_qty,i.net_paise,l.refund_total_paise,
                i.cost_total_paise,i.basis_unit_id=l.basis_unit_id AND i.sale_id=sr.sale_id
                  AND i.measure IS l.measure AND i.kind='item',l.net_paise
           FROM sale_return_lines l JOIN sale_returns sr ON sr.id=l.sale_return_id
           JOIN sale_items i ON i.id=l.sale_item_id JOIN sales s ON s.id=i.sale_id
          WHERE s.status='final' ORDER BY i.id,l.id",
    )?;
    let mut rows = stmt.query([])?;
    let mut line = None;
    let mut prior = 0;
    let mut refunded = 0;
    while let Some(r) = rows.next()? {
        let source = ("sale_return_line", r.get(0)?);
        let id = r.get::<_, i64>(1)?;
        if line != Some(id) {
            line = Some(id);
            prior = 0;
            refunded = 0;
        }
        let valid = r.get::<_, bool>(7)?;
        let sold = qty_milli(r.get(2)?);
        let returned = qty_milli(r.get(3)?);
        let Some((sold, returned)) = sold.zip(returned).filter(|&(s, q)| valid && s > 0 && q > 0)
        else {
            book.check(source, "unsupported_return_count", 0, 1);
            continue;
        };
        let through = add(prior, returned)?;
        if through > sold {
            book.check(source, "return_cap_milli", sold, through);
        } else {
            let cap = prorate(r.get(4)?, through, sold);
            book.check(source, "net_paise", sub(cap, refunded)?.max(0), r.get(8)?);
            refunded = add(refunded, r.get(5)?)?;
            if refunded > cap {
                book.check(source, "refund_cap_paise", cap, refunded);
            }
            if let Some(cost) = r.get::<_, Option<i64>>(6)? {
                let reversal = sub(prorate(cost, through, sold), prorate(cost, prior, sold))?;
                book.entry(
                    source,
                    None,
                    &[("inventory", reversal)],
                    &[("cogs", reversal)],
                )?;
            }
        }
        prior = through;
    }
    Ok(())
}

fn purchases_and_payments(c: &Connection, book: &mut Book) -> AppResult<()> {
    // A linked vendor payment is still just one payment. The header's paid
    // and balance fields are controls, never additional journal entries.
    let mut stmt = c.prepare(
        "SELECT 0,p.id,p.customer_id,p.mode,p.amount_paise,
                p.sale_id IS NULL OR (s.status IS 'final' AND s.customer_id IS p.customer_id)
           FROM customer_payments p LEFT JOIN sales s ON s.id=p.sale_id
         UNION ALL
         SELECT 1,p.id,p.vendor_id,p.mode,p.amount_paise,
                p.purchase_id IS NULL OR (b.status IS 'finalized' AND b.receipt_kind IS 'purchase'
                                            AND b.vendor_id IS p.vendor_id)
           FROM vendor_payments p LEFT JOIN purchases b ON b.id=p.purchase_id
          WHERE p.reversed_at IS NULL ORDER BY 1,2",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let vendor = r.get::<_, bool>(0)?;
        let kind = if vendor {
            "vendor_payment"
        } else {
            "customer_payment"
        };
        let source = (kind, r.get(1)?);
        let party = r.get(2)?;
        let tender = book.tender(source, &r.get::<_, String>(3)?);
        let amount = r.get(4)?;
        book.check(source, "payment_link_count", 1, r.get(5)?);
        if vendor {
            book.entry(source, party, &[("payable", amount)], &[(tender, amount)])?;
        } else {
            book.entry(
                source,
                party,
                &[(tender, amount)],
                &[("receivable", amount)],
            )?;
        }
    }
    let mut stmt = c.prepare(
        "SELECT i.id,i.piece_qty,i.basis_qty,i.cost_basis,i.cost_rate_milli,i.gross_paise,
                i.line_discount_paise,i.tax_paise,i.net_paise,i.cost_known
           FROM purchase_items i JOIN purchases p ON p.id=i.purchase_id
          WHERE p.status<>'cancelled' ORDER BY i.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("purchase_item", r.get(0)?);
        if !r.get::<_, bool>(9)? {
            book.check(source, "uncosted_receipt_count", 0, 1);
            continue;
        }
        let gross = snapshot_price(r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)?;
        book.check(source, "gross_paise", gross, r.get(5)?);
        let net = add(sub(gross, r.get(6)?)?, r.get(7)?)?;
        book.check(source, "net_paise", net, r.get(8)?);
    }
    let mut stmt = c.prepare(
        "WITH lines AS (
           SELECT purchase_id,SUM(net_paise) net FROM purchase_items GROUP BY purchase_id
         ), payments AS (
           SELECT purchase_id,SUM(amount_paise) paid FROM vendor_payments
            WHERE reversed_at IS NULL AND purchase_id IS NOT NULL GROUP BY purchase_id
         )
         SELECT p.id,p.vendor_id,p.status,p.receipt_kind,p.subtotal_paise,p.discount_paise,
                p.tax_paise,p.freight_paise,p.total_paise,p.paid_paise,p.balance_paise,
                l.purchase_id IS NOT NULL,COALESCE(l.net,0),COALESCE(v.paid,0)
           FROM purchases p LEFT JOIN lines l ON l.purchase_id=p.id
           LEFT JOIN payments v ON v.purchase_id=p.id ORDER BY p.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("purchase", r.get(0)?);
        let paid = r.get(13)?;
        book.check(source, "lines_present_count", 1, r.get(11)?);
        book.check(source, "paid_paise", paid, r.get(9)?);
        // A void retains its original economics and opposite physical movements.
        if r.get::<_, String>(2)? != "finalized" {
            book.check(source, "unposted_payment_paise", 0, paid);
            continue;
        }
        let subtotal = r.get(12)?;
        book.check(source, "subtotal_paise", subtotal, r.get(4)?);
        let kind = r.get::<_, String>(3)?;
        let total = if kind == "purchase" {
            let total = add(add(sub(subtotal, r.get(5)?)?, r.get(6)?)?, r.get(7)?)?;
            book.entry(
                source,
                r.get(1)?,
                &[("inventory", total)],
                &[("payable", total)],
            )?;
            total
        } else {
            if kind == "opening" {
                book.entry(
                    source,
                    None,
                    &[("inventory", subtotal)],
                    &[("opening_equity", subtotal)],
                )?;
            } else {
                book.check(source, "free_receipt_paise", 0, subtotal);
            }
            0
        };
        book.check(source, "total_paise", total, r.get(8)?);
        book.check(source, "balance_paise", sub(total, paid)?, r.get(10)?);
    }
    Ok(())
}

fn party_balances(c: &Connection, book: &mut Book) -> AppResult<()> {
    // Compare the posted subledgers with the application's independent
    // header-based balances, including advances and archived parties.
    let mut stmt = c.prepare(&format!(
        "SELECT 0,id,opening_balance_paise,outstanding_paise FROM {}
         UNION ALL SELECT 1,id,opening_balance_paise,outstanding_paise FROM {} ORDER BY 1,2",
        customers::WITH_BALANCES,
        vendors::WITH_BALANCES
    ))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let vendor = r.get::<_, bool>(0)?;
        let id = r.get(1)?;
        let source = (if vendor { "vendor" } else { "customer" }, id);
        let opening = r.get(2)?;
        let (debit, credit) = if vendor {
            ("opening_equity", "payable")
        } else {
            ("receivable", "opening_equity")
        };
        book.entry(source, Some(id), &[(debit, opening)], &[(credit, opening)])?;
        let posted = book.parties.remove(&source).unwrap_or_default();
        book.check(source, "outstanding_paise", posted, r.get(3)?);
    }
    for (source, _) in std::mem::take(&mut book.parties) {
        book.check(source, "missing_party_count", 1, 0);
    }
    Ok(())
}

fn stock(c: &Connection, book: &mut Book) -> AppResult<()> {
    // Compare both directions. A missing receipt and missing void must not
    // cancel. Sales can split across bins, but each pick belongs to one line.
    let mut stmt = c.prepare(
        "WITH formula_picks AS (
           SELECT i.id,MIN(m.item_id) item FROM sale_items i
             JOIN stock_movements m ON m.ref_kind='sale' AND m.ref_id=i.sale_id AND m.note='sale_item:'||i.id
            WHERE i.kind='formula' GROUP BY i.id
         ), legs(doc,id,item,unit,bin,line,expected,actual) AS (
           SELECT 'purchase',p.id,i.item_id,i.basis_unit_id,p.location_id,NULL,i.basis_qty,0
             FROM purchases p JOIN purchase_items i ON i.purchase_id=p.id
           UNION ALL
           SELECT 'purchase_void',p.id,i.item_id,i.basis_unit_id,p.location_id,NULL,-i.basis_qty,0
             FROM purchases p JOIN purchase_items i ON i.purchase_id=p.id WHERE p.status='cancelled'
           UNION ALL
           SELECT 'sale',s.id,COALESCE(i.item_id,f.item),i.basis_unit_id,NULL,
                  'sale_item:'||i.id,-i.basis_qty,0
             FROM sales s JOIN sale_items i ON i.sale_id=s.id LEFT JOIN formula_picks f ON f.id=i.id
            WHERE s.status='final' AND COALESCE(i.item_id,f.item) IS NOT NULL
           UNION ALL
           SELECT 'sale_return',l.sale_return_id,i.item_id,l.basis_unit_id,NULL,
                  'sale_item:'||i.id,l.basis_qty,0
             FROM sale_return_lines l JOIN sale_items i ON i.id=l.sale_item_id WHERE i.item_id IS NOT NULL
           UNION ALL
           SELECT CASE WHEN m.ref_kind='purchase' AND k.code='adjustment' THEN 'purchase_void'
                       WHEN m.ref_kind='return' THEN 'sale_return' ELSE m.ref_kind END,
                  m.ref_id,m.item_id,m.basis_unit_id,
                  CASE WHEN m.ref_kind='purchase' THEN m.location_id END,
                  CASE WHEN m.ref_kind<>'purchase' THEN m.note END,0,m.qty
             FROM stock_movements m JOIN stock_movement_kinds k ON k.id=m.kind_id
            WHERE m.ref_kind IN ('sale','return','purchase') AND m.ref_id IS NOT NULL
         )
         SELECT doc,id,SUM(CAST(round(expected*1000) AS INTEGER)) e,SUM(CAST(round(actual*1000) AS INTEGER)) a
           FROM legs GROUP BY doc,id,item,unit,bin,line HAVING e<>a ORDER BY doc,id,item,unit,bin,line",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let doc = match r.get::<_, String>(0)?.as_str() {
            "purchase" => "purchase",
            "purchase_void" => "purchase_void",
            "sale" => "sale",
            _ => "sale_return",
        };
        book.check(
            (doc, r.get(1)?),
            "stock_movement_milli",
            r.get(2)?,
            r.get(3)?,
        );
    }

    let mut stmt = c.prepare(
        "SELECT m.id,m.ref_kind IS 'adjustment' AND k.code='adjustment' AND m.ref_id IS NULL,
                m.qty,m.basis_unit_id,g.stock_unit_id,
                m.ref_id IS NOT NULL AND (
                  (m.ref_kind=k.code AND ((k.code IN ('purchase','return') AND m.qty>0)
                                          OR (k.code='sale' AND m.qty<0)))
                  OR (m.ref_kind='purchase' AND k.code='adjustment' AND m.qty<0))
           FROM stock_movements m JOIN stock_movement_kinds k ON k.id=m.kind_id
           JOIN items i ON i.id=m.item_id JOIN item_groups g ON g.id=i.group_id ORDER BY m.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("stock_movement", r.get(0)?);
        if r.get::<_, bool>(1)? {
            book.check(source, "unvalued_adjustment_count", 0, 1);
        } else if r.get::<_, Option<bool>>(5)? != Some(true) {
            book.check(source, "unsupported_movement_count", 0, 1);
        }
        if qty_milli(r.get::<_, f64>(2)?.abs()).is_none() {
            book.check(source, "unsupported_precision_count", 0, 1);
        }
        if r.get::<_, i64>(3)? != r.get::<_, i64>(4)? {
            book.check(source, "basis_mismatch_count", 0, 1);
        }
    }

    let mut stmt = c.prepare(
        "WITH bins AS (
           SELECT item_id,location_id,qty moved,0 cached,id last_id,0 cached_id FROM stock_movements
           UNION ALL
           SELECT item_id,location_id,0,qty,0,COALESCE(last_movement_id,0) FROM stock_balances
         )
         SELECT item_id,SUM(CAST(round(moved*1000) AS INTEGER)),SUM(CAST(round(cached*1000) AS INTEGER)),
                MAX(last_id)=MAX(cached_id)
           FROM bins GROUP BY item_id,location_id ORDER BY item_id,location_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("stock_balance", r.get(0)?);
        book.check(source, "stock_balance_milli", r.get(1)?, r.get(2)?);
        book.check(source, "last_movement_match_count", 1, r.get(3)?);
    }
    let mut stmt = c.prepare(
        "SELECT MAX(id),SUM(CAST(round(qty*1000) AS INTEGER)) excess FROM stock_movements
          WHERE ref_kind IN ('sale','return') GROUP BY item_id,location_id,note HAVING excess>0 ORDER BY 1",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        book.check(
            ("stock_movement", r.get(0)?),
            "excess_restock_milli",
            0,
            r.get(1)?,
        );
    }
    Ok(())
}

fn day_closes(c: &Connection, book: &mut Book) -> AppResult<()> {
    // The shop drawer counts only cash khata receipts, no vendor disbursements.
    // Returns belong to their posting day, not the original invoice day.
    let mut days = BTreeMap::<String, [i64; 3]>::new();
    let mut stmt = c.prepare(
        "SELECT s.date,NULL,p.mode,p.amount_paise FROM sale_payments p
           JOIN sales s ON s.id=p.sale_id WHERE s.status='final'
         UNION ALL
         SELECT sr.date,NULL,p.mode,-p.amount_paise FROM sale_return_payments p
           JOIN sale_returns sr ON sr.id=p.sale_return_id JOIN sales s ON s.id=sr.sale_id
          WHERE s.status='final'
         UNION ALL
         SELECT NULL,created_at,mode,amount_paise FROM customer_payments WHERE mode='cash'",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let mode = match r.get::<_, String>(2)?.as_str() {
            "cash" => 0,
            "card" => 1,
            "upi" => 2,
            _ => continue,
        };
        let day = match r.get::<_, Option<i64>>(1)? {
            Some(ms) => purchases::ms_to_date(ms),
            None => r.get::<_, Option<String>>(0)?.unwrap_or_default(),
        };
        let totals = days.entry(day).or_default();
        totals[mode] = add(totals[mode], r.get(3)?)?;
    }
    let mut stmt = c.prepare(
        "SELECT id,day,user_id IS NULL,COUNT(*) OVER(PARTITION BY day),
                cash_sales_paise,card_sales_paise,upi_sales_paise,opening_cash_paise,
                cash_in_paise,cash_out_paise,closing_cash_paise,actual_cash_paise,variance_paise,expenses_paise
           FROM day_close WHERE reopened_at IS NULL ORDER BY id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let source = ("day_close", r.get(0)?);
        let cash = if r.get::<_, bool>(2)? && r.get::<_, i64>(3)? == 1 {
            let totals = days
                .get(&r.get::<_, String>(1)?)
                .copied()
                .unwrap_or_default();
            book.check(source, "cash_sales_paise", totals[0], r.get(4)?);
            book.check(source, "card_sales_paise", totals[1], r.get(5)?);
            book.check(source, "upi_sales_paise", totals[2], r.get(6)?);
            totals[0]
        } else {
            book.check(source, "unsupported_close_count", 0, 1);
            r.get(4)?
        };
        book.check(source, "unsupported_expenses_paise", 0, r.get(13)?);
        let closing = sub(add(add(r.get(7)?, cash)?, r.get(8)?)?, r.get(9)?)?;
        book.check(source, "closing_cash_paise", closing, r.get(10)?);
        match (r.get::<_, Option<i64>>(11)?, r.get::<_, Option<i64>>(12)?) {
            (Some(actual), Some(variance)) => {
                book.check(source, "variance_paise", sub(actual, closing)?, variance);
            }
            _ => book.check(source, "counted_drawer_count", 1, 0),
        }
    }
    Ok(())
}
