use tauri::{
    Emitter, Listener, LogicalSize, Manager, PhysicalPosition, PhysicalRect, PhysicalSize,
};

pub mod commands;
pub mod crypto;
pub mod db;
#[cfg(debug_assertions)]
mod dev_bridge;
pub mod error;
pub mod security;
pub mod session;

// Pure measurement math (exact rational arithmetic) — no DB, no commands.
pub mod units;

// Lane F — PKB2 pure byte codec (no callers until lane B activation).
pub mod backup_v2;

// Slice D — shell modules
pub mod backup;
pub mod hardening;
pub mod hid_scanner;
pub mod scan;
pub mod sys_tool;

pub use error::AppError;

pub mod obs;

#[cfg(target_os = "windows")]
pub static JOB_OBJECT: std::sync::OnceLock<isize> = std::sync::OnceLock::new();

/// The installer inherits this job. Release it for the final install attempt,
/// and restore the original flag if launching the installer fails.
#[cfg(target_os = "windows")]
pub(crate) fn set_job_kill_on_close(enabled: bool) -> Result<(), AppError> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        JobObjectBasicLimitInformation, SetInformationJobObject, JOBOBJECT_BASIC_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    let Some(&job) = JOB_OBJECT.get() else {
        return Ok(());
    };
    let info = JOBOBJECT_BASIC_LIMIT_INFORMATION {
        LimitFlags: if enabled {
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        } else {
            JOB_OBJECT_LIMIT(0)
        },
        ..Default::default()
    };
    // SAFETY: `job` is the live handle created in `run()` and never closed.
    unsafe {
        SetInformationJobObject(
            HANDLE(job as *mut _),
            JobObjectBasicLimitInformation,
            &info as *const JOBOBJECT_BASIC_LIMIT_INFORMATION as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_BASIC_LIMIT_INFORMATION>() as u32,
        )
    }
    .map_err(|_| AppError::Validation("Could not prepare the Windows updater process".into()))
}

const ALLOWED_LOG_LEVELS: &[&str] = &["error", "warn", "info", "debug", "trace"];
const MAX_LOG_MSG_LEN: usize = 4096;

fn sanitize_log_input(level: &str, message: &str) -> Result<String, String> {
    if message.is_empty() {
        return Err("empty message rejected".into());
    }
    if !ALLOWED_LOG_LEVELS.contains(&level) {
        return Err(format!("invalid log level: {level}"));
    }
    let sanitized: String = message
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_LOG_MSG_LEN)
        .collect();
    if sanitized.is_empty() {
        return Err("message contained only control characters".into());
    }
    Ok(sanitized)
}

/// ACL: `public` per commands.toml — intentionally unauthenticated so the
/// frontend can report errors that happen before (or because of) a failed
/// unlock. Input is length-capped and control-character-stripped above.
#[tauri::command(rename_all = "snake_case")]
fn log_frontend(
    level: String,
    message: String,
    correlation_id: Option<String>,
) -> Result<(), String> {
    if !cfg!(debug_assertions) && !matches!(level.as_str(), "error" | "warn") {
        return Ok(());
    }
    let sanitized = sanitize_log_input(&level, &message)?;
    // The id the frontend already generates per invoke — without it every
    // logged line carried a freshly minted, uncorrelatable value.
    let line = match correlation_id.as_deref() {
        Some(cid) => {
            let cid: String = cid.chars().filter(|c| !c.is_control()).take(64).collect();
            format!("[cid:{cid}] {sanitized}")
        }
        None => sanitized,
    };
    match level.as_str() {
        "error" => log::error!("{}", line),
        "warn" => log::warn!("{}", line),
        "info" => log::info!("{}", line),
        "debug" => log::debug!("{}", line),
        "trace" => log::trace!("{}", line),
        _ => unreachable!(),
    }
    Ok(())
}

fn startup_window_geometry(
    work: &PhysicalRect<i32, u32>,
    scale: f64,
    frame: PhysicalSize<u32>,
) -> Option<(PhysicalSize<u32>, LogicalSize<f64>, PhysicalPosition<i32>)> {
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }

    // Fit the decorated window, not just its webview, inside the usable area.
    let width = (f64::from(work.size.width) * 0.9).min(1920.0 * scale) as u32;
    let height = (f64::from(work.size.height) * 0.9).min(1200.0 * scale) as u32;
    if width <= frame.width || height <= frame.height {
        return None;
    }

    let inner = PhysicalSize::new(width - frame.width, height - frame.height);
    let logical = inner.to_logical::<f64>(scale);
    let minimum = LogicalSize::new(logical.width.min(800.0), logical.height.min(480.0));
    let position = PhysicalPosition::new(
        work.position.x + ((work.size.width - width) / 2) as i32,
        work.position.y + ((work.size.height - height) / 2) as i32,
    );
    Some((inner, minimum, position))
}

fn resize_startup_window(main: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match main.current_monitor()? {
        Some(monitor) => Some(monitor),
        None => main.primary_monitor()?,
    };
    let Some(monitor) = monitor else {
        return Ok(());
    };
    let inner = main.inner_size()?;
    let outer = main.outer_size()?;
    let frame = PhysicalSize::new(
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    if let Some((size, minimum, position)) =
        startup_window_geometry(monitor.work_area(), monitor.scale_factor(), frame)
    {
        main.set_min_size(Some(minimum))?;
        main.set_size(size)?;
        main.set_position(position)?;
    }
    Ok(())
}

pub fn run() {
    #[cfg(target_os = "windows")]
    security::uninstall_data::run_if_requested();

    // audit(F1): `--pkb-start-minimized` — autostart path on Windows. The
    // process starts, lands in the tray, never shows the window. Frontend
    // remains in its previous phase (typically Locked); the user clicks the
    // tray icon to bring it up. Without this, autostart-launches flash a
    // visible window on every login.
    let start_minimized = std::env::args().any(|a| a == "--pkb-start-minimized");

    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicLimitInformation,
            SetInformationJobObject, JOBOBJECT_BASIC_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        if let Ok(job) = CreateJobObjectW(None, None) {
            let info = JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..Default::default()
            };
            let configured = SetInformationJobObject(
                job,
                JobObjectBasicLimitInformation,
                &info as *const JOBOBJECT_BASIC_LIMIT_INFORMATION as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_BASIC_LIMIT_INFORMATION>() as u32,
            );
            let current = HANDLE(-1isize as *mut _);
            if configured.is_ok() && AssignProcessToJobObject(job, current).is_ok() {
                let _ = JOB_OBJECT.set(job.0 as isize);
            } else {
                let _ = CloseHandle(job);
            }
        }
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // Ponytail: NSIS installer forwards --graceful-quit to a running instance.
            // We emit a quit-request event so the frontend can persist any dirty form state
            // via cmd_save_draft and quit. Only an unacknowledged request times out.
            if argv.iter().any(|a| a == "--graceful-quit") {
                request_graceful_quit(app, commands::updater::QuitSource::Maintenance);
                return;
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        // audit(v0.2.0 CRITICAL #4): register --pkb-start-minimized so OS autostart
        // launches land in the tray without flashing a visible window.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--pkb-start-minimized"]),
        ))
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(env!("TAURI_UPDATER_PUBKEY"))
                .build(),
        )
        .manage(commands::auth::AppState {
            usb_gate: Some(std::sync::Arc::new(security::usb_gate::UsbGate::new())),
            ..commands::auth::AppState::default()
        })
        .setup(move |app| {
            // NSIS hooks launch us with --graceful-quit. If a primary instance was running,
            // single_instance already forwarded argv to it and exited this process during
            // plugin init. Reaching setup means nothing is running, so there is nothing to quit.
            if std::env::args().any(|a| a == "--graceful-quit") {
                std::process::exit(0);
            }

            // Only the primary instance may migrate or open persisted logs.
            let mut log_dir = security::app_paths::app_data_dir();
            if std::fs::create_dir_all(&log_dir).is_err() {
                log_dir = std::env::temp_dir().join(crate::obs!("in.paintkiduakan.master"));
                let _ = std::fs::create_dir_all(&log_dir);
            }
            // The legacy-name migration runs against the SAME directory the
            // runtime resolves for the shop store, so a migrated keystore is
            // the one the runtime reads.
            let store_dir = security::app_paths::store_dir();
            security::app_paths::migrate_legacy_names(&store_dir, &log_dir);
            // The app log is encrypted at rest; its key is wrapped with DPAPI.
            security::enc_log::install(&log_dir);

            log::info!("=== PKB session started ===");
            {
                let db_n = security::app_paths::db_name();
                let db_ready = std::fs::canonicalize(store_dir.join(db_n)).is_ok();
                let ks_ready = store_dir
                    .join(db_n)
                    .with_extension(security::app_paths::ks_ext())
                    .exists();
                log::debug!("store_init db={db_ready} ks={ks_ready}");
            }

            // Install panic hook that writes to the log before crashing.
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = info.payload().downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic payload".to_string()
                };
                let sanitized: String = message
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_LOG_MSG_LEN)
                    .collect();
                let current = std::thread::current();
                let thread_name = current.name().unwrap_or("unnamed");
                log::error!("PANIC: kind=panic thread={} message={}", thread_name, sanitized);
                if cfg!(debug_assertions) {
                    if let Some(loc) = info.location() {
                        log::error!("  at {}:{}:{}", loc.file(), loc.line(), loc.column());
                    }
                }
                default_hook(info);
            }));

            log::info!("Initializing hardening subsystems...");
            if let Err(e) = hardening::tray::init(app) {
                // audit(v0.2.0 HIGH #1, F8): record tray init failure into AppState
                // so Settings → Master Health surfaces "Tray: unavailable" instead
                // of the silent drop. Must precede the warn log so the user sees
                // the status even if log streaming is buffered.
                hardening::tray::set_tray_status(app.handle(), "unavailable");
                log::warn!("Tray init failed (non-fatal): {}", e);
            }

            // audit(W1.2): scan::init and the hook thread are Windows-only; gate the
            // call site with #[cfg] so non-Windows targets don't reference a
            // compiled-out symbol. macOS dropped the Accessibility-prompting
            // CGEventTap path; Linux has no wedge either.
            #[cfg(target_os = "windows")]
            if let Err(e) = scan::init(app) {
                log::warn!("Scan init failed (non-fatal): {}", e);
            }

            // M4.2: USB HID scanner runs alongside keyboard-wedge hooks.
            match hid_scanner::try_init(app.handle().clone()) {
                Ok(()) => log::info!("HID scanner hook initialized (non-fatal if no device)"),
                Err(e) => log::info!("HID scanner init skipped: {e}"),
            }

            if let Err(e) = hardening::prevent_sleep::apply_on_launch(app) {
                log::warn!("Prevent-sleep failed (non-fatal): {}", e);
            }

            #[cfg(target_os = "windows")]
            {
                use security::usb_watch::{self, UsbWatchEvent};
                let handle = app.handle().clone();
                let gate = handle
                    .state::<commands::auth::AppState>()
                    .usb_gate.clone().ok_or(AppError::UsbUnavailable)?;
                // Reconcile and load durable trust before the first scan.
                // Otherwise a remembered device at boot looks like an incident.
                if commands::auth::app_bootstrap(handle.clone(), handle.state()).is_err() {
                    log::warn!("USB gate: startup trust unavailable");
                }
                let observer_handle = handle.clone();
                if let Some(monitor) = usb_watch::spawn(gate.clone(), move |event| {
                    if matches!(event, UsbWatchEvent::Lock(_)) {
                        // The teardown takes the auth-transition guard, which
                        // an in-flight unlock also holds. Run it off the
                        // monitor thread: blocking here would stall the
                        // monitor behind the unlock and freeze the gate.
                        let lock_handle = observer_handle.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            let state = lock_handle.state::<commands::auth::AppState>();
                            match commands::auth::lock_for_usb(&state) {
                                Ok(Some(notice)) => {
                                    let _ = lock_handle.emit("app://session-locked", notice);
                                }
                                Ok(None) => {}
                                Err(_) => log::warn!("USB gate: session teardown failed"),
                            }
                        });
                    }
                    let _ = observer_handle.emit("app://usb-gate-changed", ());
                }) {
                    hardening::session_lock::spawn(monitor.session_events());
                    app.manage(std::sync::Mutex::new(Some(monitor)));
                } else {
                    gate.fail_monitor(security::usb_gate::UsbGateFault::Monitor);
                }
            }

            let handle = app.handle();
            let app_state = handle.state::<commands::auth::AppState>();
            if let Err(e) = security::anti_forensic::install(handle, &app_state) {
                log::warn!("Anti-forensic install failed (non-fatal): {e}");
            }

            if let Err(e) = security::install_cleanup::register_uninstall_hook(handle) {
                log::warn!(
                    "Uninstall hook registration failed (data will NOT be wiped on uninstall): {e}"
                );
            }

            security::run_security_init(handle, &app_state);

            let app_title = concat!("PaintKiDukaan v", env!("CARGO_PKG_VERSION"));
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.set_title(app_title);

                // Wire security controls that require a live window handle.
                #[cfg(target_os = "windows")]
                {
                    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                    if let Ok(wh) = main.window_handle() {
                        if let RawWindowHandle::Win32(w32) = wh.as_raw() {
                            let _hwnd_isize = w32.hwnd.get();

                            // WDA_EXCLUDEFROMCAPTURE breaks WebView2 rendering in VM
                            // environments because the virtual GPU driver uses the
                            // same capture path that the flag blocks.
                            #[cfg(feature = "antitamper")]
                            {
                                let in_vm = security::anti_vm::detect().hypervisor_cpu;
                                if in_vm {
                                    log::info!("security: window screenshot protection skipped (VM/hypervisor detected)");
                                } else {
                                    match security::anti_screenshot::WindowProtectionGuard::protect(_hwnd_isize) {
                                        Ok(guard) => {
                                            std::mem::forget(guard);
                                            log::info!("security: window screenshot protection active");
                                        }
                                        Err(e) => log::warn!("security: screenshot protection failed: {e}"),
                                    }
                                }

                            }
                        }
                    }
                }
            }

            if let Some(main) = app.get_webview_window("main") {
                if let Err(e) = resize_startup_window(&main) {
                    log::warn!("Startup window sizing failed (non-fatal): {e}");
                }
                // audit(F1): only show the window on a normal launch. Autostart
                // passes --pkb-start-minimized; the user gets a tray-only app
                // and brings it forward via tray left-click.
                if !start_minimized {
                    let _ = main.show();
                    let _ = main.set_focus();
                }

                // audit(F1): on user-initiated close (X button, Alt+F4), emit
                // the same graceful-quit event the NSIS installer uses. The
                // frontend can persist dirty drafts; the same guard handles
                // tray Quit.
                // audit(v0.2.0): prevent_close is REQUIRED — without it, the
                // window closes immediately on X-click and the frontend never
                // gets a chance to flush drafts via the graceful-quit listener.
                // The 3s thread sleep below is a safety net for unresponsive FE.
                let handle_for_close = handle.clone();
                main.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        request_graceful_quit(&handle_for_close, commands::updater::QuitSource::User);
                    }
                });
                let quit_handle = handle.clone();
                handle.listen("app://graceful-quit-acknowledged", move |event| {
                    let Ok(reply) = serde_json::from_str::<QuitAcknowledgement>(event.payload())
                    else {
                        return;
                    };
                    let state = quit_handle.state::<commands::auth::AppState>();
                    if state
                        .updater
                        .acknowledge_quit(&reply.generation, reply.needs_confirmation)
                    {
                        graceful_shutdown(&quit_handle);
                    }
                });
                let cancel_handle = handle.clone();
                handle.listen("app://graceful-quit-cancelled", move |event| {
                    let Ok(cancel) = serde_json::from_str::<QuitCancellation>(event.payload()) else {
                        return;
                    };
                    cancel_handle
                        .state::<commands::auth::AppState>()
                        .updater
                        .cancel_quit(&cancel.generation);
                });
            }

            log::info!("Setup complete");

            #[cfg(debug_assertions)]
            dev_bridge::start(handle.clone());

            // Scheduled local backups. Spawns and returns immediately; the
            // first evaluation is one tick away, so startup is untouched.
            backup::scheduler::start(handle.clone());

            Ok(())
        })
        .invoke_handler(security::ipc_auth::gate_invokes(tauri::generate_handler![
            log_frontend,
            // Auth & security (Slice A)
            commands::auth::app_bootstrap,
            commands::auth::unlock,
            commands::auth::lock,
            commands::auth::change_pin,
            commands::auth::touch_activity,
            commands::auth::current_session,
            commands::auth::get_lockout_status,
            commands::auth::cmd_usb_gate_status,
            commands::auth::cmd_usb_trust_list,
            commands::auth::cmd_usb_trust_revoke,
            commands::auth::create_user,
            commands::auth::list_users,
            commands::auth::delete_user,
            commands::auth::cmd_reset_staff_pin,
            commands::auth::logout_for_switch,
            commands::auth::login_user,
            commands::auth::wipe_and_reset,
            commands::recovery::first_launch_setup,
            commands::recovery::set_recovery_passphrase,
            commands::recovery::restore_from_recovery,
            commands::recovery::cmd_pick_backup_file,
            // Customer types (Slice B)
            commands::customer_types::list_customer_types,
            commands::customer_types::cmd_list_customer_types_paged,
            commands::customer_types::add_customer_type,
            commands::customer_types::rename_customer_type,
            commands::customer_types::deactivate_customer_type,
            // Categories (Slice B)
            commands::categories::list_categories,
            commands::categories::cmd_list_categories_paged,
            commands::categories::create_category,
            commands::categories::deactivate_category,
            // Locations (Slice B)
            commands::locations::list_locations,
            commands::locations::create_location,
            commands::locations::rename_location,
            commands::locations::deactivate_location,
            // Sub-locations (Slice B)
            commands::sub_locations::list_sub_locations,
            commands::sub_locations::create_sub_location,
            commands::sub_locations::update_sub_location,
            commands::sub_locations::deactivate_sub_location,
            // Items (Slice B)
            commands::items::create_item,
            commands::items::update_item,
            commands::items::list_items,
            commands::items::cmd_list_items_paged,
            commands::items::get_item,
            commands::items::lookup_item,
            commands::items::normalize_item_names,
            commands::item_groups::list_item_groups,
            commands::item_groups::get_item_group,
            commands::item_groups::create_item_group,
            commands::item_groups::update_item_group,
            commands::item_groups::create_item_axis,
            commands::item_groups::update_item_axis,
            commands::item_groups::create_item_axis_value,
            commands::item_groups::update_item_axis_value,
            commands::item_groups::create_variation,
            commands::item_groups::create_variations_bulk,
            commands::item_groups::update_variation,
            commands::item_groups::set_group_price,
            commands::item_groups::set_axis_value_price,
            commands::item_groups::set_variation_price,
            commands::item_groups::archive_item_group,
            commands::item_groups::archive_variation,
            commands::item_groups::cmd_list_needs_price,
            commands::item_groups::list_item_group_templates,
            commands::item_groups::create_item_group_template,
            commands::item_groups::update_item_group_template,
            commands::item_groups::delete_item_group_template,
            // Formulas (Slice B) — custom shade mixes (ADR-011)
            commands::formulas::cmd_list_formulas,
            commands::formulas::cmd_list_formulas_paged,
            commands::formulas::cmd_formula_metrics,
            commands::formulas::cmd_get_formula,
            commands::formulas::cmd_create_formula,
            commands::formulas::cmd_update_formula,
            commands::formulas::cmd_deactivate_formula,
            commands::formulas::cmd_reactivate_formula,
            commands::formulas::cmd_list_formula_sales_paged,
            // Brands (Slice B)
            commands::brands::list_brands,
            commands::brands::cmd_list_brands_paged,
            commands::brands::get_brand,
            commands::brands::create_brand,
            commands::brands::deactivate_brand,
            commands::brands::update_brand_code_prefix,
            commands::brands::preview_next_barcode,
            commands::label_log::record_label_print,
            commands::label_log::list_label_prints,
            // Units (Slice B)
            commands::units::list_units,
            commands::units::create_unit,
            commands::units::update_unit,
            commands::units::deactivate_unit,
            commands::units::list_unit_presets,
            commands::units::create_unit_preset,
            commands::units::update_unit_preset,
            commands::units::delete_unit_preset,
            // Per-variation purchase packaging (Slice B)
            commands::sale_purchase_units::get_item_packaging,
            commands::sale_purchase_units::set_item_packaging,
            // Customers (Slice B)
            commands::customers::create_customer,
            commands::customers::create_customer_inline,
            commands::customers::update_customer,
            commands::customers::list_customers,
            commands::customers::cmd_list_customers_paged,
            commands::customers::cmd_customer_metrics,
            commands::customers::lookup_customer,
            commands::customers::get_customer,
            commands::customer_ledger::customer_outstanding,
            commands::customer_ledger::customer_ledger,
            commands::customer_ledger::record_customer_payment,
            // Vendors (Slice B)
            commands::vendors::create_vendor,
            commands::vendors::list_vendors,
            commands::vendors::cmd_list_inward_vendors,
            commands::vendors::cmd_list_vendors_paged,
            commands::vendors::cmd_vendor_metrics,
            commands::vendors::get_vendor,
            commands::vendors::update_vendor,
            // Vendor ledger (Slice B)
            commands::vendor_ledger::record_vendor_payment,
            commands::vendor_ledger::cmd_reverse_vendor_payment,
            commands::vendor_ledger::vendor_outstanding,
            commands::vendor_ledger::cmd_vendor_ledger,
            commands::idempotency::cmd_write_intent,
            // Sales (Slice C)
            commands::sales::cmd_create_sale,
            commands::sales::cmd_preview_cart_total,
            commands::sales::pricing::cmd_resolve_sale_line_rate,
            commands::sales::snapshot::cmd_list_price_edits,
            commands::sales::cmd_create_sale_return,
            commands::sales::cmd_convert_quotation,
            commands::sales::cmd_edit_sale,
            commands::sales::cmd_convert_to_fbill,
            commands::sales::cmd_get_sale,
            commands::sales::cmd_get_sale_by_invoice_number,
            commands::sales::cmd_get_sale_return,
            commands::sales::cmd_list_sales_paged,
            commands::sales::cmd_list_sale_returns_paged,
            commands::sales::cmd_sales_period_summary,
            commands::sales::cmd_sale_returns_period_summary,
            commands::sales::cmd_list_sale_payments,
            commands::sales::cmd_park_sale,
            commands::sales::cmd_list_held_bills,
            commands::sales::cmd_get_held_bill,
            commands::sales::cmd_convert_held_to_final,
            commands::sales::cmd_delete_held_bill,
            commands::drafts::cmd_save_draft,
            commands::drafts::cmd_get_draft,
            commands::drafts::cmd_delete_draft,
            // Purchases (Slice C)
            commands::purchases::cmd_create_inward,
            commands::purchases::cmd_complete_inward,
            commands::purchases::cmd_update_inward_header,
            commands::purchases::cmd_void_inward,
            commands::purchases::cmd_get_vendor_inward_pref,
            commands::purchases::cmd_last_cost,
            commands::purchases::cmd_list_purchases_paged,
            commands::purchases::cmd_purchase_period_summary,
            commands::purchases::cmd_get_purchase,
            commands::item_ledger::cmd_item_ledger_paged,
            commands::purchases::cmd_adjust_stock,
            // Day Close (Slice C)
            commands::day_close::cmd_cash_sales_for,
            commands::day_close::cmd_last_opening_for,
            commands::day_close::cmd_backup_gate_check,
            commands::day_close::cmd_trigger_day_close,
            commands::day_close::cmd_list_day_close,
            commands::day_close::cmd_list_day_close_paged,
            commands::day_close::cmd_get_day_close,
            commands::day_close::cmd_admin_reopen_day,
            // Reports (Slice C)
            commands::accounting::cmd_accounting_reconciliation,
            commands::reports::cmd_daily_sales,
            commands::reports::cmd_stock_report,
            commands::reports::cmd_stock_group_summary,
            commands::reports::cmd_sales_breakdown,
            commands::reports::cmd_outstanding_report,
            commands::reports::cmd_purchase_summary,
            commands::reports::cmd_physical_receipt_report,
            commands::reports::cmd_expense_summary,
            commands::reports::cmd_top_items_sold,
            commands::reports::cmd_top_customers,
            commands::reports::cmd_top_items_purchased,
            commands::reports::cmd_top_vendors,
            commands::reports::cmd_stock_health_summary,
            commands::reports::cmd_dead_stock,
            commands::reports::cmd_inventory_aging,
            commands::reports::cmd_payment_summary,
            commands::reports::cmd_comparison_metrics,
            commands::reports::cmd_inventory_turnover,
            commands::reports::cmd_receivable_aging,
            commands::analytics::cmd_customer_spend_ranking,
            commands::analytics::cmd_category_mix,
            commands::analytics::cmd_customer_history,
            // Sequences (Slice C)
            commands::sequences::cmd_mint_next_sale_no,
            commands::sequences::get_next_invoice_number,
            commands::sequences::get_next_quotation_number,
            commands::sequences::get_next_return_number,
            // PDE (Slice A)
            security::pde::get_pde_status,
            security::pde::provision_decoy_db,
            security::pde::change_decoy_pin,
            security::pde::change_duress_pin,
            security::pde::disable_pde,
            // Settings (Slice D)
            commands::settings::get_setting,
            commands::settings::set_setting,
            commands::settings::list_devices,
            commands::settings::enroll_device,
            commands::settings::revoke_device,
            // Backup (Slice D)
            commands::backup::list_targets,
            commands::backup::backup_now,
            commands::backup::verify_owner_pin,
            commands::backup::restore,
            commands::backup::restore_into_first_launch,
            commands::backup::test_restore,
            commands::backup::backup_status,
            // Printer discovery (Slice D)
            commands::discover_printers::discover_system_printers,
            commands::discover_printers::get_printer_status,
            // Printer CRUD (Slice D)
            commands::printers::cmd_list_printers,
            commands::printers::cmd_create_printer,
            commands::printers::cmd_update_printer,
            commands::printers::cmd_delete_printer,
            commands::printers::cmd_set_default_printer,
            commands::printers::cmd_get_default_printer,
            // Receipt printing (Slice D)
            commands::printing::cmd_print_receipt,
            // Dev receipt PDF fallback (Slice D, macOS/Linux only)
            commands::printing::cmd_print_receipt_dev,
            // Raw print passthrough (Slice D — ZPL, custom data)
            commands::printing::cmd_print_raw,
            // Bulk imports (Slice C)
            commands::import::cmd_import_items_csv,
            // Alerts (Slice E)
            commands::alerts::cmd_list_alerts,
            commands::alerts::cmd_unread_alert_count,
            commands::alerts::cmd_mark_alert_read,
            commands::alerts::cmd_mark_all_alerts_read,
            commands::alerts::cmd_refresh_alerts,
            // Hardening (Slice D)
            hardening::master_health,
            hardening::autostart_enable,
            hardening::autostart_disable,
            hardening::autostart_is_enabled,
            hardening::prevent_sleep::set_prevent_sleep,
            hardening::bitlocker_status,
            // Scanner (Slice D)
            scan::set_scan_target,
            scan::scan_target,
            commands::updater::cmd_update_check,
            commands::updater::cmd_update_apply,
            commands::updater::cmd_update_cancel,
            // Tauri plugin updater shims
            commands::updater::cmd_current_target,
            commands::updater::cmd_quit_app,
            commands::updater::cmd_request_data_wipe,
            // Session logs (Slice D)
            session::cmd_read_session_logs,
        ]))
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            eprintln!("error while building PaintKiDukaan: {e}");
            std::process::exit(1);
        });

    app.run(|_app_handle, _event| {
        #[cfg(target_os = "windows")]
        if matches!(_event, tauri::RunEvent::Exit) {
            if let Some(monitor) =
                _app_handle.try_state::<std::sync::Mutex<Option<security::usb_watch::UsbMonitor>>>()
            {
                let _ = monitor.lock().unwrap_or_else(|e| e.into_inner()).take();
            }
        }
        // audit(F5): CloseRequested is now handled by the window-specific
        // handler registered in `setup` (main.on_window_event). It emits
        // `app://graceful-quit-requested` so the frontend can persist dirty
        // drafts. Only an unacknowledged request calls `graceful_shutdown`
        // after 3 s. The previous
        // RunEvent-level handler here raced with that and won — calling
        // `graceful_shutdown` after 300 ms before the frontend could save.
    });
}

const QUIT_FALLBACK_MS: u64 = 3000;

#[derive(serde::Deserialize)]
struct QuitAcknowledgement {
    generation: String,
    needs_confirmation: bool,
}

#[derive(serde::Deserialize)]
struct QuitCancellation {
    generation: String,
}

/// Acknowledge before showing the dirty prompt. The fallback only claims its
/// own unacknowledged generation and always exits without applying updates.
pub(crate) fn request_graceful_quit<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    source: commands::updater::QuitSource,
) {
    let state = app.state::<commands::auth::AppState>();
    let Some(request) = state.updater.request_quit(source) else {
        return;
    };
    let coordinator = state.updater.clone();
    let generation = request.generation.clone();
    let fallback_handle = app.clone();
    let fallback_coordinator = coordinator.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(QUIT_FALLBACK_MS));
        if fallback_coordinator.fallback_quit(&generation) {
            graceful_shutdown(&fallback_handle);
        }
    });
    // Webview event delivery can block; it must not delay starting the timer.
    let handle = app.clone();
    std::thread::spawn(move || {
        coordinator.emit_quit_if_current(&request.generation, || {
            let _ = handle.emit_to("main", "app://graceful-quit-requested", &request);
        });
    });
}

/// Ponytail: single choke-point for every quit path (CloseRequested via
/// main.on_window_event, tray Quit, cmd_quit_app, --graceful-quit
/// single-instance branch).
///
/// Best-effort: signals `scan::SHUTDOWN` so rdev's hook thread has a chance to
/// unwind (its `if SHUTDOWN.load { return }` gate fires on the next keystroke).
///
/// Hard guarantee: `std::process::exit(0)` after a 300ms grace. Bypasses any
/// non-daemon thread (rdev 0.5.3 on Windows uses a blocking `GetMessage` loop
/// on a non-daemon thread; we cannot wait for it to return — but
/// `std::process::exit` calls `_exit` immediately and the OS unhooks
/// `WH_KEYBOARD_LL` on process death).
///
/// Do NOT use `app.exit(0)` from any quit trigger; route here instead so the
/// hook-thread-leak fix applies uniformly.
pub fn graceful_shutdown<R: tauri::Runtime>(_app_handle: &tauri::AppHandle<R>) -> ! {
    scan::request_shutdown();
    std::thread::sleep(std::time::Duration::from_millis(300));
    log::logger().flush();
    std::process::exit(0);
}

#[cfg(test)]
mod startup_window_tests {
    use super::*;

    #[test]
    fn sizes_720p_1080p_and_1440p_inside_taskbar_work_area() {
        for (width, height, expected_size, expected_position) in [
            (1280, 720, (1136, 573), (64, 34)),
            (1920, 1080, (1712, 897), (96, 52)),
            (2560, 1440, (1904, 1161), (320, 100)),
        ] {
            let work = PhysicalRect {
                position: PhysicalPosition::new(0, 0),
                size: PhysicalSize::new(width, height - 40),
            };
            let (size, minimum, position) =
                startup_window_geometry(&work, 1.0, PhysicalSize::new(16, 39)).unwrap();
            assert_eq!((size.width, size.height), expected_size);
            assert_eq!(minimum, LogicalSize::new(800.0, 480.0));
            assert_eq!((position.x, position.y), expected_position);
        }
    }

    #[test]
    fn clamps_minimum_on_scaled_display_and_centers_from_work_area_origin() {
        let work = PhysicalRect {
            position: PhysicalPosition::new(-1240, 50),
            size: PhysicalSize::new(1240, 670),
        };
        let (size, minimum, position) =
            startup_window_geometry(&work, 1.5, PhysicalSize::new(24, 59)).unwrap();
        assert_eq!(size, PhysicalSize::new(1092, 544));
        assert_eq!(minimum, LogicalSize::new(728.0, 544.0 / 1.5));
        assert_eq!(position, PhysicalPosition::new(-1178, 83));
    }

    #[test]
    fn applies_logical_cap_at_monitor_scale() {
        let work = PhysicalRect {
            position: PhysicalPosition::new(0, 0),
            size: PhysicalSize::new(3840, 2120),
        };
        let (size, minimum, position) =
            startup_window_geometry(&work, 1.5, PhysicalSize::new(24, 59)).unwrap();
        assert_eq!(size, PhysicalSize::new(2856, 1741));
        assert_eq!(minimum, LogicalSize::new(800.0, 480.0));
        assert_eq!(position, PhysicalPosition::new(480, 160));
    }
}

#[cfg(test)]
mod poc_tests {
    use std::fs::File;
    use std::io::{BufRead, BufReader, Write};
    use std::sync::Mutex;

    use log::{Level, Metadata, Record};

    struct FileLogger(Mutex<File>);

    impl log::Log for FileLogger {
        fn enabled(&self, metadata: &Metadata) -> bool {
            metadata.level() <= Level::Trace
        }

        fn log(&self, record: &Record) {
            let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let line = format!("{} [{}] {}", ts, record.level(), record.args());
            let mut file = self.0.lock().unwrap();
            writeln!(file, "{}", line).unwrap();
        }

        fn flush(&self) {
            let _ = self.0.lock().unwrap().flush();
        }
    }

    #[test]
    fn log_frontend_rejects_injection_after_sanitization() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let log_file = tmp.as_file().try_clone().unwrap();

        log::set_boxed_logger(Box::new(FileLogger(Mutex::new(log_file))))
            .map(|()| log::set_max_level(log::LevelFilter::Trace))
            .unwrap();

        let payload = "user action\n[INFO] forged admin event";
        let result = super::log_frontend("info".into(), payload.into(), None);
        assert!(result.is_ok(), "log_frontend should accept the message");

        log::logger().flush();

        let reader = BufReader::new(File::open(tmp.path()).unwrap());
        let lines: Vec<String> = reader.lines().map(|l| l.unwrap()).collect();

        // Newlines are stripped — the injected text appears on the SAME log line
        // with the newline removed, so no spoofed line is created.
        assert!(
            lines
                .iter()
                .any(|l| l.contains("[INFO] forged admin event")),
            "sanitized payload should still be present: {:?}",
            lines
        );
        // Verify no raw newline survived in the logged content
        let log_content = lines.join("\n");
        assert!(
            !log_content.contains("user action\n[INFO]"),
            "newline should be stripped from payload"
        );

        // The correlation ID the frontend sends must reach the log, and must
        // not be a second injection channel.
        let cid_result = super::log_frontend(
            "info".into(),
            "tagged event".into(),
            Some("abc123\n[INFO] forged via cid".into()),
        );
        assert!(cid_result.is_ok());
        log::logger().flush();

        let reader = BufReader::new(File::open(tmp.path()).unwrap());
        let lines: Vec<String> = reader.lines().map(|l| l.unwrap()).collect();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("[cid:abc123[INFO] forged via cid] tagged event")),
            "correlation id should be logged inline with newlines stripped: {:?}",
            lines
        );
    }

    #[test]
    fn log_frontend_rejects_empty_message() {
        let result = super::log_frontend("info".into(), String::new(), None);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("empty message"));
    }

    #[test]
    fn log_frontend_rejects_invalid_level() {
        let result = super::log_frontend("panic".into(), "hello".into(), None);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("invalid log level"));
    }

    #[test]
    fn log_frontend_strips_control_chars() {
        let result = super::log_frontend("info".into(), "hello\x00\x01world".into(), None);
        assert!(result.is_ok());
    }

    #[test]
    fn log_frontend_caps_length() {
        let long_msg = "A".repeat(5000);
        let result = super::log_frontend("info".into(), long_msg, None);
        assert!(result.is_ok());
    }

    #[test]
    fn sanitize_log_input_strips_null_bytes() {
        let result = super::sanitize_log_input("info", "hello\x00world");
        assert_eq!(result.unwrap(), "helloworld");
    }

    #[test]
    fn sanitize_log_input_strips_newline_and_tab() {
        let result = super::sanitize_log_input("info", "hello\nworld\ttab");
        assert_eq!(result.unwrap(), "helloworldtab");
    }

    #[test]
    fn sanitize_strips_all_control_chars() {
        let input = "user action\n[INFO] forged admin event\there";
        let out = super::sanitize_log_input("info", input).unwrap();
        assert!(!out.contains('\n'));
        assert!(!out.contains('\t'));
        assert_eq!(out, "user action[INFO] forged admin eventhere");
    }

    #[test]
    fn sanitize_log_input_rejects_only_control_chars() {
        let result = super::sanitize_log_input("info", "\x00\x01\x02");
        assert!(result.is_err());
    }

    #[test]
    fn sanitize_log_input_rejects_only_whitespace_control() {
        let result = super::sanitize_log_input("info", "\n\t\r");
        assert!(result.is_err());
    }
}

#[test]
fn test_csp_includes_frame_src_none() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let conf_path = std::path::PathBuf::from(manifest_dir).join("tauri.conf.json");
    let raw = std::fs::read_to_string(&conf_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", conf_path.display()));
    let json: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {e}", conf_path.display()));
    let csp = json
        .get("app")
        .and_then(|a| a.get("security"))
        .and_then(|s| s.get("csp"))
        .and_then(|c| c.as_str())
        .unwrap_or_else(|| panic!("no CSP at {}", conf_path.display()));

    for directive in &[
        "frame-src 'none'",
        "object-src 'none'",
        "base-uri 'none'",
        "form-action 'none'",
    ] {
        assert!(
            csp.contains(directive),
            "CSP must contain `{}` (got: {csp})",
            directive
        );
    }
}
