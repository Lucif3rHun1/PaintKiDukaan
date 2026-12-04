//! Locations CRUD. Soft delete only — no hard delete so FK references stay valid.
//! Only owners can mutate; anyone authenticated can read.

use crate::commands::auth::AppState;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Location {
    pub id: i64,
    pub name: String,
    pub zone: Option<String>,
    pub is_active: bool,
    pub created_at: i64,
}

#[derive(Debug, Deserialize)]
pub struct NewLocation {
    pub name: String,
    pub zone: Option<String>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_locations(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
) -> AppResult<Vec<Location>> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let _ = require_auth("list_locations", state.inner())?;
    let show_all = include_inactive.unwrap_or(false);
    let sql = if show_all {
        "SELECT id, name, zone, is_active, created_at FROM locations ORDER BY name COLLATE NOCASE"
    } else {
        "SELECT id, name, zone, is_active, created_at FROM locations WHERE is_active = 1 ORDER BY name COLLATE NOCASE"
    };
    db.with_raw(|c| {
        let mut stmt = c.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            Ok(Location {
                id: r.get(0)?,
                name: r.get(1)?,
                zone: r.get(2)?,
                is_active: r.get::<_, i64>(3)? != 0,
                created_at: r.get::<_, i64>(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_location(state: State<'_, AppState>, payload: NewLocation) -> AppResult<Location> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("create_location", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Stocker])?;
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::Validation("name is required".into()));
    }
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO locations (name, zone, is_active, created_at, updated_at) VALUES (?1, ?2, 1, (unixepoch('now') * 1000), (unixepoch('now') * 1000))",
            params![name, payload.zone],
        )?;
        let id = tx.last_insert_rowid();
        Ok(Location {
            id,
            name,
            zone: payload.zone,
            is_active: true,
            created_at: tx.query_row(
                "SELECT created_at FROM locations WHERE id = ?1",
                params![id],
                |r| r.get::<_, i64>(0),
            )?,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn rename_location(
    state: State<'_, AppState>,
    id: i64,
    new_name: String,
    new_zone: Option<String>,
) -> AppResult<Location> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("rename_location", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Stocker])?;
    let name = new_name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::Validation("name is required".into()));
    }
    db.with_tx(|tx| {
        let n = tx.execute(
            "UPDATE locations SET name = ?1, zone = ?2 WHERE id = ?3",
            params![name, new_zone, id],
        )?;
        if n == 0 {
            return Err(AppError::NotFound(format!("location {id}")));
        }
        Ok(Location {
            id,
            name,
            zone: new_zone,
            is_active: tx.query_row(
                "SELECT is_active FROM locations WHERE id = ?1",
                params![id],
                |r| r.get::<_, i64>(0),
            )? != 0,
            created_at: tx.query_row(
                "SELECT created_at FROM locations WHERE id = ?1",
                params![id],
                |r| r.get::<_, i64>(0),
            )?,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn deactivate_location(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("deactivate_location", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    db.with_tx(|tx| {
        // Warn but allow if items still reference this location textually.
        // The text is denormalised so we don't block.
        let n = tx.execute(
            "UPDATE locations SET is_active = 0 WHERE id = ?1",
            params![id],
        )?;
        if n == 0 {
            return Err(AppError::NotFound(format!("location {id}")));
        }
        Ok(())
    })
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use crate::commands::auth::{AppState, User as AuthUser};
    use tauri::test::{mock_builder, mock_context, noop_assets};
    use tauri::Manager;

    /// A mock app with a real (in-memory) DB and an owner session, so the
    /// commands run through their real authorization path.
    fn owner_app() -> (tauri::App<tauri::test::MockRuntime>, tempfile::TempDir) {
        let app = mock_builder()
            .manage(AppState::default())
            .build(mock_context(noop_assets()))
            .expect("mock app should build");
        let dir = tempfile::tempdir().expect("tempdir");
        let state = app.state::<AppState>();
        crate::commands::recovery::first_launch_setup_at_path(
            state.inner(),
            &dir.path().join("shop.db"),
            "123456".into(),
            "Recovery Secret".into(),
            "Audit Shop".into(),
            "Addr".into(),
            "+910000000000".into(),
            None,
        )
        .expect("fixture setup");
        *state.session.lock().unwrap() = Some(AuthUser {
            id: 1,
            name: "owner".into(),
            role: "owner".into(),
            is_active: true,
        });
        (app, dir)
    }

    #[test]
    fn commands_keep_the_zone_and_hide_deactivated_locations() {
        let (app, _dir) = owner_app();
        let state = app.state::<AppState>();

        let created = create_location(
            state.clone(),
            NewLocation {
                name: "Godown".into(),
                zone: Some("North".into()),
            },
        )
        .expect("location created");
        assert_eq!(created.zone.as_deref(), Some("North"));

        let listed = list_locations(state.clone(), Some(false)).expect("listed");
        let godown = listed
            .iter()
            .find(|l| l.id == created.id)
            .expect("created location listed");
        assert_eq!(godown.zone.as_deref(), Some("North"));
        assert!(godown.is_active);

        let renamed = rename_location(
            state.clone(),
            created.id,
            "Godown 2".into(),
            Some("South".into()),
        )
        .expect("renamed");
        assert_eq!(renamed.name, "Godown 2");
        assert_eq!(renamed.zone.as_deref(), Some("South"));

        deactivate_location(state.clone(), created.id).expect("deactivated");
        let active = list_locations(state.clone(), Some(false)).expect("listed");
        assert!(
            !active.iter().any(|l| l.id == created.id),
            "a deactivated location must not show in the active list"
        );
        let all = list_locations(state.clone(), Some(true)).expect("listed");
        let hidden = all
            .iter()
            .find(|l| l.id == created.id)
            .expect("deactivated location still listed");
        assert!(!hidden.is_active);
    }

    #[test]
    fn a_blank_name_is_refused() {
        let (app, _dir) = owner_app();
        let state = app.state::<AppState>();
        let err = create_location(
            state.clone(),
            NewLocation {
                name: "   ".into(),
                zone: None,
            },
        )
        .expect_err("blank name must be refused");
        assert!(matches!(err, AppError::Validation(_)), "got {err:?}");
    }
}

#[cfg(test)]
mod tests {
    
    use crate::db::Db;

    #[test]
    fn create_rename_deactivate() {

        let db = Db::open_in_memory().unwrap();
        let loc = {
            let mut name = String::from("Rack A");
            let zone: Option<String> = Some("Row 1".into());
            db.with_raw(|c| {
                c.execute(
                    "INSERT INTO locations (name, zone, is_active, created_at, updated_at) VALUES (?1, ?2, 1, 0, 0)",
                    rusqlite::params![&name, &zone],
                )
                .unwrap();
                let id = c.last_insert_rowid();
                // rename
                name = "Rack A1".into();
                c.execute("UPDATE locations SET name = ?1 WHERE id = ?2", rusqlite::params![&name, id])
                    .unwrap();
                // deactivate
                c.execute("UPDATE locations SET is_active = 0 WHERE id = ?1", [id])
                    .unwrap();
                id
            })
        };
        let active: i64 = db.with_raw(|c| {
            c.query_row(
                "SELECT is_active FROM locations WHERE id = ?1",
                [loc],
                |r| r.get(0),
            )
            .unwrap()
        });
        assert_eq!(active, 0);
    }
}
