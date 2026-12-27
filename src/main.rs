#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod alarm;
mod anniversary;
mod app_icon;
mod calendar_dock;
mod catalog;
mod chrome;
mod clipboard_copy;
mod clipboard_history;
mod clipboard_html;
mod composer;
mod content_collections;
mod date_line;
mod desktop;
mod dragging;
mod extras;
mod files;
mod float;
mod guide;
#[cfg(test)]
mod guide_stage;
mod holidays;
mod icons;
mod keys;
mod lists;
mod magnet;
mod media;
mod message;
mod model;
mod native_window;
#[cfg(test)]
mod perf_bench;
#[cfg(test)]
mod picture;
mod prefs;
mod project_dock;
mod quit;
mod refinements;
mod repeat;
mod schedule;
mod selection;
mod session;
mod settings;
mod shortcut_settings;
mod storage;
mod studio;
mod system;
mod table_edit;
mod toast;
mod trash_groups;
mod tray;
mod tutorial;
mod ui;
mod views;
mod wake;
mod win_style;
use chrono::{Datelike, Local, NaiveDate};
use eframe::egui::{self, Color32, RichText, Vec2};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyManager};
use model::{Note, Workspace};
const PALETTE: [Color32; 10] = [
    Color32::from_rgb(255, 240, 166),
    Color32::from_rgb(255, 216, 186),
    Color32::from_rgb(255, 207, 214),
    Color32::from_rgb(226, 214, 250),
    Color32::from_rgb(203, 226, 250),
    Color32::from_rgb(204, 236, 214),
    Color32::from_rgb(224, 232, 196),
    Color32::from_rgb(240, 228, 206),
    Color32::from_rgb(228, 228, 226),
    Color32::from_rgb(250, 250, 248),
];
const NO_PROJECT: usize = usize::MAX;
const INK: Color32 = Color32::from_rgb(44, 43, 40);
const MUTED: Color32 = Color32::from_rgb(120, 119, 115);
const ACCENT: Color32 = ui::ACCENT;
pub use ui::main_viewport;
#[derive(Clone)]
struct NoteDrag;
/// A calendar band's end being dragged: the window, the memo, the day that
/// stays put, and the memo's days before the drag.
type BandResize = (
    egui::ViewportId,
    usize,
    NaiveDate,
    Option<(NaiveDate, NaiveDate)>,
);
struct App {
    desktop: desktop::Desktop,
    catalog: catalog::Catalog,
    content_selection: selection::Selection<content_collections::ContentKey>,
    content_purge: Vec<content_collections::ContentKey>,
    studio: studio::Studio,
    extra: extras::Extra,
    clipboard: clipboard_history::ClipboardHistory,
    sources: Vec<dragging::Source>,
    targets: Vec<dragging::Target>,
    drag: Option<dragging::Drag>,
    data: Workspace,
    page: usize,
    active: usize,
    sidebar: bool,
    sidebar_width: f32,
    /// Width before the sidebar edge drag began, while it is being dragged.
    sidebar_drag: Option<f32>,
    split: bool,
    dark: bool,
    dark_brighter: bool,
    /// Main workspace appearance: light 1, 2 or 3 (zero based).
    light_theme: usize,
    search: String,
    editor: bool,
    sticky: bool,
    /// Share of the main calendar's width taken by the schedule beside the grid.
    /// Where each calendar window drew its dates last (screen points), by
    /// window and when: a sticker let go over one files its memo there.
    completed_stickers: Vec<usize>,
    schedule_drop_serial: u64,
    pending_date_drop: Option<(usize, NaiveDate)>,
    /// Days being dragged over in the calendar: (first, current).
    range_drag: Option<(egui::ViewportId, NaiveDate, NaiveDate)>,
    /// New memos until they are closed for the first time: closed with
    /// nothing in them, they are erased for good.
    drafts: Vec<usize>,
    /// Memos whose title was emptied by hand, in whichever window: their
    /// first line does not fill it in again.
    untitled: std::collections::HashSet<usize>,
    /// Windows that take what is dropped on them, as they were drawn last:
    /// a drop never falls through them onto a calendar behind.
    solid: std::collections::HashMap<egui::ViewportId, (f64, isize)>,
    /// A calendar band's end being dragged: the window, the memo, the day
    /// that stays put, and the memo's days before the drag.
    band_resize: Option<BandResize>,
    day_cells: std::collections::HashMap<egui::ViewportId, (f64, egui::Rect, NaiveDate)>,
    schedule_origins: std::collections::HashMap<egui::ViewportId, egui::Pos2>,
    cal_cells: std::collections::HashMap<egui::ViewportId, (f64, Vec<(egui::Rect, NaiveDate)>)>,
    cal: calendar_dock::Dock,
    project_dock: project_dock::Dock,
    /// Settings kept between runs, and the text last written to disk.
    prefs: prefs::Prefs,
    prefs_saved: prefs::Prefs,
    /// When writing the settings file failed.
    prefs_failed: Option<std::time::Instant>,
    tutorial_live: tutorial::Live,
    /// Autosave state for memos, wiki and settings.
    saving: storage::Saving,
    alarms: alarm::Alarms,
    /// Autostart value last written to Windows (`None` before the first check).
    autostart_applied: Option<bool>,
    /// When to say that Windows started the program (`--tray`).
    start_notice_at: Option<f64>,
    /// The tray icon; while it is there, closing the main window hides it.
    tray: tray::Tray,
    /// How the main window was opened, while it is open.
    main_shown: Option<MainShown>,
    /// The main window is shown (hidden in the tray otherwise).
    main_open: bool,
    /// Its close button was pressed.
    main_close: bool,
    /// Until when (egui time) the one-time "running in the tray" notice shows.
    tray_notice: Option<f64>,
    /// Filtered and sorted memo lists, reused until something changes.
    lists: lists::Cache,
    /// Input counter last seen and when it last moved (egui time).
    /// When hourly housekeeping last ran (egui time).
    tidied: f64,
    /// When unused picture textures were last released.
    textures_checked: f64,
    /// Settings are shown in the main window's content area instead of a page.
    settings: bool,
    /// The page that was current when `settings` was last seen open: choosing
    /// another page leaves the settings.
    settings_from: usize,
    month: NaiveDate,
    day: NaiveDate,
    project_filter: Option<usize>,
    recurring: bool,
    board_filter: usize,
    board_project_filter: Option<usize>,
    picked: Vec<usize>,
    project_name: String,
    project_rename: Option<(usize, String)>,
    link_source: Option<usize>,
    board_relation_kind: usize,
    journal_month: bool,
    journal_date: String,
    toast: String,
    toast_shown: (String, f64),
    /// What the button of the message named here takes back.
    undo: Option<(String, message::Undo)>,
    jobs: files::Jobs,
    arrange: Option<studio::Arrange>,
    date_edit: String,
    time_edit: String,
    completion_edit: String,
    edit_error: String,
    hotkeys: Option<GlobalHotKeyManager>,
    /// The global shortcut each action holds now (`shortcut_settings::GLOBAL`).
    registered: [Option<HotKey>; 4],
    shortcuts: [String; 4],
    /// A shortcut being changed in the settings.
    shortcut_edit: shortcut_settings::Editing,
    /// The search box takes the keyboard on the next frame (search shortcut).
    focus_search: bool,
    /// The page a search began on, to go back to.
    search_from: Option<usize>,
    /// The day as of the last frame: past midnight the calendar goes along.
    today: NaiveDate,
    hotkey_status: String,
}
/// The fonts of all windows: those of Windows that the program offers, with
/// a Korean one behind each.
fn program_fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    // Font files are mapped, not read: each file is shared by the faces
    // that come from it and only the parts in use occupy memory.
    let mut mapped: std::collections::HashMap<&str, &'static [u8]> = Default::default();
    let mut font_file = |file: &'static str| -> Option<&'static [u8]> {
        if let Some(bytes) = mapped.get(file) {
            return Some(bytes);
        }
        let f = std::fs::File::open(format!("C:/Windows/Fonts/{file}")).ok()?;
        // SAFETY: read-only map of a system font file, kept for the
        // whole run; Windows does not let a mapped file be rewritten.
        let map = unsafe { memmap2::Mmap::map(&f) }.ok()?;
        let bytes: &'static [u8] = Box::leak(Box::new(map));
        mapped.insert(file, bytes);
        Some(bytes)
    };
    if let Some(bytes) = font_file("malgun.ttf") {
        fonts
            .font_data
            .insert("korean".into(), egui::FontData::from_static(bytes).into());
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "korean".into());
    }
    for &(name, file, index) in composer::FONTS {
        if let Some(bytes) = font_file(file) {
            let mut data = egui::FontData::from_static(bytes);
            data.index = index;
            fonts.font_data.insert(name.into(), data.into());
            fonts.families.insert(
                egui::FontFamily::Name(name.into()),
                vec![name.into(), "korean".into()],
            );
        }
    }
    let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
    for (key, entries) in &mut fonts.families {
        if matches!(key, egui::FontFamily::Name(_)) {
            for f in &fallback {
                if !entries.contains(f) {
                    entries.push(f.clone());
                }
            }
        }
    }
    // Emoji modifiers (skin tones, variation selectors) draw as nothing.
    composer::add_invisible_font(&mut fonts);
    // After the fallbacks above: this family must hold nothing else.
    composer::add_spacer_font(&mut fonts);
    fonts
}

/// Side of an icon button in the icon-only sidebar.
const COMPACT_ICON: f32 = 38.;
impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
        system::log_display();
        // Ctrl and + or − is for the text of a memo, not for all windows.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // One style for all windows, whatever Windows itself is set to: the
        // program's own setting decides between light and dark.
        cc.egui_ctx.set_theme(egui::Theme::Light);
        cc.egui_ctx.set_fonts(program_fonts());
        storage::watch_input(&cc.egui_ctx);
        clipboard_copy::install(&cc.egui_ctx);
        let mut a = Self::sample(Local::now().date_naive());
        a.prefs = prefs::Prefs::load();
        composer::set_paste_tables_as_text(a.prefs.paste_table_text);
        a.sidebar_width = a.prefs.sidebar_width;
        a.cal.theme = a.prefs.cal_theme;
        a.load_or_start();
        a.clipboard = clipboard_history::ClipboardHistory::start(&cc.egui_ctx);
        a.restore_main_widths();
        a.prefs_saved = a.prefs.clone();
        a.tray = tray::Tray::new(&cc.egui_ctx);
        // Started with Windows: stay in the tray, stickers on the desktop.
        let by_windows = a.tray.active() && std::env::args().any(|x| x == "--tray");
        a.main_open = !(by_windows || toast::launch_answer().is_some_and(|x| toast::is_alarm(&x)));
        if by_windows {
            a.start_notice_at = Some(4.);
            if let Some(p) = &mut a.saving.problem {
                p.wait_quietly();
            }
        }
        if !system::sandboxed() {
            a.hotkeys = GlobalHotKeyManager::new().ok();
        }
        wake::set(&cc.egui_ctx);
        if a.desktop.toast_center {
            toast::prepare();
        }
        // Started for a press on a notification while not running.
        if let Some(answer) = toast::launch_answer() {
            toast::answer(&answer);
        }
        toast::take_queued();
        wake::watch_hotkeys();
        session::watch();
        a.apply_shortcuts();
        Ok(a)
    }
    fn sample(today: NaiveDate) -> Self {
        let app = Self {
            desktop: desktop::Desktop::default(),
            catalog: catalog::Catalog::default(),
            content_selection: Default::default(),
            content_purge: Vec::new(),
            extra: extras::Extra::default(),
            clipboard: Default::default(),
            studio: studio::Studio::default(),
            sources: vec![],
            targets: vec![],
            drag: None,
            data: Workspace::sample(today),
            page: 0,
            active: 0,
            sidebar: true,
            sidebar_width: prefs::SIDEBAR_START,
            sidebar_drag: None,
            split: true,
            dark: false,
            dark_brighter: false,
            light_theme: 1,
            search: String::new(),
            editor: false,
            sticky: false,
            completed_stickers: Vec::new(),
            schedule_drop_serial: 0,
            pending_date_drop: None,
            range_drag: None,
            drafts: vec![],
            untitled: Default::default(),
            solid: Default::default(),
            band_resize: None,
            day_cells: Default::default(),
            schedule_origins: Default::default(),
            cal_cells: Default::default(),
            cal: calendar_dock::Dock::default(),
            project_dock: project_dock::Dock::default(),
            prefs: prefs::Prefs::default(),
            prefs_saved: prefs::Prefs::default(),
            prefs_failed: None,
            tutorial_live: Default::default(),
            saving: storage::Saving::default(),
            alarms: alarm::Alarms::default(),
            autostart_applied: None,
            start_notice_at: None,
            tray: tray::Tray::default(),
            main_open: true,
            main_close: false,
            tray_notice: None,
            main_shown: None,
            lists: lists::Cache::default(),
            tidied: f64::MIN,
            textures_checked: 0.,
            settings: false,
            settings_from: 0,
            month: today.with_day(1).unwrap(),
            day: today,
            project_filter: None,
            recurring: true,
            board_filter: 0,
            board_project_filter: None,
            picked: vec![],
            project_name: "새 프로젝트".into(),
            project_rename: None,
            link_source: None,
            board_relation_kind: 0,
            journal_month: false,
            journal_date: today.to_string(),
            toast: String::new(),
            toast_shown: (String::new(), 0.),
            undo: None,
            jobs: Default::default(),
            arrange: None,
            date_edit: String::new(),
            time_edit: String::new(),
            completion_edit: String::new(),
            edit_error: String::new(),
            hotkeys: None,
            registered: [None; 4],
            shortcuts: [
                "Ctrl+Alt+N".into(),
                "Ctrl+Alt+C".into(),
                "Ctrl+Alt+S".into(),
                "Alt+V".into(),
            ],
            shortcut_edit: Default::default(),
            focus_search: false,
            search_from: None,
            today,
            hotkey_status: String::new(),
        };
        app.own_days_changed();
        app
    }
    fn theme(&self, ctx: &egui::Context) {
        self.look().apply(ctx);
    }
    fn app_tone(&self) -> ui::Tone {
        self.look().palette().tone
    }
    fn look(&self) -> ui::Look {
        ui::Look {
            dark: self.dark,
            brighter: self.dark_brighter,
            light: self.light_theme,
            font: self.desktop.font.clone(),
            font_size: self.desktop.font_size,
        }
    }
    /// Registers every global shortcut on its own: one another program
    /// holds does not keep the others from working.
    fn apply_shortcuts(&mut self) {
        let clipboy_on = self.clipboard.clipboy_enabled();
        let wanted: Vec<Option<HotKey>> = (0..self.shortcuts.len())
            .filter(|k| *k < self.registered.len())
            .map(|k| {
                if k == shortcut_settings::CLIPBOY && !clipboy_on {
                    return None;
                }
                keys::Combo::parse(&self.shortcuts[k]).and_then(|c| c.to_hotkey())
            })
            .collect();
        self.clipboard.set_clipboy_key(keys::Combo::parse(
            &self.shortcuts[shortcut_settings::CLIPBOY],
        ));
        if let Some(m) = &self.hotkeys {
            for h in self.registered.iter_mut().filter_map(Option::take) {
                let _ = m.unregister(h);
            }
            // Two actions with the same keys (an old save): the first has them.
            let mut seen = std::collections::HashSet::new();
            for (k, key) in wanted.into_iter().enumerate() {
                self.registered[k] = key.filter(|h| seen.insert(h.id()) && m.register(*h).is_ok());
            }
        }
        self.hotkey_status = self.hotkeys_said();
    }
    fn shortcut_label(&self, action: usize) -> String {
        match (
            self.registered.get(action).copied().flatten(),
            self.shortcuts
                .get(action)
                .and_then(|s| keys::Combo::parse(s)),
        ) {
            (Some(_), Some(c)) => c.to_string(),
            _ => "사용 안 함".into(),
        }
    }
    fn open_note(&mut self, i: usize) {
        if self.data.notes[i].locked {
            self.ask_unlock(i, crate::desktop::Unlocked::Window);
            return;
        }
        // Opened by the user (restoring a session does not come here).
        #[cfg(feature = "catalog-revamp")]
        {
            let now = Local::now().timestamp() as f64;
            self.revamp_touch_access(i, now);
        }
        self.active = i;
        self.extra.edit_occurrence = self.completion_day(i, None);
        self.editor = true;
        self.sticky = true;
        let new_window = !self.studio.windows.contains_key(&i);
        self.studio.open(i, self.extra.edit_occurrence);
        if let Some(w) = self.studio.windows.get_mut(&i) {
            if new_window {
                w.sticker_size = self.desktop.sticker_size;
            }
            w.schedule_start = self.data.notes[i].date;
            if self.desktop.always_sticker {
                w.sticker();
            }
        }
        self.data.notes[i].fold = 0;
        self.edit_error.clear();
        let n = &self.data.notes[i];
        self.date_edit = n.date.map(|d| d.to_string()).unwrap_or_default();
        self.time_edit = n.time.format("%H:%M").to_string();
        self.completion_edit = n
            .completed
            .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
    }
    fn add_note(&mut self, date: Option<NaiveDate>) -> usize {
        let i = self.data.notes.len();
        // Start blank: the title field's own hint text ("제목") and the
        // body's hint text already tell the user what goes there, so no
        // placeholder title/body text is needed (and had to be deleted by
        // hand every time before this fix).
        let mut n = Note::new("", date, i);
        n.body.clear();
        self.data.notes.push(n);
        // Closed while still blank, it is erased for good
        // ([`Self::drop_blank_drafts`]).
        self.drafts.push(i);
        self.open_note(i);
        // "+ 새 일정": the memo editing window (date and time fields outside
        // the text), not the sticker, whatever the sticker preference is.
        if let Some(w) = self.studio.windows.get_mut(&i) {
            w.edit();
            w.write_title = true;
        }
        i
    }
    /// '+ 새 일정': a new memo for `date`.
    fn new_schedule(&mut self, date: NaiveDate) -> usize {
        self.add_note(Some(date))
    }
    fn done(&mut self, i: usize, value: bool) {
        self.done_at(i, None, value);
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if let Some(m) = &self.hotkeys {
            for h in self.registered.iter().flatten() {
                let _ = m.unregister(*h);
            }
        }
    }
}
impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 0.]
    }
    #[cfg(windows)]
    fn on_exit(&mut self) {
        self.close_blank_drafts();
        self.keep_prefs();
        self.save_for_good(false);
    }
    #[cfg(not(windows))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.close_blank_drafts();
        self.keep_prefs();
        self.save_for_good(false);
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        tutorial::begin_frame(self.extra.tutorial != 0);
        for action in self.tray.poll() {
            match action {
                tray::Action::Open => {
                    self.main_open = true;
                    ctx.send_viewport_cmd_to(
                        main_viewport(),
                        egui::ViewportCommand::Minimized(false),
                    );
                    ctx.send_viewport_cmd_to(main_viewport(), egui::ViewportCommand::Focus);
                }
                tray::Action::NewSticker => {
                    self.new_sticker();
                }
                // Already asked for when the menu reported it; this covers a
                // report that came through the event channel.
                tray::Action::Quit => quit::request(),
            }
        }
        if quit::QUIT.requested() {
            self.wrap_up(ctx, &quit::QUIT);
            return;
        }
        if !self.tray.keep(ctx, ctx.input(|i| i.time)) && !self.main_open {
            // There is no icon to open the program with.
            self.main_open = true;
            ctx.send_viewport_cmd_to(main_viewport(), egui::ViewportCommand::Minimized(true));
        }
        self.look().set_for_program(ctx);
        if self.saving.problem.is_some() {
            // Nothing but this until the memos are there.
            self.problem_frame();
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |_| {});
            self.main_window(ctx);
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            return;
        }
        self.follow_midnight();
        self.finish_jobs();
        // A lock expiring while the app slept must precede hover and drop.
        self.auto_relock();
        if session::take_locked() {
            self.lock_opened();
        }
        self.finish_sticker_drag(ctx);
        self.finish_note_drag(ctx);
        self.clipboard.poll(ctx);
        if self.page != 7 {
            self.clipboard.idle();
        }
        // Shortcuts, the tray and a second launch wake the program
        // themselves; the timed wake-up below is only for what is due later.
        for id in wake::take_hotkeys() {
            let slot = self
                .registered
                .iter()
                .position(|h| h.is_some_and(|h| h.id() == id));
            // Quick memo and new sticker both open a new sticker memo.
            if slot == Some(0) || slot == Some(2) {
                self.new_sticker();
            } else if slot == Some(shortcut_settings::CLIPBOY) {
                self.clipboard.toggle_clipboy(ctx.input(|i| i.time));
            } else if slot == Some(1) {
                self.show_calendar();
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::from_hash_of("calendar"),
                    egui::ViewportCommand::Minimized(false),
                );
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::from_hash_of("calendar"),
                    egui::ViewportCommand::Focus,
                );
            }
        }
        // The host itself paints nothing.
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |_| {});
        self.studio.edge.main_blocked = false;
        self.studio.edge.main_hovered = false;
        self.main_window(ctx);
        self.shortcut_edit_frame();
        if self.clipboard.take_clipboy_switched() {
            self.apply_shortcuts();
        }
        self.calendar_dock(ctx);
        self.project_dock_window(ctx);
        self.daily_today(ctx);
        self.monitor_picker(ctx);
        self.size_probe_window(ctx);
        self.title_probe_window(ctx);
        self.font_dialog_window(ctx);
        self.swatch_probe_window(ctx);
        self.apply_arrangement(ctx);
        self.detached_note(ctx);
        self.keep_open_stickers_on_desktop(ctx);
        self.stack_memos_for_main();
        self.finish_completed_stickers(ctx);
        self.global_dialogs(ctx);
        self.extra_windows(ctx);
        self.desktop_dialogs(ctx);
        self.settings_dialog(ctx);
        self.rescue_dialog(ctx);
        self.folder_frame(ctx.input(|i| i.time));
        self.check_alarms(ctx);
        self.tray_notice(ctx);
        self.message_window(ctx);
        let look = self.look();
        self.clipboard.clipboy_window(ctx, &|c: &egui::Context| {
            look.apply(c);
            look.palette().tone
        });
        // Last: every window has said where its parts are.
        self.tutorial_window(ctx);
        self.keep_prefs();
        // The program stays in the tray for days: old trash is emptied and
        // unused picture textures are released while it runs.
        let now = ctx.input(|i| i.time);
        if now - self.tidied >= 3600. {
            self.tidied = now;
            self.purge_expired_trash(Local::now().naive_local());
            // A backup a day (checked at start and every hour).
            self.backup_daily();
        }
        if now - self.textures_checked >= 10. {
            self.textures_checked = now;
            lists::release_textures(ctx);
            let before = now - lists::TEXTURE_KEEP;
            for n in self.data.notes.untracked_mut() {
                let docs = n.documents_mut();
                for tab in docs.flat_map(|d| d.tabs.iter_mut().chain(&mut d.trash)) {
                    for b in &mut tab.blocks {
                        if let composer::Block::Picture(p) = b {
                            p.release_texture(before);
                        }
                    }
                }
            }
        }
        self.apply_autostart();
        self.start_notice(ctx);
        self.autosave(ctx.input(|i| i.time), false);
        // Sleep until something is due: an alarm, an automatic lock, a
        // pending save, the next housekeeping. Input wakes the program anyway.
        ctx.request_repaint_after(self.next_wake(ctx.input(|i| i.time)));
    }
}
impl App {
    /// The program runs for days: what showed yesterday as today shows today.
    fn follow_midnight(&mut self) {
        let today = Local::now().date_naive();
        let old = std::mem::replace(&mut self.today, today);
        if old == today {
            return;
        }
        if self.day == old {
            self.day = today;
            if self.month == old.with_day(1).unwrap_or(old) {
                self.month = today.with_day(1).unwrap_or(today);
            }
        }
        if self.journal_date == old.to_string() {
            self.journal_date = today.to_string();
        }
        lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    /// How long the program may sleep when nothing is going on.
    fn next_wake(&self, now: f64) -> std::time::Duration {
        let mut wait = 30.0_f64;
        if self.saving.save_due() {
            wait = wait.min(2.);
        }
        if let Some(s) = self.saving.retry_in(now) {
            wait = wait.min(s);
        }
        if self.tray_notice.is_some() {
            wait = wait.min(1.);
        }
        if let Some(s) = self.next_alarm_in(Local::now().naive_local()) {
            wait = wait.min(s);
        }
        if let Some(s) = self.next_relock_in() {
            wait = wait.min(s);
        }
        wait = wait.min((self.tidied + 3600. - now).max(0.));
        std::time::Duration::from_secs_f64(wait.max(0.1))
    }
    /// Ends the program in order after a quit request. The first frame does
    /// the work and draws nothing, so every window closes with it; the next
    /// root frame then sees the close request and eframe leaves its event
    /// loop (`on_exit`, GL teardown), after which `main` ends the process.
    /// eframe judges the close request after the frame that carries it, so
    /// that frame (and one more) is left alone; a loop still here after that
    /// did not leave, and everything is saved by then, so the process is
    /// ended outright. `quit`'s watchdog covers the case of this never being
    /// reached at all.
    fn wrap_up(&mut self, ctx: &egui::Context, quit: &quit::Quit) {
        if !quit.begin_wrap_up() {
            if quit.later_pass() > 2 {
                quit.terminate();
            } else {
                ctx.request_repaint();
            }
            return;
        }
        // 1. The tray icon first, so it never outlives the program.
        self.tray = tray::Tray::default();
        // 2. Global shortcuts.
        if let Some(m) = self.hotkeys.take() {
            for h in self.registered.iter_mut().filter_map(Option::take) {
                let _ = m.unregister(h);
            }
        }
        // 3. The standing calendar's desktop mouse watch.
        self.release_standing();
        // 4. The clipboard history's two threads and its database.
        self.clipboard
            .shutdown(std::time::Duration::from_millis(1500));
        // 5. Settings and every changed memo; a new memo left blank goes.
        self.close_blank_drafts();
        self.keep_prefs();
        self.save_for_good(true);
        // 6. Close every window and leave the event loop.
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        ctx.request_repaint();
    }
    /// Shown once, the first time the main window is closed to the tray.
    fn tray_notice(&mut self, ctx: &egui::Context) {
        let Some(until) = self.tray_notice else {
            return;
        };
        if ctx.input(|i| i.time) > until || self.main_open {
            self.tray_notice = None;
            return;
        }
        let size = egui::vec2(380., 96.);
        let id = egui::ViewportId::from_hash_of("tray_notice");
        native_window::keep_in_corner(ctx, id, size);
        let builder = egui::ViewportBuilder::default()
            .with_title("OhMemoJang")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let mut close = false;
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            self.theme(ctx);
            win_style::shape(ctx, 1.);
            let tone = self.app_tone();
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(tone.bg)
                        .stroke(egui::Stroke::new(1.0_f32, tone.line))
                        .inner_margin(egui::Margin::symmetric(14, 10)),
                )
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new("OhMemoJang은 트레이에서 계속 실행돼요")
                            .strong()
                            .size(14.),
                    );
                    ui::hint(
                        ui,
                        "스티커 메모는 바탕화면에 남아요 · 트레이 아이콘 클릭: 열기 · 우클릭: 종료",
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        close = ui.button("확인").clicked();
                    });
                });
        });
        if close {
            self.tray_notice = None;
        }
    }
    fn main_window(&mut self, root: &egui::Context) {
        if !self.main_open {
            self.studio.main_focused = false;
            self.main_shown = None;
            return;
        }
        // Decided once: what changes here later is carried out on the window.
        let shown = *self.main_shown.get_or_insert_with(|| {
            let screen = native_window::work_screen(root);
            // Not larger than the screen it opens on.
            let room = screen.as_ref().map(|s| s.work.size() / s.scale);
            let fit = |w: f32, h: f32| room.map_or(egui::vec2(w, h), |r| r.min(egui::vec2(w, h)));
            // The first time it fills the screen, and is a little smaller in
            // the middle of it once it no longer does.
            let first = screen.map(|s| {
                let size = (egui::vec2(1440., 900.) * s.scale).min(s.work.size() * 0.86);
                let r = egui::Rect::from_center_size(s.work.center(), size);
                win_style::Placement {
                    normal: [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| v.round() as i32),
                    maximized: true,
                }
            });
            MainShown {
                size: fit(1440., 900.),
                min: fit(980., 640.),
                place: self.prefs.main_place.or(first),
                placed: false,
            }
        });
        let builder = egui::ViewportBuilder::default()
            .with_title("OhMemoJang")
            .with_inner_size(shown.size)
            .with_min_inner_size(shown.min)
            .with_decorations(false)
            .with_maximized(shown.place.is_none_or(|p| p.maximized))
            .with_icon(app_icon::window());
        root.show_viewport_immediate(main_viewport(), builder, |ctx, _| {
            if let Some(hwnd) = crate::win_style::hwnd(ctx) {
                if !shown.placed {
                    if let Some(place) = shown.place {
                        crate::win_style::set_placement(hwnd, place);
                    }
                    if let Some(s) = &mut self.main_shown {
                        s.placed = true;
                    }
                } else if !system::left_button_down() {
                    let now = crate::win_style::placement(hwnd);
                    self.prefs.main_place = now.or(self.prefs.main_place);
                }
            }
            crate::win_style::shape(ctx, 1.);
            crate::win_style::resize_edges(ctx, 6.);
            chrome::note_host(ctx);
            self.theme(ctx);
            self.drag_input(ctx);
            self.request_main_memo_stack(ctx);
            let close = std::mem::take(&mut self.main_close);
            if close || ctx.input(|i| i.viewport().close_requested()) {
                if self.tray.active() && !self.tray.shown() {
                    // Without its icon the program could not be opened again.
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                } else if self.tray.active() {
                    // Down to the tray; the program and its stickers keep running.
                    self.main_open = false;
                    if !self.prefs.tray_hint_done {
                        self.prefs.tray_hint_done = true;
                        self.tray_notice = Some(ctx.input(|i| i.time) + 12.);
                    }
                    self.save_soon();
                } else {
                    root.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
            }
            // Minimized, it shows nothing: its pages are not laid out again
            // each time the mouse moves over a sticker (every window's frame
            // runs together). Restored, it is drawn and painted at once.
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                egui::CentralPanel::default().show(ctx, |_| {});
                return;
            }
            if self.saving.problem.is_some() {
                let fill = self.app_tone().bg;
                self.window_bar(ctx);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(fill))
                    .show(ctx, |ui| self.problem_page(ui));
                return;
            }
            // Pointer moves inside a sticker in front of it: like a quiet
            // sticker, it keeps its last picture for a moment.
            let now = ctx.input(|i| i.time);
            let changes = lists::CHANGES.load(std::sync::atomic::Ordering::Relaxed);
            if studio::may_rest(self.main_quiet(ctx, changes, now)) {
                ui::keep_picture(ctx);
                root.request_repaint_after(std::time::Duration::from_secs_f64(
                    studio::REST_MAX + 0.05,
                ));
                return;
            }
            self.studio.main_drawn = Some((now, changes));
            self.note_solid(ctx);
            // The menu marker lasts until its owner consumes it. A menu that
            // closed on a previous frame must not suppress edge input forever.
            crate::float::was_open_in(ctx);
            self.main_shortcuts(ctx);
            self.main_ui(ctx);
            self.picker_window(ctx);
            self.scope_dialog(ctx);
            self.studio.edge.block_main_input(ctx, self.settings);
        });
    }
    fn main_shortcuts(&mut self, ctx: &egui::Context) {
        if self.desktop.purge_target.is_some() || !self.content_purge.is_empty() {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.extra.picker = None;
            self.link_source = None;
        }
        use keys::{consume, Action};
        if ctx.input_mut(|i| consume(i, Action::CloseStickers)) {
            for w in self.studio.windows.values_mut() {
                w.open = false;
            }
        }
        if ctx.input_mut(|i| consume(i, Action::Project)) {
            self.desktop.project_popup = true;
        }
        // The list of all memos has a replacement of its own; elsewhere in
        // this window the keys for replacing search as well.
        let list = self.page == 4 && !self.settings;
        let find =
            ctx.input_mut(|i| consume(i, Action::Find) | (!list && consume(i, Action::Replace)));
        if find {
            self.search_shortcut();
        }
        if ctx.input_mut(|i| consume(i, Action::Topmost)) {
            let i = self.catalog.selected.unwrap_or(self.active);
            self.data.notes[i].topmost = !self.data.notes[i].topmost;
        }
    }
    /// Ctrl+F in the main window, whatever page is open: the cursor goes to
    /// the search box of the sidebar, which is opened (and widened from its
    /// icon-only width) when needed.
    fn search_shortcut(&mut self) {
        self.settings = false;
        self.sidebar = true;
        if self.sidebar_width < prefs::SIDEBAR_LABELS + prefs::SIDEBAR_PADDING {
            self.sidebar_width = prefs::SIDEBAR_START;
        }
        self.focus_search = true;
    }
    /// A page chosen in the menu. It also leaves the settings, even when it
    /// is the page that was open behind them.
    fn open_page(&mut self, page: usize) {
        if self.page != page {
            self.catalog.selection.clear();
            self.catalog.selection_ui = false;
            #[cfg(not(feature = "catalog-revamp"))]
            if page == 4 {
                self.catalog.tab = crate::catalog::PROJECT_TAB;
            }
            self.content_selection.clear();
            self.content_purge.clear();
            self.desktop.trash_selection.clear();
            self.desktop.trash_selected_groups.clear();
        }
        self.page = page;
        self.settings = false;
    }

    fn reset_workspace_interactions(&mut self) {
        self.clear_catalog_transients();
        self.clear_trash_listing();
        self.content_selection.clear();
        self.content_purge.clear();
        self.desktop.trash_selection.clear();
        self.desktop.trash_selected_groups.clear();
        self.desktop.purge_target = None;
        self.desktop.purge_save = None;
    }
    /// The top of the main window: where one is and what can be done there,
    /// the place to move the window by, and its buttons.
    fn window_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("window_bar")
            .exact_height(chrome::BAR)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(self.app_tone().bg))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                chrome::drag_area(ui, rect, true);
                let (close, left) = chrome::main_buttons(ui, rect.right_top());
                self.main_close |= close;
                if self.saving.problem.is_some() {
                    return;
                }
                let bar = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 28., rect.top() + 4.),
                    egui::pos2(left - 12., rect.bottom()),
                );
                let mut ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("page_bar")
                        .max_rect(bar)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                self.page_bar(&mut ui);
            });
    }
    fn main_ui(&mut self, ctx: &egui::Context) {
        let tone = self.app_tone();
        if self.sidebar {
            let left = ctx.screen_rect().left();
            let edge = left + self.sidebar_width;
            // Only a free edge can be grabbed: not under a popup, menu or
            // tip, and not while a card or sticker is being dragged.
            let free = |pos: egui::Pos2| {
                ctx.dragged_id().is_none()
                    && ctx
                        .layer_id_at(pos)
                        .is_none_or(|l| l.order == egui::Order::Background)
            };
            let (events, focused) = ctx.input(|i| (i.events.clone(), i.focused));
            if let Some(width) = sidebar_edge_step(
                &mut self.sidebar_drag,
                self.sidebar_width,
                left,
                &events,
                focused,
                free,
            ) {
                self.sidebar_width = width.0;
                if width.1 {
                    self.prefs.sidebar_width = width.0;
                }
            }
            // `free` reads the context: never inside `ctx.input` (its lock
            // is held there, and taking it again hangs the program).
            let hover = ctx.input(|i| i.pointer.hover_pos());
            if self.sidebar_drag.is_some()
                || hover.is_some_and(|p| (p.x - edge).abs() <= 6. && free(p))
            {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            egui::SidePanel::left("sidebar")
                .exact_width(self.sidebar_width)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(tone.sidebar)
                        .inner_margin(egui::Margin {
                            left: 12,
                            right: 12,
                            top: 14,
                            bottom: 12,
                        }),
                )
                .show(ctx, |ui| self.sidebar_ui(ui));
        }
        self.window_bar(ctx);
        // Choosing another page (or search result) leaves the settings.
        if self.settings && self.page != self.settings_from {
            self.settings = false;
        }
        self.settings_from = self.page;
        if self.split && self.page == 0 && !self.settings {
            // Side by side needs room for two panes; each layout keeps its own width.
            let available = ctx.available_rect();
            // The list keeps room for its buttons, 40 are margins.
            let max_width = (available.width() - 300.).max(380.);
            let fits = max_width - 40. >= views::SIDE_BY_SIDE;
            let side = usize::from(self.prefs.cal_side_work && fits);
            let id = egui::Id::new(if side == 1 { "split_side" } else { "split" });
            let width = self.prefs.main_widths.work_calendar[side].clamp(380., max_width);
            // SidePanel remembers the last layout even when the window gets
            // narrower. Seed it from the saved user width, clamped for this frame.
            if egui::containers::panel::PanelState::load(ctx, id)
                .is_none_or(|state| (state.size().x - width).abs() >= 0.5)
            {
                let mut rect = available;
                rect.min.x = rect.right() - width;
                ctx.data_mut(|data| {
                    data.insert_persisted(id, egui::containers::panel::PanelState { rect })
                });
            }
            let panel = egui::SidePanel::right(id)
                .default_width(width)
                .min_width(380.)
                .max_width(max_width)
                .resizable(true)
                .show_separator_line(true)
                .frame(egui::Frame::NONE.fill(tone.bg).inner_margin(egui::Margin {
                    left: 20,
                    right: 20,
                    top: 8,
                    bottom: 8,
                }))
                .show(ctx, |ui| self.calendar_main(ui, true));
            if ctx.is_being_dragged(id.with("__resize")) {
                self.prefs.main_widths.work_calendar[side] =
                    panel.response.rect.width().clamp(380., max_width);
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tone.bg).inner_margin(egui::Margin {
                left: 28,
                right: 24,
                top: 8,
                bottom: 12,
            }))
            .show(ctx, |ui| {
                self.save_banner(ui);
                if self.settings {
                    self.ppt_settings(ui);
                } else if self.page == 4 || (self.page == 0 && !self.split) {
                    if self.page == 4 {
                        self.catalog_ui(ui);
                    } else {
                        self.agenda(ui, 0);
                    }
                } else if self.page == 5 {
                    self.calendar_main(ui, false);
                } else if self.page == 7 {
                    self.clipboard.ui(ui);
                    // The page the tutorial lights.
                    tutorial::mark(
                        ui.ctx(),
                        tutorial::Spot::Clipboard,
                        ui.min_rect().intersect(ui.clip_rect()),
                    );
                } else if matches!(self.page, 2 | 3) {
                    self.agenda_preview(ui);
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(("page_scroll", self.page))
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 10.).max(200.));
                            match self.page {
                                1 => self.wiki(ui),
                                0 | 2 | 3 => self.agenda(ui, self.page),
                                6 => self.utilities(ui),
                                _ => {}
                            }
                        });
                }
            });
    }
    /// The page's title and what goes with it on the left, what is always at
    /// hand on the right.
    fn page_bar(&mut self, ui: &mut egui::Ui) {
        let searching = self.extra.search_mode && self.page == 0;
        let title = if self.settings {
            "설정"
        } else if searching {
            "검색 결과"
        } else {
            page_name(self.page)
        };
        if !self.sidebar && icons::icon_button(ui, icons::Icon::Sidebar, "메뉴 열기").clicked()
        {
            self.sidebar = true;
        }
        let ink = ui::t(ui).ink;
        ui.label(RichText::new(title).size(20.).strong().color(ink));
        if matches!(self.page, 2 | 3) && !self.settings {
            ui.add_space(8.);
            let mut next = usize::from(self.page == 3);
            if ui::segmented(ui, &mut next, &["오늘", "다음"]) {
                self.open_page(2 + next);
            }
        }
        if self.extra.search_mode && !self.settings {
            self.search_chips(ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if self.settings {
                if icons::icon_button(ui, icons::Icon::Close, "설정 닫기").clicked() {
                    self.settings = false;
                }
                return;
            }
            let detach = icons::icon_button(ui, icons::Icon::Detach, "캘린더를 따로 띄우기");
            tutorial::mark(ui.ctx(), tutorial::Spot::Detach, detach.rect);
            if detach.clicked() {
                self.show_calendar();
            }
            let tip = format!("새 스티커 · {}", self.shortcut_label(2));
            if icons::icon_button(ui, icons::Icon::StickyPlus, &tip).clicked() {
                self.new_sticker();
            }
            if self.page == 0 {
                let label = if self.split {
                    "캘린더 닫고 메모를 크게 보기"
                } else {
                    "캘린더 함께 보기"
                };
                if icons::toggle_icon(ui, icons::Icon::Calendar, label, self.split).clicked() {
                    self.split = !self.split;
                }
            }
        });
    }
    /// What is searched for; a click takes a condition away.
    fn search_chips(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.);
        let mut chip = |text: &str| {
            ui::pill(ui, true, &format!("{text}  ✕"))
                .on_hover_text("누르면 이 조건을 빼요")
                .clicked()
        };
        let x = &mut self.extra;
        if !self.search.is_empty() && chip(&format!("‘{}’", shorten(&self.search, 12))) {
            self.search.clear();
        }
        for (on, name) in [
            (&mut x.search_created, "작성 기간"),
            (&mut x.search_scheduled, "일정 기간"),
            (&mut x.image, "그림 있음"),
            (&mut x.table, "표 있음"),
            (&mut x.link, "링크 있음"),
            (&mut x.include_hidden, "숨긴 프로젝트도"),
        ] {
            if *on && chip(name) {
                *on = false;
            }
        }
        if let Some(p) = x.search_project {
            let name = refinements::project_label(Some(p), &self.data.projects);
            if chip(&format!("# {name}")) {
                x.search_project = None;
            }
        }
        if self.search.is_empty() && !x.search_conditions() {
            self.end_search();
        }
    }
    /// Shows the memos found, whatever page is open. All of them: neither
    /// the project chosen in the menu nor the page's days narrow it.
    fn show_search(&mut self) {
        self.settings = false;
        if !self.extra.search_mode {
            self.search_from = Some(self.page);
        }
        self.extra.search_mode = true;
        self.project_filter = None;
        self.page = 0;
    }
    /// Back to the page the search began on.
    fn end_search(&mut self) {
        self.search.clear();
        self.extra.search_mode = false;
        self.extra.clear_search_conditions();
        if let Some(page) = self.search_from.take() {
            self.page = page;
        }
    }
    /// The search box was typed into.
    fn search_typed(&mut self) {
        if self.search.is_empty() && !self.extra.search_conditions() {
            self.end_search();
        } else {
            self.show_search();
        }
    }
    /// Shows the memos of a project in the to-do lists (again: all).
    fn choose_project(&mut self, p: usize) {
        self.settings = false;
        self.project_filter = (self.project_filter != Some(p)).then_some(p);
        if self.extra.search_mode {
            self.search_from = None;
            self.end_search();
        }
        if !matches!(self.page, 0 | 2 | 3) {
            self.page = 0;
        }
    }
    fn compact_sidebar(&mut self, ui: &mut egui::Ui) {
        let id = egui::Id::new("sidebar_app_icon");
        let texture = ui
            .ctx()
            .data_mut(|d| d.get_temp::<egui::TextureHandle>(id))
            .unwrap_or_else(|| {
                let icon = app_icon::window();
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                );
                let tex =
                    ui.ctx()
                        .load_texture("sidebar_app_icon", image, egui::TextureOptions::LINEAR);
                ui.ctx().data_mut(|d| d.insert_temp(id, tex.clone()));
                tex
            });
        ui.vertical_centered(|ui| {
            ui.image((texture.id(), Vec2::splat(COMPACT_ICON + 8.)));
            ui.add_space(12.);
            ui.spacing_mut().interact_size = Vec2::splat(COMPACT_ICON);
            let search = ui.menu_button("   ", |ui| {
                let r = ui::search_field(ui, &mut self.search, "compact_search", "검색", 220.);
                if r.changed() {
                    self.search_typed();
                }
            });
            icons::paint_icon(
                ui.painter(),
                search.response.rect.shrink(COMPACT_ICON * 0.2),
                icons::Icon::Search,
                ui::t(ui).ink,
            );
            search.response.on_hover_text("검색");
            if icons::icon_button_sized(ui, icons::Icon::PlusCircle, "빠른 메모", COMPACT_ICON)
                .clicked()
            {
                self.new_sticker();
            }
            for (page, name, icon) in PAGES {
                if !self.prefs.hidden_pages.contains(&page)
                    && icons::toggle_icon_sized(
                        ui,
                        icon,
                        name,
                        page_shown(page, self.page) && !self.settings,
                        COMPACT_ICON,
                    )
                    .clicked()
                {
                    self.open_page(page);
                }
            }
            ui.add_space(6.);
            self.compact_projects(ui);
            ui.add_space(6.);
            if icons::toggle_icon_sized(
                ui,
                icons::Icon::Settings,
                "설정",
                self.settings,
                COMPACT_ICON,
            )
            .clicked()
            {
                self.settings = !self.settings;
            }
        });
    }
    /// The narrow sidebar has no room for the project list: a ▶ button opens
    /// a popup to choose the project instead.
    fn compact_projects(&mut self, ui: &mut egui::Ui) {
        let active = self.project_filter.is_some();
        let button = ui.menu_button("   ", |ui| {
            ui.set_min_width(180.);
            let mut any = false;
            let mut chosen = None;
            for (i, p) in self.data.projects.iter().enumerate() {
                if self.extra.hidden_projects.contains(&i)
                    || self.extra.deleted_projects.contains(&i)
                {
                    continue;
                }
                any = true;
                let selected = self.project_filter == Some(i);
                if tutorial::marked(
                    studio::project_button(ui, p, selected),
                    tutorial::Spot::Projects,
                )
                .clicked()
                {
                    chosen = Some(i);
                    ui.close_menu();
                }
            }
            if let Some(p) = chosen {
                self.choose_project(p);
            }
            if !any {
                ui::hint(ui, "메모에서 프로젝트를 만들면 여기에 나와요");
            }
            ui.separator();
            if ui.button("프로젝트 수첩").clicked() {
                self.open_project_dock();
                ui.close_menu();
            }
            if ui.button("프로젝트 관리").clicked() {
                self.extra.project_manager = true;
                ui.close_menu();
            }
        });
        let rect = button.response.rect.shrink(COMPACT_ICON * 0.28);
        let ink = if active {
            ui::t(ui).ink
        } else {
            ui::t(ui).muted
        };
        let (a, b, c) = (
            rect.left_top(),
            rect.left_bottom(),
            egui::pos2(rect.right(), rect.center().y),
        );
        ui.painter().add(egui::Shape::convex_polygon(
            vec![a, b, c],
            ink,
            egui::Stroke::NONE,
        ));
        button.response.on_hover_text("프로젝트");
    }
    fn sidebar_ui(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < prefs::SIDEBAR_LABELS {
            self.compact_sidebar(ui);
            return;
        }
        // The window can be moved here as well.
        let top = egui::Rect::from_min_size(
            ui.clip_rect().min,
            Vec2::new(ui.clip_rect().width() - 8., chrome::BAR),
        );
        chrome::drag_area(ui, top, true);
        // The original brand banner is present in every light theme.
        ui::banner(ui, ui.available_width().max(16.));
        ui.add_space(10.);
        ui.horizontal(|ui| {
            let width = ui.available_width() - 28. - ui.spacing().item_spacing.x;
            if std::mem::take(&mut self.focus_search) {
                ui.memory_mut(|m| {
                    m.request_focus(egui::Id::new(("search_field", "global_search")))
                });
            }
            let r = ui::search_field(ui, &mut self.search, "global_search", "검색", width);
            if r.changed() {
                self.search_typed();
            }
            if icons::toggle_icon(
                ui,
                icons::Icon::Filter,
                "상세 검색",
                self.extra.search_options,
            )
            .clicked()
            {
                self.extra.search_options = !self.extra.search_options;
            }
        });
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 28. - ui.spacing().item_spacing.x).max(16.);
            let quick = ui
                .allocate_ui(Vec2::new(width, 30.), |ui| {
                    studio::nav_button(ui, "빠른 메모", false, icons::Icon::PlusCircle, None, true)
                })
                .inner;
            if quick.on_hover_text("새 스티커 메모").clicked() {
                self.new_sticker();
            }
            if icons::icon_button(ui, icons::Icon::Sidebar, "메뉴 접기").clicked() {
                self.sidebar = false;
            }
        });
        ui.add_space(6.);
        let today = Local::now().date_naive();
        let mut cache = std::mem::take(&mut self.lists);
        let key = lists::key((today, self.data.notes.len()));
        let today_count = *cache.get("today_count", key, || {
            self.data
                .notes
                .iter()
                .enumerate()
                .filter(|(i, n)| self.visible(*i) && n.occurs(today) && !n.done_on(Some(today)))
                .count()
        });
        self.lists = cache;
        for (page, name, icon) in PAGES {
            if self.prefs.hidden_pages.contains(&page) {
                continue;
            }
            let badge = (page == 2 && today_count > 0).then(|| today_count.to_string());
            let r = studio::nav_button(
                ui,
                name,
                page_shown(page, self.page) && !self.settings,
                icon,
                badge,
                false,
            );
            if page == 6 {
                tutorial::mark(ui.ctx(), tutorial::Spot::NavUtilities, r.rect);
            }
            if page == 7 {
                tutorial::mark(ui.ctx(), tutorial::Spot::NavClipboard, r.rect);
            }
            if r.clicked() {
                self.open_page(page);
            }
        }
        ui.add_space(18.);
        ui.horizontal(|ui| {
            ui.add_space(8.);
            ui::caption(ui, "프로젝트");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::small_icon(ui, icons::Icon::Settings, "프로젝트 관리").clicked() {
                    self.extra.project_manager = true;
                }
                if icons::small_icon(ui, icons::Icon::Detach, "프로젝트 수첩 (따로 띄우기)")
                    .clicked()
                {
                    self.open_project_dock();
                }
            });
        });
        ui.add_space(2.);
        // egui keeps a scroll area at least 64 points high unless told
        // otherwise; in a short window that put the list under "설정".
        egui::ScrollArea::vertical()
            .id_salt("sidebar_projects")
            .max_height((ui.available_height() - 48.).max(0.))
            .min_scrolled_height(0.)
            .show(ui, |ui| {
                let mut any = false;
                let mut chosen = None;
                let mut noted = None;
                for (i, p) in self.data.projects.iter().enumerate() {
                    if self.extra.hidden_projects.contains(&i)
                        || self.extra.deleted_projects.contains(&i)
                    {
                        continue;
                    }
                    any = true;
                    let selected = self.project_filter == Some(i);
                    let r = tutorial::marked(
                        studio::project_button(ui, p, selected),
                        tutorial::Spot::Projects,
                    );
                    if r.clicked() {
                        chosen = Some(i);
                    }
                    float::context_menu(&r, 180., |ui| {
                        if let Some(show) = self.project_dock_item(ui, i) {
                            noted = Some((i, show));
                        }
                    });
                }
                if let Some(p) = chosen {
                    self.choose_project(p);
                }
                if let Some((p, show)) = noted {
                    self.put_in_project_dock(p, show);
                }
                if !any {
                    ui.horizontal(|ui| {
                        ui.add_space(8.);
                        ui::hint(ui, "메모에서 프로젝트를 만들면 여기에 나와요");
                    });
                }
            });
        // Reserve a fixed footer against the visible panel, even when the
        // project list consumes all available height.
        let clip = ui.clip_rect();
        let settings_rect = egui::Rect::from_min_size(
            egui::pos2(clip.left() + 12., clip.bottom() - 48.),
            Vec2::new((clip.width() - 24.).max(0.), 36.),
        );
        let mut footer = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("sidebar_settings_footer")
                .max_rect(settings_rect),
        );
        footer.set_clip_rect(clip);
        if studio::nav_button(
            &mut footer,
            "설정",
            self.settings,
            icons::Icon::Settings,
            None,
            false,
        )
        .clicked()
        {
            self.settings = !self.settings;
        }
    }
    /// Dialogs that belong to the application rather than to one window.
    fn global_dialogs(&mut self, ctx: &egui::Context) {
        let mut open = self.studio.help;
        ui::dialog(
            ctx,
            "help",
            "도움말",
            [420., 380.],
            false,
            &mut open,
            |ui| {
                ui.label(RichText::new("OhMemoJang 사용법").size(16.).strong());
                ui.add_space(8.);
                for line in [
                    "메모 제목을 누르면 편집창이 열려요.",
                    "메모를 달력 날짜로 끌면 일정이 지정돼요.",
                    "스티커를 우클릭하면 바탕화면 정렬 메뉴가 나와요.",
                    "접기: 스티커 → 제목 한 줄 → 색상 상자 · 상자를 누르면 복원",
                    "이미지와 표는 클립보드에서 본문에 붙여 넣어요.",
                ] {
                    ui.label(format!("·  {line}"));
                }
                ui.add_space(10.);
                ui::divider(ui);
                ui.add_space(10.);
                for (i, name) in ["빠른 메모", "분리 캘린더", "새 스티커", "클립보이"]
                    .iter()
                    .enumerate()
                {
                    ui::field(ui, name, |ui| {
                        ui.monospace(self.shortcut_label(i));
                    });
                }
            },
        );
        self.studio.help = open;
    }
}
impl App {
    /// Keep Windows' start-up entry in step with the setting. At start-up an
    /// enabled entry is rewritten so it follows the program if it moved.
    fn apply_autostart(&mut self) {
        let want = self.desktop.autostart;
        if self.autostart_applied == Some(want) {
            return;
        }
        if self.autostart_applied.is_none() && !want {
            self.autostart_applied = Some(false);
            return;
        }
        match system::set_autostart(want) {
            Ok(()) => self.autostart_applied = Some(want),
            Err(e) => {
                self.toast = e;
                self.desktop.autostart = !want;
                self.autostart_applied = Some(!want);
            }
        }
    }
    /// Started by Windows: a notification says the program is in the tray
    /// (a few seconds in, so Windows does not drop it as the first one).
    fn start_notice(&mut self, ctx: &egui::Context) {
        let Some(due) = self.start_notice_at else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if now < due {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
            return;
        }
        self.start_notice_at = None;
        let _ = toast::notice(
            "OhMemoJang이 시작되었어요",
            "트레이의 OhMemoJang 아이콘을 누르면 메인 창이 열려요",
        );
    }
    fn restore_main_widths(&mut self) {
        let widths = &self.prefs.main_widths;
        self.catalog.preview_width = widths.memo_preview;
        self.catalog.project_preview_width = widths.project_preview;
        self.catalog.column_widths = widths.memo_columns;
        self.extra.wiki_left_width = widths.wiki_tree;
        self.extra.wiki_detail_width = widths.wiki_detail;
        self.catalog.panes = widths.catalog.sanitized();
    }

    /// Save changed settings, and leave a page whose menu was hidden.
    fn keep_prefs(&mut self) {
        let widths = &mut self.prefs.main_widths;
        widths.memo_preview = self.catalog.preview_width;
        widths.project_preview = self.catalog.project_preview_width;
        widths.memo_columns = self.catalog.column_widths;
        widths.wiki_tree = self.extra.wiki_left_width;
        widths.wiki_detail = self.extra.wiki_detail_width;
        widths.catalog = self.catalog.panes;
        self.prefs.cal_theme = self.cal.theme;
        let shown = |p: usize| !self.prefs.hidden_pages.contains(&p);
        if !PAGES
            .iter()
            .any(|p| page_shown(p.0, self.page) && shown(p.0))
        {
            self.page = 0;
        }
        if self.prefs != self.prefs_saved {
            // A new data folder gets a full save right away.
            if self.prefs_saved.data_path != self.prefs.data_path {
                self.autosave(0., true);
                if self.prefs_saved.data_path != self.prefs.data_path {
                    self.reset_workspace_interactions();
                }
            }
            // Not for every step of a divider that is being dragged, and not
            // over and over when the file cannot be written.
            let later = system::left_button_down() && !quit::QUIT.requested()
                || self.prefs_failed.is_some_and(|t| t.elapsed().as_secs() < 5);
            if !later {
                self.prefs_failed = None;
                if self.prefs.save() {
                    self.prefs_saved = self.prefs.clone();
                } else {
                    self.prefs_failed = Some(std::time::Instant::now());
                }
            }
        }
    }
}
/// The main window as it was opened.
#[derive(Clone, Copy)]
struct MainShown {
    size: Vec2,
    min: Vec2,
    /// Where it was the last time, and whether it was put there again.
    place: Option<win_style::Placement>,
    placed: bool,
}

/// Navigation pages: (page index, label, icon) in display order. Page 3 is
/// the other half of 할 일: what is due after today.
pub const PAGES: [(usize, &str, icons::Icon); 7] = [
    (0, "내 작업실", icons::Icon::Home),
    (2, "할 일", icons::Icon::Today),
    (5, "캘린더", icons::Icon::Calendar),
    (4, "전체 메모", icons::Icon::Notes),
    (1, "위키", icons::Icon::Book),
    (6, "모아보기", icons::Icon::Grid),
    (7, "클립보드", icons::Icon::Copy),
];
/// The menu entry `entry` stands for the open page.
fn page_shown(entry: usize, open: usize) -> bool {
    entry == open || (entry == 2 && open == 3)
}
fn page_name(page: usize) -> &'static str {
    PAGES
        .iter()
        .find(|p| page_shown(p.0, page))
        .map_or("OhMemoJang", |p| p.1)
}
fn shorten(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() > n {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    } else {
        s
    }
}
/// One frame of dragging the sidebar's right edge. `drag` holds the width
/// from before the drag. Returns the new width and whether to save it.
///
/// A drag whose release never arrives (another window took the mouse or the
/// focus, the pointer was lost) puts the width back instead of leaving the
/// edge stuck to the pointer, where the next click anywhere would fold the
/// menu down to its narrowest.
fn sidebar_edge_step(
    drag: &mut Option<f32>,
    width: f32,
    left: f32,
    events: &[egui::Event],
    focused: bool,
    free: impl Fn(egui::Pos2) -> bool,
) -> Option<(f32, bool)> {
    let edge = left + width;
    let mut out = None;
    for event in events {
        match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            } if drag.is_none() && (pos.x - edge).abs() <= 6. && free(*pos) => *drag = Some(width),
            egui::Event::PointerMoved(pos) if drag.is_some() => {
                out = Some((prefs::sidebar_fits(pos.x - left), false))
            }
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                ..
            } if drag.is_some() => {
                *drag = None;
                out = Some((prefs::sidebar_fits(pos.x - left), true));
            }
            egui::Event::PointerGone | egui::Event::WindowFocused(false) => {
                if let Some(from) = drag.take() {
                    out = Some((from, false));
                }
            }
            _ => {}
        }
    }
    if !focused {
        if let Some(from) = drag.take() {
            out = Some((from, false));
        }
    }
    out
}
fn main() -> eframe::Result {
    // Started by another copy to record a shortcut (settings › 단축키).
    if let Some(parent) = keys::recorder_parent() {
        keys::run_recorder(parent);
        return Ok(());
    }
    system::log_crashes();
    system::file_log_init();
    let by_windows = std::env::args().any(|x| x == "--tray");
    // A second launch only brings the running copy's main window back.
    if !tray::single_instance() {
        if by_windows {
            system::log_line("start.log", "Windows 시작: 이미 실행 중");
        }
        return Ok(());
    }
    if by_windows {
        // Shows whether Windows started the program at sign-in at all.
        system::log_line("start.log", "Windows 시작: 트레이로 실행");
    }
    toast::set_process_identity();
    system::migrate_old_data_dirs();
    // The root window is an invisible, never-minimized host. Every visible
    // window (main, calendar, stickers, dialogs) is an independent child, so
    // minimizing the main window leaves stickers alive on the desktop.
    let result = eframe::run_native(
        "OhMemoJang",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("OhMemoJang")
                .with_inner_size([1., 1.])
                .with_position([0., 0.])
                .with_decorations(false)
                .with_resizable(false)
                .with_transparent(true)
                .with_active(false)
                .with_taskbar(false)
                .with_icon(app_icon::window()),
            vsync: false,
            ..Default::default()
        },
        Box::new(|cc| match App::new(cc) {
            Ok(app) => Ok(Box::new(app)),
            Err(message) => {
                rfd::MessageDialog::new()
                    .set_title("OhMemoJang")
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(&message)
                    .show();
                Err(message.into())
            }
        }),
    );
    if let Err(e) = &result {
        system::log_line("crash.log", &format!("창을 만들지 못함: {e}"));
    }
    // After a quit everything is saved and every window is gone: end the
    // process now instead of waiting for it to be taken down piece by piece.
    if quit::QUIT.requested() {
        quit::QUIT.terminate();
    }
    result
}

#[cfg(test)]
mod workspace_layout_tests {
    use super::*;

    #[test]
    fn themes_keep_workspace_controls_in_the_same_places() {
        let pages: &[(usize, bool, &[&str])] = &[
            (2, false, &["+ 새 일정", "할 일", "다음", "미리보기"]),
            (3, false, &["+ 새 일정", "할 일", "미리보기"]),
            (
                4,
                false,
                &["목록", "관계 보드", "프로젝트 구조", "미리보기"],
            ),
            (1, false, &["영역 1", "영역 2"]),
            (5, false, &["오늘", "작성일", "화", "+ 스티커"]),
            (6, false, &["업무일지", "즐겨찾기", "휴지통", "날짜별"]),
            (0, true, &["일반", "백업", "Windows 시작 시 자동 실행"]),
        ];
        for width in [980., 1440.] {
            let mut reference = Vec::new();
            for (dark, brighter, light) in [
                (false, false, 0),
                (false, false, 1),
                (false, false, 2),
                (true, false, 0),
                (true, true, 2),
            ] {
                let mut app = App::sample(Local::now().date_naive());
                app.dark = dark;
                app.dark_brighter = brighter;
                app.light_theme = light;
                app.sidebar = true;
                let ctx = egui::Context::default();
                let mut positions = Vec::new();
                for &(page, settings, labels) in pages {
                    app.page = page;
                    app.settings = settings;
                    app.settings_from = page;
                    let mut input = egui::RawInput {
                        viewport_id: main_viewport(),
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, 900.),
                        )),
                        ..Default::default()
                    };
                    input.viewports.entry(main_viewport()).or_default();
                    let draw = |ctx: &egui::Context| {
                        app.theme(ctx);
                        app.main_ui(ctx);
                    };
                    let output = ctx.run(input, draw);
                    for &label in labels.iter().chain([&"빠른 메모"]) {
                        let pos = output
                            .shapes
                            .iter()
                            .find_map(|s| match &s.shape {
                                egui::Shape::Text(t) if t.galley.job.text == label => Some(t.pos),
                                _ => None,
                            })
                            .unwrap_or_else(|| panic!("missing {label} on page {page} at {width}"));
                        positions.push((label, pos));
                    }
                }
                if reference.is_empty() {
                    reference = positions;
                } else {
                    assert_eq!(
                        positions, reference,
                        "width={width}, light={light}, dark={dark}, brighter={brighter}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod sidebar_edge_tests {
    use super::*;

    /// The sidebar starts as narrow as its labels allow: every menu label is
    /// drawn as text (not the icon-only sidebar) and ends inside the padding.
    #[test]
    fn the_sidebar_starts_narrow_with_every_label_whole() {
        let mut app = App::sample(Local::now().date_naive());
        assert_eq!(app.sidebar_width, prefs::SIDEBAR_START);
        let ctx = egui::Context::default();
        if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/malgun.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("korean".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(0, "korean".into());
            ctx.set_fonts(fonts);
        }
        let draw = |app: &mut App| {
            let mut input = egui::RawInput {
                viewport_id: main_viewport(),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1200., 900.),
                )),
                ..Default::default()
            };
            input.viewports.entry(main_viewport()).or_default();
            ctx.run(input, |ctx| {
                app.theme(ctx);
                app.main_ui(ctx);
            })
        };
        draw(&mut app);
        let output = draw(&mut app);
        let edge = prefs::SIDEBAR_START - prefs::SIDEBAR_PADDING / 2.;
        for label in PAGES
            .iter()
            .map(|&(_, name, _)| name)
            .chain(["빠른 메모", "설정"])
        {
            let rect = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("‘{label}’ is drawn as text"));
            assert!(
                rect.right() <= edge + 0.5,
                "‘{label}’ ends at {} past {edge}",
                rect.right()
            );
        }
    }

    /// At the smallest window the program allows (980×640) the sidebar's
    /// project list ends above "설정": no project name is drawn under it.
    #[test]
    fn the_project_list_stays_above_settings_in_the_smallest_window() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/malgun.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("korean".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(0, "korean".into());
            ctx.set_fonts(fonts);
        }
        let draw = |app: &mut App| {
            let mut input = egui::RawInput {
                viewport_id: main_viewport(),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(980., 640.),
                )),
                ..Default::default()
            };
            input.viewports.entry(main_viewport()).or_default();
            ctx.run(input, |ctx| {
                app.theme(ctx);
                app.main_ui(ctx);
            })
        };
        draw(&mut app);
        let output = draw(&mut app);
        // The visible part of each sidebar text with this label.
        let seen = |label: &str| -> Vec<egui::Rect> {
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t)
                        if t.galley.job.text == label
                            && t.visual_bounding_rect().left() < app.sidebar_width =>
                    {
                        Some(s.clip_rect.intersect(t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .filter(|r| r.is_positive())
                .collect()
        };
        let settings = seen("설정");
        assert_eq!(settings.len(), 1, "‘설정’ once in the sidebar");
        let settings = settings[0];
        assert!(!app.data.projects.is_empty());
        for name in &app.data.projects {
            for r in seen(name) {
                assert!(
                    r.bottom() <= settings.top(),
                    "‘{name}’ shows at {r:?}, under ‘설정’ at {settings:?}"
                );
            }
        }
    }

    #[test]
    fn workspace_widths_restore_after_a_fresh_context() {
        let today = Local::now().date_naive();
        let mut app = App::sample(today);
        app.sidebar = false;
        app.split = true;
        app.prefs.cal_side_work = true;
        let ctx = egui::Context::default();
        let id = egui::Id::new("split_side");
        let panel = |ctx: &egui::Context| {
            egui::containers::panel::PanelState::load(ctx, id)
                .unwrap()
                .rect
        };
        let draw = |app: &mut App, ctx: &egui::Context, width, time, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(width, 900.),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.main_ui(ctx),
            );
        };
        draw(&mut app, &ctx, 1450., 0., vec![]);
        let grab = panel(&ctx).left_center();
        let end = grab - Vec2::new(100., 0.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        draw(
            &mut app,
            &ctx,
            1450.,
            0.1,
            vec![egui::Event::PointerMoved(grab), button(grab, true)],
        );
        draw(
            &mut app,
            &ctx,
            1450.,
            0.2,
            vec![egui::Event::PointerMoved(end)],
        );
        draw(&mut app, &ctx, 1450., 0.3, vec![button(end, false)]);
        let wanted = app.prefs.main_widths.work_calendar[1];
        assert!((wanted - 920.).abs() < 1., "stored width was {wanted}");

        app.catalog.preview_width = 371.;
        app.catalog.column_widths[1] = 189.;
        app.extra.wiki_left_width = 235.;
        app.extra.wiki_detail_width = 340.;
        app.prefs.main_widths.calendar_detail = [291., 301.];
        app.prefs.main_widths.agenda_preview = [300., 320.];
        app.keep_prefs();

        let mut reopened = App::sample(today);
        reopened.prefs = prefs::Prefs::from_text(&app.prefs.to_text());
        reopened.restore_main_widths();
        assert_eq!(reopened.prefs.main_widths, app.prefs.main_widths);
        assert_eq!(reopened.catalog.preview_width, 371.);
        assert_eq!(reopened.catalog.column_widths[1], 189.);
        assert_eq!(reopened.extra.wiki_left_width, 235.);
        assert_eq!(reopened.extra.wiki_detail_width, 340.);
        reopened.split = true;
        reopened.sidebar = false;
        let fresh = egui::Context::default();
        draw(&mut reopened, &fresh, 1000., 0., vec![]);
        assert_eq!(reopened.prefs.main_widths.work_calendar[1], wanted);
        draw(&mut reopened, &fresh, 1450., 0.1, vec![]);
        assert!((panel(&fresh).width() - wanted).abs() < 1.);
    }
    fn press(x: f32, down: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: egui::pos2(x, 300.),
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: Default::default(),
        }
    }
    fn moved(x: f32) -> egui::Event {
        egui::Event::PointerMoved(egui::pos2(x, 300.))
    }
    #[test]
    fn dragging_the_edge_sets_and_saves_the_width() {
        let mut drag = None;
        let free = |_| true;
        assert_eq!(
            sidebar_edge_step(&mut drag, 236., 0., &[press(238., true)], true, free),
            None
        );
        assert_eq!(drag, Some(236.));
        let out = sidebar_edge_step(&mut drag, 236., 0., &[moved(300.)], true, free);
        assert_eq!(
            out,
            Some((300., false)),
            "follows the pointer, not saved yet"
        );
        let out = sidebar_edge_step(&mut drag, 300., 0., &[press(310., false)], true, free);
        assert_eq!(out, Some((310., true)), "saved on release");
        assert_eq!(drag, None);
    }
    #[test]
    fn a_release_that_never_comes_puts_the_width_back() {
        // The menu folded to its narrowest when the release went to another
        // window: the edge stayed on the pointer until the next click.
        for lost in [egui::Event::WindowFocused(false), egui::Event::PointerGone] {
            let mut drag = None;
            let free = |_| true;
            sidebar_edge_step(&mut drag, 236., 0., &[press(236., true)], true, free);
            sidebar_edge_step(&mut drag, 236., 0., &[moved(80.)], true, free);
            let out =
                sidebar_edge_step(&mut drag, 80., 0., std::slice::from_ref(&lost), true, free);
            assert_eq!(out, Some((236., false)), "{lost:?}");
            assert_eq!(drag, None);
            // A later click far left does nothing.
            let out = sidebar_edge_step(
                &mut drag,
                236.,
                0.,
                &[press(20., true), press(20., false)],
                true,
                free,
            );
            assert_eq!(out, None);
        }
        let mut drag = None;
        sidebar_edge_step(&mut drag, 236., 0., &[press(236., true)], true, |_| true);
        let out = sidebar_edge_step(&mut drag, 236., 0., &[moved(70.)], false, |_| true);
        assert_eq!(out, Some((236., false)), "the window lost the focus");
    }
    #[test]
    fn the_edge_is_not_grabbed_under_a_popup_or_away_from_it() {
        let mut drag = None;
        assert_eq!(
            sidebar_edge_step(&mut drag, 236., 0., &[press(238., true)], true, |_| false),
            None
        );
        assert_eq!(drag, None);
        assert_eq!(
            sidebar_edge_step(&mut drag, 236., 0., &[press(250., true)], true, |_| true),
            None
        );
        assert_eq!(drag, None);
        // Narrowest and widest stay in range.
        sidebar_edge_step(&mut drag, 236., 0., &[press(236., true)], true, |_| true);
        let out = sidebar_edge_step(
            &mut drag,
            236.,
            0.,
            &[moved(5.), press(900., false)],
            true,
            |_| true,
        );
        assert_eq!(out, Some((360., true)));
    }
}
