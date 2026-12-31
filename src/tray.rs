//! The notification-area (tray) icon, and keeping a single running copy.
//!
//! Closing the main window leaves the program running in the tray, with its
//! stickers on the desktop; "종료" in the tray menu really quits. Starting the
//! program again while it runs only brings the main window back.

/// Actions the tray menu reported through its own callback. The callback
/// runs the moment an item is chosen, so a quit is taken (and its watchdog
/// armed) even when the frame loop is blocked; the frame loop reads the rest.
#[cfg(windows)]
static MENU_ACTIONS: std::sync::Mutex<Vec<Action>> = std::sync::Mutex::new(Vec::new());

/// What the user asked for from the tray (or a second launch).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Action {
    Open,
    NewSticker,
    Quit,
}

#[derive(Default)]
pub struct Tray {
    #[cfg(windows)]
    icon: Option<tray_icon::TrayIcon>,
    /// There should be an icon.
    wanted: bool,
    /// The icon was seen or retries ended for the current taskbar.
    seen: bool,
    /// The next time to look for it, and how often it was missing (egui time).
    look_at: f64,
    missing: u32,
}

/// How long to go on trying to put the icon there.
const TRIES: u32 = 40;
const EVERY: f64 = 3.;

/// What a menu item asks for. The ids stay the same when the icon is made
/// again, because the menu's callback can be set only once.
#[cfg(windows)]
fn action_of(id: &tray_icon::menu::MenuId) -> Option<Action> {
    match id.as_ref() {
        "open" => Some(Action::Open),
        "sticker" => Some(Action::NewSticker),
        "quit" => Some(Action::Quit),
        _ => None,
    }
}

impl Tray {
    /// Show the tray icon (on Windows; elsewhere nothing). `ctx` is woken
    /// when the menu reports something.
    pub fn new(ctx: &eframe::egui::Context) -> Self {
        #[cfg(not(windows))]
        let _ = ctx;
        #[cfg(windows)]
        {
            use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
            let open = MenuItem::with_id("open", "열기", true, None);
            let sticker = MenuItem::with_id("sticker", "새 스티커 메모", true, None);
            let quit = MenuItem::with_id("quit", "종료", true, None);
            let menu = Menu::new();
            let _ = menu.append(&open);
            let _ = menu.append(&sticker);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&quit);
            let icon = tray_icon::Icon::from_rgba(crate::app_icon::tray_rgba(), 32, 32)
                .ok()
                .and_then(|icon| {
                    tray_icon::TrayIconBuilder::new()
                        .with_tooltip("OhMemoJang")
                        .with_icon(icon)
                        .with_menu(Box::new(menu))
                        .with_menu_on_left_click(false)
                        .build()
                        .ok()
                });
            let ctx_for_clicks = ctx.clone();
            let ctx = ctx.clone();
            // Replaces the menu event channel; `poll` still drains the channel
            // in case a handler was already set.
            tray_icon::menu::MenuEvent::set_event_handler(Some(
                move |e: tray_icon::menu::MenuEvent| {
                    let Some(action) = action_of(&e.id) else {
                        return;
                    };
                    if action == Action::Quit {
                        crate::quit::request();
                    }
                    MENU_ACTIONS
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(action);
                    ctx.request_repaint();
                },
            ));
            // Clicks on the icon itself wake the program the same way.
            let ctx = ctx_for_clicks;
            tray_icon::TrayIconEvent::set_event_handler(Some(
                move |e: tray_icon::TrayIconEvent| {
                    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
                    if matches!(
                        e,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } | TrayIconEvent::DoubleClick { .. }
                    ) {
                        MENU_ACTIONS
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(Action::Open);
                        ctx.request_repaint();
                    }
                },
            ));
            Self {
                icon,
                wanted: true,
                ..Self::default()
            }
        }
        #[cfg(not(windows))]
        Self::default()
    }

    /// The program runs with a tray icon (it may not be there yet).
    pub fn active(&self) -> bool {
        #[cfg(windows)]
        return self.wanted;
        #[cfg(not(windows))]
        false
    }

    /// Whether the icon really is in the tray: right after signing in the
    /// taskbar may be too busy to take it, and nobody is told.
    pub fn shown(&self) -> bool {
        #[cfg(windows)]
        return self.icon.as_ref().is_some_and(|i| i.rect().is_some());
        #[cfg(not(windows))]
        false
    }

    /// Give tray-icon its first attempt on a new taskbar. Explorer can still
    /// be busy then, even if the previous taskbar had the icon for days.
    fn due(&mut self, ctx: &eframe::egui::Context, now: f64, new_taskbar: bool) -> bool {
        if !self.wanted {
            return false;
        }
        if new_taskbar {
            self.seen = false;
            self.missing = 0;
            self.look_at = now + EVERY;
        }
        if self.seen {
            return false;
        }
        if now < self.look_at {
            // An unrelated or slightly early frame must not lose the retry.
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.look_at - now));
            return false;
        }
        true
    }

    /// Looks for the icon on each new taskbar until seen, and puts it there
    /// again when missing. Returns false when all retries have failed.
    pub fn keep(&mut self, ctx: &eframe::egui::Context, now: f64) -> bool {
        if !self.due(ctx, now, crate::session::take_taskbar_change()) {
            return true;
        }
        self.look_at = now + EVERY;
        if self.shown() {
            self.seen = true;
            return true;
        }
        self.missing += 1;
        if self.missing > TRIES {
            self.seen = true;
            return false;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(EVERY));
        // The first look comes early: the taskbar may just be slow.
        if self.missing > 1 {
            let (look_at, missing) = (self.look_at, self.missing);
            // The old one goes first, or there would be two.
            *self = Self::default();
            *self = Self {
                look_at,
                missing,
                ..Self::new(ctx)
            };
        }
        true
    }

    /// Something to tell when the pointer rests on the icon.
    pub fn say(&self, what: Option<&str>) {
        #[cfg(windows)]
        if let Some(icon) = &self.icon {
            let text = what.map_or("OhMemoJang".into(), |w| format!("OhMemoJang · {w}"));
            let _ = icon.set_tooltip(Some(text));
        }
        #[cfg(not(windows))]
        let _ = what;
    }

    /// Actions requested since the last call.
    pub fn poll(&self) -> Vec<Action> {
        let mut out = vec![];
        #[cfg(windows)]
        {
            use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
            while let Ok(e) = TrayIconEvent::receiver().try_recv() {
                match e {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick { .. } => out.push(Action::Open),
                    _ => {}
                }
            }
            while let Ok(e) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                out.extend(action_of(&e.id));
            }
        }
        #[cfg(windows)]
        out.extend(std::mem::take(
            &mut *MENU_ACTIONS.lock().unwrap_or_else(|e| e.into_inner()),
        ));
        if SHOW.swap(false, std::sync::atomic::Ordering::Relaxed) {
            out.push(Action::Open);
        }
        out
    }
}

/// Set when another launch asked this one to show its main window.
static SHOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Make this the only running copy. Returns false when another copy is
/// already running; it has then been asked to show its main window.
pub fn single_instance() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::{
            CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
        };
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let own = if crate::system::sandboxed() {
            ".Sandbox"
        } else {
            ""
        };
        let (mutex, event) = (
            wide(&format!("Local\\OhMemoJang{own}.Running")),
            wide(&format!("Local\\OhMemoJang{own}.Show")),
        );
        // SAFETY: plain Win32 calls with valid, nul-terminated names. The
        // handles live as long as the process.
        unsafe {
            let keep = CreateMutexW(std::ptr::null(), 0, mutex.as_ptr());
            // None at all: it belongs to a copy started as administrator,
            // which this one may not even look at.
            let first = !keep.is_null() && GetLastError() != ERROR_ALREADY_EXISTS;
            let show = CreateEventW(std::ptr::null(), 0, 0, event.as_ptr());
            if !first {
                // A press on a notification: handed to the running copy.
                if let Some(answer) = crate::toast::launch_answer() {
                    crate::toast::queue_for_running(&answer);
                }
                // Started by Windows (`--tray`) while already running: stay quiet.
                if !show.is_null() && !std::env::args().any(|x| x == "--tray") {
                    // This launch may bring a window forward (the user just
                    // started it); the running copy may not on its own, so
                    // its main window would stay behind the others.
                    windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                        windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                    );
                    SetEvent(show);
                }
                return false;
            }
            if !show.is_null() {
                let show = show as usize;
                std::thread::spawn(move || loop {
                    if WaitForSingleObject(show as _, INFINITE) != 0 {
                        break;
                    }
                    // A press handed over is answered without opening the
                    // main window; any other launch shows it.
                    if !crate::toast::take_queued() {
                        SHOW.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    crate::wake::now();
                });
            }
        }
        true
    }
    #[cfg(not(windows))]
    true
}

#[cfg(all(test, windows))]
mod tests {
    use eframe::egui;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
        EnumThreadWindows, GetClassNameW, IsIconic, IsWindowVisible, PostMessageW,
        SetWindowLongPtrW, ShowWindowAsync, TrackPopupMenu, GWLP_WNDPROC, MF_STRING,
        SW_SHOWMINNOACTIVE, WM_APP, WM_CANCELMODE, WS_POPUP,
    };
    use winit::platform::windows::EventLoopBuilderExtWindows;

    const OPEN_MENU: u32 = WM_APP + 1;

    #[test]
    fn a_new_taskbar_restarts_the_check_after_success_or_exhaustion() {
        let ctx = egui::Context::default();
        for missing in [0, super::TRIES + 1] {
            let mut tray = super::Tray {
                wanted: true,
                seen: true,
                missing,
                ..Default::default()
            };
            assert!(!tray.due(&ctx, 10., false));
            assert!(!tray.due(&ctx, 10., true));
            assert_eq!(tray.missing, 0);
            assert!(!tray.due(&ctx, 10. + super::EVERY - 0.01, false));
            assert!(tray.due(&ctx, 10. + super::EVERY, false));
        }
        assert!(!super::Tray::default().due(&ctx, 10., true));
    }

    /// Shows a menu as the icon's own window does on a right click.
    unsafe extern "system" fn menu_owner(
        window: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == OPEN_MENU {
            let menu = CreatePopupMenu();
            let text: Vec<u16> = "OhMemoJang\0".encode_utf16().collect();
            AppendMenuW(menu, MF_STRING, 1, text.as_ptr());
            TrackPopupMenu(menu, 0, 0, 0, 0, window, std::ptr::null());
            DestroyMenu(menu);
            return 0;
        }
        DefWindowProcW(window, msg, wparam, lparam)
    }
    fn menu_open(thread: u32) -> bool {
        unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
            let mut class = [0u16; 16];
            let n = GetClassNameW(window, class.as_mut_ptr(), 16).max(0) as usize;
            if String::from_utf16_lossy(&class[..n]) == "#32768" && IsWindowVisible(window) != 0 {
                *(found as *mut bool) = true;
            }
            1
        }
        let mut found = false;
        // SAFETY: `found` lives through the call that writes to it.
        unsafe { EnumThreadWindows(thread, Some(visit), &mut found as *mut bool as LPARAM) };
        found
    }
    fn within(longest: Duration, mut done: impl FnMut() -> bool) -> bool {
        let begun = Instant::now();
        while begun.elapsed() < longest {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        done()
    }

    struct Program {
        frames: Arc<AtomicU32>,
        quit: Arc<AtomicBool>,
    }
    impl eframe::App for Program {
        fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
            self.frames.fetch_add(1, SeqCst);
            if self.quit.load(SeqCst) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// The loop of a menu loses what a window is asked to paint. In 3.1.0
    /// nothing was drawn any more after the tray's menu had been open: the
    /// program neither opened nor quit, and kept a processor core busy.
    #[test]
    fn frames_go_on_after_a_menu_was_open() {
        // Its window would come between those of the other tests.
        let _alone = crate::win_style::tests::alone();
        let (frames, quit) = (Arc::<AtomicU32>::default(), Arc::<AtomicBool>::default());
        let program = Program {
            frames: frames.clone(),
            quit: quit.clone(),
        };
        let (tell, started) = mpsc::channel();
        let ended = std::thread::spawn(move || {
            let options = eframe::NativeOptions {
                // The program's own invisible host window.
                viewport: egui::ViewportBuilder::default()
                    .with_inner_size([1., 1.])
                    .with_position([0., 0.])
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_active(false)
                    .with_taskbar(false),
                vsync: false,
                event_loop_builder: Some(Box::new(|builder| {
                    // The other tests keep the scale they began with.
                    builder.with_any_thread(true).with_dpi_aware(false);
                })),
                ..Default::default()
            };
            eframe::run_native(
                "OhMemoJang test",
                options,
                Box::new(move |cc| {
                    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                    let host = match cc.window_handle().map(|h| h.as_raw()) {
                        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
                        _ => 0,
                    };
                    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
                    // SAFETY: a window of this thread, which outlives its use.
                    let (window, thread) = unsafe {
                        let window = CreateWindowExW(
                            0,
                            class.as_ptr(),
                            std::ptr::null(),
                            WS_POPUP,
                            0,
                            0,
                            0,
                            0,
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            std::ptr::null(),
                        );
                        SetWindowLongPtrW(window, GWLP_WNDPROC, menu_owner as *const () as isize);
                        (window as isize, GetCurrentThreadId())
                    };
                    let _ = tell.send((cc.egui_ctx.clone(), host, window, thread));
                    Ok(Box::new(program))
                }),
            )
            .is_ok()
        });
        let Ok((ctx, host, window, thread)) = started.recv_timeout(Duration::from_secs(30)) else {
            println!("no desktop to show a window on");
            return;
        };
        // SAFETY: posting to a window is harmless even when it is gone.
        let post = |msg| unsafe { PostMessageW(window as HWND, msg, 0, 0) };
        let seen = || frames.load(SeqCst);
        assert!(within(Duration::from_secs(20), || seen() > 0));
        for round in 0..4 {
            // A minimized host is told to paint as well, and loses it as well.
            if round == 2 {
                let host = host as HWND;
                // SAFETY: as above.
                unsafe { ShowWindowAsync(host, SW_SHOWMINNOACTIVE) };
                assert!(within(Duration::from_secs(10), || unsafe {
                    IsIconic(host) != 0
                }));
            }
            // At rest first: a frame that comes anyway would hide the loss.
            let mut before = u32::MAX;
            assert!(within(Duration::from_secs(20), || {
                std::thread::sleep(Duration::from_millis(200));
                std::mem::replace(&mut before, seen()) == before
            }));
            post(OPEN_MENU);
            if !within(Duration::from_secs(10), || menu_open(thread)) {
                println!("no menu can be shown here");
                break;
            }
            // As a shortcut, an alarm or the watch at the screen edge does.
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            std::thread::sleep(Duration::from_millis(150));
            post(WM_CANCELMODE);
            assert!(within(Duration::from_secs(10), || !menu_open(thread)));
            assert!(
                within(Duration::from_secs(10), || seen() > before),
                "round {round}: the frame asked for while the menu was open never came"
            );
        }
        quit.store(true, SeqCst);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        assert!(within(Duration::from_secs(20), || ended.is_finished()));
        assert!(ended.join().unwrap());
    }
}
