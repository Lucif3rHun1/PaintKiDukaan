//! Keyboard-wedge barcode scanner hook (Windows).
//!
//! Runs `rdev::listen` on a background thread, buffers printable keystrokes,
//! and emits a `barcode:scan` Tauri event when the buffer matches the wedge
//! rule from settings: length ≥ `scanner_min_length` and total keystroke time
//! ≤ `len * scanner_avg_ms_per_char` (with a 150 ms floor).
//!
//! Settings are re-read on every keystroke so the user can tune them at
//! runtime from Settings → Scanner.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::ThreadId;
#[cfg(target_os = "windows")]
use std::time::Duration;
use std::time::Instant;

#[cfg(target_os = "windows")]
use rdev::{Event, EventType, Key};
use serde::Serialize;
#[cfg(target_os = "windows")]
use tauri::Emitter;
use tauri::Manager;

use crate::commands::auth::{is_session_expired, AppState};
use crate::security::ipc_auth::authorize_err;
#[cfg(target_os = "windows")]
use crate::AppError;

#[derive(Clone, Debug, Serialize)]
pub struct ScanEvent {
    pub barcode: String,
    pub ts: i64,
}

#[derive(Default)]
pub struct WedgeBuffer {
    pub chars: String,
    pub started: Option<Instant>,
    pub last_keypress: Option<Instant>,
}

#[derive(Default)]
pub struct Scanner {
    target: String,
    usb_ticket: Option<u64>,
    revision: u64,
    // The wedge and each HID device have their own reader thread.
    buffers: HashMap<ThreadId, WedgeBuffer>,
}

impl Scanner {
    fn clear_buffers(&mut self) {
        self.buffers.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    pub(crate) fn disable(&mut self) {
        self.clear_buffers();
        self.target.clear();
        self.usb_ticket = None;
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    fn active(&mut self, state: &AppState) -> bool {
        if self.target.is_empty() {
            return false;
        }
        // USB admission closes synchronously, before the teardown worker runs.
        if is_session_expired(state)
            || state.usb_gate.as_ref().is_some_and(|gate| {
                self.usb_ticket
                    .is_none_or(|ticket| !gate.admission_is_current(ticket))
            })
        {
            self.disable();
            return false;
        }
        true
    }

    pub(crate) fn buffer(&mut self, state: &AppState) -> Option<&mut WedgeBuffer> {
        self.active(state)
            .then(|| self.buffers.entry(std::thread::current().id()).or_default())
    }
}

static SHUTDOWN: AtomicBool = AtomicBool::new(false);

pub fn request_shutdown() {
    SHUTDOWN.store(true, Ordering::SeqCst);
}

pub fn clear_hook_buffer<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.scanner.lock().clear_buffers();
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_scan_target(target: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let revision = state.scanner.lock().revision();
    let ticket = state.usb_admission()?;
    authorize_err("set_scan_target", state.inner())?;
    let mut scanner = state.scanner.lock();
    let enable = !target.is_empty() && target != "locked";
    if enable && scanner.revision() != revision {
        return Err("Scanner target changed".into());
    }
    scanner.disable();
    if enable {
        state.check_usb_admission(ticket)?;
        scanner.usb_ticket = ticket;
        scanner.target = target;
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn scan_target(state: tauri::State<'_, AppState>) -> Result<String, String> {
    authorize_err("scan_target", state.inner())?;
    let mut scanner = state.scanner.lock();
    Ok(if scanner.active(&state) {
        scanner.target.clone()
    } else {
        String::new()
    })
}

#[cfg(target_os = "windows")]
pub fn init<R: tauri::Runtime>(app: &mut tauri::App<R>) -> Result<(), Box<dyn std::error::Error>> {
    let app_for_thread = app.handle().clone();
    if let Err(e) = std::thread::Builder::new()
        .name("pkb-inp".into())
        .spawn(move || run_hook(app_for_thread))
    {
        log::warn!("failed to start scanner hook thread: {e}");
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn is_our_process_foreground() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == std::process::id()
    }
}

#[cfg(target_os = "windows")]
fn run_hook<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    let callback = move |event: Event| {
        if SHUTDOWN.load(Ordering::SeqCst) {
            return;
        }
        match event.event_type {
            EventType::KeyPress(Key::ShiftLeft | Key::ShiftRight) => {}
            EventType::KeyPress(key) => {
                // On Windows, only capture keystrokes when our process owns the
                // foreground window — prevents logging keys from other apps.
                #[cfg(target_os = "windows")]
                if !is_our_process_foreground() {
                    return;
                }

                let app_state = app.state::<crate::commands::auth::AppState>();
                let mut scanner = app_state.scanner.lock();
                if scanner.target.is_empty() {
                    return;
                }

                let settings = match app_state.settings.lock() {
                    Ok(s) => s,
                    Err(_) => {
                        log::error!(
                            "scanner: {}",
                            AppError::Internal("settings lock poisoned".into())
                        );
                        return;
                    }
                };
                let min_length = settings
                    .get("scanner_min_length")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize)
                    .unwrap_or(4);
                let avg_ms_per_char = settings
                    .get("scanner_avg_ms_per_char")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(25);
                drop(settings);

                let Some(buf) = scanner.buffer(&app_state) else {
                    return;
                };
                if let Some(c) = key_to_char(key) {
                    let now = Instant::now();

                    // Inter-scan pause: >500ms gap = fresh start. Prevents a
                    // slow scanner run-on from merging with the next scan.
                    if let Some(last) = buf.last_keypress {
                        if now.duration_since(last) > Duration::from_millis(500) {
                            buf.chars.clear();
                            buf.started = Some(now);
                        }
                    }
                    if buf.started.is_none() {
                        buf.started = Some(now);
                    }
                    buf.last_keypress = Some(now);
                    // Ponytail: 1024-char cap prevents memory DoS from stuck/slow scanners.
                    if buf.chars.len() < 1024 {
                        buf.chars.push(c);
                    }
                }

                // Terminator check (Enter or Tab) — must be OUTSIDE the
                // key_to_char guard because key_to_char returns None for
                // Return/Tab, making the terminator unreachable inside it.
                if matches!(key, Key::Return | Key::Tab) {
                    let now = Instant::now();
                    let len = buf.chars.len();
                    if len >= min_length {
                        let Some(started) = buf.started else { return };
                        let total = now.duration_since(started).as_millis() as u64;
                        if len as u64 * avg_ms_per_char >= total.max(150) {
                            let barcode = std::mem::take(&mut buf.chars);
                            let _ = app.emit(
                                "barcode:scan",
                                &ScanEvent {
                                    barcode,
                                    ts: now_unix_ms(),
                                },
                            );
                            buf.started = None;
                            buf.last_keypress = None;
                        }
                    }
                }
            }
            _ => {}
        }
    };

    if let Err(e) = rdev::listen(callback) {
        log::error!("scanner hook terminated: {e:?}");
    }
}

#[cfg(target_os = "windows")]
fn key_to_char(key: Key) -> Option<char> {
    match key {
        Key::KeyA => Some('a'),
        Key::KeyB => Some('b'),
        Key::KeyC => Some('c'),
        Key::KeyD => Some('d'),
        Key::KeyE => Some('e'),
        Key::KeyF => Some('f'),
        Key::KeyG => Some('g'),
        Key::KeyH => Some('h'),
        Key::KeyI => Some('i'),
        Key::KeyJ => Some('j'),
        Key::KeyK => Some('k'),
        Key::KeyL => Some('l'),
        Key::KeyM => Some('m'),
        Key::KeyN => Some('n'),
        Key::KeyO => Some('o'),
        Key::KeyP => Some('p'),
        Key::KeyQ => Some('q'),
        Key::KeyR => Some('r'),
        Key::KeyS => Some('s'),
        Key::KeyT => Some('t'),
        Key::KeyU => Some('u'),
        Key::KeyV => Some('v'),
        Key::KeyW => Some('w'),
        Key::KeyX => Some('x'),
        Key::KeyY => Some('y'),
        Key::KeyZ => Some('z'),
        Key::Num0 => Some('0'),
        Key::Num1 => Some('1'),
        Key::Num2 => Some('2'),
        Key::Num3 => Some('3'),
        Key::Num4 => Some('4'),
        Key::Num5 => Some('5'),
        Key::Num6 => Some('6'),
        Key::Num7 => Some('7'),
        Key::Num8 => Some('8'),
        Key::Num9 => Some('9'),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::auth::{self, User};
    use crate::security::usb_gate::UsbGate;

    fn login(state: &AppState, role: &str) {
        let user = User {
            id: 1,
            name: "Test".into(),
            role: role.into(),
            is_active: true,
        };
        state.replace_session(&mut state.session.lock().unwrap(), Some(user));
    }

    fn partial(state: &AppState) {
        let mut scanner = state.scanner.lock();
        let buf = scanner.buffer(state).unwrap();
        assert!(buf.chars.is_empty() && buf.started.is_none() && buf.last_keypress.is_none());
        buf.chars.push('1');
        buf.started = Some(Instant::now());
        buf.last_keypress = buf.started;
    }

    fn assert_disabled(state: &AppState) {
        let mut scanner = state.scanner.lock();
        assert!(scanner.target.is_empty() && scanner.buffers.is_empty());
        assert!(scanner.buffer(state).is_none());
    }

    #[test]
    fn disabling_clears_every_reader_even_when_reopening_the_same_target() {
        let app = tauri::test::mock_app();
        app.manage(AppState::default());
        let state = app.state::<AppState>();
        login(&state, "cashier");
        for disabled in ["", "locked"] {
            set_scan_target("search".into(), state.clone()).unwrap();
            assert_eq!(scan_target(state.clone()).unwrap(), "search");
            partial(&state);
            std::thread::scope(|s| s.spawn(|| partial(&state)).join().unwrap());
            let old = state.scanner.lock().revision();
            set_scan_target(disabled.into(), state.clone()).unwrap();
            assert_ne!(old, state.scanner.lock().revision());
            assert_disabled(&state);
        }
    }

    #[test]
    fn session_replacement_lock_and_usb_teardown_revoke_without_frontend_cleanup() {
        let app = tauri::test::mock_app();
        app.manage(AppState::default());
        let state = app.state::<AppState>();
        for transition in ["switch", "lock", "usb"] {
            login(&state, "owner");
            set_scan_target("sales".into(), state.clone()).unwrap();
            partial(&state);
            match transition {
                "switch" => login(&state, "stocker"),
                "lock" => {
                    auth::lock(state.clone(), state.session_generation().to_string())
                        .unwrap()
                        .unwrap();
                }
                _ => {
                    auth::lock_for_usb(&state).unwrap().unwrap();
                }
            }
            assert_disabled(&state);
            assert!(set_scan_target(String::new(), state.clone()).is_err());
            assert!(set_scan_target("sales".into(), state.clone()).is_err());
        }
    }

    #[test]
    fn usb_closure_blocks_input_before_async_teardown() {
        let gate = std::sync::Arc::new(UsbGate::for_test());
        gate.set_durable_trust(Ok(Default::default()));
        gate.reconcile(gate.native_epoch(), Default::default(), &[], false)
            .unwrap();
        let app = tauri::test::mock_app();
        app.manage(AppState {
            usb_gate: Some(gate.clone()),
            ..AppState::default()
        });
        let state = app.state::<AppState>();
        login(&state, "cashier");
        set_scan_target("inward".into(), state.clone()).unwrap();
        partial(&state);
        gate.interrupt().unwrap();
        assert!(state.scanner.lock().buffer(&state).is_none());
        assert_disabled(&state);
    }

    #[test]
    fn wedge_rule_honors_min_length() {
        // 3 chars < 4 min → false even with 0ms total.
        assert!(!matches_wedge(3, 0, 4, 25));
        // 6 chars in 150ms, budget = 6*25=150 >= max(150,150) → pass.
        assert!(matches_wedge(6, 150, 4, 25));
    }

    fn matches_wedge(len: usize, total_ms: u64, min_length: usize, avg_ms_per_char: u64) -> bool {
        len >= min_length && len as u64 * avg_ms_per_char >= total_ms.max(150)
    }
}
