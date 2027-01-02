//! Native window details on Windows.
//!
//! No window has a Windows frame. There are two kinds:
//!
//! * Ordinary ones (the main window, dialogs, menus, the calendar): painted
//!   opaque and square; Windows rounds their corners and gives them a shadow.
//! * Translucent ones (`ViewportBuilder::with_transparent`: stickers, edge
//!   tabs, hints): egui paints their rounded shape and the transparency
//!   around it, and the window as a whole can be faded.
//!
//! `vendor/eframe/src/native/soft_present.rs` shows both without a graphics
//! driver. Nothing here changes how a window is layered or clipped while it
//! is on the screen: doing so is what made stickers flicker.

use eframe::egui;

/// Shapes the window `ctx` draws and sets how opaque it is as a whole
/// (`0.0..=1.0`, translucent windows only). Cheap to call every frame.
pub fn shape(ctx: &egui::Context, opacity: f32) {
    #[cfg(windows)]
    imp::shape(ctx, opacity);
    #[cfg(not(windows))]
    let _ = (ctx, opacity);
}

/// Lets the window `ctx` draws, which has no Windows frame, be resized at
/// its edges like any other window: within `width` points of them.
pub fn resize_edges(ctx: &egui::Context, width: f32) {
    resize_free_edges(ctx, width, 0);
}

/// Stickers have their own drag handling in winit. Zero clears it when this
/// same window is folded, locked or opened as an editor.
pub fn sticker_edges(ctx: &egui::Context, width: f32) -> bool {
    #[cfg(windows)]
    return imp::sticker_edges(ctx, width);
    #[cfg(not(windows))]
    {
        let _ = (ctx, width);
        false
    }
}
/// The same but for the sides in `fixed` (1 left, 2 top, 4 right, 8 bottom).
pub fn resize_free_edges(ctx: &egui::Context, width: f32, fixed: u8) {
    #[cfg(windows)]
    imp::resize_edges(ctx, width, fixed);
    #[cfg(not(windows))]
    let _ = (ctx, width, fixed);
}

/// Tells Windows where the window's own maximize button is, so that resting
/// the mouse on it offers the snap layouts.
pub fn maximize_button(ctx: &egui::Context, rect: egui::Rect) {
    #[cfg(windows)]
    imp::maximize_button(ctx, rect);
    #[cfg(not(windows))]
    let _ = (ctx, rect);
}

/// Whether the native window exists and is shown.
pub fn alive(hwnd: isize) -> bool {
    #[cfg(windows)]
    // SAFETY: plain queries; any handle value may be passed.
    return unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};
        IsWindow(hwnd as _) != 0 && IsWindowVisible(hwnd as _) != 0
    };
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

/// Points to pixels on the monitor the window is on (without egui's zoom).
pub fn scale_of(hwnd: isize) -> f32 {
    #[cfg(windows)]
    // SAFETY: a plain query; 0 for a window that is gone.
    return match unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd as _) } {
        0 => 1.,
        dpi => dpi as f32 / 96.,
    };
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        1.
    }
}

/// Shows or takes away the window's button in the taskbar.
pub fn taskbar_button(hwnd: isize, show: bool) {
    #[cfg(windows)]
    desk::taskbar_button(hwnd, show);
    #[cfg(not(windows))]
    let _ = (hwnd, show);
}

/// Whether the native window is always on top.
pub fn on_top(hwnd: isize) -> bool {
    #[cfg(windows)]
    // SAFETY: a plain query; any handle value may be passed.
    return unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongW, GWL_EXSTYLE, WS_EX_TOPMOST,
        };
        GetWindowLongW(hwnd as _, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
    };
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

/// Makes `hwnd` a dialog of the window `owner`: it stays in front of it and
/// goes away with it.
pub fn own(hwnd: isize, owner: isize) {
    #[cfg(windows)]
    // SAFETY: both are windows of this thread (checked by `alive`).
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_HWNDPARENT};
        if hwnd != owner && alive(owner) {
            SetWindowLongPtrW(hwnd as _, GWLP_HWNDPARENT, owner);
        }
    }
    #[cfg(not(windows))]
    let _ = (hwnd, owner);
}

/// The place of the window `ctx` draws, in pixels of the whole desktop.
pub fn window_rect(ctx: &egui::Context) -> Option<egui::Rect> {
    #[cfg(windows)]
    return hwnd(ctx).and_then(rect_of);
    #[cfg(not(windows))]
    ctx.input(|i| i.viewport().outer_rect)
        .map(|r| r * ctx.pixels_per_point())
}
/// [`window_rect`] of any window; `None` for one that is gone or minimized.
#[cfg(windows)]
pub fn rect_of(hwnd: isize) -> Option<egui::Rect> {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{GetWindowRect, IsIconic},
    };
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `r` is a valid out parameter.
    let ok = unsafe { GetWindowRect(hwnd as _, &mut r) != 0 && IsIconic(hwnd as _) == 0 };
    ok.then(|| {
        egui::Rect::from_min_max(
            egui::pos2(r.left as f32, r.top as f32),
            egui::pos2(r.right as f32, r.bottom as f32),
        )
    })
}
#[cfg(not(windows))]
pub fn rect_of(_: isize) -> Option<egui::Rect> {
    None
}

/// Where a window is when it is neither maximized nor minimized, and whether
/// it is maximized: what Windows wants kept for the next start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub normal: [i32; 4],
    pub maximized: bool,
}
impl Placement {
    pub fn to_text(self) -> String {
        let [l, t, r, b] = self.normal;
        format!("{l},{t},{r},{b},{}", u8::from(self.maximized))
    }
    pub fn from_text(text: &str) -> Option<Self> {
        let n: Vec<i32> = text
            .split(',')
            .map_while(|v| v.trim().parse().ok())
            .collect();
        let [l, t, r, b, max] = n[..] else {
            return None;
        };
        (r - l > 100 && b - t > 100).then_some(Self {
            normal: [l, t, r, b],
            maximized: max != 0,
        })
    }
}
#[cfg(windows)]
pub fn placement(hwnd: isize) -> Option<Placement> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, WINDOWPLACEMENT,
        WPF_RESTORETOMAXIMIZED,
    };
    // SAFETY: a plain structure for Windows to fill in.
    let p = unsafe {
        let mut p: WINDOWPLACEMENT = std::mem::zeroed();
        p.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        (GetWindowPlacement(hwnd as _, &mut p) != 0).then_some(p)?
    };
    let show = p.showCmd as i32;
    let r = p.rcNormalPosition;
    Some(Placement {
        normal: [r.left, r.top, r.right, r.bottom],
        maximized: show == SW_SHOWMAXIMIZED
            || show == SW_SHOWMINIMIZED && p.flags & WPF_RESTORETOMAXIMIZED != 0,
    })
}
#[cfg(not(windows))]
pub fn placement(_: isize) -> Option<Placement> {
    None
}
/// Puts a window where it was. Windows moves it to a monitor that is there
/// when its own is gone.
#[cfg(windows)]
pub fn set_placement(hwnd: isize, to: Placement) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWNORMAL, WINDOWPLACEMENT,
    };
    let [left, top, right, bottom] = to.normal;
    // SAFETY: the structure is filled in completely.
    unsafe {
        let mut p: WINDOWPLACEMENT = std::mem::zeroed();
        p.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        p.rcNormalPosition = RECT {
            left,
            top,
            right,
            bottom,
        };
        // As an ordinary window first: one that is maximized already stays on
        // its monitor. Twice, because crossing to a monitor of another scale
        // changes the size once more (`WM_DPICHANGED`).
        p.showCmd = SW_SHOWNORMAL as u32;
        SetWindowPlacement(hwnd as _, &p);
        SetWindowPlacement(hwnd as _, &p);
        if to.maximized {
            p.showCmd = SW_SHOWMAXIMIZED as u32;
            SetWindowPlacement(hwnd as _, &p);
        }
    }
}

/// Whether the window never takes the keyboard, as the calendar standing on
/// the desktop does not.
pub fn takes_no_keys(hwnd: isize) -> bool {
    #[cfg(windows)]
    return desk::takes_no_keys(hwnd);
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}
#[cfg(not(windows))]
pub fn set_placement(_: isize, _: Placement) {}

/// The native foreground window can change before egui sees both focus events.
pub fn is_foreground(ctx: &egui::Context) -> Option<bool> {
    #[cfg(windows)]
    return hwnd(ctx).map(|hwnd| unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as isize == hwnd
    });
    #[cfg(not(windows))]
    {
        let _ = ctx;
        None
    }
}

/// Move the native sticker without entering the Windows modal window-drag loop.
pub fn move_carried_sticker(hwnd: isize, position: egui::Pos2) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        };
        SetWindowPos(
            hwnd as _,
            std::ptr::null_mut(),
            position.x.round() as i32,
            position.y.round() as i32,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
    #[cfg(not(windows))]
    let _ = (hwnd, position);
}

/// Native handle of the window `ctx` draws, if it has one.
pub fn hwnd(ctx: &egui::Context) -> Option<isize> {
    let key = egui::Id::new("eframe_win32_hwnd").with(ctx.viewport_id());
    ctx.data(|d| d.get_temp::<isize>(key))
}

/// The window of the program that is held by its border or its bar just now:
/// Windows moves or sizes it in a loop of its own.
pub fn held() -> Option<isize> {
    #[cfg(windows)]
    // SAFETY: asks about the calling thread, which has all of the windows.
    unsafe {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetGUIThreadInfo, GUITHREADINFO, GUI_INMOVESIZE,
        };
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        (GetGUIThreadInfo(GetCurrentThreadId(), &mut info) != 0 && info.flags & GUI_INMOVESIZE != 0)
            .then_some(info.hwndMoveSize as isize)
    }
    #[cfg(not(windows))]
    None
}

/// Stack the ordinary windows immediately below the main window in their
/// current order, without activating them.
pub fn stack_below(main: isize, windows: &[isize]) {
    #[cfg(windows)]
    desk::stack_below(main, windows);
    #[cfg(not(windows))]
    let _ = (main, windows);
}

/// Puts a window on the desktop, right above the wallpaper and the icons and
/// below every other window, and keeps it there: also when the desktop is
/// brought up (Win+D). It stays an ordinary window of this program: nothing
/// of it is put into Explorer's windows, so nothing of it can stay behind on
/// the wallpaper. Clicking it works, but does not bring it to the front.
/// Several windows may stand there; they keep their order among themselves.
/// `keys`: it can be written in, so a click gives it the keyboard. Else the
/// keyboard stays where it is.
pub fn stand_on_desktop(hwnd: isize, keys: bool) {
    #[cfg(windows)]
    desk::stand(hwnd, keys);
    #[cfg(not(windows))]
    let _ = (hwnd, keys);
}

/// Makes a window standing on the desktop an ordinary one again, in front.
pub fn leave_desktop(hwnd: isize) {
    #[cfg(windows)]
    desk::leave(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// A window that stood on the desktop goes: nothing keeps it there any more,
/// and it is not brought to the front either.
pub fn forget_desktop(hwnd: isize) {
    #[cfg(windows)]
    desk::forget(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Gives the keyboard to a window that had it before one of ours. Only the
/// program that has it can do that.
pub fn give_keys(hwnd: isize) {
    #[cfg(windows)]
    // SAFETY: plain calls; any handle value may be passed.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow};
        if alive(hwnd) && IsIconic(hwnd as _) == 0 {
            SetForegroundWindow(hwnd as _);
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Observes foreground changes so that idle stickers can sleep between events.
#[cfg(windows)]
pub struct ForegroundWatch(windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK);

#[cfg(windows)]
impl ForegroundWatch {
    pub fn start() -> Self {
        Self(desk::watch_foreground())
    }
}

#[cfg(windows)]
impl Drop for ForegroundWatch {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { windows_sys::Win32::UI::Accessibility::UnhookWinEvent(self.0) };
        }
    }
}

#[cfg(windows)]
pub use desk::{
    desktop_foreground, desktop_is_raised, is_desktop_sticker_visible, keep_above_panel,
    keep_desktop_sticker, release_desktop_sticker, window_under_drag,
};

#[cfg(windows)]
mod desk {
    use std::cell::{Cell, RefCell};
    use windows_sys::Win32::{
        Foundation::{BOOL, HWND, LPARAM, RECT},
        Graphics::Dwm::{
            DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXCLUDED_FROM_PEEK,
        },
        UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
        UI::WindowsAndMessaging::{
            EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetForegroundWindow,
            GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect, IsIconic, IsWindow,
            IsWindowVisible, KillTimer, RemovePropW, SetPropW, SetTimer, SetWindowLongW,
            SetWindowPos, ShowWindow, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GW_HWNDNEXT,
            GW_HWNDPREV, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        },
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub(super) unsafe fn class_of(h: HWND) -> String {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buf[..n])
    }

    unsafe fn holds_icons(h: HWND) -> bool {
        !FindWindowExW(
            h,
            std::ptr::null_mut(),
            wide("SHELLDLL_DefView").as_ptr(),
            std::ptr::null(),
        )
        .is_null()
    }

    /// The window that shows the desktop icons: `Progman`, or on Windows 10
    /// and 11 up to 23H2, once something split the two, a `WorkerW` above it.
    unsafe fn icon_window() -> HWND {
        let progman = FindWindowW(wide("Progman").as_ptr(), std::ptr::null());
        if progman.is_null() || holds_icons(progman) {
            return progman;
        }
        unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
            if class_of(h) == "WorkerW" && holds_icons(h) {
                *(data as *mut HWND) = h;
                return 0;
            }
            1
        }
        let mut found: HWND = std::ptr::null_mut();
        EnumWindows(Some(visit), &mut found as *mut HWND as LPARAM);
        if found.is_null() {
            progman
        } else {
            found
        }
    }

    unsafe fn topmost(h: HWND) -> bool {
        GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
    }

    /// The window is on screen: shown, not minimized, not empty and not
    /// cloaked (on another virtual desktop, say).
    unsafe fn on_screen(n: HWND) -> bool {
        if IsWindowVisible(n) == 0 || IsIconic(n) != 0 {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(n, &mut r);
        if r.right <= r.left || r.bottom <= r.top {
            return false;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            n,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        cloaked == 0
    }

    /// `h` is above the window `other` in the stacking order.
    unsafe fn above(h: HWND, other: HWND) -> bool {
        let mut n = GetWindow(h, GW_HWNDNEXT);
        while !n.is_null() {
            if n == other {
                return true;
            }
            n = GetWindow(n, GW_HWNDNEXT);
        }
        false
    }

    /// The lowest always-on-top window above `below`: a window placed after
    /// it comes first of the ordinary ones, whichever program is in front.
    unsafe fn lowest_topmost(h: HWND, below: HWND) -> HWND {
        let mut n = GetWindow(below, GW_HWNDPREV);
        while !n.is_null() {
            if n != h && topmost(n) {
                return n;
            }
            n = GetWindow(n, GW_HWNDPREV);
        }
        HWND_TOPMOST
    }

    const STAY: u32 = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;

    /// Only reorder inside the topmost group. The viewport controls membership.
    pub fn keep_above_panel(window: isize, panel: isize) {
        unsafe {
            let h = window as HWND;
            if topmost(h) && topmost(panel as HWND) && above(panel as HWND, h) {
                SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, STAY);
            }
        }
    }

    /// Marks a window that keeps its place in the stacking order whatever
    /// would raise it: a click, or a menu or dialog that belongs to it. The
    /// event loop looks at it (`WM_WINDOWPOSCHANGING` in vendor/winit).
    unsafe fn hold_level(h: HWND, on: bool) {
        let name = wide("OhMemoJang.Level");
        if on {
            SetPropW(h, name.as_ptr(), 1 as _);
        } else {
            RemovePropW(h, name.as_ptr());
        }
    }

    /// Puts `h` right above the desktop window `desktop`, with no window that
    /// can be seen in between but those of `beside`, which stand there too.
    /// Returns whether it had to be moved.
    pub(super) unsafe fn place_above(h: HWND, desktop: HWND, beside: &[isize]) -> bool {
        if h.is_null() || desktop.is_null() || IsWindow(h) == 0 {
            return false;
        }
        if IsIconic(h) != 0 {
            // Minimized along with the others: back, without the focus.
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        let passed =
            |n: HWND| IsWindowVisible(n) == 0 || IsIconic(n) != 0 || beside.contains(&(n as isize));
        // Up from the desktop: the first window that can be seen.
        let mut n = GetWindow(desktop, GW_HWNDPREV);
        while !n.is_null() && n != h && passed(n) {
            n = GetWindow(n, GW_HWNDPREV);
        }
        if n == h && !topmost(h) {
            return false;
        }
        if topmost(h) {
            // Some versions of Windows made it one while the desktop was up.
            SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, STAY);
            n = GetWindow(desktop, GW_HWNDPREV);
            while !n.is_null() && (n == h || passed(n)) {
                n = GetWindow(n, GW_HWNDPREV);
            }
        }
        // Behind that window is right above the desktop. With only windows
        // that are always on top above it (Win+D brought the desktop up), the
        // place behind the lowest of them is the front of the ordinary ones.
        // `HWND_TOP` would be ignored there: this program is not in front.
        let after = if n.is_null() { HWND_TOP } else { n };
        SetWindowPos(h, after, 0, 0, 0, 0, STAY);
        true
    }

    thread_local! {
        /// The windows standing on the desktop, the hook that tells when
        /// another window comes to the front, and the timer for a second look.
        static STANDING: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
        static HOOK: Cell<HWINEVENTHOOK> = const { Cell::new(std::ptr::null_mut()) };
        static TIMER: Cell<usize> = const { Cell::new(0) };
        static LOOKS: Cell<usize> = const { Cell::new(0) };
    }

    /// When to look again after something came to the front, in milliseconds:
    /// Win+D raises the desktop a moment after making it the foreground, on a
    /// busy PC more than a second.
    const AGAIN: [u32; 7] = [40, 120, 300, 500, 700, 900, 900];
    /// And now and then, for what no event told.
    const IDLE: u32 = 3000;

    fn look_again(after: u32) {
        // SAFETY: a timer of this (the window's) thread; replaced, not added.
        unsafe {
            let old = TIMER.with(Cell::get);
            if old != 0 {
                KillTimer(std::ptr::null_mut(), old);
            }
            let new = SetTimer(std::ptr::null_mut(), 0, after, Some(tick));
            TIMER.with(|t| t.set(new));
        }
    }

    /// Every standing window back to its place. Returns false when none is
    /// left (their program closed them).
    unsafe fn keep_all() -> bool {
        // Moving a window can call back into this thread: no borrow is held.
        let all = STANDING.with(|s| {
            let mut s = s.borrow_mut();
            s.retain(|h| IsWindow(*h as HWND) != 0);
            s.clone()
        });
        let desktop = icon_window();
        for h in &all {
            hold_level(*h as HWND, false);
            place_above(*h as HWND, desktop, &all);
            hold_level(*h as HWND, true);
        }
        !all.is_empty()
    }

    unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
        if !keep_all() {
            stop();
            return;
        }
        let look = LOOKS.with(|n| n.replace((n.get() + 1).min(AGAIN.len())));
        look_again(AGAIN.get(look).copied().unwrap_or(IDLE));
    }

    unsafe extern "system" fn came_to_front(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        if keep_all() {
            LOOKS.with(|n| n.set(1));
            look_again(AGAIN[0]);
        }
    }

    fn stop() {
        STANDING.with(|s| s.borrow_mut().clear());
        let (hook, timer) = (
            HOOK.with(|h| h.replace(std::ptr::null_mut())),
            TIMER.with(|t| t.replace(0)),
        );
        // SAFETY: made by this thread in `stand` and `look_again`.
        unsafe {
            if !hook.is_null() {
                UnhookWinEvent(hook);
            }
            if timer != 0 {
                KillTimer(std::ptr::null_mut(), timer);
            }
        }
    }

    /// Whether a look at the desktop leaves the window alone.
    unsafe fn exclude_from_peek(h: HWND, on: bool) {
        let on = i32::from(on);
        DwmSetWindowAttribute(
            h,
            DWMWA_EXCLUDED_FROM_PEEK as u32,
            (&raw const on).cast(),
            4,
        );
    }

    pub fn stand(hwnd: isize, keys: bool) {
        let h = hwnd as HWND;
        // SAFETY: calls on a window of this thread.
        unsafe {
            if IsWindow(h) == 0 {
                return;
            }
            let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            // Out of the taskbar and Alt+Tab.
            let still = if keys { 0 } else { WS_EX_NOACTIVATE };
            let own = WS_EX_TOOLWINDOW | still;
            SetWindowLongW(h, GWL_EXSTYLE, (style | own) as i32);
            exclude_from_peek(h, true);
            taskbar_button(hwnd, false);
            STANDING.with(|s| {
                let mut s = s.borrow_mut();
                if !s.contains(&hwnd) {
                    s.push(hwnd);
                }
            });
            if HOOK.with(Cell::get).is_null() {
                HOOK.with(|k| k.set(hook_foreground(came_to_front)));
            }
            keep_all();
            LOOKS.with(|n| n.set(1));
            look_again(AGAIN[0]);
        }
    }

    pub fn takes_no_keys(hwnd: isize) -> bool {
        // SAFETY: a plain query; 0 for a window that is gone.
        unsafe { GetWindowLongW(hwnd as HWND, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0 }
    }

    pub fn forget(hwnd: isize) {
        let left = STANDING.with(|s| {
            let mut s = s.borrow_mut();
            s.retain(|other| *other != hwnd);
            s.len()
        });
        if left == 0 {
            stop();
        }
    }

    pub fn leave(hwnd: isize) {
        let h = hwnd as HWND;
        forget(hwnd);
        // SAFETY: calls on a window of this thread.
        unsafe {
            if IsWindow(h) == 0 {
                return;
            }
            hold_level(h, false);
            let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let own = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            SetWindowLongW(h, GWL_EXSTYLE, (style & !own) as i32);
            exclude_from_peek(h, false);
            if topmost(h) {
                SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, STAY);
            }
            SetWindowPos(
                h,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            taskbar_button(hwnd, true);
        }
    }

    type OnEvent = unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32);

    fn hook_foreground(call: OnEvent) -> HWINEVENTHOOK {
        // SAFETY: called back in this thread's message loop; no library.
        unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(call),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        }
    }

    pub fn watch_foreground() -> HWINEVENTHOOK {
        unsafe extern "system" fn changed(
            _: HWINEVENTHOOK,
            _: u32,
            _: HWND,
            _: i32,
            _: i32,
            _: u32,
            _: u32,
        ) {
            crate::wake::now();
        }
        hook_foreground(changed)
    }

    /// First visible window under the cursor, ignoring just the sticker
    /// being carried. Never drop through another application onto a memo.
    pub fn window_under_drag(p: eframe::egui::Pos2, skip: Option<isize>) -> Option<isize> {
        // SAFETY: window handles are borrowed, rectangles are local outputs.
        unsafe {
            let mut h = GetTopWindow(std::ptr::null_mut());
            for _ in 0..4096 {
                if h.is_null() {
                    break;
                }
                let mut r: RECT = std::mem::zeroed();
                if Some(h as isize) != skip
                    && GetWindowLongW(h, GWL_EXSTYLE) as u32
                        & windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_TRANSPARENT
                        == 0
                    && GetWindowRect(h, &mut r) != 0
                    && (r.left..r.right).contains(&(p.x as i32))
                    && (r.top..r.bottom).contains(&(p.y as i32))
                    && on_screen(h)
                {
                    return Some(h as isize);
                }
                h = GetWindow(h, GW_HWNDNEXT);
            }
        }
        None
    }

    pub fn desktop_foreground() -> Option<isize> {
        unsafe {
            let h = GetForegroundWindow();
            matches!(class_of(h).as_str(), "Progman" | "WorkerW").then_some(h as isize)
        }
    }

    pub fn desktop_is_raised(desktop: isize, stickers: &[isize]) -> bool {
        unsafe {
            let mut h = GetTopWindow(std::ptr::null_mut());
            while !h.is_null() {
                if h as isize == desktop {
                    return true;
                }
                if GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TOPMOST | WS_EX_TOOLWINDOW) == 0
                    && !stickers.contains(&(h as isize))
                    && class_of(h) != "WorkerW"
                    && on_screen(h)
                {
                    return false;
                }
                h = GetWindow(h, GW_HWNDNEXT);
            }
            false
        }
    }

    pub fn is_desktop_sticker_visible(hwnd: isize) -> bool {
        unsafe { on_screen(hwnd as HWND) }
    }

    /// Show an already-open sticker with no focus change. Returns whether it
    /// acquired a temporary topmost style that the caller must remove.
    pub fn keep_desktop_sticker(desktop: isize, hwnd: isize) -> bool {
        unsafe {
            let h = hwnd as HWND;
            let desktop = desktop as HWND;
            if IsWindow(h) == 0 {
                return false;
            }
            if IsIconic(h) != 0 || IsWindowVisible(h) == 0 {
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            let was_topmost = topmost(h);
            if !was_topmost && !above(h, desktop) {
                SetWindowPos(h, lowest_topmost(h, desktop), 0, 0, 0, 0, STAY);
            }
            !was_topmost && topmost(h)
        }
    }

    pub fn release_desktop_sticker(hwnd: isize) {
        unsafe {
            SetWindowPos(hwnd as HWND, HWND_NOTOPMOST, 0, 0, 0, 0, STAY);
        }
    }

    pub fn stack_below(main: isize, windows: &[isize]) {
        unsafe {
            let mut order = Vec::with_capacity(windows.len());
            let mut h = GetTopWindow(std::ptr::null_mut());
            while !h.is_null() && order.len() < windows.len() {
                if windows.contains(&(h as isize)) && !topmost(h) && IsIconic(h) == 0 {
                    order.push(h);
                }
                h = GetWindow(h, GW_HWNDNEXT);
            }

            let mut after = main as HWND;
            for h in order {
                if GetWindow(after, GW_HWNDNEXT) != h
                    && SetWindowPos(h, after, 0, 0, 0, 0, STAY) == 0
                {
                    continue;
                }
                after = h;
            }
        }
    }

    /// Takes the window's button off the taskbar (`show` false) or puts it
    /// back: Explorer does not follow a change of the window's style.
    pub fn taskbar_button(hwnd: isize, show: bool) {
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
        // SAFETY: COM calls on this (the UI) thread; the window handle is
        // only passed on, and a gone window is an error Explorer ignores.
        unsafe {
            // Already initialized by the window system: the result is ignored.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(list) =
                CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            if list.HrInit().is_err() {
                return;
            }
            let h = windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void);
            let _ = if show {
                list.AddTab(h)
            } else {
                list.DeleteTab(h)
            };
        }
    }
}

#[cfg(windows)]
mod imp {
    use eframe::egui;
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMNCRP_USEWINDOWSTYLE,
            DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
            DWMWCP_ROUND,
        },
        UI::WindowsAndMessaging::{GetWindowLongPtrW, SetPropW, GWL_EXSTYLE, WS_EX_LAYERED},
    };

    /// What was last told to the native window.
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Told {
        hwnd: isize,
        translucent: Option<bool>,
        edges: i32,
        sticker_edges: i32,
        fixed: u8,
        button: [i16; 4],
    }

    fn told(ctx: &egui::Context) -> Option<(egui::Id, Told)> {
        let hwnd = super::hwnd(ctx)?;
        let key = egui::Id::new("win_style").with(ctx.viewport_id());
        let told = ctx
            .data(|d| d.get_temp::<Told>(key))
            .filter(|t| t.hwnd == hwnd)
            .unwrap_or(Told {
                hwnd,
                ..Default::default()
            });
        Some((key, told))
    }

    unsafe fn attribute(hwnd: isize, what: i32, value: i32) {
        DwmSetWindowAttribute(hwnd as HWND, what as u32, (&raw const value).cast(), 4);
    }

    pub fn shape(ctx: &egui::Context, opacity: f32) {
        let Some((key, mut t)) = told(ctx) else {
            return;
        };
        // SAFETY: plain calls on a window of this thread.
        let translucent =
            unsafe { GetWindowLongPtrW(t.hwnd as HWND, GWL_EXSTYLE) & WS_EX_LAYERED as isize != 0 };
        if translucent {
            let id = egui::Id::new("eframe_opacity").with(ctx.viewport_id());
            ctx.data_mut(|d| d.insert_temp(id, opacity.clamp(0., 1.)));
        }
        if t.translucent != Some(translucent) {
            t.translucent = Some(translucent);
            // A translucent window is all its own picture: no corners cut
            // and no shadow added by Windows.
            let (corners, frame) = if translucent {
                (DWMWCP_DONOTROUND, DWMNCRP_DISABLED)
            } else {
                (DWMWCP_ROUND, DWMNCRP_USEWINDOWSTYLE)
            };
            unsafe {
                attribute(t.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, corners);
                attribute(t.hwnd, DWMWA_NCRENDERING_POLICY, frame);
            }
            ctx.data_mut(|d| d.insert_temp(key, t));
        }
    }

    fn set_property(hwnd: isize, name: &str, value: isize) {
        let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        // SAFETY: a number kept with a window of this thread; read by the
        // window procedure (`vendor/winit`, `WM_NCHITTEST`).
        unsafe { SetPropW(hwnd as HWND, name.as_ptr(), value as _) };
    }

    pub fn sticker_edges(ctx: &egui::Context, width: f32) -> bool {
        let Some((key, mut t)) = told(ctx) else {
            return false;
        };
        let px = (width * ctx.pixels_per_point()).round() as i32;
        if t.sticker_edges != px {
            t.sticker_edges = px;
            set_property(t.hwnd, "OhMemoJang.StickerEdges", px as isize);
            ctx.data_mut(|d| d.insert_temp(key, t));
        }
        px > 0
    }

    pub fn resize_edges(ctx: &egui::Context, width: f32, fixed: u8) {
        let Some((key, mut t)) = told(ctx) else {
            return;
        };
        let px = (width * ctx.pixels_per_point()).round() as i32;
        if (t.edges, t.fixed) != (px, fixed) {
            (t.edges, t.fixed) = (px, fixed);
            set_property(t.hwnd, "OhMemoJang.ResizeEdges", px as isize);
            set_property(t.hwnd, "OhMemoJang.FixedEdges", fixed as isize);
            ctx.data_mut(|d| d.insert_temp(key, t));
        }
    }

    pub fn maximize_button(ctx: &egui::Context, rect: egui::Rect) {
        let Some((key, mut t)) = told(ctx) else {
            return;
        };
        let ppp = ctx.pixels_per_point();
        let button = [rect.min.x, rect.min.y, rect.max.x, rect.max.y]
            .map(|v| (v * ppp).round().clamp(0., 32000.) as i16);
        if t.button != button {
            t.button = button;
            let packed = button
                .iter()
                .fold(0u64, |all, v| (all << 16) | u64::from(*v as u16));
            set_property(t.hwnd, "OhMemoJang.MaximizeButton", packed as isize);
            ctx.data_mut(|d| d.insert_temp(key, t));
        }
    }
}

#[cfg(all(test, windows))]
pub(crate) mod tests {
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindow, SetWindowLongW, SetWindowPos, GWL_EXSTYLE,
            GW_HWNDNEXT, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
            WS_EX_NOACTIVATE, WS_POPUP,
        },
    };

    const FLAGS: u32 = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    /// The stacking order belongs to the whole desktop: one test at a time.
    static ORDER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    pub(crate) fn alone() -> std::sync::MutexGuard<'static, ()> {
        ORDER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Small windows far off the screen, from the top down.
    fn stack<const N: usize>(shown: bool) -> [HWND; N] {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let made = [(); N].map(|_| unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                -9000,
                -9000,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        });
        assert!(made.iter().all(|h| !h.is_null()));
        let show = if shown { SWP_SHOWWINDOW } else { 0 };
        let mut after = HWND_TOP;
        for h in made {
            unsafe { SetWindowPos(h, after, 0, 0, 0, 0, FLAGS | show) };
            after = h;
        }
        made
    }
    /// The next of these windows: past the hidden ones the input method adds,
    /// which go along with the window that owns them.
    fn next(h: HWND) -> HWND {
        let mut n = h;
        loop {
            n = unsafe { GetWindow(n, GW_HWNDNEXT) };
            if n.is_null() || unsafe { super::desk::class_of(n) } == "Static" {
                return n;
            }
        }
    }
    fn close(windows: &[HWND]) {
        for &h in windows {
            unsafe { DestroyWindow(h) };
        }
    }

    #[test]
    fn carried_sticker_can_pass_a_new_topmost_notebook_without_a_permanent_pin() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_NOTOPMOST, HWND_TOPMOST};
        let _guard = alone();
        let [panel, sticker] = stack(true);
        unsafe {
            SetWindowPos(sticker, HWND_TOPMOST, 0, 0, 0, 0, FLAGS);
            SetWindowPos(panel, HWND_TOPMOST, 0, 0, 0, 0, FLAGS);
        }
        super::keep_above_panel(sticker as isize, panel as isize);
        let above = next(sticker) == panel;
        unsafe {
            SetWindowPos(sticker, HWND_NOTOPMOST, 0, 0, 0, 0, FLAGS);
        }
        super::keep_above_panel(sticker as isize, panel as isize);
        let pinned = super::on_top(sticker as isize);
        close(&[panel, sticker]);
        assert!(above && !pinned);
    }

    #[test]
    fn a_window_place_is_written_and_read_back() {
        let p = super::Placement {
            normal: [-1900, 40, -300, 900],
            maximized: true,
        };
        assert_eq!(super::Placement::from_text(&p.to_text()), Some(p));
        for bad in ["", "1,2,3", "0,0,50,50,1", "a,b,c,d,e", "0,0,900,700"] {
            assert_eq!(super::Placement::from_text(bad), None, "{bad}");
        }
    }
    #[test]
    fn memos_stack_below_the_main_window_in_order() {
        let _alone = alone();
        let all @ [c, main, a, other, b] = stack::<5>(false);
        let ids = [a, b, c].map(|h| h as isize);
        super::stack_below(main as isize, &ids);
        assert_eq!(next(main), c);
        assert_eq!(next(c), a);
        assert_eq!(next(a), b);
        assert_eq!(next(b), other);
        close(&all);
    }

    #[test]
    fn the_standing_calendar_goes_right_above_the_desktop() {
        let _alone = alone();
        // From the top: two programs, the "desktop", something behind it.
        let all @ [calendar, first, second, desktop, behind] = stack::<5>(true);
        unsafe {
            assert!(super::desk::place_above(calendar, desktop, &[]));
            assert_eq!([next(first), next(second)], [second, calendar]);
            assert_eq!([next(calendar), next(desktop)], [desktop, behind]);
            assert!(
                !super::desk::place_above(calendar, desktop, &[]),
                "stays there"
            );
            // The desktop is brought up above the programs (Win+D).
            SetWindowPos(desktop, HWND_TOP, 0, 0, 0, 0, FLAGS);
            assert!(super::desk::place_above(calendar, desktop, &[]));
            assert_eq!(next(calendar), desktop);
            assert_eq!(next(desktop), first);
            // And goes back down.
            SetWindowPos(desktop, second, 0, 0, 0, 0, FLAGS);
            assert!(super::desk::place_above(calendar, desktop, &[]));
            assert_eq!([next(second), next(calendar)], [calendar, desktop]);
        }
        close(&all);
    }

    #[test]
    fn windows_standing_side_by_side_do_not_push_each_other_away() {
        let _alone = alone();
        let all @ [calendar, project, program, desktop] = stack::<4>(true);
        let both = [calendar as isize, project as isize];
        unsafe {
            for h in [calendar, project] {
                assert!(super::desk::place_above(h, desktop, &both));
            }
            // Both are between the program and the desktop, and stay as they are.
            let order = [next(program), next(next(program))];
            assert!(order.contains(&calendar) && order.contains(&project));
            assert_eq!(next(order[1]), desktop);
            for h in [calendar, project] {
                assert!(!super::desk::place_above(h, desktop, &both), "stays there");
            }
            assert_eq!([next(program), next(next(program))], order);
        }
        close(&all);
    }

    /// The calendar on the desktop leaves the keyboard to the memo that is
    /// written in: what is asked for there opens over the calendar all the
    /// same, until the memo is used again.
    #[test]
    fn the_user_is_where_he_clicked_last_also_without_the_keyboard() {
        use crate::chrome::{host, note_host};
        use eframe::egui::{self, Event, ViewportId};
        let _alone = alone();
        let all @ [calendar, memo] = stack::<2>(true);
        unsafe { SetWindowLongW(calendar, GWL_EXSTYLE, WS_EX_NOACTIVATE as i32) };
        let ctx = egui::Context::default();
        let id = |h: HWND| ViewportId::from_hash_of(h as isize);
        for h in all {
            let key = egui::Id::new("eframe_win32_hwnd").with(id(h));
            ctx.data_mut(|d| d.insert_temp(key, h as isize));
        }
        // The calendar is drawn before the memos, which have the keyboard.
        let keys = std::cell::Cell::new(memo);
        let frame = |to: HWND, events: Vec<Event>| {
            for h in all {
                let mut input = egui::RawInput {
                    viewport_id: id(h),
                    ..Default::default()
                };
                if h == to {
                    input.events = events.clone();
                }
                input.viewports.entry(id(h)).or_default().focused = Some(h == keys.get());
                let _ = ctx.run(input, note_host);
            }
            host(&ctx).unwrap().hwnd as HWND
        };
        let button = |pressed| Event::PointerButton {
            pos: egui::pos2(5., 5.),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        assert_eq!(frame(memo, vec![]), memo);
        for pressed in [true, false] {
            assert_eq!(frame(calendar, vec![button(pressed)]), calendar);
        }
        assert_eq!(frame(memo, vec![]), calendar);
        // From what is asked there the keyboard goes back to the memo.
        assert_eq!(crate::chrome::owner(&ctx), Some(memo as isize));
        for used in [
            button(true),
            Event::Text("가".into()),
            Event::WindowFocused(true),
        ] {
            assert_eq!(frame(memo, vec![used]), memo);
            assert_eq!(frame(calendar, vec![button(true)]), calendar);
        }
        // Another program has it.
        keys.set(std::ptr::null_mut());
        frame(calendar, vec![button(true)]);
        assert_eq!(crate::chrome::owner(&ctx), Some(calendar as isize));
        close(&all);
    }

    #[test]
    fn a_window_that_is_gone_is_left_alone() {
        let _alone = alone();
        let all @ [a, b] = stack::<2>(false);
        close(&all);
        super::stand_on_desktop(a as isize, false);
        super::leave_desktop(b as isize);
        super::stand_on_desktop(0, true);
    }
}
