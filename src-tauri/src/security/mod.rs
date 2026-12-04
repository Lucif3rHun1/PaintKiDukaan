#[cfg(feature = "antitamper")]
pub mod amsi_check;
pub mod app_paths;
#[cfg(feature = "antitamper")]
pub mod anti_debug;
#[cfg(feature = "antitamper")]
pub mod anti_dump;
pub mod anti_forensic;
#[cfg(feature = "antitamper")]
pub mod anti_hook;
#[cfg(feature = "antitamper")]
pub mod anti_injection;
#[cfg(feature = "antitamper")]
pub mod anti_screenshot;
#[cfg(feature = "antitamper")]
pub mod anti_sniff;
#[cfg(feature = "antitamper")]
pub mod anti_vm;
// NOT antitamper-gated: the persisted rollback check below is the one guard
// here that a default shop build actually needs, and `antitamper` ships off.
pub mod clock_guard;
pub mod destructive_policy;
pub mod dpapi_keystore;
pub mod enc_log;
#[cfg(feature = "antitamper")]
pub mod firewall;
#[cfg(feature = "antitamper")]
pub mod hostile_env;
pub mod install_cleanup;
pub mod ipc_auth;
#[cfg(feature = "antitamper")]
pub mod mitigation_policy;
#[cfg(feature = "antitamper")]
pub mod ntdll_integrity;
pub mod pde;
pub mod pde_seed;
pub mod pin_entry;
#[cfg(feature = "antitamper")]
pub mod priv_strip;
#[cfg(feature = "antitamper")]
pub mod registry_watch;
pub mod roles;
pub mod secrets_compat;
pub mod secure_delete;
pub mod secure_log;
#[cfg(feature = "antitamper")]
pub mod self_integrity;
pub mod string_obfusc;
#[cfg(feature = "antitamper")]
pub mod syscall;
#[cfg(feature = "antitamper")]
pub mod telemetry_suppress;
#[cfg(feature = "antitamper")]
pub mod usb_watch;

#[cfg(feature = "antitamper")]
pub use amsi_check::*;
#[cfg(feature = "antitamper")]
pub use anti_dump::*;
#[cfg(feature = "antitamper")]
pub use firewall::*;
#[cfg(feature = "antitamper")]
pub use hostile_env::{HostileEnvReport, HostileResponse, ResponseAction};
#[cfg(feature = "antitamper")]
pub use mitigation_policy::*;
#[cfg(feature = "antitamper")]
pub use ntdll_integrity::NtdllReport;
#[cfg(feature = "antitamper")]
pub use priv_strip::*;
#[cfg(feature = "antitamper")]
pub use registry_watch::*;
pub use secrets_compat::*;
pub use secure_delete::*;
pub use secure_log::*;
#[cfg(feature = "antitamper")]
pub use self_integrity::*;
#[cfg(feature = "antitamper")]
pub use syscall::{clear_ssn_cache, resolve_ssn_with_fallback};
#[cfg(feature = "antitamper")]
pub use usb_watch::*;

pub fn install<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    state: &crate::commands::auth::AppState,
) -> tauri::Builder<R> {
    
    ipc_auth::install(builder, state)
}

/// Run all security module startup checks. Called from the Tauri setup hook.
/// Each module's result is logged; failures are non-fatal (defense-in-depth).
pub fn run_security_init(
    app: &tauri::AppHandle<impl tauri::Runtime>,
    state: &crate::commands::auth::AppState,
) {
    // A panic in any single check must NOT abort dev startup. Wrap the whole
    // sequence in catch_unwind; a panicking check becomes a logged warning.
    // (Caveat: STATUS_ACCESS_VIOLATION from unsafe FFI is not a Rust panic and
    // will still terminate the process — those need a code-level fix.)
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_security_init_inner(app, state);
    }));
    if let Err(e) = res {
        log::error!("security: a startup check panicked; continuing: {e:?}");
    }
}

/// Without the `antitamper` feature the startup checks are absent entirely.
/// Access control (`ipc_auth`), the encrypted keystore, secure logging and
/// secure delete are unconditional and live elsewhere in this module.
#[cfg(not(feature = "antitamper"))]
fn run_security_init_inner(
    _app: &tauri::AppHandle<impl tauri::Runtime>,
    _state: &crate::commands::auth::AppState,
) {
}

#[cfg(feature = "antitamper")]
fn run_security_init_inner(
    app: &tauri::AppHandle<impl tauri::Runtime>,
    state: &crate::commands::auth::AppState,
) {
    // Anti-debug detection
    let debug_report = anti_debug::detect();
    if debug_report.debugger_present || debug_report.remote_debugger {
        log::warn!("security: debugger detected — {:?}", debug_report.evidence);
    }

    // Anti-VM detection
    let vm_report = anti_vm::detect();
    if vm_report.hypervisor_cpu || vm_report.vm_registry {
        log::warn!(
            "security: VM environment detected — {:?}",
            vm_report.evidence
        );
    }

    // Anti-sniff detection
    let sniff_report = anti_sniff::detect();
    if sniff_report.pcap_driver || sniff_report.analyzer_process {
        log::warn!(
            "security: network analyzer detected — {:?}",
            sniff_report.evidence
        );
    }

    // Hostile environment orchestration
    let hostile = hostile_env::check_all();
    log::info!("security: hostile env score = {}", hostile.score);

    let response_policy = state
        .settings
        .lock()
        .unwrap()
        .get("security.hostile_response")
        .and_then(|v| v.as_str())
        .map(|s| match s {
            "lock" => HostileResponse::Lock,
            "wipe" => HostileResponse::Wipe,
            _ => HostileResponse::Warn,
        })
        .unwrap_or(HostileResponse::Lock);

    // ponytail: dev builds skip hostile-lock so VM/CI dev stays usable. Production untouched.
    let response_policy = if cfg!(debug_assertions) {
        HostileResponse::Warn
    } else {
        response_policy
    };

    let action = hostile_env::respond(&hostile, response_policy);
    match &action {
        ResponseAction::Log => {}
        ResponseAction::LockSession => {
            log::warn!("security: hostile environment — locking session");
        }
        ResponseAction::WipeData => {
            log::warn!("security: hostile environment — wipe requested (score >= 60)");
        }
    }

    // NTDLL integrity
    let ntdll_report = ntdll_integrity::check_ntdll_integrity();
    if !ntdll_report.text_hash_match || ntdll_report.hook_count > 0 {
        log::warn!(
            "security: ntdll integrity issue — hash_match={}, hooks={}",
            ntdll_report.text_hash_match,
            ntdll_report.hook_count
        );
    }

    // IAT hook detection
    match anti_hook::walk_iat() {
        Ok(iat) if iat.hooked_imports > 0 => {
            log::warn!(
                "security: {} IAT hooks detected — {:?}",
                iat.hooked_imports,
                iat.hooked_functions
            );
        }
        Ok(_) => {}
        Err(e) => log::warn!("security: IAT walk failed: {e}"),
    }

    // Process injection detection
    match anti_injection::check_peb_consistency() {
        Ok(false) => log::warn!("security: PEB consistency check failed — possible injection"),
        Ok(true) => {}
        Err(e) => log::warn!("security: PEB check failed: {e}"),
    }

    // Self-integrity check
    match self_integrity::self_integrity_check() {
        Ok(report) => {
            if !report.signed {
                log::warn!("security: executable is not Authenticode-signed");
            }
            log::info!("security: exe hash = {}", hex::encode(report.exe_hash));
        }
        Err(e) => log::warn!("security: self-integrity check failed: {e}"),
    }

    // Mitigation policies
    match mitigation_policy::apply_full_hardening() {
        Ok(report) => {
            if !report.all_critical_applied {
                log::warn!(
                    "security: not all critical mitigations applied — skipped {:?}",
                    report.skipped
                );
            }
        }
        Err(e) => log::warn!("security: mitigation policy failed: {e}"),
    }

    // Privilege stripping
    if let Err(e) = priv_strip::strip_se_debug_privilege() {
        log::warn!("security: failed to strip SeDebugPrivilege: {e}");
    }

    // Firewall
    match firewall::block_outbound_traffic() {
        Ok(report) => {
            if !report.outbound_blocked {
                log::warn!(
                    "security: outbound firewall rule not applied — {:?}",
                    report.errors
                );
            }
        }
        Err(e) => log::warn!("security: firewall setup failed: {e}"),
    }

    // Clock guard is deliberately absent from this sequence. Its only useful
    // check needs the database path so it can compare against a persisted
    // high-water mark, and it therefore runs on the unlock path
    // (`commands::auth::unlock`) rather than at startup. The in-process
    // monotonic-vs-wall comparison that used to live here set its own baseline
    // microseconds before reading it and could never fire.

    // AMSI check — log full verdict so false positives are diagnosable.
    match amsi_check::init_amsi("PaintKiDukaan") {
        Ok(ctx) if ctx.initialized => {
            let verdict = amsi_check::self_scan_eicar(&ctx);
            log::debug!(
                "security: AMSI scan raw_result={} detected={} — {}",
                verdict.raw_result, verdict.detected, verdict.explanation,
            );
            if !verdict.scanned {
                // The scan could not run (no AV provider registered, the
                // provider disabled, or the call failed). That is not a
                // bypass - a host without AV proves nothing about tampering.
                log::warn!(
                    "security: AMSI scan could not run (raw_result={}) — AV may be absent, disabled, or blocking AMSI",
                    verdict.raw_result,
                );
            } else if !verdict.detected {
                log::warn!(
                    "security: AMSI bypassed (raw_result={}) — {}",
                    verdict.raw_result, verdict.explanation,
                );
            }
        }
        Ok(_) => {
            log::warn!(
                "security: AMSI could not initialize (AmsiInitialize returned !initialized) \
                 — AV may be absent, disabled, or blocking AMSI"
            );
        }
        Err(e) => {
            log::warn!("security: AMSI init error — {e}");
        }
    }

    // Registry watch (non-blocking, spawns thread)
    match registry_watch::watch_critical_keys(|| {
        log::warn!("security: critical registry key changed");
    }) {
        Ok(_) => log::info!("security: registry watch started"),
        Err(e) => log::warn!("security: registry watch failed: {e}"),
    }

    // Telemetry suppression (ETW/AppCompat/Prefetch/Timeline)
    telemetry_suppress::suppress_all();

    // Anti-forensic periodic scrub
    if let Err(e) = anti_forensic::install(app, state) {
        log::warn!("security: anti-forensic install failed: {e}");
    }

    // Anti-dump WER exclusion
    if let Err(e) = anti_dump::exclude_from_windows_error_reporting() {
        log::warn!("security: WER exclusion failed: {e}");
    }

    // USB watch (requires window handle, deferred to when window is available)
    log::info!("security: USB watch deferred (requires window handle)");

    // Secure desktop (created on-demand for PIN entry, not at startup)
    log::info!("security: secure desktop available on-demand");

    log::info!("security: all startup checks complete");
}
pub mod acl_generated;
