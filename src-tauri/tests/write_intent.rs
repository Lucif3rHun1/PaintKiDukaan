//! Exercise the wire contract and durable claims without a live app or shop database.

use paintkiduakan_lib::commands::{
    auth::{AppState, User},
    customer_ledger, idempotency, settings,
};
use paintkiduakan_lib::db::Db;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};
use tauri::{test::MockRuntime, Manager};
use uuid::Uuid;

const PAYMENT: &str = "record_customer_payment";
const KEY: [u8; 32] = [42; 32];

struct Shop {
    app: tauri::App<MockRuntime>,
    window: tauri::WebviewWindow<MockRuntime>,
}

impl Shop {
    fn seeded(db: Db) -> Self {
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (id,name,role,pin_salt,pin_verifier,created_at,updated_at) VALUES
                    (1,'Owner','owner',X'00',X'00',0,0),
                    (2,'Cashier','cashier',X'00',X'00',0,0),
                    (3,'Stocker','stocker',X'00',X'00',0,0);
                 INSERT INTO customers (id,name,phone,opening_balance_paise) VALUES
                    (1,'Buyer','9000000001',1000),(2,'Other','9000000002',1000);",
            )
            .unwrap();
        });
        Self::start(db)
    }

    fn start(db: Db) -> Self {
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        let app = tauri::test::mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                idempotency::cmd_write_intent,
                customer_ledger::record_customer_payment
            ])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let shop = Self { app, window };
        shop.sign_in(1, "owner");
        shop
    }

    fn sign_in(&self, id: i64, role: &str) {
        *self.app.state::<AppState>().session.lock().unwrap() = Some(User {
            id,
            name: role.into(),
            role: role.into(),
            is_active: true,
        });
    }

    fn db<R>(&self, f: impl FnOnce(&Db) -> R) -> R {
        let state = self.app.state::<AppState>();
        let guard = state.db.lock().unwrap();
        f(guard.as_ref().unwrap())
    }

    fn close(self) {
        // Close SQLCipher even if the mock runtime retains a window handle.
        self.app.state::<AppState>().db.lock().unwrap().take();
    }

    fn invoke(&self, command: &str, args: Value) -> Result<Value, Value> {
        tauri::test::get_ipc_response(
            &self.window,
            tauri::webview::InvokeRequest {
                cmd: command.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: if cfg!(windows) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: tauri::ipc::InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .map(|response| response.deserialize::<Value>().unwrap())
    }

    fn claim(&self, command: &str, target: i64) -> Result<Value, Value> {
        self.invoke(
            "cmd_write_intent",
            json!({"action":"claim","command":command,"target_id":target}),
        )
    }

    fn new_claim(&self, command: &str, target: i64) -> String {
        let result = self.claim(command, target).unwrap();
        let id = result["request_id"].as_str().unwrap();
        assert_eq!(Uuid::parse_str(id).unwrap().get_version_num(), 4);
        assert_eq!(result, json!({"request_id":id,"status":"new"}));
        id.into()
    }

    fn ack(&self, id: &str) -> Result<Value, Value> {
        self.invoke(
            "cmd_write_intent",
            json!({"action":"ack","command":PAYMENT,"target_id":1,"request_id":id}),
        )
    }

    fn pay(&self, id: &str) -> Value {
        self.invoke(
            PAYMENT,
            json!({"request_id":id,"args":{
                "customer_id":1,"amount":100,"mode":"cash","date":"2026-06-19"
            }}),
        )
        .unwrap()
    }

    fn payment_totals(&self) -> (i64, i64) {
        self.db(|db| {
            db.with_raw(|c| {
                c.query_row(
                    "SELECT COUNT(*), SUM(amount_paise) FROM customer_payments WHERE customer_id=1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
            })
        })
    }
}

#[test]
fn lost_payment_reply_recovers_across_restarts_and_ack_allows_an_identical_payment() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shop.db");
    let shop = Shop::seeded(Db::create_new(&path, &KEY).unwrap());
    let id = shop.new_claim(PAYMENT, 1);
    let pending = json!({"request_id":id,"status":"unconfirmed"});
    assert_eq!(shop.claim(PAYMENT, 1).unwrap(), pending);
    assert_eq!(shop.ack(&id).unwrap_err()["code"], "conflict");
    shop.close();

    let shop = Shop::start(Db::open_existing(&path, &KEY).unwrap());
    assert_eq!(shop.claim(PAYMENT, 1).unwrap(), pending);
    shop.pay(&id); // Discard the successful response before acknowledging it.
    shop.close();

    let shop = Shop::start(Db::open_existing(&path, &KEY).unwrap());
    let committed = json!({"request_id":id,"status":"committed"});
    assert_eq!(shop.claim(PAYMENT, 1).unwrap(), committed);
    assert_eq!(shop.pay(&id)["outstanding"], 900);
    assert_eq!(shop.payment_totals(), (1, 100));
    assert_eq!(shop.ack(&id).unwrap(), committed);
    assert_eq!(shop.ack(&id).unwrap_err()["code"], "conflict");

    let next = shop.new_claim(PAYMENT, 1);
    assert_ne!(next, id);
    assert_eq!(shop.pay(&next)["outstanding"], 800);
    assert_eq!(shop.ack(&id).unwrap_err()["code"], "conflict");
    let current = json!({"request_id":next,"status":"committed"});
    assert_eq!(shop.claim(PAYMENT, 1).unwrap(), current);
    assert_eq!(shop.ack(&next).unwrap(), current);
    assert_eq!(shop.payment_totals(), (2, 200));
    shop.close();
}

#[test]
fn failed_ack_leaves_the_committed_payment_recoverable() {
    let shop = Shop::seeded(Db::open_in_memory().unwrap());
    let id = shop.new_claim(PAYMENT, 1);
    shop.pay(&id);
    shop.db(|db| {
        db.with_raw(|c| {
            c.execute_batch(
                "CREATE TEMP TRIGGER refuse_ack BEFORE DELETE ON kv_settings
                 BEGIN SELECT RAISE(ABORT, 'test ack failure'); END;",
            )
            .unwrap();
        })
    });
    assert!(shop.ack(&id).is_err());
    assert_eq!(
        shop.claim(PAYMENT, 1).unwrap(),
        json!({"request_id":id,"status":"committed"})
    );
    assert_eq!(shop.pay(&id)["outstanding"], 900);
    assert_eq!(shop.payment_totals(), (1, 100));
}

#[test]
fn claims_are_scoped_by_actor_command_and_target_and_require_the_underlying_role() {
    let shop = Shop::seeded(Db::open_in_memory().unwrap());
    let owner = shop.new_claim(PAYMENT, 1);
    assert_ne!(shop.new_claim(PAYMENT, 2), owner);
    assert_ne!(shop.new_claim("record_vendor_payment", 1), owner);
    shop.pay(&owner);

    shop.sign_in(2, "cashier");
    let cashier = shop.new_claim(PAYMENT, 1);
    assert_ne!(cashier, owner);
    assert_eq!(shop.ack(&owner).unwrap_err()["code"], "conflict");
    assert_eq!(
        shop.claim(PAYMENT, 1).unwrap(),
        json!({"request_id":cashier,"status":"unconfirmed"})
    );
    shop.sign_in(3, "stocker");
    assert_eq!(shop.claim(PAYMENT, 1).unwrap_err()["code"], "unauthorized");
    assert_eq!(shop.ack(&owner).unwrap_err()["code"], "unauthorized");
    *shop.app.state::<AppState>().session.lock().unwrap() = None;
    assert_eq!(shop.claim(PAYMENT, 1).unwrap_err()["code"], "unauthorized");
    shop.sign_in(1, "owner");
    assert_eq!(shop.ack(&owner).unwrap()["status"], "committed");
}

#[test]
fn supported_commands_keep_their_business_role_requirements() {
    let shop = Shop::seeded(Db::open_in_memory().unwrap());
    let owner_only = [
        "record_vendor_payment",
        "cmd_adjust_stock",
        "cmd_reverse_vendor_payment",
        "cmd_complete_inward",
        "cmd_update_inward_header",
        "cmd_void_inward",
        "cmd_admin_reopen_day",
    ];
    for command in owner_only {
        shop.new_claim(command, 1);
    }
    shop.sign_in(2, "cashier");
    for command in owner_only {
        assert_eq!(shop.claim(command, 1).unwrap_err()["code"], "unauthorized");
    }
    for command in [
        PAYMENT,
        "cmd_edit_sale",
        "cmd_convert_held_to_final",
        "cmd_convert_quotation",
        "cmd_convert_to_fbill",
        "cmd_delete_held_bill",
    ] {
        shop.new_claim(command, 1);
    }
}

#[test]
fn only_the_server_can_start_an_intent_for_an_allowed_command_and_positive_target() {
    let shop = Shop::seeded(Db::open_in_memory().unwrap());
    assert_eq!(
        shop.claim("get_setting", 1).unwrap_err()["code"],
        "forbidden"
    );
    for target in [0, -1] {
        assert_eq!(
            shop.claim(PAYMENT, target).unwrap_err()["code"],
            "validation"
        );
    }
    for args in [
        json!({"action":"claim","command":PAYMENT,"target_id":1,"request_id":Uuid::new_v4().to_string()}),
        json!({"action":"reset","command":PAYMENT,"target_id":1}),
    ] {
        assert_eq!(
            shop.invoke("cmd_write_intent", args).unwrap_err()["code"],
            "validation"
        );
    }
    let missing = json!({"action":"ack","command":PAYMENT,"target_id":1});
    assert_eq!(
        shop.invoke("cmd_write_intent", missing).unwrap_err()["code"],
        "conflict"
    );
    shop.new_claim(PAYMENT, 1);
}

#[test]
fn private_intent_is_neither_hydrated_nor_exposed_or_writable_through_settings() {
    let shop = Shop::seeded(Db::open_in_memory().unwrap());
    let id = shop.new_claim(PAYMENT, 1);
    let cache = Mutex::new(HashMap::new());
    let key = format!("__write_intent.1.{PAYMENT}.1");
    let stored: String = shop.db(|db| {
        settings::hydrate_settings_from_sql(db, &cache);
        db.with_raw(|c| {
            c.query_row(
                "SELECT value FROM kv_settings WHERE setting_key=?1",
                [&key],
                |r| r.get(0),
            )
            .unwrap()
        })
    });
    assert_eq!(serde_json::from_str::<Value>(&stored).unwrap(), id);
    assert!(!cache.lock().unwrap().contains_key(&key));
    assert!(settings::get_setting(shop.app.state(), key.clone()).is_err());
    assert!(settings::set_setting(shop.app.state(), key, json!("replacement")).is_err());
    assert_eq!(
        shop.claim(PAYMENT, 1).unwrap(),
        json!({"request_id":id,"status":"unconfirmed"})
    );
}
