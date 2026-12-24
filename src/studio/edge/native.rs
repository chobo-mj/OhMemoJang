//! Screen coordinates here are physical pixels, including on negative-origin displays.
use super::{Pos2, Rect, Screen};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{BOOL, LPARAM, POINT, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};

#[cfg(windows)]
pub(super) fn screens() -> Vec<Screen> {
    unsafe extern "system" fn visit(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut info.monitorInfo) == 0 {
            return 0;
        }
        let work = info.monitorInfo.rcWork;
        let end = info
            .szDevice
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(info.szDevice.len());
        let id = String::from_utf16_lossy(&info.szDevice[..end]);
        let (mut x, mut y) = (0, 0);
        if id.is_empty()
            || work.right <= work.left
            || work.bottom <= work.top
            || GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0
            || x == 0
        {
            return 0;
        }
        let out = &mut *(data as *mut Vec<Screen>);
        out.push(Screen {
            id,
            work: Rect::from_min_max(
                Pos2::new(work.left as f32, work.top as f32),
                Pos2::new(work.right as f32, work.bottom as f32),
            ),
            scale: x as f32 / 96.,
            primary: info.monitorInfo.dwFlags & 1 != 0,
        });
        1
    }
    let mut result = Vec::<Screen>::new();
    // The synchronous callback only borrows this vector for the enumeration.
    if unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(visit),
            &mut result as *mut _ as LPARAM,
        )
    } == 0
    {
        return vec![];
    }
    result.sort_by_key(|s| (!s.primary, s.work.left() as i32, s.work.top() as i32));
    result
}
#[cfg(not(windows))]
pub(super) fn screens() -> Vec<Screen> {
    Vec::new()
}

pub(super) fn escape() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
        GetAsyncKeyState(VK_ESCAPE.into()) < 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}
pub(super) fn under_pointer(p: Pos2) -> Option<isize> {
    #[cfg(windows)]
    unsafe {
        let hwnd = WindowFromPoint(POINT {
            x: p.x as i32,
            y: p.y as i32,
        });
        (!hwnd.is_null()).then(|| GetAncestor(hwnd, GA_ROOT) as isize)
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        None
    }
}
/// egui creates a viewport at the parent DPI. Correct its physical rectangle
/// once the target HWND exists, without making the tab strip the active window.
pub(in crate::studio) fn place(ctx: &eframe::egui::Context, rect: Rect) {
    #[cfg(windows)]
    if let Some(hwnd) = crate::win_style::hwnd(ctx) {
        let mut old = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let (x, y, w, h) = (
            rect.min.x.round() as i32,
            rect.min.y.round() as i32,
            rect.width().round() as i32,
            rect.height().round() as i32,
        );
        unsafe {
            if GetWindowRect(hwnd as _, &mut old) != 0
                && (
                    old.left,
                    old.top,
                    old.right - old.left,
                    old.bottom - old.top,
                ) != (x, y, w, h)
            {
                SetWindowPos(
                    hwnd as _,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (ctx, rect);
}

pub(super) fn capture_lost(owner: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture;
        GetCapture() as isize != owner
    }
    #[cfg(not(windows))]
    {
        let _ = owner;
        false
    }
}
