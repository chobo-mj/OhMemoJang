//! Locking Windows (Win+L) also locks the memos that have a password. Windows
//! tells it only to a window that asks for it: a hidden one, on a small
//! thread of its own, so it is heard whatever the program is doing.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static LOCKED: AtomicBool = AtomicBool::new(false);
static TASKBAR_CHANGED: AtomicBool = AtomicBool::new(false);

/// Explorer may have lost the tray icon while rebuilding the taskbar.
pub fn take_taskbar_change() -> bool {
    TASKBAR_CHANGED.swap(false, Relaxed)
}

/// Windows was locked (or the user switched away) since the last call.
pub fn take_locked() -> bool {
    LOCKED.swap(false, Relaxed)
}

/// Starts listening. Called once, when the program starts.
pub fn watch() {
    #[cfg(windows)]
    let _ = std::thread::Builder::new()
        .name("session".into())
        .stack_size(128 << 10)
        // SAFETY: the thread owns the window it creates and its messages.
        .spawn(|| unsafe { native::run() });
}

#[cfg(windows)]
mod native {
    use super::{Relaxed, LOCKED, TASKBAR_CHANGED};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::AtomicU32;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, RegisterClassW,
        RegisterWindowMessageW, SetTimer, MSG, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_POPUP,
        WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK,
    };

    /// Right after signing in the service that tells it may not run yet.
    const AGAIN_MS: u32 = 5000;
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

    pub(super) unsafe fn run() {
        let taskbar: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
        TASKBAR_CREATED.store(RegisterWindowMessageW(taskbar.as_ptr()), Relaxed);
        let class: Vec<u16> = "OhMemoJangSession\0".encode_utf16().collect();
        let module = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = module;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // Never shown. Not a message-only window: those are left out of some
        // of the notices Windows sends round.
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if window.is_null() {
            return;
        }
        ask(window);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }

    unsafe fn ask(window: HWND) {
        if WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) == 0 {
            SetTimer(window, 1, AGAIN_MS, None);
        } else {
            KillTimer(window, 1);
        }
    }

    unsafe extern "system" fn proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_WTSSESSION_CHANGE => {
                if matches!(
                    w as u32,
                    WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT
                ) {
                    LOCKED.store(true, Relaxed);
                    crate::wake::now();
                }
                0
            }
            WM_TIMER => {
                ask(window);
                0
            }
            _ if msg != 0 && msg == TASKBAR_CREATED.load(Relaxed) => {
                TASKBAR_CHANGED.store(true, Relaxed);
                crate::wake::now();
                0
            }
            _ => DefWindowProcW(window, msg, w, l),
        }
    }
}
