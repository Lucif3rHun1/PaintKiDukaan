//! Day-close commands (end-of-day cash reconciliation).
//!
//! One shop drawer (Q18): every close is a shop-level row tagged with the
//! active location and `user_id IS NULL`. Per-cashier rows are from older
//! builds. Any unreopened row closes the shop day, regardless of location.
//!
//! The `closing_cash_paise` formula is:
//!
//! ```text
//!     closing = opening_cash
//!             + cash_sales
//!             + cash_in
//!             - cash_out
//! ```
//!
//! `variance_paise = actual_cash_paise - closing_cash_paise`.
//!
//! Backup gate (E48 / §7.6): when `settings.last_backup_unix_ms` is NULL or older
//! than 24h, the frontend must prompt the operator to "Back up & close | Skip
//! once | Cancel close". The backend returns a `BackupGate` decision the frontend
//! renders; the actual save accepts `backup_decision` but no longer stores it.

use chrono::{Local, NaiveDate, NaiveTime, Utc};
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::commands::auth::{AppState, Continuity};
use crate::commands::idempotency;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;

// -----------------------------------------------------------------------------
// Public types.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct DayClose {
    pub id: i64,
    pub day: String,
    pub location_id: i64,
    /// `None` marks a shop-level close (single-cashier mode). Some
    /// `user_id` marks a per-cashier close (multi-cashier mode).
    pub user_id: Option<i64>,
    pub opening_cash_paise: i64,
    pub cash_sales_paise: i64,
    pub card_sales_paise: i64,
    pub upi_sales_paise: i64,
    pub expenses_paise: i64,
    pub cash_in_paise: i64,
    pub cash_out_paise: i64,
    pub closing_cash_paise: i64,
    pub actual_cash_paise: i64,
    pub variance_paise: i64,
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CashSalesSummary {
    pub date: String,
    /// Net cash into the drawer: the three parts below.
    pub cash_sales_paise: i64,
    pub cash_from_sales_paise: i64,
    pub khata_cash_paise: i64,
    pub cash_refunds_paise: i64,
    pub card_sales_paise: i64,
    pub upi_sales_paise: i64,
    pub non_cash_sales_paise: i64,
    pub total_sales_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupGate {
    pub needs_prompt: bool,
    pub age_hours: Option<f64>,
    pub reason: String,
    pub last_backup_unix_ms: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NewDayClose {
    pub date: Option<String>,
    pub opening_cash: i64,
    pub cash_in: i64,
    pub cash_out: i64,
    pub counted_cash: i64,
    pub notes: Option<String>,
    pub backup_decision: String, // "back_up" | "skip" | "fresh"
    /// Typed BACKUP phrase sealing the pre-close archive. `None`/missing
    /// means the UI did not supply one: `back_up` then refuses with a stable
    /// credential-needed error (never silently skips, never DEK-fallbacks).
    /// `skip`/`fresh` ignore it. Added for the v2 contract; `#[serde(default)]`
    /// keeps older payloads decoding while the UI catches up.
    #[serde(default, skip_serializing)]
    pub backup_passphrase: Option<String>,
}

// -----------------------------------------------------------------------------
// Errors.
// -----------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum DayCloseError {
    #[error("opening_cash must be >= 0")]
    BadOpening,
    #[error("cash_in/cash_out must be >= 0")]
    BadDelta,
    #[error("counted_cash must be >= 0")]
    BadCounted,
    #[error("invalid backup_decision: {0} (expected 'back_up' | 'skip' | 'fresh')")]
    BadBackupDecision(String),
    #[error("day close already exists for user on {date} — owner override required")]
    AlreadyClosed { date: String },
    #[error("date must be a valid YYYY-MM-DD")]
    BadDate,
    #[error("cannot close {date}: the day is in the future")]
    FutureDate { date: String },
    #[error("a reason is required to reopen a day")]
    MissingReason,
    #[error("db error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

impl From<DayCloseError> for AppError {
    fn from(error: DayCloseError) -> Self {
        match error {
            DayCloseError::BadOpening => AppError::Validation("Bad opening balance".into()),
            DayCloseError::BadDelta => AppError::Validation("Bad cash delta".into()),
            DayCloseError::BadCounted => AppError::Validation("Bad counted cash".into()),
            DayCloseError::BadBackupDecision(s) => {
                AppError::Validation(format!("Bad backup decision: {s}"))
            }
            DayCloseError::AlreadyClosed { date } => {
                AppError::Conflict(format!("Day {date} already closed"))
            }
            DayCloseError::BadDate => AppError::Validation(error.to_string()),
            DayCloseError::FutureDate { date } => {
                AppError::Validation(format!("Cannot close {date} — the day is in the future"))
            }
            DayCloseError::MissingReason => {
                AppError::Validation("Give a reason for reopening the day".into())
            }
            // A shop with no active location cannot close a day. The raw
            // "Query returned no rows" must never reach the operator.
            DayCloseError::Db(rusqlite::Error::QueryReturnedNoRows) => {
                AppError::Validation("No active location".into())
            }
            DayCloseError::Db(error) => AppError::Db(error),
            DayCloseError::Other(error) => AppError::Internal(error.to_string()),
        }
    }
}

// -----------------------------------------------------------------------------
// Pure helpers.
// -----------------------------------------------------------------------------

pub fn closing_cash(opening: i64, cash_sales: i64, cash_in: i64, cash_out: i64) -> i64 {
    opening
        .saturating_add(cash_sales)
        .saturating_add(cash_in)
        .saturating_sub(cash_out)
}

/// Variance within this threshold (₹5) is considered normal cash handling noise.
pub fn variance(actual: i64, closing: i64) -> i64 {
    actual - closing
}

/// Resolve the day to close, defaulting to today. A mistyped forward date
/// writes a phantom close that permanently blocks that day's real close and
/// poisons the carry-forward, so reject it here rather than at either caller.
fn resolve_day(date: Option<&str>) -> Result<String, DayCloseError> {
    let today = today();
    let day = date.unwrap_or(&today);
    parse_day(day)?;
    // 'YYYY-MM-DD' sorts lexicographically, so a plain string compare is right.
    if day > today.as_str() {
        return Err(DayCloseError::FutureDate { date: day.into() });
    }
    Ok(day.into())
}

fn parse_day(day: &str) -> Result<NaiveDate, DayCloseError> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .ok()
        .filter(|parsed| day.len() == 10 && parsed.format("%Y-%m-%d").to_string() == day)
        .ok_or(DayCloseError::BadDate)
}

/// Every request-level check that needs no database: the money fields, the
/// backup decision and the day to close. Shared by the pre-flight check and
/// the save so both refuse exactly the same requests with the same errors.
fn validate_request(req: &NewDayClose) -> Result<String, DayCloseError> {
    if req.opening_cash < 0 {
        return Err(DayCloseError::BadOpening);
    }
    if req.cash_in < 0 || req.cash_out < 0 {
        return Err(DayCloseError::BadDelta);
    }
    if req.counted_cash < 0 {
        return Err(DayCloseError::BadCounted);
    }
    if !matches!(req.backup_decision.as_str(), "back_up" | "skip" | "fresh") {
        return Err(DayCloseError::BadBackupDecision(
            req.backup_decision.clone(),
        ));
    }
    resolve_day(req.date.as_deref())
}

fn closed_exists(c: &rusqlite::Connection, day: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM day_close WHERE day = ?1 AND reopened_at IS NULL)",
        [day],
        |r| r.get(0),
    )
}

/// Check the event day, not the source bill day, inside the posting transaction.
pub(crate) fn ensure_posting_day_open(c: &rusqlite::Connection, day: &str) -> AppResult<()> {
    parse_day(day)?;
    if closed_exists(c, day).map_err(|_| {
        AppError::Internal("Could not check whether the posting day is closed".into())
    })? {
        return Err(AppError::Conflict(format!(
            "Day {day} is closed. An owner must reopen it with a reason before posting."
        )));
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Reads / gate / save.
// -----------------------------------------------------------------------------

/// Sum the day's takings across every user from the normalized `sale_payments`
/// table. One drawer (Q18): the shop close counts the owner's and every
/// cashier's takings. Only cash, card and upi modes have day-close columns.
pub fn cash_sales_all_users_for(db: &Db, date: &str) -> Result<CashSalesSummary, DayCloseError> {
    db.with_conn(|c| cash_sales_in(c, date))
}

fn cash_sales_in(c: &rusqlite::Connection, date: &str) -> Result<CashSalesSummary, DayCloseError> {
    let day = parse_day(date)?;
    let mut stmt = c.prepare(
        "SELECT sp.mode, sp.amount_paise
         FROM sale_payments sp
         JOIN sales s ON s.id = sp.sale_id
         WHERE s.date = ?1
           AND s.status = 'final'",
    )?;
    let rows = stmt.query_map(params![date], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    let mut cash: i64 = 0;
    let mut card: i64 = 0;
    let mut upi: i64 = 0;
    let mut other: i64 = 0;
    for row in rows {
        let (mode, amount) = row?;
        match mode.as_str() {
            "cash" => cash = cash.saturating_add(amount),
            "card" => card = card.saturating_add(amount),
            "upi" => upi = upi.saturating_add(amount),
            _ => other = other.saturating_add(amount),
        }
    }
    // Khata settlements are physical cash into the same drawer and write no
    // sale_payments row of their own, so without this every day a credit
    // customer pays arrears reports a phantom surplus. `created_at` is
    // within the payment date's local day (customer_ledger.rs).
    // Bound candidates in UTC, then compare local dates. Even a skipped or
    // repeated local midnight cannot assign a payment to the wrong close.
    const DAY_MS: i64 = 86_400_000;
    let utc_midnight = day.and_time(NaiveTime::MIN).and_utc().timestamp_millis();
    let mut stmt = c.prepare(
        "SELECT created_at, amount_paise
         FROM customer_payments
         WHERE mode = 'cash'
           AND created_at >= ?1
           AND created_at < ?2",
    )?;
    let rows = stmt.query_map(
        params![utc_midnight - DAY_MS, utc_midnight + 2 * DAY_MS],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let mut credit_settlements = 0i64;
    for row in rows {
        let (timestamp, amount) = row?;
        if chrono::DateTime::from_timestamp_millis(timestamp)
            .is_some_and(|ts| ts.with_timezone(&Local).date_naive() == day)
        {
            credit_settlements = credit_settlements.saturating_add(amount);
        }
    }
    let cash_from_sales = cash;
    let cash = cash.saturating_add(credit_settlements);
    // B6: cash handed back over the counter leaves the same drawer. Without
    // this every day with a cash return reports a false cashier shortage.
    let mut refunds = c.prepare(
        "SELECT srp.mode,SUM(srp.amount_paise) FROM sale_return_payments srp
         JOIN sale_returns sr ON sr.id=srp.sale_return_id JOIN sales s ON s.id=sr.sale_id
         WHERE sr.date=?1 AND s.status='final' AND srp.mode<>'balance' GROUP BY srp.mode",
    )?;
    let mut rows = refunds.query([date])?;
    let mut cash_refunds = 0_i64;
    while let Some(r) = rows.next()? {
        let amount = r.get(1)?;
        match r.get::<_, String>(0)?.as_str() {
            "cash" => cash_refunds = amount,
            "card" => card = card.saturating_sub(amount),
            "upi" => upi = upi.saturating_sub(amount),
            _ => other = other.saturating_sub(amount),
        }
    }
    let cash = cash.saturating_sub(cash_refunds);
    let total = cash
        .saturating_add(card)
        .saturating_add(upi)
        .saturating_add(other);
    Ok(CashSalesSummary {
        date: date.into(),
        cash_sales_paise: cash,
        cash_from_sales_paise: cash_from_sales,
        khata_cash_paise: credit_settlements,
        cash_refunds_paise: cash_refunds,
        card_sales_paise: card,
        upi_sales_paise: upi,
        non_cash_sales_paise: total.saturating_sub(cash),
        total_sales_paise: total,
    })
}

/// Carry-forward for the shop drawer: the counted cash of the latest prior close.
pub fn last_opening_shop(db: &Db, day: &str) -> Result<i64, DayCloseError> {
    db.with_conn(|c| -> Result<i64, DayCloseError> {
        let v: Option<i64> = c
            .query_row(
                // Not filtered on `user_id IS NULL`: shops that ran cashier
                // mode (or any build before B7) wrote openings keyed to a real
                // user, and filtering them out would silently carry ?0 forward.
                // Summing the latest prior close day is correct for both — one
                // NULL row in shop mode, one row per cashier otherwise.
                // `reopened_at IS NULL` on both halves: a superseded row is
                // not the day's close any more, and summing it alongside the
                // re-close would carry double the drawer forward.
                "SELECT COALESCE(SUM(actual_cash_paise), 0) FROM day_close
                 WHERE reopened_at IS NULL
                   AND day = (SELECT MAX(day) FROM day_close
                               WHERE day < ?1 AND reopened_at IS NULL)",
                params![day],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v.unwrap_or(0))
    })
}

/// Check the backup gate (E48). Returns gate info so the UI can render the
/// "Back up & close | Skip once | Cancel close" prompt (E49).
pub fn backup_gate_check(db: &Db, now_epoch_ms: i64) -> Result<BackupGate, DayCloseError> {
    db.with_conn(|c| -> Result<BackupGate, DayCloseError> {
        let v: Option<Option<i64>> = c
            .query_row(
                "SELECT last_backup_unix_ms FROM settings WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let last = v.flatten();
        let age = match last {
            Some(ms) => {
                let ms_diff = now_epoch_ms - ms;
                Some((ms_diff as f64) / (3600.0 * 1000.0))
            }
            None => None,
        };
        let needs_prompt = match age {
            None => true,
            Some(h) if h >= 24.0 => true,
            Some(_) => false,
        };
        let reason = match age {
            None => "never".into(),
            Some(h) if h >= 24.0 => format!("stale_{}h", h.round()),
            Some(h) => format!("fresh_{}h", h.round()),
        };
        Ok(BackupGate {
            needs_prompt,
            age_hours: age,
            reason,
            last_backup_unix_ms: last,
        })
    })
}

pub fn list(db: &Db, limit: i64) -> Result<Vec<DayClose>, DayCloseError> {
    db.with_conn(|c| -> Result<Vec<DayClose>, DayCloseError> {
        let limit = limit.clamp(1, 365);
        let mut stmt = c.prepare(
            "SELECT id, day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                    card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                    actual_cash_paise, variance_paise, note, created_at, updated_at,
                    cash_in_paise, cash_out_paise
             FROM day_close WHERE reopened_at IS NULL
             ORDER BY day DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], row_to_day_close)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    })
}

pub fn get(db: &Db, id: i64) -> Result<Option<DayClose>, DayCloseError> {
    db.with_conn(|c| -> Result<Option<DayClose>, DayCloseError> {
        let r = c
            .query_row(
                "SELECT id, day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                        card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                        actual_cash_paise, variance_paise, note, created_at, updated_at,
                        cash_in_paise, cash_out_paise
                 FROM day_close WHERE id = ?1",
                params![id],
                row_to_day_close,
            )
            .optional()?;
        Ok(r)
    })
}

/// Owner-override re-open of a day_close row (E52: owner can re-open a day).
///
/// Supersedes the row rather than deleting it (M-INLINE-042): `reopened_at` /
/// `reopened_by` are stamped and the figures stay on disk, so the counted cash
/// and the variance that justified the re-open survive it. Every "is this day
/// closed?" query — and both partial unique indexes — skip stamped rows, so the
/// day reads as open and can be closed again. The audit-log line stays: it is
/// the record of *who* re-opened and what the row said at that moment.
///
/// Already-reopened rows are not re-stamped (`reopened_at IS NULL` guard), so a
/// double call returns `false` instead of overwriting the first actor.
pub fn admin_reopen(
    db: &Db,
    id: i64,
    actor_user_id: i64,
    reason: &str,
) -> Result<bool, DayCloseError> {
    let reason = reason.trim();
    let row = db.with_conn_immediate(|c| reopen_in(c, id, actor_user_id, reason))?;
    if let Some(r) = &row {
        audit_reopen(r, actor_user_id, reason);
    }
    Ok(row.is_some())
}

fn reopen_in(
    c: &rusqlite::Connection,
    id: i64,
    actor_user_id: i64,
    reason: &str,
) -> Result<Option<DayClose>, DayCloseError> {
    if reason.is_empty() {
        return Err(DayCloseError::MissingReason);
    }
    Ok(c.query_row(
        "UPDATE day_close SET reopened_at = ?2, reopened_by = ?3, updated_at = ?2
         WHERE id = ?1 AND reopened_at IS NULL
         RETURNING id, day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                   card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                   actual_cash_paise, variance_paise, note, created_at, updated_at,
                   cash_in_paise, cash_out_paise",
        params![id, now_ms(), actor_user_id],
        row_to_day_close,
    )
    .optional()?)
}

fn audit_reopen(r: &DayClose, actor_user_id: i64, reason: &str) {
    let id = r.id;
    crate::obs::audit_event(
        "AUDIT",
        &format!(
            "[day_close] reopen id={id} actor={actor_user_id} day={} user_id={:?} \
             opening={} cash_sales={} cash_in={} cash_out={} closing={} counted={} \
             variance={} reason={reason:?}",
            r.day,
            r.user_id,
            r.opening_cash_paise,
            r.cash_sales_paise,
            r.cash_in_paise,
            r.cash_out_paise,
            r.closing_cash_paise,
            r.actual_cash_paise,
            r.variance_paise
        ),
    );
}

/// Shop-level close: inserts a row with `user_id = NULL`, enforcing
/// uniqueness on `(day, location_id)` via the partial unique index
/// `day_close_shop_uniq`.
pub fn trigger_day_close_shop(db: &Db, req: NewDayClose) -> Result<i64, DayCloseError> {
    let day = validate_request(&req)?;
    db.with_conn_immediate(|c| close_in(c, &req, day))
}

fn close_in(
    c: &rusqlite::Connection,
    req: &NewDayClose,
    day: String,
) -> Result<i64, DayCloseError> {
    // B7: one shop, one drawer. The old code seeded off the lowest-id active
    // cashier and filtered sales to that user, so the owner's (or a second
    // cashier's) cash sat in the drawer but never in `cash_sales_paise` — and
    // an owner-only shop hard-failed with "no active cashier" and could never
    // close a day. Both go away by not naming a user at all.

    // Taken literally: ₹0 is a real opening. The carry-forward is only the
    // form's prefill (`last_opening_shop`), never substituted here.
    let opening = req.opening_cash;
    let location_id = open_day_location(c, &day)?;
    // Snapshot and close together: a posting either precedes this snapshot or sees the close.
    let summary = cash_sales_in(c, &day)?;
    let closing = closing_cash(opening, summary.cash_sales_paise, req.cash_in, req.cash_out);
    let var = variance(req.counted_cash, closing);
    let now = now_ms();
    let id: i64 = c.query_row(
        "INSERT INTO day_close
            (day, location_id, user_id, opening_cash_paise, cash_sales_paise, card_sales_paise,
             upi_sales_paise, expenses_paise, closing_cash_paise, actual_cash_paise,
             variance_paise, note, created_at, updated_at,
             cash_in_paise, cash_out_paise)
         VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?13, ?14)
         RETURNING id",
        params![
            day,
            location_id,
            opening,
            summary.cash_sales_paise,
            summary.card_sales_paise,
            summary.upi_sales_paise,
            0i64, // expenses_paise: dead, bound only because the column is NOT NULL
            closing,
            req.counted_cash,
            var,
            req.notes,
            now,
            req.cash_in,
            req.cash_out,
        ],
        |r| r.get(0),
    )?;
    Ok(id)
}

/// Reject existing closes both before sealing a backup and at commit.
fn open_day_location(c: &rusqlite::Connection, day: &str) -> Result<i64, DayCloseError> {
    if closed_exists(c, day)? {
        return Err(DayCloseError::AlreadyClosed { date: day.into() });
    }
    active_location(c)
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}
fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// The shop's active location. A shop with no active location cannot close
/// a day: the raw "Query returned no rows" must never reach the operator
/// (the `From<DayCloseError>` mapping turns it into a plain reason).
fn active_location(c: &rusqlite::Connection) -> Result<i64, DayCloseError> {
    c.query_row(
        "SELECT id FROM locations WHERE is_active = 1 ORDER BY id LIMIT 1",
        [],
        |r| r.get(0),
    )
    .map_err(DayCloseError::from)
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_cash_sales_for(
    state: tauri::State<'_, AppState>,
    date: String,
) -> AppResult<CashSalesSummary> {
    ipc_auth::authorize_err("cmd_cash_sales_for", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(cash_sales_all_users_for(db, &date)?)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_last_opening_for(state: tauri::State<'_, AppState>, date: String) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_last_opening_for", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(last_opening_shop(db, &date)?)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_backup_gate_check(
    state: tauri::State<'_, AppState>,
    now_epoch_ms: Option<i64>,
) -> AppResult<BackupGate> {
    ipc_auth::authorize_err("cmd_backup_gate_check", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let now = now_epoch_ms.unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
    Ok(backup_gate_check(db, now)?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cmd_trigger_day_close(
    state: tauri::State<'_, AppState>,
    req: NewDayClose,
    request_id: String,
) -> AppResult<i64> {
    let generation = state.session_generation();
    close_shop_day(state.inner(), req, generation, &request_id).await
}

fn day_write_session(
    state: &AppState,
    generation: u64,
) -> AppResult<parking_lot::MutexGuard<'_, Continuity>> {
    let guard = state.auth_before_replacement()?;
    if state.session_generation() != generation {
        return Err(AppError::Unauthorized("owner session changed".into()));
    }
    Ok(guard)
}

async fn close_shop_day(
    state: &AppState,
    mut req: NewDayClose,
    generation: u64,
    request_id: &str,
) -> AppResult<i64> {
    const COMMAND: &str = "cmd_trigger_day_close";
    static CLOSE_BACKUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let phrase = req.backup_passphrase.take().map(zeroize::Zeroizing::new);
    let actor_id = crate::session::require_auth(COMMAND, state)?.id;
    let backup = req.backup_decision == "back_up";
    // Keep the checked date if a request without a date crosses midnight during backup.
    // Fingerprint the original request, not the server-resolved date.
    let (date, source_file, _permit) = if backup {
        let _continuity = day_write_session(state, generation)?;
        let guard = state
            .db
            .lock()
            .map_err(|_| AppError::Internal("lock poisoned".into()))?;
        let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
        if let Some(id) =
            db.with_raw(|c| idempotency::lookup::<i64>(c, request_id, actor_id, COMMAND, &req))?
        {
            return Ok(id);
        }
        let date = validate_request(&req)?;
        db.with_conn(|c| open_day_location(c, &date))?;
        // The shared backup permit ends before the close commits. Cover that gap too.
        let permit = CLOSE_BACKUP
            .try_lock()
            .map_err(|_| AppError::Conflict("A day close backup is already running".into()))?;
        (Some(date), db.file_identity(), Some(permit))
    } else {
        (None, None, None)
    };

    // The pre-close backup seals a portable PKB2 archive via the shared
    // creation core — same owner-session witness gate as manual/scheduled
    // jobs, same single permit, no db mutex awaited. NEVER silently skips
    // and never falls back to a machine-bound key: without the typed phrase
    // the close refuses with a stable credential-needed error. `skip` and
    // `fresh` stay explicit operator decisions and are preserved as-is.
    if backup {
        #[cfg(test)]
        BACKUP_BRANCH_ENTRIES.with(|entries| entries.set(entries.get() + 1));
        let phrase = phrase.filter(|p| !p.is_empty()).ok_or_else(|| {
            AppError::Validation("backup phrase required — enter it or choose Skip".into())
        })?;
        crate::backup_v2::validate_passphrase(&phrase).map_err(|_| {
            AppError::Validation("backup phrase must be at least 12 characters".into())
        })?;
        let witness = crate::commands::backup::OwnerWitness { user_id: actor_id };
        crate::commands::backup::create_using_authorized_owner(state, phrase, witness, generation)
            .await
            .map_err(AppError::Internal)?;
    }

    let continuity = day_write_session(state, generation)?;
    if backup && crate::commands::auth::real_owner_id(state, &continuity, generation)? != actor_id {
        return Err(AppError::Unauthorized(
            "owner session changed during backup".into(),
        ));
    }
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    if backup && (source_file.is_none() || db.file_identity() != source_file) {
        return Err(AppError::Unauthorized(
            "owner session changed during backup".into(),
        ));
    }
    db.with_conn_immediate(|c| {
        idempotency::run(c, request_id, actor_id, COMMAND, &req, || {
            let day = match date {
                Some(day) => day,
                None => validate_request(&req)?,
            };
            Ok(close_in(c, &req, day)?)
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_day_close(
    state: tauri::State<'_, AppState>,
    limit: Option<i64>,
) -> AppResult<Vec<DayClose>> {
    ipc_auth::authorize_err("cmd_list_day_close", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(list(db, limit.unwrap_or(60))?)
}

const DAY_CLOSE_SORT_WHITELIST: &[&str] =
    &["day", "created_at", "closing_cash_paise", "variance_paise"];

fn row_to_day_close(r: &rusqlite::Row<'_>) -> rusqlite::Result<DayClose> {
    Ok(DayClose {
        id: r.get(0)?,
        day: r.get(1)?,
        location_id: r.get(2)?,
        user_id: r.get::<_, Option<i64>>(3)?,
        opening_cash_paise: r.get(4)?,
        cash_sales_paise: r.get(5)?,
        card_sales_paise: r.get(6)?,
        upi_sales_paise: r.get(7)?,
        expenses_paise: r.get(8)?,
        closing_cash_paise: r.get(9)?,
        // Nullable columns: a legacy row without a count reads as 0, not an error.
        actual_cash_paise: r.get::<_, Option<i64>>(10)?.unwrap_or(0),
        variance_paise: r.get::<_, Option<i64>>(11)?.unwrap_or(0),
        note: r.get(12)?,
        created_at: r.get::<_, i64>(13)?,
        updated_at: r.get::<_, i64>(14)?,
        cash_in_paise: r.get(15)?,
        cash_out_paise: r.get(16)?,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_day_close_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<DayClose>> {
    ipc_auth::authorize_err("cmd_list_day_close_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_paged(db, &query)
}

fn list_paged(db: &Db, query: &ListQuery) -> AppResult<ListPage<DayClose>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field = sanitize_sort(query.sort_field.as_deref(), DAY_CLOSE_SORT_WHITELIST, "day");
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    db.with_raw(|c| {
        let mut wheres: Vec<&str> = vec!["reopened_at IS NULL"];
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(q) = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            let like = format!("%{q}%");
            wheres.push("(note LIKE ? OR day LIKE ?)");
            params.push(Box::new(like.clone()));
            params.push(Box::new(like));
        }
        if let Some(day) = query.filters.get("day").and_then(|v| v.as_str()) {
            wheres.push("day = ?");
            params.push(Box::new(day.to_string()));
        }

        let order_by = format!(
            " ORDER BY {} COLLATE NOCASE {}, id {} LIMIT ? OFFSET ?",
            sort_field, sort_dir, sort_dir
        );
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let base_select = "SELECT id, day, location_id, user_id, opening_cash_paise, \
                           cash_sales_paise, card_sales_paise, upi_sales_paise, expenses_paise, \
                           closing_cash_paise, actual_cash_paise, variance_paise, note, \
                           created_at, updated_at, cash_in_paise, cash_out_paise \
                           FROM day_close";
        let count_select = "SELECT COUNT(*) FROM day_close";

        let (rows, total) = paged_query(
            c,
            base_select,
            count_select,
            &wheres,
            &order_by,
            &params,
            row_to_day_close,
        )?;
        Ok(ListPage { rows, total })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_day_close(
    state: tauri::State<'_, AppState>,
    id: i64,
) -> AppResult<Option<DayClose>> {
    ipc_auth::authorize_err("cmd_get_day_close", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(get(db, id)?)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_admin_reopen_day(
    state: tauri::State<'_, AppState>,
    id: i64,
    reason: String,
    request_id: String,
) -> AppResult<bool> {
    const COMMAND: &str = "cmd_admin_reopen_day";
    let generation = state.session_generation();
    let actor_id = crate::session::require_auth(COMMAND, state.inner())?.id;
    let _continuity = day_write_session(state.inner(), generation)?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let reason = reason.trim();
    let mut reopened = None;
    let result = db.with_conn_immediate(|c| -> AppResult<bool> {
        idempotency::run(c, &request_id, actor_id, COMMAND, &(id, reason), || {
            reopened = reopen_in(c, id, actor_id, reason)?;
            Ok(reopened.is_some())
        })
    })?;
    // Only a newly committed reopen has a row to audit, never a replay.
    if let Some(r) = &reopened {
        audit_reopen(r, actor_id, reason);
    }
    Ok(result)
}

#[cfg(test)]
std::thread_local! {
    static BACKUP_BRANCH_ENTRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// -----------------------------------------------------------------------------
// Unit tests.
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::auth::User;
    use crate::commands::sales::{self, date_to_ms, CartLine, NewSale, PaymentSplit};

    fn seed_basic(db: &Db) -> i64 {
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
                 VALUES ('Owner','owner',X'00',X'00',6,0,0)",
                [],
            )?;
            c.execute_batch("INSERT INTO item_groups(name,stock_unit_id,sell_unit_id,price_basis,created_at,updated_at)
                SELECT 'Red',id,id,'per_unit',0,0 FROM units WHERE code='pc';
                INSERT INTO items(group_id,sku_code,barcode,variation_label,combination_key,retail_price_paise,cost_paise,created_at,updated_at)
                VALUES (1,'TEST-001','1234567890','','[]',10000,5000,0,0);")?;
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Main',NULL,1,1,0,0)",
                [],
            )?;
            // Sales deduct stock; without a balance every sale fails InsufficientStock.
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (1, 1, 100, NULL, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        1
    }

    #[test]
    fn closing_cash_formula() {
        // E47: opening 500 + cash_sales 1200 + cash_in 100 - cash_out 200 = 1600.
        assert_eq!(closing_cash(500, 1200, 100, 200), 1600);
    }

    #[test]
    fn variance_signs() {
        // E50: counted < expected = negative variance (shortage).
        assert_eq!(variance(1500, 1600), -100);
        // E51: counted > expected = positive variance (overage).
        assert_eq!(variance(1700, 1600), 100);
        // Exact match.
        assert_eq!(variance(1600, 1600), 0);
    }

    #[test]
    fn backup_gate_never_backed_up() {
        let db = crate::db::Db::open_in_memory().expect("mem db");

        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT OR REPLACE INTO settings (id, shop_name, last_backup_unix_ms, created_at, updated_at) VALUES (1, 'Test', NULL, 0, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        let gate = backup_gate_check(&db, chrono::Utc::now().timestamp_millis()).expect("gate");
        assert!(gate.needs_prompt);
        assert!(gate.last_backup_unix_ms.is_none());
        assert_eq!(gate.reason, "never");
    }

    #[test]
    fn backup_gate_stale_over_24h() {
        let db = crate::db::Db::open_in_memory().expect("mem db");

        let now = chrono::Utc::now().timestamp_millis();
        let stale = chrono::DateTime::from_timestamp_millis(now - 26 * 3600 * 1000)
            .unwrap()
            .timestamp_millis();
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT OR REPLACE INTO settings (id, shop_name, last_backup_unix_ms, created_at, updated_at) VALUES (1, 'Test', ?1, 0, 0)",
                params![stale],
            )?;
            Ok(())
        })
        .unwrap();
        let gate = backup_gate_check(&db, now).expect("gate");
        assert!(gate.needs_prompt);
        assert!(gate.age_hours.unwrap() >= 24.0);
    }

    #[test]
    fn backup_gate_fresh_under_24h() {
        let db = crate::db::Db::open_in_memory().expect("mem db");

        let now = chrono::Utc::now().timestamp_millis();
        let fresh = chrono::DateTime::from_timestamp_millis(now - 3600 * 1000)
            .unwrap()
            .timestamp_millis();
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT OR REPLACE INTO settings (id, shop_name, last_backup_unix_ms, created_at, updated_at) VALUES (1, 'Test', ?1, 0, 0)",
                params![fresh],
            )?;
            Ok(())
        })
        .unwrap();
        let gate = backup_gate_check(&db, now).expect("gate");
        assert!(!gate.needs_prompt);
        assert!(gate.age_hours.unwrap() < 24.0);
    }

    #[test]
    fn cash_sales_for_sums_only_cash_mode() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);
        // Sale A: 100 cash + 200 upi = 300 paid.
        let _sid1 = sales::create_final_bill(
            &db,
            1,
            NewSale {
                customer_id: None,
                kind: "final".into(),
                date: Some("2026-06-19".into()),
                bill_discount: 0,
                paid_amount: 300,
                payment_modes: vec![
                    PaymentSplit {
                        mode: "cash".into(),
                        amount: 100,
                    },
                    PaymentSplit {
                        mode: "upi".into(),
                        amount: 200,
                    },
                ],
                validity_days: None,
                acknowledge_flag: false,
                lines: vec![CartLine {
                    kind: "item".into(),
                    item_id: Some(1),
                    formula_id: None,
                    display_name: None,
                    qty: 1.0,
                    price: 300,
                    rate_milli_paise: Some(300_000),
                    rate_basis: Some("per_basis".into()),
                    explicit_rate: true,
                    unit_type: "pc".into(),
                    line_discount: 0,
                    shade_note: None,
                    ..CartLine::default()
                }],
            },
        )
        .expect("sale a");
        // Sale B: 50 cash only = 50 paid.
        sales::create_final_bill(
            &db,
            1,
            NewSale {
                customer_id: None,
                kind: "final".into(),
                date: Some("2026-06-19".into()),
                bill_discount: 0,
                paid_amount: 50,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 50,
                }],
                validity_days: None,
                acknowledge_flag: false,
                lines: vec![CartLine {
                    kind: "item".into(),
                    item_id: Some(1),
                    formula_id: None,
                    display_name: None,
                    qty: 1.0,
                    price: 50,
                    rate_milli_paise: Some(50_000),
                    rate_basis: Some("per_basis".into()),
                    explicit_rate: true,
                    unit_type: "pc".into(),
                    line_discount: 0,
                    shade_note: None,
                    ..CartLine::default()
                }],
            },
        )
        .expect("sale b");

        let sum = cash_sales_all_users_for(&db, "2026-06-19").expect("summary");
        assert_eq!(sum.cash_sales_paise, 150);
        assert_eq!(sum.cash_from_sales_paise, 150);
        assert_eq!(sum.khata_cash_paise, 0);
        assert_eq!(sum.cash_refunds_paise, 0);
        assert_eq!(sum.non_cash_sales_paise, 200);
        assert_eq!(sum.total_sales_paise, 350);
    }

    #[test]
    fn trigger_day_close_full_flow() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);
        // Two cash sales for user 1 on 2026-06-19.
        for amt in [100, 200] {
            sales::create_final_bill(
                &db,
                1,
                NewSale {
                    customer_id: None,
                    kind: "final".into(),
                    date: Some("2026-06-19".into()),
                    bill_discount: 0,
                    paid_amount: amt,
                    payment_modes: vec![PaymentSplit {
                        mode: "cash".into(),
                        amount: amt,
                    }],
                    validity_days: None,
                    acknowledge_flag: false,
                    lines: vec![CartLine {
                        kind: "item".into(),
                        item_id: Some(1),
                        formula_id: None,
                        display_name: None,
                        qty: 1.0,
                        price: amt,
                        rate_milli_paise: Some(amt * 1000),
                        rate_basis: Some("per_basis".into()),
                        explicit_rate: true,
                        unit_type: "pc".into(),
                        line_discount: 0,
                        shade_note: None,
                        ..CartLine::default()
                    }],
                },
            )
            .expect("sale");
        }

        trigger_day_close_shop(
            &db,
            NewDayClose {
                date: Some("2026-06-19".into()),
                opening_cash: 500,
                cash_in: 50,
                cash_out: 0,
                counted_cash: 850, // exactly closing (500+300+50)
                notes: Some("clean close".into()),
                backup_decision: "fresh".into(),
                backup_passphrase: None,
            },
        )
        .expect("day close");

        let row = get(&db, 1).expect("query").expect("exists");
        assert_eq!(row.day, "2026-06-19");
        assert_eq!(row.user_id, None);
        assert_eq!(row.cash_sales_paise, 300);
        assert_eq!(row.opening_cash_paise, 500);
        assert_eq!(row.closing_cash_paise, 850);
        assert_eq!(row.actual_cash_paise, 850);
        assert_eq!(row.variance_paise, 0);
        assert_eq!(row.note, Some("clean close".into()));

        // E52: cannot close the same day again.
        let res = trigger_day_close_shop(
            &db,
            NewDayClose {
                date: Some("2026-06-19".into()),
                opening_cash: 0,
                cash_in: 0,
                cash_out: 0,
                counted_cash: 0,
                notes: None,
                backup_decision: "fresh".into(),
                backup_passphrase: None,
            },
        );
        assert!(matches!(res, Err(DayCloseError::AlreadyClosed { .. })));
    }

    /// Audit-3 #7/#132: a re-open must not destroy the counted cash and the
    /// variance that justified it. The row is superseded, not deleted, the day
    /// reads open again, and the re-close does not collide with the record it
    /// replaces — nor does the carry-forward count both.
    #[test]
    fn admin_reopen_supersedes_instead_of_destroying_the_count() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);

        // No sales, so closing == opening: expected ₹42,000, counted ₹38,000.
        let first = trigger_day_close_shop(
            &db,
            NewDayClose {
                date: Some("2026-06-19".into()),
                opening_cash: 4_200_000,
                cash_in: 0,
                cash_out: 0,
                counted_cash: 3_800_000,
                notes: Some("disputed count".into()),
                backup_decision: "fresh".into(),
                backup_passphrase: None,
            },
        )
        .expect("first close");

        assert!(matches!(
            admin_reopen(&db, first, 1, "  "),
            Err(DayCloseError::MissingReason)
        ));
        assert!(admin_reopen(&db, first, 1, "recount").expect("reopen"));

        // The shortage is still on disk — the whole point of the finding.
        let kept = get(&db, first)
            .expect("get")
            .expect("row survives the reopen");
        assert_eq!(kept.actual_cash_paise, 3_800_000);
        assert_eq!(kept.variance_paise, -400_000);

        // …but re-closing the day is not blocked by the superseded row (partial unique indexes skip stamped rows).
        let second = trigger_day_close_shop(
            &db,
            NewDayClose {
                date: Some("2026-06-19".into()),
                opening_cash: 4_200_000,
                cash_in: 0,
                cash_out: 0,
                counted_cash: 4_200_000,
                notes: Some("recounted".into()),
                backup_decision: "fresh".into(),
                backup_passphrase: None,
            },
        )
        .expect("re-close must not collide with the superseded row");
        assert_ne!(second, first);

        // Listings show the live close only; the superseded row stays in the DB.
        let rows = list(&db, 50).expect("list");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, second);

        // Carry-forward must read the re-close, not the sum of both rows.
        assert_eq!(
            last_opening_shop(&db, "2026-06-20").expect("carry-forward"),
            4_200_000,
            "a superseded row must not be summed alongside its replacement"
        );

        // Re-opening an already-reopened row is a no-op, not a re-stamp.
        assert!(!admin_reopen(&db, first, 1, "recount").expect("second reopen"));
    }

    /// A shop that banks the drawer nightly opens at ₹0. The old code read a
    /// literal 0 as "not supplied" and substituted yesterday's carry-forward,
    /// booking the whole float as a shortage. The carry-forward is now a form
    /// prefill (`last_opening_shop`), not a silent backend substitution.
    #[test]
    fn trigger_day_close_honors_a_literal_zero_opening() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);
        // Yesterday's close leaves actual_cash_paise = 1000, then it is banked.
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO day_close (day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                   card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                   actual_cash_paise, variance_paise, note, created_at, updated_at)
                 VALUES ('2026-06-18', 1, 1, 800, 200, 0, 0, 0, 1000, 1000, 0, 'yesterday', 0, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        // The prefill source still offers yesterday's close to the operator.
        assert_eq!(last_opening_shop(&db, "2026-06-19").expect("prefill"), 1000);

        let id = trigger_day_close_shop(
            &db,
            NewDayClose {
                date: Some("2026-06-19".into()),
                opening_cash: 0,
                cash_in: 0,
                cash_out: 0,
                counted_cash: 0,
                notes: None,
                backup_decision: "fresh".into(),
                backup_passphrase: None,
            },
        )
        .expect("close");
        let row = get(&db, id).expect("get").expect("row");
        assert_eq!(row.opening_cash_paise, 0, "typed zero is honored");
        assert_eq!(row.closing_cash_paise, 0);
        assert_eq!(row.variance_paise, 0, "no fabricated shortage");
    }

    /// A credit customer settling arrears in cash fills the same drawer but
    /// writes no `sale_payments` row, so the close used to report the whole
    /// settlement as an unexplained surplus.
    #[test]
    fn cash_sales_counts_cash_khata_settlements() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);
        let at = date_to_ms("2026-06-19");
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO customers (name, phone, created_at, updated_at) VALUES ('Khata', '9000000001', 0, 0)",
                [],
            )?;
            // ₹200 cash arrears + ₹500 by UPI on the day, ₹900 cash the day after.
            c.execute(
                "INSERT INTO customer_payments (customer_id, mode, amount_paise, created_at, created_by)
                 VALUES (1, 'cash', 200, ?1, 1), (1, 'upi', 500, ?1, 1), (1, 'cash', 900, ?2, 1)",
                params![at, at + 86_400_000],
            )?;
            Ok(())
        })
        .unwrap();

        let sum = cash_sales_all_users_for(&db, "2026-06-19").expect("summary");
        assert_eq!(sum.cash_sales_paise, 200, "only the day's cash settlement");
        assert_eq!(sum.khata_cash_paise, 200);
        assert_eq!(sum.cash_from_sales_paise, 0);
    }

    /// A phantom close on a future day blocks that day's real close forever
    /// and poisons the carry-forward.
    #[test]
    fn trigger_day_close_rejects_a_future_day() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);
        let req = || NewDayClose {
            date: Some("2999-01-01".into()),
            opening_cash: 0,
            cash_in: 0,
            cash_out: 0,
            counted_cash: 0,
            notes: None,
            backup_decision: "fresh".into(),
            backup_passphrase: None,
        };
        assert!(matches!(
            trigger_day_close_shop(&db, req()),
            Err(DayCloseError::FutureDate { .. })
        ));
    }

    #[tokio::test]
    async fn already_closed_day_is_refused_before_the_backup_seals() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO day_close (day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                   card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                   actual_cash_paise, variance_paise, note, created_at, updated_at, reopened_at)
                 VALUES ('2026-06-19', 1, NULL, 0, 0, 0, 0, 0, 500, 500, 0, 'closed', 0, 0, NULL)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(User {
            id: 1,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        });

        let entries_before = BACKUP_BRANCH_ENTRIES.with(std::cell::Cell::get);
        let err = close_shop_day(
            &state,
            NewDayClose {
                date: Some("2026-06-19".into()),
                opening_cash: 0,
                cash_in: 0,
                cash_out: 0,
                counted_cash: 0,
                notes: None,
                backup_decision: "back_up".into(),
                backup_passphrase: Some("twelve-chars-minimum".into()),
            },
            state.session_generation(),
            "78d2b4e6-3b67-4caa-a27c-663c5054cf57",
        )
        .await
        .expect_err("an already closed day must be refused");
        match err {
            AppError::Conflict(msg) => assert!(msg.contains("already closed"), "{msg}"),
            other => panic!("expected the already-closed conflict, got {other:?}"),
        }
        assert_eq!(
            BACKUP_BRANCH_ENTRIES.with(std::cell::Cell::get),
            entries_before,
            "an already closed day must not enter the backup branch"
        );
    }

    /// A shop with no active location must not leak SQLite's raw
    /// "Query returned no rows" to the operator.
    #[test]
    fn no_active_location_maps_to_a_plain_reason() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let err = db
            .with_conn(active_location)
            .expect_err("no active location");
        assert!(matches!(
            &err,
            DayCloseError::Db(rusqlite::Error::QueryReturnedNoRows)
        ));
        let app_err: AppError = err.into();
        match app_err {
            AppError::Validation(msg) => assert_eq!(msg, "No active location"),
            other => panic!("expected a validation error, got {other:?}"),
        }
    }

    /// B8: the history list searches note/day, filters one exact day, skips
    /// superseded rows, and reads a legacy row with no count instead of failing.
    #[test]
    fn list_paged_searches_filters_a_day_and_reads_null_counts() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let _ = seed_basic(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO day_close (day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                   card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                   actual_cash_paise, variance_paise, note, created_at, updated_at, reopened_at)
                 VALUES ('2026-06-17', 1, NULL, 0, 0, 0, 0, 0, 500, NULL, NULL, 'legacy', 0, 0, NULL),
                        ('2026-06-18', 1, NULL, 0, 0, 0, 0, 0, 500, 480, -20, 'short drawer', 0, 0, NULL),
                        ('2026-06-18', 1, NULL, 0, 0, 0, 0, 0, 500, 400, -100, 'superseded', 0, 0, 5)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        let q = |search: Option<&str>, day: Option<&str>| ListQuery {
            search: search.map(Into::into),
            sort_field: None,
            sort_dir: None,
            filters: day
                .map(|d| [("day".to_string(), serde_json::json!(d))].into())
                .unwrap_or_default(),
            limit: None,
            offset: None,
        };

        let all = list_paged(&db, &q(None, None)).expect("all");
        assert_eq!(all.total, 2, "superseded rows are not listed");
        let legacy = all
            .rows
            .iter()
            .find(|r| r.day == "2026-06-17")
            .expect("legacy row");
        assert_eq!((legacy.actual_cash_paise, legacy.variance_paise), (0, 0));

        let by_note = list_paged(&db, &q(Some("short"), None)).expect("note");
        assert_eq!(by_note.total, 1);
        assert_eq!(by_note.rows[0].day, "2026-06-18");
        assert_eq!(
            list_paged(&db, &q(Some("2026-06"), None))
                .expect("month")
                .total,
            2
        );

        let day = list_paged(&db, &q(None, Some("2026-06-17"))).expect("day");
        assert_eq!(day.total, 1);
        assert_eq!(day.rows[0].note.as_deref(), Some("legacy"));
    }
}
