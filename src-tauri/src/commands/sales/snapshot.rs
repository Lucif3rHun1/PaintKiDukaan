use super::helpers::*;
use super::pricing::*;
use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::auth::AppState;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};
use crate::units::pricing::{effective_paise, RateBasis, RateSource, SAFE_MAX};
use rusqlite::{named_params, params, Connection, OptionalExtension, Row};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct LineSnapshot {
    pub entered_qty: f64,
    pub entered_unit_id: i64,
    pub entered_unit_code: String,
    pub entered_unit_label: String,
    pub basis_unit_id: i64,
    pub basis_unit_code: String,
    pub basis_unit_label: String,
    pub basis_qty: f64,
    pub piece_qty: f64,
    pub measure: Option<f64>,
    pub measure_unit_label: Option<String>,
    pub rate_milli_paise: i64,
    pub rate_basis: String,
    pub rate_source: String,
    pub gross_paise: i64,
    pub line_discount_paise: i64,
    pub bill_discount_paise: i64,
    pub net_paise: i64,
}

pub(super) const SNAPSHOT_COLUMNS: &str = "entered_qty,entered_unit_id,entered_unit_code,entered_unit_label,
    basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,measure,measure_unit_label,
    rate_milli_paise,rate_basis,rate_source,gross_paise,line_discount_paise,bill_discount_paise,net_paise";

pub(super) fn snapshot_select(alias: &str) -> String {
    SNAPSHOT_COLUMNS
        .split(',')
        .map(|field| format!("{alias}.{}", field.trim()))
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn snapshot_row(r: &Row<'_>, n: usize) -> rusqlite::Result<LineSnapshot> {
    Ok(LineSnapshot {
        entered_qty: r.get(n)?,
        entered_unit_id: r.get(n + 1)?,
        entered_unit_code: r.get(n + 2)?,
        entered_unit_label: r.get(n + 3)?,
        basis_unit_id: r.get(n + 4)?,
        basis_unit_code: r.get(n + 5)?,
        basis_unit_label: r.get(n + 6)?,
        basis_qty: r.get(n + 7)?,
        piece_qty: r.get(n + 8)?,
        measure: r.get(n + 9)?,
        measure_unit_label: r.get(n + 10)?,
        rate_milli_paise: r.get(n + 11)?,
        rate_basis: r.get(n + 12)?,
        rate_source: r.get(n + 13)?,
        gross_paise: r.get(n + 14)?,
        line_discount_paise: r.get(n + 15)?,
        bill_discount_paise: r.get(n + 16)?,
        net_paise: r.get(n + 17)?,
    })
}

impl LineSnapshot {
    pub(super) fn display_price(&self) -> Result<i64, SaleError> {
        let qty_per_entered = if self.rate_basis == "per_piece" {
            self.piece_qty
        } else {
            self.basis_qty
        } / self.entered_qty;
        effective_paise(
            RateBasis::PerBasis,
            self.rate_milli_paise,
            Some(qty_per_entered),
        )
        .map_err(SaleError::Input)
    }

    fn rate(&self) -> Result<Rate, SaleError> {
        Ok(Rate {
            milli: self.rate_milli_paise,
            mode: mode(&self.rate_basis)?,
            source: self.rate_source.clone(),
            reference: None,
        })
    }
}

pub(super) fn actor_is_owner(c: &Connection, actor: i64) -> Result<bool, SaleError> {
    c.query_row(
        "SELECT role='owner' FROM users WHERE id=?1 AND is_active AND role IN ('owner','cashier')",
        [actor],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(SaleError::InvalidHeldActor)
}

pub(super) struct PreparedLine {
    input: CartLine,
    snap: LineSnapshot,
    audit: Option<(Option<Rate>, Option<i64>)>,
    stock_item: Option<i64>,
    indivisible_qty: Option<f64>,
}

struct SavedLine {
    kind: String,
    item: Option<i64>,
    formula: Option<i64>,
    snap: LineSnapshot,
}

pub(super) fn prepare_lines(
    c: &Connection,
    lines: &[CartLine],
    customer: Option<i64>,
    owner: bool,
    editing: Option<i64>,
    discount: i64,
) -> Result<(Vec<PreparedLine>, i64), SaleError> {
    if lines.is_empty() {
        return Err(SaleError::EmptyCart);
    }
    let mut saved = HashMap::new();
    let mut saved_customer = None;
    if let Some(id) = editing {
        saved_customer = c.query_row("SELECT customer_id FROM sales WHERE id=?1", [id], |r| {
            r.get(0)
        })?;
        let mut stmt = c.prepare(&format!(
            "SELECT id,kind,item_id,formula_id,{SNAPSHOT_COLUMNS} FROM sale_items WHERE sale_id=?1 AND line_order>=0"
        ))?;
        for pair in stmt.query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                SavedLine {
                    kind: r.get(1)?,
                    item: r.get(2)?,
                    formula: r.get(3)?,
                    snap: snapshot_row(r, 4)?,
                },
            ))
        })? {
            let (id, line) = pair?;
            saved.insert(id, line);
        }
    }
    let mut cats = HashMap::new();
    let mut suggestions = HashMap::new();
    let mut units = HashMap::new();
    let mut out = Vec::with_capacity(lines.len());
    for input in lines {
        let mut input = input.clone();
        let prior = input
            .sale_item_id
            .map(|id| {
                saved
                    .remove(&id)
                    .filter(|l| {
                        l.item == input.item_id
                            && l.kind == input.kind
                            && l.formula == input.formula_id
                    })
                    .ok_or_else(|| invalid("Line does not belong to this provisional bill"))
            })
            .transpose()?;
        let formula = match (input.kind.as_str(), input.item_id, input.formula_id) {
            ("item", _, None) => None,
            ("formula", None, Some(id)) => Some(c.query_row(
                        "SELECT base_item_id,retail_price_paise,id_code || COALESCE(' · ' || NULLIF(name,''),'') FROM formulas WHERE id=?1",
                [id], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
            ).optional()?.ok_or_else(|| invalid("Formula not found"))?),
            _ => return Err(invalid("Choose a valid variation, formula or custom line")),
        };
        let stock_item = input.item_id.or_else(|| formula.as_ref().and_then(|f| f.0));
        let cat = if let Some(id) = stock_item {
            if let std::collections::hash_map::Entry::Vacant(entry) = cats.entry(id) {
                entry.insert(catalogue(c, id)?);
            }
            cats.get(&id)
        } else {
            None
        };
        let key = (
            input.entered_unit_id,
            input.unit_type.clone(),
            prior.as_ref().map(|p| p.snap.entered_unit_id),
        );
        if let std::collections::hash_map::Entry::Vacant(entry) = units.entry(key.clone()) {
            let unit = if let Some(prev) = prior.as_ref().filter(|l| {
                (input.entered_unit_id.is_none()
                    || input.entered_unit_id == Some(l.snap.entered_unit_id))
                    && input.unit_type == l.snap.entered_unit_code
            }) {
                crate::commands::units::get_unit(c, prev.snap.entered_unit_id)
                    .map_err(SaleError::Input)?
            } else {
                entered_unit(c, input.entered_unit_id, &input.unit_type)?
            };
            entry.insert(unit);
        }
        let unit = &units[&key];
        let shape = cat.map(|cat| &cat.shape);
        let qty = quantity(input.qty, unit, shape)?;
        let stock = shape.map_or(unit, |s| &s.stock);
        let measure = shape.and_then(|s| s.measure);
        let measure_label = shape.and_then(|s| {
            s.measure
                .map(|_| format!("{} / {}", s.stock.label, s.sell.label))
        });
        let mut audit = None;
        let reference = if let (Some(id), Some(cat)) = (input.item_id, cat) {
            if let std::collections::hash_map::Entry::Vacant(entry) = suggestions.entry(id) {
                entry.insert(suggested(c, id, customer, cat)?);
            }
            suggestions[&id].clone()
        } else {
            formula.as_ref().map(|f| {
                Rate::new(
                    f.1.checked_mul(1000).unwrap_or(i64::MAX),
                    RateBasis::PerPiece,
                    RateSource::Formula,
                )
            })
        };
        let previous = prior.as_ref().map(|p| p.snap.rate()).transpose()?;
        let custom = formula.is_none() && input.item_id.is_none();
        // A saved counter edit can be the previous customer's automatic history rate.
        let reuse_snapshot = prior.is_some() && (saved_customer == customer || custom);
        let has_catalogue =
            custom || formula.is_some() || cat.is_some_and(|cat| cat.retail.is_some());
        let rate = if input.explicit_rate {
            let milli = input
                .rate_milli_paise
                .ok_or_else(|| invalid("Enter a rate for this line"))?;
            let mode = mode(
                input
                    .rate_basis
                    .as_deref()
                    .ok_or_else(|| invalid("Choose a rate mode"))?,
            )?;
            let before = previous
                .clone()
                .or_else(|| reference.clone().filter(|_| has_catalogue));
            if let Some(prior) = previous
                .as_ref()
                .filter(|p| reuse_snapshot && p.milli == milli && p.mode == mode)
            {
                prior.clone()
            } else {
                if !custom || previous.is_some() {
                    let provenance = reference.as_ref().and_then(|r| r.reference);
                    audit = Some((before, provenance));
                }
                Rate::new(
                    milli,
                    mode,
                    if custom && previous.is_none() {
                        RateSource::Custom
                    } else {
                        RateSource::CounterEdit
                    },
                )
            }
        } else if let Some(prev) = previous.filter(|_| reuse_snapshot) {
            prev
        } else if custom {
            return Err(invalid("Enter an explicit rate for the custom line"));
        } else {
            let mut offered = reference
                .filter(|_| has_catalogue)
                .ok_or_else(|| invalid("Enter a rate for this variation"))?;
            if let Some(id) = offered.reference {
                audit = Some((
                    prior
                        .as_ref()
                        .map(|p| p.snap.rate())
                        .transpose()?
                        .or_else(|| cat.and_then(|cat| cat.retail.clone())),
                    Some(id),
                ));
                offered.source = RateSource::CounterEdit.as_str().into();
            }
            offered
        };
        if rate.milli == 0 && (!owner || (!input.explicit_rate && !reuse_snapshot)) {
            return Err(invalid("Only the owner may enter an explicit zero rate"));
        }
        let gross = rate.gross(&qty)?;
        if input.line_discount < 0 || input.line_discount as f64 > SAFE_MAX {
            return Err(invalid("Enter a valid line discount"));
        }
        if let Some(cat) = cat.filter(|_| input.item_id.is_some()) {
            input.display_name = Some(cat.name.clone());
        } else if let Some(f) = formula.as_ref() {
            input.display_name = Some(f.2.clone());
        }
        let snap = LineSnapshot {
            entered_qty: qty.entered,
            entered_unit_id: unit.id,
            entered_unit_code: unit.code.clone(),
            entered_unit_label: unit.label.clone(),
            basis_unit_id: stock.id,
            basis_unit_code: stock.code.clone(),
            basis_unit_label: stock.label.clone(),
            basis_qty: qty.basis,
            piece_qty: qty.pieces,
            measure,
            measure_unit_label: measure_label,
            rate_milli_paise: rate.milli,
            rate_basis: rate.mode.as_str().into(),
            rate_source: rate.source,
            gross_paise: gross,
            line_discount_paise: input.line_discount,
            bill_discount_paise: 0,
            net_paise: (gross - input.line_discount).max(0),
        };
        out.push(PreparedLine {
            input,
            snap,
            audit,
            stock_item,
            indivisible_qty: shape.filter(|s| s.whole).map(|s| s.measure.unwrap_or(1.0)),
        });
    }
    let subtotal = out
        .iter()
        .try_fold(0, |total: i64, l| total.checked_add(l.snap.net_paise))
        .filter(|&n| n <= SAFE_MAX as i64)
        .ok_or_else(|| invalid("Cart total is too large"))?;
    if discount < 0 || discount > subtotal {
        return Err(invalid("Bill discount must be between zero and subtotal"));
    }
    let mut prefix = 0;
    let mut prev = 0;
    for line in &mut out {
        prefix += line.snap.net_paise;
        let next = super::return_sale::prorate(discount, prefix, subtotal);
        line.snap.bill_discount_paise = next - prev;
        line.snap.net_paise -= next - prev;
        prev = next;
    }
    Ok((out, subtotal))
}

pub(super) fn save_lines(
    c: &Connection,
    sale: i64,
    actor: i64,
    lines: &[PreparedLine],
    editing: bool,
) -> Result<(), SaleError> {
    if editing {
        // Negative line orders retain removed audited revisions without presenting them as live cart lines.
        c.execute(
            "UPDATE sale_items SET line_order=-id WHERE sale_id=?1 AND line_order>=0",
            [sale],
        )?;
    }
    let values = ":qty,:entered,:code,:label,:basis_id,:basis_code,:basis_label,:basis_qty,:pieces,
                  :measure,:measure_label,:rate,:mode,:source,:gross,:discount,:bill_discount,:net";
    let mut insert = c.prepare(&format!("INSERT INTO sale_items
        (sale_id,kind,item_id,formula_id,display_name,shade_note,line_order,created_by,{SNAPSHOT_COLUMNS})
        VALUES (:sale,:kind,:item,:formula,:name,:shade,:ordering,:actor,{values}) RETURNING id"))?;
    let mut update = c.prepare(&format!("UPDATE sale_items SET
        (kind,item_id,formula_id,display_name,shade_note,line_order,{SNAPSHOT_COLUMNS})
        = (:kind,:item,:formula,:name,:shade,:ordering,{values}) WHERE id=:identity AND sale_id=:sale RETURNING id"))?;
    let mut audit = c.prepare(
        "INSERT INTO sale_price_edits
        (sale_id,sale_item_id,item_id,piece_qty,basis_qty,measure,measure_unit_label,
         before_rate_milli,before_rate_basis,after_rate_milli,after_rate_basis,before_total_paise,
         after_total_paise,reference_sale_item_id,edited_by,edited_at)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
    )?;
    for (order, line) in lines.iter().enumerate() {
        let l = &line.input;
        let s = &line.snap;
        let order = order as i64;
        let base_args = named_params! {
            ":sale": sale, ":kind": l.kind, ":item": l.item_id, ":formula": l.formula_id,
            ":name": l.display_name, ":shade": l.shade_note, ":ordering": order,
            ":qty": s.entered_qty, ":entered": s.entered_unit_id, ":code": s.entered_unit_code,
            ":label": s.entered_unit_label, ":basis_id": s.basis_unit_id, ":basis_code": s.basis_unit_code,
            ":basis_label": s.basis_unit_label, ":basis_qty": s.basis_qty, ":pieces": s.piece_qty,
            ":measure": s.measure, ":measure_label": s.measure_unit_label, ":rate": s.rate_milli_paise,
            ":mode": s.rate_basis, ":source": s.rate_source, ":gross": s.gross_paise,
            ":discount": s.line_discount_paise, ":bill_discount": s.bill_discount_paise, ":net": s.net_paise,
        };
        let mut args = base_args.to_vec();
        let id: i64 = if let Some(ref id) = l.sale_item_id {
            args.push((":identity", id));
            update.query_row(args.as_slice(), |r| r.get(0))?
        } else {
            args.push((":actor", &actor));
            insert.query_row(args.as_slice(), |r| r.get(0))?
        };
        if let Some((before, reference)) = &line.audit {
            let before_total = before
                .as_ref()
                .map(|r| {
                    r.gross(&Quantity {
                        entered: s.entered_qty,
                        pieces: s.piece_qty,
                        basis: s.basis_qty,
                    })
                })
                .transpose()?;
            audit.execute(params![
                sale,
                id,
                l.item_id,
                s.piece_qty,
                s.basis_qty,
                s.measure,
                s.measure_unit_label,
                before.as_ref().map(|r| r.milli),
                before.as_ref().map(|r| r.mode.as_str()),
                s.rate_milli_paise,
                s.rate_basis,
                before_total,
                s.gross_paise,
                reference,
                actor,
                now_epoch_ms()
            ])?;
        }
    }
    if editing {
        c.execute("DELETE FROM sale_items WHERE sale_id=?1 AND line_order<0
                   AND NOT EXISTS(SELECT 1 FROM sale_price_edits a WHERE a.sale_item_id=sale_items.id)", [sale])?;
    }
    Ok(())
}

pub(super) fn copy_lines(
    c: &Connection,
    source: i64,
    target: i64,
    actor: i64,
) -> Result<(), SaleError> {
    c.execute(&format!("INSERT INTO sale_items
        (sale_id,kind,item_id,formula_id,display_name,shade_note,line_order,created_by,{SNAPSHOT_COLUMNS})
        SELECT ?2,kind,item_id,formula_id,display_name,shade_note,line_order,?3,{SNAPSHOT_COLUMNS}
        FROM sale_items WHERE sale_id=?1 AND line_order>=0 ORDER BY line_order,id"), params![source,target,actor])?;
    Ok(())
}

pub(super) fn write_payments(
    c: &Connection,
    id: i64,
    user: i64,
    payments: &[PaymentSplit],
) -> Result<(), SaleError> {
    let now = now_epoch_ms();
    let mut stmt = c.prepare(
        "INSERT INTO sale_payments (sale_id,mode,amount_paise,created_at,created_by)
                           VALUES (?1,?2,?3,?4,?5)",
    )?;
    for p in payments {
        stmt.execute(params![id, p.mode, p.amount, now, user])?;
    }
    Ok(())
}

pub(super) fn posting_payment(
    c: &Connection,
    sale: &NewSale,
    total: i64,
    flagged: bool,
) -> Result<(), SaleError> {
    let customer = sale
        .customer_id
        .map(|id| {
            crate::commands::customers::get_by_id(c, id)
                .map_err(|_| SaleError::Other(anyhow::anyhow!("Could not read customer")))?
                .ok_or_else(|| invalid("Customer not found"))
        })
        .transpose()?;
    if flagged && customer.as_ref().is_some_and(|c| c.is_flagged) && !sale.acknowledge_flag {
        return Err(SaleError::MustAcknowledgeFlag);
    }
    validate_paid(sale.paid_amount, total, customer.as_ref())?;
    if validate_payment_modes(&sale.payment_modes).is_err() {
        return Err(invalid("Payment split amounts must be positive"));
    }
    let sum = sale
        .payment_modes
        .iter()
        .try_fold(0_i64, |n, p| n.checked_add(p.amount))
        .ok_or_else(|| invalid("Payment split total is too large"))?;
    if sum != sale.paid_amount {
        return Err(SaleError::ModesSumMismatch {
            got: sum,
            want: sale.paid_amount,
        });
    }
    Ok(())
}

pub(super) fn insert_header(
    c: &Connection,
    actor: i64,
    sale: &NewSale,
    subtotal: i64,
    source: Option<i64>,
    kind: crate::commands::sequences::Kind,
) -> Result<i64, SaleError> {
    let no = crate::commands::sequences::mint_next_sale_no_with_conn(c, kind)?;
    let date = sale.date.clone().unwrap_or_else(today);
    if chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_err() {
        return Err(invalid("Use a valid sale date"));
    }
    let provisional = if sale.kind == "final" {
        "held"
    } else {
        sale.kind.as_str()
    };
    let validity = matches!(sale.kind.as_str(), "held" | "quotation")
        .then(|| sale.validity_days.unwrap_or(7).max(1));
    let payment_json = serde_json::to_string(&sale.payment_modes).map_err(anyhow::Error::from)?;
    Ok(c.query_row(
        "INSERT INTO sales(no,customer_id,date,status,subtotal,bill_discount,total,
       paid_amount,payment_modes_json,validity_days,user_id,converted_from_id,created_by)
       VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?11) RETURNING id",
        params![
            no,
            sale.customer_id,
            date,
            provisional,
            subtotal,
            sale.bill_discount,
            subtotal - sale.bill_discount,
            sale.paid_amount,
            payment_json,
            validity,
            actor,
            source
        ],
        |r| r.get(0),
    )?)
}

pub(super) fn post_provisional(
    c: &Connection,
    actor: i64,
    sale: &NewSale,
    owner: bool,
    sequence: crate::commands::sequences::Kind,
) -> Result<i64, SaleError> {
    let (lines, subtotal) = prepare_lines(
        c,
        &sale.lines,
        sale.customer_id,
        owner,
        None,
        sale.bill_discount,
    )?;
    if sale.kind == "fbill" {
        posting_payment(c, sale, subtotal - sale.bill_discount, false)?;
    } else if sale.paid_amount != 0 || !sale.payment_modes.is_empty() {
        return Err(invalid("Provisional carts cannot take payment"));
    }
    let id = insert_header(c, actor, sale, subtotal, None, sequence)?;
    save_lines(c, id, actor, &lines, false)?;
    write_payments(c, id, actor, &sale.payment_modes)?;
    Ok(id)
}

pub(super) fn move_stock_and_cost(
    c: &Connection,
    sale: i64,
    actor: i64,
    owner: bool,
) -> Result<(), SaleError> {
    let mut stmt = c.prepare(&format!(
        "SELECT si.id,COALESCE(si.item_id,f.base_item_id),si.kind,
         {} FROM sale_items si LEFT JOIN formulas f ON f.id=si.formula_id
         WHERE si.sale_id=?1 AND si.line_order>=0 ORDER BY si.line_order,si.id",
        snapshot_select("si"),
    ))?;
    let lines = stmt
        .query_map([sale], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                snapshot_row(r, 3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut cats = HashMap::new();
    for (id, item, kind, line) in lines {
        if line.rate_milli_paise == 0 && !owner {
            return Err(invalid("Only the owner may post a zero rate"));
        }
        let Some(item) = item else { continue };
        if let std::collections::hash_map::Entry::Vacant(entry) = cats.entry(item) {
            entry.insert(catalogue(c, item)?);
        }
        let cat = &cats[&item];
        if line.basis_unit_id != cat.shape.stock.id || line.measure != cat.shape.measure {
            return Err(invalid("Saved stock basis does not match the variation"));
        }
        let picks = super::helpers::plan_sale_picks(
            c,
            item,
            line.basis_qty,
            cat.shape.whole.then_some(line.measure.unwrap_or(1.0)),
            &cat.name,
            None,
        )?;
        let cost = if kind == "item" {
            known_cost(c, item, &line, &picks)?
        } else {
            None
        };
        if let Some((rate, cost_mode, total)) = cost {
            c.execute("UPDATE sale_items SET cost_known=1,cost_rate_milli=?2,cost_basis=?3,cost_total_paise=?4 WHERE id=?1",
                params![id,rate,cost_mode,total])?;
        }
        let now = now_epoch_ms();
        let note = stock_line_key(id);
        for (location, qty) in picks {
            insert_stock_movement(
                c,
                item,
                location,
                -qty,
                StockMovementKind::Sale,
                Some(sale),
                Some(&note),
                now,
                actor,
            )?;
        }
    }
    Ok(())
}

pub(super) fn preview_cart(
    c: &Connection,
    lines: &[CartLine],
    discount: i64,
    customer: Option<i64>,
    owner: bool,
) -> Result<CartPreview, SaleError> {
    let editing=lines.iter().find_map(|l|l.sale_item_id).map(|id| {
        c.query_row("SELECT s.id FROM sale_items i JOIN sales s ON s.id=i.sale_id
            WHERE i.id=?1 AND i.line_order>=0 AND (s.status='held' OR (s.status='fbill' AND (?2 OR s.date=?3)))",
            params![id,owner,today()],|r|r.get::<_,i64>(0)).optional()?
            .ok_or_else(||invalid("Line does not belong to a visible provisional bill"))
    }).transpose()?;
    if let Some(id) = customer {
        if !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM customers WHERE id=?1)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(invalid("Customer not found"));
        }
    }
    let (lines, subtotal) = prepare_lines(c, lines, customer, owner, editing, discount)?;
    let mut used = HashMap::new();
    let mut previews = Vec::with_capacity(lines.len());
    for line in lines {
        let mut unknown_cost = true;
        if let Some(item) = line.stock_item {
            let item_used = used.entry(item).or_insert_with(HashMap::new);
            match plan_sale_picks(
                c,
                item,
                line.snap.basis_qty,
                line.indivisible_qty,
                line.input.display_name.as_deref().unwrap_or("Variation"),
                Some(item_used),
            ) {
                Ok(picks) => {
                    unknown_cost = line.input.kind != "item"
                        || known_cost(c, item, &line.snap, &picks)?.is_none();
                    for (bin, qty) in picks {
                        *item_used.entry(bin).or_default() += qty;
                    }
                }
                Err(SaleError::InsufficientStock { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        previews.push(CartPreviewLine {
            line_value_paise: line.snap.gross_paise,
            line_subtotal_paise: (line.snap.gross_paise - line.snap.line_discount_paise).max(0),
            unknown_cost,
            snapshot: line.snap,
        });
    }
    Ok(CartPreview {
        lines: previews,
        cart_subtotal_paise: subtotal,
        cart_total_paise: subtotal - discount,
        bill_discount_paise: discount,
    })
}

pub(super) fn stock_line_key(line: i64) -> String {
    format!("sale_item:{line}")
}

const SOURCE_KNOWN: &str = "CASE sm.ref_kind
                WHEN 'purchase' THEN EXISTS(SELECT 1 FROM purchase_items pi JOIN purchases p ON p.id=pi.purchase_id
                    WHERE p.id=sm.ref_id AND p.location_id=sm.location_id AND p.status='finalized'
                      AND p.finalized_at IS NOT NULL AND pi.item_id=sm.item_id AND pi.basis_unit_id=?3
                      AND pi.measure IS ?4 AND pi.cost_known AND pi.basis_qty=sm.qty)
                WHEN 'return' THEN EXISTS(SELECT 1 FROM sale_returns r JOIN sale_return_lines rl ON rl.sale_return_id=r.id
                    JOIN sale_items si ON si.id=rl.sale_item_id JOIN sales s ON s.id=si.sale_id
                    WHERE r.id=sm.ref_id AND sm.note='sale_item:' || si.id AND s.status='final' AND si.cost_known
                      AND si.item_id=sm.item_id AND rl.basis_unit_id=?3 AND rl.measure IS ?4)
                ELSE 0 END";

fn verified_bins(
    c: &Connection,
    item: i64,
    line: &LineSnapshot,
    picks: &[(i64, f64)],
) -> Result<bool, SaleError> {
    let bins = picks.iter().map(|p| p.0).collect::<Vec<_>>();
    let bins_json = serde_json::to_string(&bins).map_err(anyhow::Error::from)?;
    let args = params![item, bins_json, line.basis_unit_id, line.measure];
    // Whole quantities with absolute sum below 2^53 add exactly in any order.
    // Check clean bins in SQLite without sorting or decoding every pick in Rust.
    let clean: i64 = c.query_row(
        &format!(
            "SELECT COUNT(*) FROM stock_balances sb
             WHERE sb.item_id=?1 AND sb.location_id IN (SELECT value FROM json_each(?2))
               AND (SELECT MAX(sm.id)=sb.last_movement_id AND SUM(sm.qty)=sb.qty
                      AND SUM(ABS(sm.qty)) < 9007199254740992.0
                      AND MIN(sm.qty=CAST(sm.qty AS INTEGER) AND sm.basis_unit_id=?3
                          AND CASE WHEN sm.qty<0 THEN 1 ELSE {SOURCE_KNOWN} END)
                    FROM stock_movements sm WHERE sm.item_id=?1 AND sm.location_id=sb.location_id)"
        ),
        args,
        |r| r.get(0),
    )?;
    if clean == bins.len() as i64 {
        return Ok(clean != 0);
    }

    // Replay in ledger order for fractional sums and taint cleared by an exact zero.
    let mut stmt = c.prepare(&format!(
        "SELECT sb.location_id,sb.qty,sb.last_movement_id,sm.id,sm.qty,sm.basis_unit_id,
                {SOURCE_KNOWN}
           FROM stock_balances sb JOIN json_each(?2) bins ON sb.location_id=bins.value
           JOIN stock_movements sm ON sm.item_id=sb.item_id AND sm.location_id=sb.location_id
          WHERE sb.item_id=?1
          ORDER BY sb.location_id,sm.id"
    ))?;
    let mut rows = stmt.query(args)?;
    let mut state = None::<(i64, f64, Option<i64>, f64, i64, bool)>;
    let mut seen = HashSet::new();
    let verified = |(_, balance, cached_id, running, last, tainted): (
        i64,
        f64,
        Option<i64>,
        f64,
        i64,
        bool,
    )| { balance == running && cached_id == Some(last) && !tainted };
    while let Some(r) = rows.next()? {
        let bin = r.get::<_, i64>(0)?;
        if state.is_some_and(|p| p.0 != bin) && !state.take().is_some_and(verified) {
            return Ok(false);
        }
        if state.is_none() {
            seen.insert(bin);
            state = Some((bin, r.get(1)?, r.get(2)?, 0.0, 0, false));
        }
        if let Some((_, _, _, running, last, tainted)) = &mut state {
            let qty = r.get::<_, f64>(4)?;
            let source_known = r.get::<_, bool>(6)?;
            if r.get::<_, i64>(5)? != line.basis_unit_id || (qty > 0.0 && !source_known) {
                *tainted = true;
            }
            *running += qty;
            *last = r.get(3)?;
            if *running == 0.0 {
                *tainted = false;
            }
        }
    }
    Ok(seen.len() == bins.len() && state.is_some_and(verified))
}

fn known_cost(
    c: &Connection,
    item: i64,
    line: &LineSnapshot,
    picks: &[(i64, f64)],
) -> Result<Option<(i64, String, i64)>, SaleError> {
    if !verified_bins(c, item, line, picks)? {
        return Ok(None);
    }
    let latest = c.query_row(
        "SELECT pi.cost_rate_milli,pi.cost_basis FROM purchase_items pi JOIN purchases p ON p.id=pi.purchase_id
         WHERE pi.item_id=?1 AND p.status='finalized' AND p.finalized_at IS NOT NULL
           AND pi.cost_known AND pi.basis_unit_id=?2 AND pi.measure IS ?3
         ORDER BY p.finalized_at DESC,p.id DESC,pi.id DESC LIMIT 1",
        params![item,line.basis_unit_id,line.measure], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)),
    ).optional()?;
    latest
        .map(|(rate, cost_mode)| {
            let cost = crate::units::pricing::price_line(
                mode(&cost_mode)?,
                line.piece_qty,
                line.basis_qty,
                rate,
            )
            .map_err(SaleError::Input)?;
            Ok((rate, cost_mode, cost))
        })
        .transpose()
}

#[derive(Serialize)]
pub struct SalePriceEdit {
    pub id: i64,
    pub sale_id: i64,
    pub sale_item_id: i64,
    pub item_id: Option<i64>,
    pub piece_qty: f64,
    pub basis_qty: f64,
    pub measure: Option<f64>,
    pub measure_unit_label: Option<String>,
    pub before_rate_milli: Option<i64>,
    pub before_rate_basis: Option<String>,
    pub after_rate_milli: i64,
    pub after_rate_basis: String,
    pub before_total_paise: Option<i64>,
    pub after_total_paise: i64,
    pub reference_sale_item_id: Option<i64>,
    pub edited_by: i64,
    pub edited_at: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_price_edits(
    state: tauri::State<'_, AppState>,
    sale_id: i64,
) -> AppResult<Vec<SalePriceEdit>> {
    let user = require_auth("cmd_list_price_edits", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_raw(|c| -> Result<_,SaleError> {
        let mut stmt = c.prepare("WITH RECURSIVE sources(id) AS (
           SELECT ?1 UNION SELECT s.converted_from_id FROM sales s JOIN sources x ON x.id=s.id
             WHERE s.converted_from_id IS NOT NULL
        ) SELECT a.id,a.sale_id,a.sale_item_id,a.item_id,a.piece_qty,a.basis_qty,a.measure,a.measure_unit_label,
           a.before_rate_milli,a.before_rate_basis,a.after_rate_milli,a.after_rate_basis,a.before_total_paise,
           a.after_total_paise,a.reference_sale_item_id,a.edited_by,a.edited_at
        FROM sale_price_edits a JOIN sources s ON s.id=a.sale_id ORDER BY a.id")?;
        let rows = stmt.query_map([sale_id], |r| Ok(SalePriceEdit {
            id:r.get(0)?,sale_id:r.get(1)?,sale_item_id:r.get(2)?,item_id:r.get(3)?,
            piece_qty:r.get(4)?,basis_qty:r.get(5)?,measure:r.get(6)?,measure_unit_label:r.get(7)?,
            before_rate_milli:r.get(8)?,before_rate_basis:r.get(9)?,after_rate_milli:r.get(10)?,
            after_rate_basis:r.get(11)?,before_total_paise:r.get(12)?,after_total_paise:r.get(13)?,
            reference_sale_item_id:r.get(14)?,edited_by:r.get(15)?,edited_at:r.get(16)?,
        }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }).map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::purchases::{self, InwardLine, NewPurchase, ReceiptKind};
    use crate::commands::sales::{
        create_fbill, create_final_bill, create_quotation, create_sale_return, edit_fbill, get,
        get_return, CreateSaleReturnLine, CreateSaleReturnPayload, EditFbillPayload,
    };
    use crate::db::Db;
    use tauri::Manager;

    fn db() -> Db {
        let db = purchases::tests::seeded_db();
        db.with_raw(|c| {
            c.execute_batch(
                "
            INSERT INTO users(id,name,role,pin_salt,pin_verifier,pin_length,created_at,updated_at)
               VALUES (3,'Cashier','cashier',X'00',X'00',6,0,0);
            INSERT INTO customers(id,name,phone,created_at,updated_at) VALUES (1,'Named','9000000001',0,0);
            UPDATE item_groups SET retail_rate_milli=250000 WHERE id=1;
            UPDATE item_groups SET retail_rate_milli=1235 WHERE id=2;
            UPDATE locations SET is_active=1 WHERE id=2;
        ",
            )
        })
        .unwrap();
        db
    }

    fn stock(db: &Db, item: i64, bin: i64, qty: f64) {
        db.with_raw(|c| {
            insert_stock_movement(
                c,
                item,
                bin,
                qty,
                StockMovementKind::Adjustment,
                None,
                Some("count"),
                now_epoch_ms(),
                1,
            )
        })
        .unwrap();
    }

    fn line(item: i64, qty: f64, rate: Option<i64>) -> CartLine {
        CartLine {
            kind: "item".into(),
            item_id: Some(item),
            qty,
            unit_type: "pc".into(),
            explicit_rate: rate.is_some(),
            rate_basis: rate.map(|_| "per_piece".into()),
            rate_milli_paise: rate,
            ..Default::default()
        }
    }

    fn sale(lines: Vec<CartLine>, customer: Option<i64>, discount: i64, paid: i64) -> NewSale {
        NewSale {
            customer_id: customer,
            kind: "final".into(),
            date: None,
            bill_discount: discount,
            paid_amount: paid,
            payment_modes: (paid > 0)
                .then(|| PaymentSplit {
                    mode: "cash".into(),
                    amount: paid,
                })
                .into_iter()
                .collect(),
            validity_days: None,
            acknowledge_flag: false,
            lines,
        }
    }

    fn return_payload(
        sale_id: i64,
        lines: Vec<CreateSaleReturnLine>,
        amount: i64,
    ) -> CreateSaleReturnPayload {
        CreateSaleReturnPayload {
            sale_id,
            customer_id: None,
            date: None,
            reason: None,
            owner_pin: String::new(),
            lines,
            payment_modes: (amount > 0)
                .then(|| PaymentSplit {
                    mode: "cash".into(),
                    amount,
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn preview_matches_sealed_measured_sale_and_refund_after_catalogue_change() {
        let db = db();
        stock(&db, 2, 1, 64.0);
        stock(&db, 2, 2, 64.0);
        let mut catalogue_line = line(2, 2.0, None);
        catalogue_line.line_discount = 2;
        let lines = vec![catalogue_line, line(2, 1.0, Some(100_000))];
        let quoted = db
            .with_raw(|c| preview_cart(c, &lines, 7, None, false))
            .unwrap();
        assert_eq!(quoted.cart_total_paise, 170);
        assert_eq!(quoted.lines[0].snapshot.gross_paise, 79);
        assert_eq!(quoted.lines[0].snapshot.bill_discount_paise, 3);
        assert_eq!(quoted.lines[1].snapshot.gross_paise, 100);
        assert!(quoted.lines[0].unknown_cost);
        assert_eq!(
            db.with_raw(|c| c.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get::<_, i64>(0)))
                .unwrap(),
            0
        );
        let id = create_final_bill(&db, 3, sale(lines, None, 7, 170)).unwrap();
        db.with_raw(|c| {
            assert!(c
                .execute("UPDATE sales SET total=0 WHERE id=?1", [id])
                .is_err());
            c.execute(
                "UPDATE item_groups SET retail_rate_milli=999999 WHERE id=2",
                [],
            )
            .unwrap();
            c.execute("UPDATE items SET is_active=0 WHERE id=2", [])
                .unwrap();
        });
        let invoice = get(&db, id).unwrap().unwrap();
        assert_eq!(
            (invoice.status.as_str(), invoice.total),
            ("final", quoted.cart_total_paise)
        );
        for (posted, preview) in invoice.items.iter().zip(&quoted.lines) {
            assert_eq!(posted.snapshot.net_paise, preview.snapshot.net_paise);
        }
        let id1 = invoice.items[0].id;
        let unit = invoice.items[0].snapshot.basis_unit_id;
        let r = |qty, amount| CreateSaleReturnLine {
            sale_item_id: id1,
            item_id: Some(2),
            qty,
            entered_unit_id: Some(unit),
            refund_line_paise: Some(amount),
            ..Default::default()
        };
        assert!(create_sale_return(&db, 1, return_payload(id, vec![r(16.0, 0)], 0)).is_err());
        assert!(create_sale_return(&db, 1, return_payload(id, vec![r(32.0, 38)], 38)).is_err());
        let ret = create_sale_return(
            &db,
            1,
            return_payload(id, vec![r(32.0, 36), r(32.0, 38)], 74),
        )
        .unwrap();
        let doc = get_return(&db, ret).unwrap().unwrap();
        assert_eq!(
            (doc.refund_total, doc.lines[0].snapshot.rate_milli_paise),
            (74, 1235)
        );
        assert_eq!(doc.lines[0].snapshot.piece_qty, 1.0);
        let invoice = get(&db, id).unwrap().unwrap();
        assert_eq!((invoice.total, invoice.net_total_paise), (170, 96));
        let bin_qty = db
            .with_raw(|c| {
                c.query_row(
                    "SELECT qty FROM stock_balances WHERE item_id=2 AND location_id=1",
                    [],
                    |r| r.get::<_, f64>(0),
                )
            })
            .unwrap();
        assert_eq!(bin_qty, 64.0);
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 3,
            name: "Cashier".into(),
            role: "cashier".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let loaded = crate::commands::sales::cmd_get_sale(app.state::<AppState>(), id)
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                loaded.items[0].sku_code.as_deref(),
                loaded.items[0].snapshot.measure,
                loaded.items[0].snapshot.basis_qty
            ),
            (Some("SKU-2"), Some(32.0), 64.0)
        );
    }

    #[test]
    fn missing_rate_and_zero_are_explicit_and_provisional_audits_keep_identity() {
        let db = db();
        db.with_raw(|c| c.execute("UPDATE items SET is_unpriced=1 WHERE id=1", []))
            .unwrap();
        assert!(db
            .with_raw(|c| preview_cart(c, &[line(1, 1.0, None)], 0, None, false))
            .is_err());
        assert!(db
            .with_raw(|c| preview_cart(c, &[line(1, 1.0, Some(0))], 0, None, false))
            .is_err());
        assert_eq!(
            db.with_raw(|c| preview_cart(c, &[line(1, 1.0, Some(0))], 0, None, true))
                .unwrap()
                .cart_total_paise,
            0
        );
        let mut new = sale(vec![line(1, 1.0, Some(101_000))], None, 0, 101);
        new.kind = "fbill".into();
        let id = create_fbill(&db, 3, new).unwrap();
        let line_id = get(&db, id).unwrap().unwrap().items[0].id;
        let mut next = line(1, 1.0, Some(102_000));
        next.sale_item_id = Some(line_id);
        let edit = EditFbillPayload {
            sale_id: id,
            lines: vec![next],
            bill_discount: 0,
            customer_id: None,
            paid_amount: 102,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 102,
            }],
        };
        edit_fbill(&db, 3, edit).unwrap();
        let row = db.with_raw(|c| {
            let mut stmt = c
                .prepare(
                    "SELECT before_rate_milli,after_rate_milli,edited_by
                 FROM sale_price_edits WHERE sale_item_id=?1 ORDER BY id",
                )
                .unwrap();
            stmt.query_map([line_id], |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
        });
        assert_eq!(row, vec![(None, 101_000, 3), (Some(101_000), 102_000, 3)]);
        assert_eq!(get(&db, id).unwrap().unwrap().items[0].id, line_id);
    }

    #[test]
    fn customer_reference_keeps_latest_piece_rate_even_on_a_catalogue_tie() {
        let db = db();
        stock(&db, 1, 1, 20.0);
        let mut first = line(1, 3.0, Some(300_000));
        first.line_discount = 120;
        let original = create_final_bill(&db, 3, sale(vec![first], Some(1), 80, 700)).unwrap();
        let prev = get(&db, original).unwrap().unwrap().items[0].id;
        let mut quote = sale(vec![line(1, 1.0, Some(900_000))], Some(1), 0, 0);
        quote.kind = "quotation".into();
        create_quotation(&db, 3, quote).unwrap();
        create_sale_return(
            &db,
            1,
            return_payload(
                original,
                vec![CreateSaleReturnLine {
                    sale_item_id: prev,
                    qty: 1.0,
                    refund_line_paise: Some(100),
                    ..Default::default()
                }],
                100,
            ),
        )
        .unwrap();
        let lines = [line(1, 1.0, None)];
        let preview = db
            .with_raw(|c| preview_cart(c, &lines, 9, Some(1), false))
            .unwrap();
        assert_eq!(preview.cart_total_paise, 291);
        assert_eq!(preview.lines[0].snapshot.rate_basis, "per_piece");
        let id = create_final_bill(&db, 3, sale(lines.to_vec(), Some(1), 9, 291)).unwrap();
        let audit = db
            .with_raw(|c| {
                c.query_row(
                    "SELECT reference_sale_item_id,before_rate_milli,after_rate_milli
            FROM sale_price_edits WHERE sale_id=?1",
                    [id],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    },
                )
            })
            .unwrap();
        assert_eq!(audit, (prev, 250_000, 300_000));
        db.with_raw(|c| {
            c.execute(
                "UPDATE item_groups SET retail_rate_milli=300000 WHERE id=1",
                [],
            )
        })
        .unwrap();
        let tie = db
            .with_raw(|c| preview_cart(c, &lines, 0, Some(1), false))
            .unwrap();
        assert_eq!(tie.lines[0].snapshot.rate_source, "counter_edit");
        assert_eq!(tie.lines[0].snapshot.rate_basis, "per_piece");
        let catalogue = db
            .with_raw(|c| preview_cart(c, &lines, 0, None, false))
            .unwrap();
        assert_eq!(catalogue.lines[0].snapshot.rate_basis, "per_basis");
        assert_eq!(tie.cart_total_paise, catalogue.cart_total_paise);
    }

    #[test]
    fn cost_verification_preserves_zero_resets_fractional_replay_and_cache_checks() {
        let db = db();
        let cost = || {
            db.with_raw(|c| {
                let preview = preview_cart(c, &[line(1, 1.0, None)], 0, None, false).unwrap();
                known_cost(c, 1, &preview.lines[0].snapshot, &[(1, 1.0)]).unwrap()
            })
        };
        purchases::tests::priced_paint(&db, 1, 40, Some("first"), &today());
        let expected = Some((40_000, "per_basis".to_string(), 40));
        assert_eq!(cost(), expected);
        stock(&db, 1, 1, 1.0);
        assert_eq!(cost(), None);
        stock(&db, 1, 1, -2.0);
        purchases::tests::priced_paint(&db, 1, 40, Some("next"), &today());
        assert_eq!(cost(), expected);
        stock(&db, 1, 1, -0.1);
        stock(&db, 1, 1, -0.2);
        assert_eq!(cost(), expected);
        db.with_raw(|c| c.execute("UPDATE stock_balances SET last_movement_id=NULL", []))
            .unwrap();
        assert_eq!(cost(), None);
    }

    #[test]
    fn split_bin_sale_keeps_unknown_cost_when_one_source_is_unpriced() {
        let db = db();
        purchases::tests::priced_paint(&db, 1, 40, Some("priced"), &today());
        let pc = db
            .with_raw(|c| {
                c.query_row("SELECT id FROM units WHERE code='pc'", [], |r| {
                    r.get::<_, i64>(0)
                })
            })
            .unwrap();
        let pending = purchases::create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: Some(1),
                location_id: 2,
                receipt_kind: ReceiptKind::Purchase,
                date: None,
                notes: None,
                bill_number: Some("pending".into()),
                vendor_preference: None,
                lines: vec![InwardLine {
                    item_id: 1,
                    qty: 2.0,
                    entered_unit_id: pc,
                    dimensions: None,
                }],
            },
        )
        .unwrap();
        let lines = vec![line(1, 3.0, None)];
        assert!(
            db.with_raw(|c| preview_cart(c, &lines, 0, None, false))
                .unwrap()
                .lines[0]
                .unknown_cost
        );
        let id = create_final_bill(&db, 3, sale(lines, None, 0, 750)).unwrap();
        let receipt = purchases::get(&db, pending.id).unwrap().unwrap();
        let req=serde_json::from_value(serde_json::json!({"purchase_id":pending.id,"lines":[{
            "line_id":receipt.items[0].id,"entered_qty":2.0,"cost":{"rate_milli":90_000,"rate_basis":"per_basis"}
        }]})).unwrap();
        purchases::complete_inward(&db, 1, req).unwrap();
        assert_eq!(
            db.with_raw(|c| c.query_row(
                "SELECT cost_known,cost_total_paise FROM sale_items WHERE sale_id=?1",
                [id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
            ))
            .unwrap(),
            (0, None)
        );
    }
}
