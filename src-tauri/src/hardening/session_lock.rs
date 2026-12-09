//! Lock the app when the Windows session locks.
//!
//! A locked Windows session means nobody is at the machine. The app holds
//! the database key in memory while it is unlocked, so it has to lock
//! itself the moment the session locks — otherwise an unlocked window
//! waits on the desktop for whoever walks back.
//!
//! Windows reports this through `WM_WTSSESSION_CHANGE`, which needs a
//! window to receive. The watcher owns a message-only window on its own
//! thread. On other platforms there is nothing to watch for.

use tauri::AppHandle;

/// Start the session-lock watcher.
pub fn spawn(app: AppHandle) {
    #[cfg(target_os = "windows")]
    platform::spawn(app);
    #[cfg(not(target_os = "windows"))]
    let _ = app;
}

#[cfg(target_os = "windows")]
mod platform {
    use std::sync::OnceLock;

    use tauri::{AppHandle, Emitter, Manager};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_WTSSESSION_CHANGE,
        WNDCLASSW, WTS_SESSION_LOCK,
    };

    static APP: OnceLock<AppHandle> = OnceLock::new();

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_WTSSESSION_CHANGE && wparam.0 as u32 == WTS_SESSION_LOCK {
            if let Some(app) = APP.get() {
                lock_the_app(app);
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    /// Lock the app and tell the frontend to show the lock screen.
    fn lock_the_app(app: &AppHandle) {
        use crate::commands::auth::AppState;

        let state = app.state::<AppState>();
        let generation = state.session_generation();
        match crate::commands::auth::lock_app(state.inner(), generation) {
            // Nothing was unlocked, so there is nothing to lock.
            Ok(None) => {}
            Err(e) => log::warn!("session lock: app lock failed: {e}"),
            Ok(Some(notice)) => {
                log::info!("session lock: locked the app after the Windows session locked");
                let _ = app.emit("app://session-locked", notice);
            }
        }
    }

    pub fn spawn(app: AppHandle) {
        let _ = APP.set(app);

        std::thread::Builder::new()
            .name("session-lock-watch".into())
            .spawn(run)
            .ok();
    }

    fn run() {
        unsafe {
            let class_name: Vec<u16> = "PaintKiDukaanSessionLock\0".encode_utf16().collect();
            let class = PCWSTR(class_name.as_ptr());

            let instance = GetModuleHandleW(None)
                .map(|m| HINSTANCE(m.0))
                .unwrap_or_default();

            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                instance,
                None,
            )
            .ok();

            let Some(hwnd) = hwnd else {
                log::warn!("session lock: could not create the watcher window");
                return;
            };

            if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_err() {
                log::warn!("session lock: could not register for session notifications");
                return;
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
