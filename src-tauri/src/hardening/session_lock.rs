//! Windows OS session and power observation. The receiver never touches app auth.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionLockEvent {
    Ready,
    Unavailable,
    Lock,
    Disconnect,
    Logoff,
    Suspend,
    Resume,
}

pub fn spawn(notify: impl Fn(SessionLockEvent) + Send + Sync + 'static) {
    #[cfg(target_os = "windows")]
    platform::spawn(notify);
    #[cfg(not(target_os = "windows"))]
    let _ = notify;
}

#[cfg(target_os = "windows")]
mod platform {
    use std::sync::Arc;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetWindowLongPtrW, RegisterClassW, SetWindowLongPtrW, TranslateMessage, UnregisterClassW,
        GWLP_USERDATA, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_CONSOLE_DISCONNECT,
        WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
    };

    use super::SessionLockEvent;

    type Notify = Arc<dyn Fn(SessionLockEvent) + Send + Sync>;

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let event = match (msg, wparam.0 as u32) {
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Some(SessionLockEvent::Lock),
            (WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => {
                Some(SessionLockEvent::Disconnect)
            }
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOGOFF) => Some(SessionLockEvent::Logoff),
            (WM_POWERBROADCAST, PBT_APMSUSPEND) => Some(SessionLockEvent::Suspend),
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC) => Some(SessionLockEvent::Resume),
            _ => None,
        };
        if let Some(event) = event {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Notify;
            if let Some(notify) = ptr.as_ref() {
                notify(event);
            }
            return LRESULT(if msg == WM_POWERBROADCAST { 1 } else { 0 });
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn spawn(notify: impl Fn(SessionLockEvent) + Send + Sync + 'static) {
        let notify: Notify = Arc::new(notify);
        let worker = notify.clone();
        if std::thread::Builder::new()
            .name("session-lock-watch".into())
            .spawn(move || {
                run(&worker);
                worker(SessionLockEvent::Unavailable);
            })
            .is_err()
        {
            notify(SessionLockEvent::Unavailable);
        }
    }

    fn run(notify: &Notify) {
        unsafe {
            let class_name: Vec<u16> = "PaintKiDukaanSessionLock\0".encode_utf16().collect();
            let class = PCWSTR(class_name.as_ptr());

            let Ok(module) = GetModuleHandleW(None) else {
                return;
            };
            let instance = HINSTANCE(module.0);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return;
            }

            // A hidden top-level window receives power broadcasts; HWND_MESSAGE doesn't.
            if let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                instance,
                None,
            ) {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, notify as *const Notify as isize);
                if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == notify as *const Notify as isize
                    && WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok()
                {
                    notify(SessionLockEvent::Ready);
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = WTSUnRegisterSessionNotification(hwnd);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
            let _ = UnregisterClassW(class, instance);
        }
    }
}
