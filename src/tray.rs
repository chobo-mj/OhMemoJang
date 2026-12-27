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
    /// Windows has shown the icon at least once.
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

    /// Looks for the icon from time to time until it was there once, and puts
    /// it there again when it is missing. Returns false once it never came.
    pub fn keep(&mut self, ctx: &eframe::egui::Context, now: f64) -> bool {
        if self.seen || !self.wanted || now < self.look_at {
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
