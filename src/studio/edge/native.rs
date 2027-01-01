//! Screen coordinates here are physical pixels, including on negative-origin displays.
use super::{Pointer, Pos2, Rect, Screen};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{BOOL, LPARAM, POINT, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};

/// What a test tells instead of what this computer has and does.
#[cfg(test)]
#[derive(Clone)]
pub(super) struct Told {
    pub screens: Vec<Screen>,
    pub pointer: Pointer,
}
#[cfg(test)]
thread_local! {
    pub(super) static TOLD: std::cell::RefCell<Option<Told>> = const { std::cell::RefCell::new(None) };
}
/// A test tells where the pointer is.
pub(super) fn told() -> bool {
    #[cfg(test)]
    return TOLD.with_borrow(|t| t.is_some());
    #[cfg(not(test))]
    false
}

/// Where the pointer is and what is under it; `None` while Windows does not
/// tell.
pub(super) fn look() -> Option<Pointer> {
    #[cfg(test)]
    if let Some(told) = TOLD.with_borrow(Clone::clone) {
        return Some(told.pointer);
    }
    let (x, y) = crate::system::cursor_pos()?;
    let pos = Pos2::new(x as f32, y as f32);
    Some(Pointer {
        pos,
        down: crate::system::left_button_down(),
        hit: under_pointer(pos),
        front: front(),
    })
}

/// The native window `ctx` draws. A test has none, but a number for each.
pub(super) fn window(ctx: &eframe::egui::Context) -> Option<isize> {
    #[cfg(test)]
    if told() {
        return Some(told_window(ctx.viewport_id()));
    }
    crate::win_style::hwnd(ctx)
}
#[cfg(test)]
pub(super) fn told_window(id: eframe::egui::ViewportId) -> isize {
    (id.0.value() >> 2) as isize
}

/// The path of the monitor behind a display name: the same as long as it is
/// the same monitor on the same connection, whatever number it has today.
#[cfg(windows)]
unsafe fn device_path(name: &[u16; 32]) -> Option<String> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    // EDD_GET_DEVICE_INTERFACE_NAME
    const PATH: u32 = 1;
    let mut device: DISPLAY_DEVICEW = std::mem::zeroed();
    device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
    if EnumDisplayDevicesW(name.as_ptr(), 0, &mut device, PATH) == 0 {
        return None;
    }
    let end = device.DeviceID.iter().position(|c| *c == 0)?;
    (end > 0).then(|| String::from_utf16_lossy(&device.DeviceID[..end]))
}

/// Another program fills the whole monitor at `p`: a presentation, a video,
/// a remote desktop.
pub(super) fn screen_taken(p: Pos2) -> bool {
    if told() {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
        let point = POINT {
            x: p.x as i32,
            y: p.y as i32,
        };
        let front = GetForegroundWindow();
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONULL);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let mut process = 0;
        let mut r: RECT = std::mem::zeroed();
        if front.is_null()
            || monitor.is_null()
            || GetWindowThreadProcessId(front, &mut process) == 0
            || process == std::process::id()
            || crate::win_style::desktop_foreground().is_some()
            || GetMonitorInfoW(monitor, &mut info.monitorInfo) == 0
            || GetWindowRect(front, &mut r) == 0
        {
            return false;
        }
        let m = info.monitorInfo.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
            // A maximized window reaches a little over the edges, too.
            && GetWindowLongW(front, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        false
    }
}

#[cfg(windows)]
pub(crate) fn screens() -> Vec<Screen> {
    #[cfg(test)]
    if let Some(told) = TOLD.with_borrow(Clone::clone) {
        return told.screens;
    }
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
        let name = String::from_utf16_lossy(&info.szDevice[..end]);
        let id = device_path(&info.szDevice).unwrap_or_else(|| name.clone());
        let full = info.monitorInfo.rcMonitor;
        let (mut x, mut y) = (0, 0);
        if name.is_empty()
            || work.right <= work.left
            || work.bottom <= work.top
            || GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0
            || x == 0
        {
            return 0;
        }
        let out = &mut *(data as *mut Vec<Screen>);
        let rect = |r: RECT| {
            Rect::from_min_max(
                Pos2::new(r.left as f32, r.top as f32),
                Pos2::new(r.right as f32, r.bottom as f32),
            )
        };
        out.push(Screen {
            id,
            name,
            full: rect(full),
            work: rect(work),
            scale: x as f32 / 96.,
            primary: info.monitorInfo.dwFlags & 1 != 0,
            off: [false; 4],
            panel: Default::default(),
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
pub(crate) fn screens() -> Vec<Screen> {
    Vec::new()
}

pub(super) fn escape() -> bool {
    if told() {
        return false;
    }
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
/// The window with the keyboard.
pub(super) fn front() -> Option<isize> {
    #[cfg(test)]
    if let Some(told) = TOLD.with_borrow(Clone::clone) {
        return told.pointer.front;
    }
    #[cfg(windows)]
    unsafe {
        let hwnd = GetForegroundWindow();
        (!hwnd.is_null()).then_some(hwnd as isize)
    }
    #[cfg(not(windows))]
    None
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

/// The window is one of this program.
pub(super) fn ours(hwnd: isize) -> bool {
    #[cfg(test)]
    if told() {
        // Those of others have small numbers.
        return hwnd > 1000;
    }
    #[cfg(windows)]
    unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(hwnd as _, &mut process);
        process == std::process::id()
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        true
    }
}

pub(super) fn capture_lost(owner: isize) -> bool {
    if told() {
        return false;
    }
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
