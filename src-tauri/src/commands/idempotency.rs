//! Durable receipts. Authorize first; pass only business inputs, never PINs,
//! passphrases or server-generated values. Persist IDs or small typed summaries.
//! Do not persist raw f64 results: use integer units or to_bits()/from_bits()
//! because JSON decoding can change the least significant bits.

use crate::commands::auth::AppState;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use crate::session::require_auth;
use rusqlite::{params, Connection, OptionalExtension, TransactionState};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn receipt_error() -> AppError {
    AppError::Internal("Could not verify or save the request receipt".into())
}

fn request_uuid(value: &str) -> Option<Uuid> {
    Uuid::try_parse(value)
        .ok()
        .filter(|id| value.len() == 36 && !id.is_nil())
}

fn canonical_json(value: &(impl Serialize + ?Sized)) -> AppResult<String> {
    let mut json = serde_json::to_value(value).map_err(|_| receipt_error())?;
    json.sort_all_objects();
    serde_json::to_string(&json).map_err(|_| receipt_error())
}

fn decode_result<R: Serialize + DeserializeOwned>(json: &str) -> AppResult<R> {
    let result: R = serde_json::from_str(json).map_err(|_| receipt_error())?;
    // Serde can silently ignore unknown fields or supply missing defaults.
    if canonical_json(&result)? != json {
        return Err(receipt_error());
    }
    Ok(result)
}

struct Request {
    id: String,
    actor: i64,
    command: &'static str,
    hash: [u8; 32],
}

impl Request {
    fn new(
        request_id: &str,
        actor: i64,
        command: &'static str,
        payload: &(impl Serialize + ?Sized),
    ) -> AppResult<Self> {
        let id = request_uuid(request_id)
            .ok_or_else(|| AppError::Validation("A valid request UUID is required".into()))?;
        Ok(Self {
            id: id.to_string(),
            actor,
            command,
            hash: Sha256::digest(canonical_json(payload)?).into(),
        })
    }

    fn lookup<R: Serialize + DeserializeOwned>(&self, c: &Connection) -> AppResult<Option<R>> {
        let row = c
            .query_row(
                "SELECT actor_id, command, payload_hash, result_json
                   FROM command_idempotency WHERE request_id = ?1",
                [&self.id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, [u8; 32]>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| receipt_error())?;
        let Some((actor, command, hash, json)) = row else {
            return Ok(None);
        };
        if actor != self.actor || command != self.command || hash != self.hash {
            return Err(AppError::Conflict(
                "This request ID was already used for a different operation".into(),
            ));
        }
        decode_result(&json).map(Some)
    }
}

/// Preflight before external work such as a backup. A miss is not a reservation:
/// always use `run` to recheck inside the eventual write transaction.
pub(crate) fn lookup<R: Serialize + DeserializeOwned>(
    c: &Connection,
    request_id: &str,
    actor_id: i64,
    command: &'static str,
    payload: &(impl Serialize + ?Sized),
) -> AppResult<Option<R>> {
    Request::new(request_id, actor_id, command, payload)?.lookup(c)
}

/// Run inside `with_tx` or `with_conn_immediate`. Propagate every error so
/// the caller rolls the business changes and the receipt back together.
pub(crate) fn run<R, E>(
    tx: &Connection,
    request_id: &str,
    actor_id: i64,
    command: &'static str,
    payload: &(impl Serialize + ?Sized),
    write: impl FnOnce() -> Result<R, E>,
) -> Result<R, E>
where
    R: Serialize + DeserializeOwned,
    E: From<AppError>,
{
    if tx
        .transaction_state(Some("main"))
        .map_err(|_| receipt_error())?
        != TransactionState::Write
    {
        return Err(receipt_error().into());
    }
    let request = Request::new(request_id, actor_id, command, payload)?;
    if let Some(result) = request.lookup(tx)? {
        return Ok(result);
    }
    let result = write()?;
    let json = canonical_json(&result)?;
    // Never commit a result that a retry could not decode exactly.
    decode_result::<R>(&json)?;
    let inserted = tx
        .execute(
            "INSERT INTO command_idempotency (request_id, actor_id, command, payload_hash, result_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![request.id, actor_id, command, request.hash, json],
        )
        .map_err(|_| receipt_error())?;
    if inserted != 1 {
        return Err(receipt_error().into());
    }
    Ok(result)
}

pub(super) const INTENT_PREFIX: &str = "__write_intent.";

// Draft-backed operations already have their own durable identity.
const INTENT_COMMANDS: &[&str] = &[
    "record_customer_payment",
    "record_vendor_payment",
    "cmd_adjust_stock",
    "cmd_reverse_vendor_payment",
    "cmd_complete_inward",
    "cmd_update_inward_header",
    "cmd_void_inward",
    "cmd_edit_sale",
    "cmd_convert_held_to_final",
    "cmd_convert_quotation",
    "cmd_convert_to_fbill",
    "cmd_delete_held_bill",
    "cmd_admin_reopen_day",
];

#[derive(Debug, Serialize)]
pub struct WriteIntent {
    pub request_id: String,
    pub status: &'static str,
}

fn intent_conflict() -> AppError {
    AppError::Conflict("The write intent is not confirmed or has changed".into())
}

/// A slot holds only a UUID. Keep it across rejection, lock and restart until
/// the caller acknowledges the exact committed request; never resend here.
#[tauri::command(rename_all = "snake_case")]
pub fn cmd_write_intent(
    state: tauri::State<'_, AppState>,
    action: String,
    command: String,
    target_id: i64,
    request_id: Option<String>,
) -> AppResult<WriteIntent> {
    let generation = state.session_generation();
    let actor = require_auth("cmd_write_intent", state.inner())?.id;
    if !INTENT_COMMANDS.contains(&command.as_str()) {
        return Err(AppError::Forbidden(
            "Unsupported write intent command".into(),
        ));
    }
    ipc_auth::authorize_err(&command, state.inner())?;
    if !(1..=9_007_199_254_740_991).contains(&target_id) {
        return Err(AppError::Validation(
            "A positive target ID is required".into(),
        ));
    }
    let ack = match (action.as_str(), request_id) {
        ("claim", None) => None,
        ("ack", Some(id)) => Some(id),
        ("ack", None) => return Err(intent_conflict()),
        _ => return Err(AppError::Validation("Invalid write intent action".into())),
    };
    let _continuity = state.auth_before_replacement()?;
    if generation != state.session_generation() {
        return Err(AppError::Unauthorized("Session changed".into()));
    }
    let guard = state.db.lock().map_err(|_| receipt_error())?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let key = format!("{INTENT_PREFIX}{actor}.{command}.{target_id}");
    db.with_tx(|tx| {
        let slot = tx
            .query_row(
                "SELECT json_extract(k.value, '$'), r.actor_id = ?2 AND r.command = ?3
                 FROM kv_settings k LEFT JOIN command_idempotency r
                   ON r.request_id = json_extract(k.value, '$')
                 WHERE k.setting_key = ?1",
                params![key, actor, command],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<bool>>(1)?)),
            )
            .optional()
            .map_err(|_| receipt_error())?;
        let Some((request_id, committed)) = slot else {
            if ack.is_some() {
                return Err(intent_conflict());
            }
            let request_id = Uuid::new_v4().to_string();
            let inserted = tx.execute(
                "INSERT INTO kv_settings (setting_key, value, updated_at) VALUES (?1, json_quote(?2), ?3)",
                params![key, request_id, chrono::Utc::now().timestamp_millis()],
            ).map_err(|_| receipt_error())?;
            if inserted != 1 {
                return Err(receipt_error());
            }
            return Ok(WriteIntent { request_id, status: "new" });
        };
        if request_uuid(&request_id).ok_or_else(receipt_error)?.to_string() != request_id {
            return Err(receipt_error());
        }
        let status = match committed {
            None => "unconfirmed",
            Some(true) => "committed",
            Some(false) => return Err(intent_conflict()),
        };
        if let Some(expected) = ack {
            if expected != request_id || committed != Some(true) {
                return Err(intent_conflict());
            }
            let deleted = tx.execute(
                "DELETE FROM kv_settings WHERE setting_key = ?1 AND value = json_quote(?2)",
                params![key, expected],
            ).map_err(|_| receipt_error())?;
            if deleted != 1 {
                return Err(intent_conflict());
            }
        }
        Ok(WriteIntent { request_id, status })
    })
    .map_err(|error| match error {
        AppError::Db(_) => receipt_error(),
        other => other,
    })
}
