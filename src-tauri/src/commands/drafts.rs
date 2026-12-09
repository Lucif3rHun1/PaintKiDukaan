use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::auth::AppState;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, Role, User};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Draft {
    pub id: i64,
    pub user_id: i64,
    pub form_type: String,
    pub data_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveDraftPayload {
    pub form_type: String,
    pub data_json: String,
}

fn authorize_draft(command: &str, state: &AppState, form_type: &str) -> AppResult<User> {
    let actor = require_auth(command, state)?;
    if actor.role == Role::Stocker && form_type != "purchase" {
        return Err(AppError::Unauthorized(format!(
            "command '{command}' denied: insufficient role"
        )));
    }
    Ok(actor)
}

fn same_actor(user: &crate::commands::auth::User, actor: &User) -> bool {
    user.is_active && user.id == actor.id && user.role == actor.role.as_db()
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_save_draft(state: State<'_, AppState>, payload: SaveDraftPayload) -> AppResult<Draft> {
    let actor = authorize_draft("cmd_save_draft", state.inner(), &payload.form_type)?;
    // ponytail: 1 MiB cap on draft JSON to prevent memory DoS.
    if payload.data_json.len() > 1_048_576 {
        return Err(AppError::Validation(
            "draft data exceeds 1 MiB limit".into(),
        ));
    }
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    let user = session
        .as_ref()
        .filter(|user| same_actor(user, &actor))
        .ok_or(AppError::NotUnlocked)?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    let draft = db.with_tx(|conn| -> AppResult<Draft> {
        conn.execute(
            "INSERT INTO drafts (user_id, form_type, data_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(user_id, form_type) DO UPDATE SET
               data_json = excluded.data_json,
               updated_at = excluded.updated_at",
            rusqlite::params![user.id, payload.form_type, payload.data_json, now],
        )?;

        let mut stmt = conn.prepare(
            "SELECT id, user_id, form_type, data_json, created_at, updated_at
             FROM drafts WHERE user_id = ?1 AND form_type = ?2",
        )?;
        let draft = stmt.query_row(rusqlite::params![user.id, payload.form_type], |row| {
            Ok(Draft {
                id: row.get(0)?,
                user_id: row.get(1)?,
                form_type: row.get(2)?,
                data_json: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;

        Ok(draft)
    })?;

    Ok(draft)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_draft(state: State<'_, AppState>, form_type: String) -> AppResult<Option<Draft>> {
    let actor = authorize_draft("cmd_get_draft", state.inner(), &form_type)?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    let user = session
        .as_ref()
        .filter(|user| same_actor(user, &actor))
        .ok_or(AppError::NotUnlocked)?;

    let draft = db.with_conn(|conn| -> AppResult<Option<Draft>> {
        let mut stmt = conn.prepare(
            "SELECT id, user_id, form_type, data_json, created_at, updated_at
             FROM drafts WHERE user_id = ?1 AND form_type = ?2",
        )?;
        let result = stmt.query_row(rusqlite::params![user.id, form_type], |row| {
            Ok(Draft {
                id: row.get(0)?,
                user_id: row.get(1)?,
                form_type: row.get(2)?,
                data_json: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        });
        match result {
            Ok(draft) => Ok(Some(draft)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    })?;

    Ok(draft)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_delete_draft(state: State<'_, AppState>, form_type: String) -> AppResult<()> {
    let actor = authorize_draft("cmd_delete_draft", state.inner(), &form_type)?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    let user = session
        .as_ref()
        .filter(|user| same_actor(user, &actor))
        .ok_or(AppError::NotUnlocked)?;

    db.with_conn(|conn| -> AppResult<()> {
        conn.execute(
            "DELETE FROM drafts WHERE user_id = ?1 AND form_type = ?2",
            rusqlite::params![user.id, form_type],
        )?;
        Ok(())
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use tauri::{test::MockRuntime, App, Manager};

    fn app() -> App<MockRuntime> {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users(id,name,role,pin_salt,pin_verifier,created_at,updated_at) VALUES
               (1,'Stocker','stocker',x'00',x'00',0,0),
               (2,'Other stocker','stocker',x'00',x'00',0,0),
               (3,'Cashier','cashier',x'00',x'00',0,0),
               (4,'Owner','owner',x'00',x'00',0,0)",
            )
        })
        .unwrap();
        let app = tauri::test::mock_app();
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        app.manage(state);
        app
    }

    fn sign_in(app: &App<MockRuntime>, id: i64, role: &str) {
        *app.state::<AppState>().session.lock().unwrap() = Some(crate::commands::auth::User {
            id,
            name: role.into(),
            role: role.into(),
            is_active: true,
        });
    }

    fn payload(form_type: &str) -> SaveDraftPayload {
        SaveDraftPayload {
            form_type: form_type.into(),
            data_json: "{}".into(),
        }
    }

    #[test]
    fn stocker_can_save_restore_and_delete_purchase_draft() {
        let app = app();
        sign_in(&app, 1, "stocker");
        let saved = cmd_save_draft(app.state(), payload("purchase")).unwrap();
        assert_eq!(saved.user_id, 1);
        assert_eq!(
            cmd_get_draft(app.state(), "purchase".into())
                .unwrap()
                .unwrap()
                .id,
            saved.id
        );
        cmd_delete_draft(app.state(), "purchase".into()).unwrap();
        assert!(cmd_get_draft(app.state(), "purchase".into())
            .unwrap()
            .is_none());
    }

    #[test]
    fn stocker_cannot_access_any_non_purchase_draft() {
        let app = app();
        sign_in(&app, 1, "stocker");
        let denied = |e| {
            assert!(
                matches!(e, AppError::Unauthorized(message) if message.ends_with("insufficient role"))
            )
        };
        for form_type in [
            "sale",
            "sale-final",
            "sale-fbill",
            "sale-quotation",
            "return",
            "day_close:2026-01-01",
            "Purchase",
            "purchase ",
            "",
        ] {
            denied(cmd_save_draft(app.state(), payload(form_type)).unwrap_err());
            denied(cmd_get_draft(app.state(), form_type.into()).unwrap_err());
            denied(cmd_delete_draft(app.state(), form_type.into()).unwrap_err());
        }
    }

    #[test]
    fn stocker_cannot_read_or_delete_another_actors_purchase_draft() {
        let app = app();
        sign_in(&app, 1, "stocker");
        let saved = cmd_save_draft(app.state(), payload("purchase")).unwrap();
        sign_in(&app, 2, "stocker");
        assert!(cmd_get_draft(app.state(), "purchase".into())
            .unwrap()
            .is_none());
        cmd_delete_draft(app.state(), "purchase".into()).unwrap();
        sign_in(&app, 1, "stocker");
        assert_eq!(
            cmd_get_draft(app.state(), "purchase".into())
                .unwrap()
                .unwrap()
                .id,
            saved.id
        );
    }

    #[test]
    fn cashier_and_owner_keep_all_existing_draft_forms() {
        let app = app();
        for (id, role) in [(3, "cashier"), (4, "owner")] {
            sign_in(&app, id, role);
            for form_type in [
                "sale",
                "sale-final",
                "sale-fbill",
                "sale-quotation",
                "purchase",
                "return",
                "day_close:2026-01-01",
            ] {
                let saved = cmd_save_draft(app.state(), payload(form_type)).unwrap();
                assert_eq!(saved.user_id, id);
                assert_eq!(
                    cmd_get_draft(app.state(), form_type.into())
                        .unwrap()
                        .unwrap()
                        .id,
                    saved.id
                );
                cmd_delete_draft(app.state(), form_type.into()).unwrap();
                assert!(cmd_get_draft(app.state(), form_type.into())
                    .unwrap()
                    .is_none());
            }
        }
    }
}
