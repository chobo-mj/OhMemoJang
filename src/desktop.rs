use crate::trash_groups::{Group, PurgeKind, PurgeRequest, TrashItem};
use crate::*;
use chrono::{Duration, NaiveDateTime};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What follows once the password of a memo was right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlocked {
    /// The memo opens in its window.
    Window,
    Sticker,
    /// It shows where it was asked for.
    Here,
}

pub struct Desktop {
    pub settings_tab: usize,
    /// A page of the settings open as a dialog over another window.
    pub settings_dialog: Option<usize>,
    pub edge: crate::studio::edge::Settings,
    /// Sides of monitors on which no memo is hidden.
    pub(crate) edge_off: crate::studio::edge::SidesOff,
    pub(crate) panels: crate::studio::edge::Panels,
    pub hide_completed: bool,
    pub hide_locked: bool,
    pub show_preview: bool,
    pub auto_toolbar: bool,
    pub skip_title: bool,
    pub unpin_minimized: bool,
    pub default_color: Color32,
    pub font: String,
    pub note_font: String,
    pub font_size: f32,
    pub note_font_size: f32,
    pub color_emoji: bool,
    pub emoji_size: u16,
    pub letter_spacing: f32,
    pub row_spacing: usize,
    pub opacity: f32,
    pub image_scale: usize,
    pub autostart: bool,
    pub taskbar: bool,
    pub retention: usize,
    pub auto_lock: usize,
    pub sound: bool,
    pub popup: bool,
    /// Alarms go to the Windows notification center.
    pub toast_center: bool,
    pub mute: bool,
    pub calendar_basis: usize,
    pub deleted_at: BTreeMap<usize, NaiveDateTime>,
    pub passwords: BTreeMap<usize, String>,
    /// When each password memo was last unlocked (for automatic re-locking).
    pub unlocked_at: BTreeMap<usize, std::time::Instant>,
    /// The memo a password is asked for, whether to lock it, and what follows
    /// once it is open.
    pub lock_target: Option<(usize, bool, Unlocked)>,
    /// Pictures nothing uses, waiting for the user's yes: the data folder,
    /// their names and sizes.
    pub shelve: Option<(std::path::PathBuf, Vec<(String, u64)>)>,
    pub lock_input: String,
    /// The password goes away for good when the memo is opened.
    pub lock_remove: bool,
    pub lock_confirm: String,
    pub lock_error: String,
    pub reminder_target: Option<usize>,
    pub reminder_date: NaiveDate,
    pub reminder_hour: u32,
    pub reminder_minute: u32,
    pub reminder_month: NaiveDate,
    pub purge_target: Option<PurgeRequest>,
    pub purge_save: Option<String>,
    pub trash_selection: crate::selection::Selection<TrashItem>,
    pub trash_selected_groups: HashMap<Group, Vec<usize>>,
    pub trash_leaf_order: std::rc::Rc<[TrashItem]>,
    pub trash_group_members: std::rc::Rc<HashMap<Group, Vec<usize>>>,
    pub trash_cursor: Option<TrashItem>,
    pub project_popup: bool,
    pub last_escape: std::collections::HashMap<egui::ViewportId, f64>,
    pub last_action: String,
    /// The data location being typed in the settings, applied only by Enter
    /// or 적용 (`None`: the field shows the applied one). Typing never moves
    /// the data folder halfway through a path.
    pub data_path_draft: Option<String>,
    pub focus_dialog: bool,
    pub schedule: Option<crate::schedule::ScheduleEdit>,
    /// Open memos as stickers; the editor is entered from the sticker's edit button.
    pub always_sticker: bool,
    /// Size of newly opened stickers.
    pub sticker_size: Vec2,
    /// Every day (from 05:00) open unfinished past and today's memos as
    /// titles arranged on the right.
    pub daily_today: bool,
    pub daily_shown: Option<NaiveDate>,
    /// Monitor (index into `native_window::monitors`) used for arranging.
    pub arrange_monitor: Option<usize>,
    pub monitor_pick: bool,
    /// Monitor (index into `native_window::monitors`) new memos open on;
    /// `None`: the one the program is being used on.
    pub new_monitor: Option<usize>,
    /// New memos open on the right edge of the monitor, one below the other.
    pub new_right: bool,
    /// Width of a memo's title line when it is folded once (step 1).
    pub title_width: f32,
    /// The window for setting that width is open, and its width when last
    /// drawn.
    pub title_probe: bool,
    pub title_probe_last: Option<f32>,
    /// Folding stops at the title line: no color box. Never on together
    /// with `skip_title` (nothing would be left to fold to).
    pub skip_swatch: bool,
    /// A click inside the main window brings stickers and folded memos in
    /// front of it.
    pub memo_front: bool,
    /// New memos take the palette's colors in turn instead of
    /// `default_color`; `color_turn` is the one the next memo takes.
    pub cycle_color: bool,
    pub color_turn: usize,
    /// Size of a memo folded into a color box (step 2).
    pub swatch_size: Vec2,
    /// The window for setting that size is open, and the size it shows.
    pub swatch_probe: bool,
    pub swatch_probe_last: Option<Vec2>,
    /// Folded memos snap to each other's edges within `magnet_pt` points.
    pub magnet: bool,
    pub magnet_pt: f32,
    /// The window for setting the size of new stickers is open.
    pub size_probe: bool,
    /// The size the size window had when it was last drawn.
    pub size_probe_last: Option<Vec2>,
}
impl Default for Desktop {
    fn default() -> Self {
        let today = Local::now().date_naive();
        Self {
            settings_tab: 0,
            settings_dialog: None,
            edge: Default::default(),
            edge_off: Default::default(),
            panels: Default::default(),
            hide_completed: true,
            hide_locked: false,
            show_preview: false,
            auto_toolbar: true,
            skip_title: false,
            unpin_minimized: true,
            default_color: Color32::from_rgb(255, 240, 166),
            font: "맑은 고딕".into(),
            note_font: "맑은 고딕".into(),
            font_size: 10.,
            note_font_size: 10.,
            color_emoji: true,
            emoji_size: 100,
            letter_spacing: 0.,
            row_spacing: 1,
            opacity: 100.,
            image_scale: 3,
            autostart: true,
            taskbar: false,
            retention: 1,
            auto_lock: 1,
            sound: true,
            popup: true,
            toast_center: true,
            mute: false,
            calendar_basis: 1,
            deleted_at: BTreeMap::new(),
            passwords: BTreeMap::new(),
            unlocked_at: BTreeMap::new(),
            lock_target: None,
            shelve: None,
            lock_input: String::new(),
            lock_remove: false,
            lock_confirm: String::new(),
            lock_error: String::new(),
            reminder_target: None,
            reminder_date: today,
            reminder_hour: 9,
            reminder_minute: 0,
            reminder_month: today.with_day(1).unwrap(),
            purge_target: None,
            purge_save: None,
            trash_selection: Default::default(),
            trash_selected_groups: HashMap::new(),
            trash_leaf_order: Default::default(),
            trash_group_members: Default::default(),
            trash_cursor: None,
            project_popup: false,
            last_escape: Default::default(),
            last_action: String::new(),
            data_path_draft: None,
            focus_dialog: false,
            schedule: None,
            always_sticker: true,
            sticker_size: Vec2::splat(360.),
            daily_today: false,
            daily_shown: None,
            arrange_monitor: None,
            monitor_pick: false,
            new_monitor: None,
            new_right: true,
            title_width: crate::studio::TITLE_WIDTH,
            title_probe: false,
            title_probe_last: None,
            skip_swatch: false,
            memo_front: true,
            cycle_color: false,
            color_turn: 0,
            swatch_size: Vec2::splat(crate::studio::SWATCH_SIZE),
            swatch_probe: false,
            swatch_probe_last: None,
            magnet: true,
            magnet_pt: crate::magnet::SNAP,
            size_probe: false,
            size_probe_last: None,
        }
    }
}
/// Enter and Escape in the dialog that deletes for good. While a button has
/// the keyboard (reached with Tab), Enter is a click on that button.
fn purge_dialog_keys(ctx: &egui::Context, opened: bool) -> (bool, bool) {
    let on_button = ctx.memory(|m| m.focused()).is_some();
    ctx.input_mut(|input| {
        let focused = input.focused;
        let mut enter = false;
        let mut escape = false;
        input.events.retain(|event| match event {
            egui::Event::Key {
                key: egui::Key::Enter,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if modifiers.is_none() && !on_button => {
                enter |= focused && opened && !repeat;
                false
            }
            egui::Event::Key {
                key: egui::Key::Escape,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() => {
                escape |= focused;
                false
            }
            _ => true,
        });
        (enter, escape)
    })
}

pub fn family(ui: &egui::Ui, name: &str) -> egui::FontFamily {
    let key = egui::FontFamily::Name(name.into());
    if ui.fonts(|f| f.lock().fonts.definitions().families.contains_key(&key)) {
        key
    } else {
        egui::FontFamily::Proportional
    }
}
pub fn infer_title(title: &mut String, body: &str) {
    if !title.trim().is_empty() {
        return;
    }
    // The first line with real text gives the title; the body is left as it
    // is, the line stays where it was written. A picture-only line never
    // becomes a title. A list item ("1. 내용", "- 내용") gives its text
    // without the number or bullet; a marker with nothing after it is skipped.
    let found = body.lines().find_map(|line| {
        let text = crate::composer::strip_pictures(line);
        match crate::composer::list_item_text(&text) {
            Some(rest) => (!rest.is_empty()).then_some(rest),
            None => (!text.trim().is_empty() && !text.trim_start().starts_with('#'))
                .then(|| text.trim().to_owned()),
        }
    });
    if let Some(t) = found {
        *title = shorten(&t, 80);
    }
}
impl App {
    /// The title of memo `i` was changed in one of its fields.
    pub(crate) fn title_edited(&mut self, i: usize) {
        if self.data.notes[i].title.is_empty() {
            self.untitled.insert(i);
        } else {
            self.untitled.remove(&i);
        }
    }
    /// A memo without a title gets its first line for one. Not if the title
    /// was emptied by hand; and not one with a password, whose first line
    /// would stand in every list once it is locked.
    pub(crate) fn name_by_first_line(&mut self, i: usize) {
        let secret = self.desktop.passwords.contains_key(&i)
            || self.desktop.lock_target.is_some_and(|(id, ..)| id == i);
        let wanted = self.data.notes.get(i).is_some_and(|n| {
            n.title.trim().is_empty()
                && !n.body.trim().is_empty()
                && n.document.active == 0
                && !n.locked
                && !n.purged
        });
        if wanted && !secret && !self.untitled.contains(&i) {
            let n = &mut self.data.notes[i];
            infer_title(&mut n.title, &n.body);
        }
    }
    pub fn open_sticker(&mut self, i: usize, day: Option<NaiveDate>) {
        if self.data.notes[i].locked {
            self.ask_unlock(i, Unlocked::Sticker);
            return;
        }
        self.open_note_on(i, day);
        if let Some(w) = self.studio.windows.get_mut(&i) {
            w.sticker();
        }
    }
    /// Memo `i` stands on the desktop; one hidden in a tab does not.
    pub fn sticker_seen(&self, i: usize) -> bool {
        self.studio.windows.get(&i).is_some_and(|w| w.on_desktop())
    }
    /// Shows memo `i` as a sticker, for the day of the row it was asked for
    /// in, or puts it away: one that has a tab goes back there.
    pub fn toggle_sticker(&mut self, i: usize, day: Option<NaiveDate>) {
        if !self.sticker_seen(i) {
            self.open_sticker(i, day);
        } else if let Some(w) = self.studio.windows.get_mut(&i) {
            w.put_away(self.data.notes[i].topmost);
        }
    }
    pub fn inline_note(&mut self, ui: &mut egui::Ui, i: usize) {
        self.studio.edge.main_hovered |= ui.rect_contains_pointer(ui.available_rect_before_wrap());
        if self.data.notes[i].locked {
            ui.vertical_centered(|ui| {
                ui.add_space(36.);
                ui.heading("잠긴 메모");
                ui.label("제목만 표시해요.");
                if ui.button("잠금 해제").clicked() {
                    self.ask_unlock(i, Unlocked::Here);
                }
            });
            return;
        }
        let day = if self.catalog.selected == Some(i) {
            self.catalog.selected_day
        } else {
            None
        }
        .or_else(|| self.completion_day(i, None));
        let mut done = self.data.notes[i].done_on(day);
        let mut done_changed = false;
        let completion_enabled = !self.catalog_selecting();
        let mut action = None;
        let mut titled = false;
        let mut picked = None;
        let fill = self.data.notes[i].color;
        let page = egui::Frame::NONE
            .fill(fill)
            .corner_radius(18.)
            .inner_margin(20.)
            .show(ui, |ui| {
                crate::studio::paper_ink(ui, fill);
                let n = &mut self.data.notes[i];
                ui.horizontal_top(|ui| {
                    if n.starred {
                        ui.label(RichText::new("★").color(crate::studio::STAR).size(20.));
                    }
                    // Its own field: another memo shown in its place does
                    // not take over the keyboard.
                    let field = ui.make_persistent_id(("inline_title", i));
                    crate::composer::leave_title(ui, field, &mut n.document);
                    let title = ui.add(
                        egui::TextEdit::multiline(&mut n.title)
                            .id(field)
                            .lock_focus(true)
                            .font(egui::FontId::proportional(22.))
                            .desired_rows(1)
                            .desired_width((ui.available_width() - 34.).max(60.))
                            .frame(false)
                            .hint_text("제목"),
                    );
                    titled = title.changed();
                    ui.add_space((ui.available_width() - 24.).max(0.));
                    done_changed = ui
                        .add_enabled(completion_enabled, |ui: &mut egui::Ui| {
                            ui::round_check(ui, &mut done, Some(INK.gamma_multiply(0.45)))
                        })
                        .on_hover_text("완료")
                        .changed();
                });
                ui.add_space(8.);
                ui.separator();
                ui.add_space(8.);
                if self
                    .catalog
                    .find_selection
                    .as_ref()
                    .is_some_and(|(id, _, _)| *id == i)
                {
                    if let Some((_, tab, range)) = self.catalog.find_selection.take() {
                        n.document.requested_tab = Some(tab);
                        n.document.requested_selection = Some(range);
                    }
                }
                n.document.toolbar_visible = true;
                let tools = 4. * 30.;
                picked = crate::composer::memo_tools(
                    ui,
                    n.starred,
                    crate::composer::MemoHost::Preview,
                    |ui| {
                        crate::composer::show_with(
                            ui,
                            &mut n.body,
                            &mut n.document,
                            ("inline", i),
                            tools,
                        );
                    },
                );
                // Memo actions sit at the right end of the tool row.
                let area = ui.min_rect();
                let rect = egui::Rect::from_min_max(
                    egui::pos2(area.right() - tools, area.bottom() - 28.),
                    area.right_bottom(),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.;
                        if icons::icon_button(ui, icons::Icon::Alarm, "알람").clicked() {
                            action = Some(0);
                        }
                        if icons::icon_button(ui, icons::Icon::Calendar, "일정").clicked() {
                            action = Some(1);
                        }
                        let project =
                            icons::icon_button(ui, icons::Icon::ChevronDown, "프로젝트 선택");
                        let popup = ui.make_persistent_id(("inline_project", i));
                        if project.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(popup));
                        }
                        crate::float::popup(ui, popup, &project, 214., |ui| {
                            ui.set_min_width(200.);
                            if self.project_items(ui, i) {
                                ui.memory_mut(|m| m.close_popup());
                            }
                        });
                        let linked =
                            icons::icon_button(ui, icons::Icon::ChevronRight, "연결된 메모");
                        let popup = ui.make_persistent_id(("inline_linked", i));
                        if linked.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(popup));
                        }
                        crate::float::popup(ui, popup, &linked, 254., |ui| {
                            ui.set_min_width(240.);
                            if self.linked_items(ui, i) {
                                ui.memory_mut(|m| m.close_popup());
                            }
                        });
                    });
                });
            });
        #[cfg(feature = "catalog-revamp")]
        self.revamp_note_writing(ui, i, page.response.rect);
        #[cfg(not(feature = "catalog-revamp"))]
        let _ = page;
        if titled {
            self.title_edited(i);
        }
        if done_changed {
            self.done_at(i, day, done);
        }
        self.consume_body_project(i);
        match picked {
            Some(crate::composer::HostAction::OpenSticker) => self.open_sticker(i, day),
            Some(a) => self.memo_action(ui.ctx(), i, a),
            None => {}
        }
        match action {
            Some(0) => self.open_reminder(i),
            Some(1) => self.open_schedule(i),
            _ => {}
        }
    }
    pub fn consume_body_project(&mut self, i: usize) {
        // Asked every frame for every open memo: look before copying the body.
        if !self.data.notes[i].body.starts_with('#') {
            return;
        }
        let first = self.data.notes[i].body.clone();
        let Some(rest) = first.strip_prefix('#') else {
            return;
        };
        let Some(end) = rest.find(char::is_whitespace) else {
            return;
        };
        let name = rest[..end].trim().to_owned();
        if name.is_empty() {
            return;
        }
        let Some(p) = self.project_named(&name) else {
            return;
        };
        self.assign_project(i, Some(p));
        let remove = 1 + end + rest[end..].chars().next().unwrap().len_utf8();
        self.data.notes[i].body.replace_range(..remove, "");
        self.toast = format!("#{name} 프로젝트에 추가했어요");
    }
    /// Ask, then move the pictures nothing uses out of the images folder.
    pub fn shelve_unused_images(&mut self, dir: &std::path::Path) {
        self.autosave(0., true);
        if !self.saving.error.is_empty() || self.saving_dir().as_deref() != Some(dir) {
            self.desktop.last_action =
                "저장 상태를 확인할 수 없어 이미지를 정리하지 않았어요".into();
            return;
        }
        // Every backup is searched: that may take a while.
        self.desktop.last_action = "쓰지 않는 그림을 찾고 있어요…".into();
        let (dir, used) = (dir.to_owned(), self.picture_files());
        self.work("unused-pictures", move || {
            let found = crate::storage::unused_images(&dir, &used);
            Box::new(move |app| match found {
                Ok(unused) if unused.is_empty() => {
                    app.desktop.last_action = "쓰지 않는 그림이 없어요".into();
                }
                Ok(unused) => {
                    app.desktop.last_action.clear();
                    app.desktop.shelve = Some((dir, unused));
                }
                Err(e) => {
                    app.desktop.last_action =
                        format!("그림을 확인하지 못해 정리하지 않았어요: {e}");
                }
            })
        });
    }
    /// Asks before the pictures nothing uses are put aside.
    fn shelve_dialog(&mut self, ctx: &egui::Context) {
        let Some((dir, unused)) = &self.desktop.shelve else {
            return;
        };
        let bytes: u64 = unused.iter().map(|u| u.1).sum();
        let text = format!(
            "쓰지 않는 그림 {}개({:.1}MB)를 images\\unused 폴더로 옮길까요?",
            unused.len(),
            bytes as f64 / 1_048_576.
        );
        let mut open = true;
        let mut answer = (false, false);
        crate::ui::dialog(
            ctx,
            "shelve_dialog",
            "그림 정리",
            [380., 120.],
            true,
            &mut open,
            |ui| {
                ui.label(text);
                crate::ui::hint(ui, "지우지는 않아요");
                answer = crate::ui::dialog_buttons(ui, "옮기기", "취소");
            },
        );
        if answer.0 {
            // A memo may have taken one of them back since they were found.
            let used = self.picture_files();
            let left: Vec<_> = (unused.iter())
                .filter(|(name, _)| !used.contains(name))
                .cloned()
                .collect();
            let moved = crate::storage::shelve_images(dir, &left);
            self.desktop.last_action = format!("쓰지 않는 그림 {moved}개를 옮겼어요");
        }
        if !open || answer.0 || answer.1 {
            self.desktop.shelve = None;
        }
    }
    /// Pick a backed-up `data.db` and load it, after backing up the current
    /// data.
    pub fn restore_from_backup(&mut self, ctx: &egui::Context, dir: &std::path::Path) {
        let dir = dir.to_owned();
        let dialog = rfd::FileDialog::new()
            .add_filter("OhMemoJang 데이터", &["db", "json"])
            .set_directory(dir.join("backups"));
        self.ask_file(ctx, crate::files::Pick::Open, dialog, move |app, file| {
            app.desktop.last_action = app.restore_backup_file(&dir, &file);
        });
    }
    /// Restore a backup `file` into the data folder `dir`; what happened,
    /// to tell. The data now in use is saved and backed up first; when
    /// either fails nothing is restored. A save failing after the restore
    /// is told apart from success (M4.5 R11).
    pub fn restore_backup_file(&mut self, dir: &std::path::Path, file: &std::path::Path) -> String {
        let Some(from) = file.parent() else {
            return "복원하지 못했어요: 백업 파일의 위치를 알 수 없어요".into();
        };
        let saved = match crate::storage::read_file(file) {
            Ok(saved) => saved,
            Err(e) => return format!("복원하지 못했어요: {e}"),
        };
        self.autosave(0., true);
        if !self.saving.error.is_empty() {
            return format!(
                "지금 데이터를 저장하지 못해 복원하지 않았어요: {}",
                self.saving.error
            );
        }
        if self.saving_dir().as_deref() != Some(dir) {
            return "현재 데이터 위치와 백업할 위치가 달라 복원하지 않았어요".into();
        }
        if let Err(e) = crate::storage::backup(dir) {
            return format!("지금 데이터를 백업하지 못해 복원하지 않았어요: {e}");
        }
        // Backups from older versions carry their own pictures.
        let copied = crate::storage::copy_images(
            &from.join("images"),
            &dir.join("images"),
            &Default::default(),
        );
        self.restore(&saved);
        self.apply_shortcuts();
        self.refresh_guide();
        self.saving.rewrite();
        self.autosave(0., true);
        if self.saving.error.is_empty() {
            match copied {
                Ok(()) => format!("복원했어요: {}", file.display()),
                Err(e) => format!("복원했어요. 그림 일부는 가져오지 못했어요: {e}"),
            }
        } else {
            format!(
                "복원했지만 저장하지 못했어요: {} — 앱을 닫기 전에 데이터 위치를 확인하세요",
                self.saving.error
            )
        }
    }
    /// Locks every memo that was opened with its password again.
    pub fn lock_opened(&mut self) {
        for i in std::mem::take(&mut self.desktop.unlocked_at).into_keys() {
            self.lock_again(i);
        }
    }
    /// The memo is shown only with its password again, if it has one.
    pub fn lock_again(&mut self, i: usize) {
        self.desktop.unlocked_at.remove(&i);
        if self.desktop.passwords.contains_key(&i) {
            if let Some(n) = self.data.notes.get_mut(i) {
                n.locked = true;
            }
            // Lists that leave locked memos out: no input comes with this.
            crate::lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    /// Password memos lock again 1, 5 or 15 minutes after they were opened,
    /// and always when Windows is locked (the last choice: only then).
    /// Seconds until the next one locks again.
    pub fn next_relock_in(&self) -> Option<f64> {
        let minutes = [1u64, 5, 15].get(self.desktop.auto_lock).copied()?;
        let limit = std::time::Duration::from_secs(minutes * 60);
        self.desktop
            .unlocked_at
            .values()
            .map(|at| limit.saturating_sub(at.elapsed()).as_secs_f64() + 0.05)
            .reduce(f64::min)
    }
    pub fn auto_relock(&mut self) {
        let Some(minutes) = [1u64, 5, 15].get(self.desktop.auto_lock).copied() else {
            return;
        };
        let limit = std::time::Duration::from_secs(minutes * 60);
        let expired: Vec<usize> = self
            .desktop
            .unlocked_at
            .iter()
            .filter(|(_, at)| at.elapsed() >= limit)
            .map(|(i, _)| *i)
            .collect();
        for i in expired {
            self.lock_again(i);
        }
    }
    /// Erase a memo's content for good (it stays as an empty tombstone so
    /// memo indexes keep their meaning).
    pub fn purge_note(&mut self, i: usize) {
        self.purge_notes(&HashSet::from([i]));
    }
    pub fn purge_notes(&mut self, ids: &HashSet<usize>) {
        if ids.is_empty() {
            return;
        }
        for &i in ids {
            let Some(n) = self.data.notes.get_mut(i).filter(|n| !n.purged) else {
                continue;
            };
            let mut tombstone = Note::new("삭제된 메모", None, i);
            tombstone.body.clear();
            tombstone.deleted = true;
            tombstone.purged = true;
            *n = tombstone;
            self.studio.windows.remove(&i);
            self.desktop.passwords.remove(&i);
            self.desktop.unlocked_at.remove(&i);
            self.desktop.deleted_at.remove(&i);
            self.catalog.assignments.remove(&i);
            self.catalog.project_assignments.remove(&i);
            if self.catalog.selected == Some(i) {
                self.catalog.selected = None;
                self.catalog.selected_day = None;
            }
        }
        self.extra
            .pinned_content
            .retain(|(i, _, _, _)| !ids.contains(i));
        self.picked.retain(|i| !ids.contains(i));
        self.data
            .links
            .retain(|(a, b)| !ids.contains(a) && !ids.contains(b));
        for i in 0..self.data.notes.len() {
            if self.data.notes[i].parents.iter().any(|p| ids.contains(p)) {
                self.data.notes[i].parents.retain(|p| !ids.contains(p));
            }
        }
        if ids.contains(&self.active) {
            self.editor = false;
            self.sticky = false;
        }
        crate::lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    /// Erase memos that sat in the trash longer than the retention setting
    /// (7, 30, 90 or 365 days; the last choice keeps them).
    pub fn purge_expired_trash(&mut self, now: NaiveDateTime) {
        let Some(days) = [7, 30, 90, 365].get(self.desktop.retention).copied() else {
            return;
        };
        let expired: Vec<usize> = self
            .desktop
            .deleted_at
            .iter()
            .filter(|(i, at)| {
                now - **at > Duration::days(days)
                    && self
                        .data
                        .notes
                        .get(**i)
                        .is_some_and(|n| n.deleted && !n.purged)
            })
            .map(|(i, _)| *i)
            .collect();
        self.purge_notes(&expired.into_iter().collect());
    }
    pub fn trash_note(&mut self, i: usize) {
        let Some(n) = self
            .data
            .notes
            .get_mut(i)
            .filter(|n| !n.deleted && !n.purged)
        else {
            return;
        };
        n.deleted = true;
        self.desktop
            .deleted_at
            .insert(i, Local::now().naive_local());
        // Asked for in its own window, that is closed by its own code.
        let mut open = self.studio.building == Some(i);
        if let Some(w) = self.studio.windows.get_mut(&i) {
            open = std::mem::replace(&mut w.open, false);
        }
        self.say_undoable(
            "휴지통으로 옮겼어요".into(),
            crate::message::Undo::Trash(vec![(i, open)]),
        );
    }
    pub fn restore_note(&mut self, i: usize) {
        if !self.data.notes[i].purged {
            self.data.notes[i].deleted = false;
            self.desktop.deleted_at.remove(&i);
            self.revive_containers(i);
        }
    }
    pub fn request_purge(&mut self, i: usize) {
        self.request_trash_purge(PurgeKind::Memo, Some(TrashItem::Memo(i)));
    }
    pub fn duplicate_note(&mut self, i: usize) {
        if self.data.notes[i].locked {
            self.ask_unlock(i, Unlocked::Window);
            return;
        }
        let mut n = self.data.notes[i].clone();
        n.title = format!("{} 사본", n.title);
        n.created = Local::now().naive_local();
        n.done = false;
        n.completed = None;
        n.occurrence_completed.clear();
        n.occurrence_comments.clear();
        n.journal_comments.clear();
        n.locked = false;
        n.deleted = false;
        n.purged = false;
        let id = self.data.notes.len();
        self.data.notes.push(n);
        self.open_sticker(id, self.data.notes[id].date);
    }
    pub fn ask_unlock(&mut self, i: usize, then: Unlocked) {
        self.desktop.focus_dialog = true;
        self.desktop.lock_target = Some((i, false, then));
        self.desktop.lock_input.clear();
        self.desktop.lock_confirm.clear();
        self.desktop.lock_error.clear();
        self.desktop.lock_remove = false;
    }
    /// Locks a memo: at once with the password it already has, else a new one
    /// is asked for.
    pub fn ask_lock(&mut self, i: usize) {
        if self.desktop.passwords.contains_key(&i) {
            self.lock_again(i);
            return;
        }
        self.desktop.focus_dialog = true;
        self.desktop.lock_target = Some((i, true, Unlocked::Here));
        self.desktop.lock_input.clear();
        self.desktop.lock_confirm.clear();
        self.desktop.lock_error.clear();
    }
    pub fn open_reminder(&mut self, i: usize) {
        self.desktop.focus_dialog = true;
        use chrono::Timelike;
        self.desktop.reminder_target = Some(i);
        let t = self.data.notes[i]
            .reminder
            .unwrap_or_else(|| Local::now().naive_local() + Duration::hours(1));
        self.desktop.reminder_date = t.date();
        self.desktop.reminder_month = t.date().with_day(1).unwrap();
        self.desktop.reminder_hour = t.hour();
        self.desktop.reminder_minute = t.minute();
    }
    pub fn desktop_dialogs(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.desktop.focus_dialog) {
            for id in [
                "project_popup",
                "lock_dialog",
                "reminder_dialog",
                "purge_dialog",
                "schedule_dialog",
                "date_drop_choice",
                "vacation",
            ] {
                crate::ui::raise(ctx, id);
            }
        }
        if self.desktop.project_popup {
            let mut open = true;
            crate::ui::dialog(
                ctx,
                "project_popup",
                "프로젝트 선택",
                [300., 380.],
                true,
                &mut open,
                |ui| {
                    crate::ui::caption(ui, "프로젝트로 필터");
                    ui.add_space(4.);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let mut pick = None;
                        if crate::studio::project_button(
                            ui,
                            "모든 프로젝트",
                            self.project_filter.is_none(),
                            None,
                        )
                        .clicked()
                        {
                            pick = Some(None);
                        }
                        if crate::studio::project_button(
                            ui,
                            "프로젝트 없음",
                            self.project_filter == Some(NO_PROJECT),
                            None,
                        )
                        .clicked()
                        {
                            pick = Some(Some(NO_PROJECT));
                        }
                        for (i, name) in self.data.projects.iter().enumerate() {
                            if self.extra.hidden_projects.contains(&i)
                                || self.extra.deleted_projects.contains(&i)
                            {
                                continue;
                            }
                            if crate::studio::project_button(
                                ui,
                                name,
                                self.project_filter == Some(i),
                                self.project_mark(i, crate::ui::t(ui).bg),
                            )
                            .clicked()
                            {
                                pick = Some(Some(i));
                            }
                        }
                        if let Some(p) = pick {
                            self.settings = false;
                            self.project_filter = p;
                            self.page = 0;
                            self.desktop.project_popup = false;
                        }
                    });
                },
            );
            self.desktop.project_popup &= open;
        }
        if let Some((i, set, then)) = self.desktop.lock_target {
            let mut open = true;
            let mut apply = false;
            crate::ui::dialog(
                ctx,
                "lock_dialog",
                if set {
                    "메모 잠금"
                } else {
                    "잠금 해제"
                },
                [360., 250.],
                true,
                &mut open,
                |ui| {
                    let title = &self.data.notes[i].title;
                    crate::ui::memo_head(ui, crate::icons::Icon::Lock, title);
                    if set {
                        crate::ui::hint(
                            ui,
                            "화면에서만 가려요(파일은 암호화하지 않아요). 비밀번호를 잊으면 열 수 없어요",
                        );
                    }
                    ui.add_space(8.);
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.desktop.lock_input)
                            .password(true)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 7))
                            .hint_text("비밀번호"),
                    );
                    if self.desktop.lock_input.is_empty() && !r.has_focus() {
                        r.request_focus();
                    }
                    if set {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.desktop.lock_confirm)
                                .password(true)
                                .desired_width(f32::INFINITY)
                                .margin(egui::Margin::symmetric(10, 7))
                                .hint_text("비밀번호 확인"),
                        );
                    }
                    if !set {
                        ui.add_space(4.);
                        ui.checkbox(&mut self.desktop.lock_remove, "비밀번호 없애기 · 바꾸기")
                            .on_hover_text("열고 나면 다시 잠기지 않아요. ‘잠금’을 누르면 새 비밀번호를 정해요");
                    }
                    // The dots hide that the keyboard is in Korean mode: the
                    // same keys would not open the memo tomorrow.
                    let korean = |s: &str| !s.is_ascii();
                    if korean(&self.desktop.lock_input) || korean(&self.desktop.lock_confirm) {
                        crate::ui::hint(ui, "한글로 입력하고 있어요 (한/영 키)");
                    }
                    if !self.desktop.lock_error.is_empty() {
                        ui.colored_label(crate::ui::accent(ui), &self.desktop.lock_error);
                    }
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let (ok, cancel) =
                        crate::ui::dialog_buttons(ui, if set { "잠그기" } else { "열기" }, "취소");
                    // Enter on the focused 취소 is a click on it.
                    apply = (ok || enter) && !cancel;
                    if cancel {
                        self.desktop.lock_target = None;
                    }
                },
            );
            if apply {
                let valid = if set {
                    !self.desktop.lock_input.is_empty()
                        && self.desktop.lock_input == self.desktop.lock_confirm
                } else {
                    self.desktop.passwords.get(&i).is_some_and(|h| {
                        crate::storage::check_password(h, &self.desktop.lock_input)
                    })
                };
                if valid {
                    if set {
                        self.desktop
                            .passwords
                            .insert(i, crate::storage::hash_password(&self.desktop.lock_input));
                        self.data.notes[i].locked = true;
                    } else {
                        self.data.notes[i].locked = false;
                        if self.desktop.lock_remove {
                            self.desktop.passwords.remove(&i);
                            crate::storage::INPUT.store(true, std::sync::atomic::Ordering::Relaxed);
                        } else {
                            self.desktop
                                .unlocked_at
                                .insert(i, std::time::Instant::now());
                        }
                        match then {
                            Unlocked::Window => self.open_note(i),
                            Unlocked::Sticker => self.open_sticker(i, self.data.notes[i].date),
                            Unlocked::Here => {}
                        }
                    }
                    open = false;
                } else {
                    // Emptied: the field takes the keyboard back by itself.
                    self.desktop.lock_input.clear();
                    self.desktop.lock_confirm.clear();
                    self.desktop.lock_error = if set {
                        "같은 비밀번호를 두 번 입력하세요"
                    } else {
                        "비밀번호가 달라요. 한/영 키와 Caps Lock을 확인하세요"
                    }
                    .into();
                }
            }
            if !open || self.desktop.lock_target.is_none() {
                self.desktop.lock_target = None;
                self.desktop.lock_input.clear();
                self.desktop.lock_confirm.clear();
            }
        }
        if let Some(i) = self.desktop.reminder_target {
            let mut open = true;
            let mut applied = false;
            let mut cleared = false;
            let mut add_extra = false;
            crate::ui::dialog(
                ctx,
                "reminder_dialog",
                "알람 설정",
                [370., 730.],
                true,
                &mut open,
                |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let title = &self.data.notes[i].title;
                        crate::ui::memo_head(ui, crate::icons::Icon::Alarm, title);
                        ui.add_space(8.);
                        ui.horizontal_wrapped(|ui| {
                            let now = Local::now().naive_local();
                            for (label, t) in [
                                ("+10분", now + Duration::minutes(10)),
                                ("+1시간", now + Duration::hours(1)),
                                ("오늘 18:00", now.date().and_hms_opt(18, 0, 0).unwrap()),
                                (
                                    "내일 09:00",
                                    (now.date() + Duration::days(1))
                                        .and_hms_opt(9, 0, 0)
                                        .unwrap(),
                                ),
                            ] {
                                if t > now && crate::ui::pill(ui, false, label).clicked() {
                                    use chrono::Timelike;
                                    self.desktop.reminder_date = t.date();
                                    self.desktop.reminder_month = t.date().with_day(1).unwrap();
                                    self.desktop.reminder_hour = t.hour();
                                    self.desktop.reminder_minute = t.minute();
                                }
                            }
                        });
                        ui.add_space(10.);
                        crate::ui::month_grid(
                            ui,
                            &mut self.desktop.reminder_month,
                            &mut self.desktop.reminder_date,
                        );
                        ui.add_space(6.);
                        crate::ui::time_row(
                            ui,
                            &mut self.desktop.reminder_hour,
                            &mut self.desktop.reminder_minute,
                        );
                        ui.add_space(6.);
                        let n = &mut self.data.notes[i];
                        ui.horizontal_wrapped(|ui| {
                            ui.label("반복");
                            for (k, label) in crate::alarm::REPEATS.iter().enumerate() {
                                if crate::ui::pill(ui, n.alarm_repeat as usize == k, label)
                                    .clicked()
                                {
                                    n.alarm_repeat = k as u8;
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("미리 알림");
                            for (m, label) in crate::alarm::LEADS {
                                if crate::ui::pill(ui, n.alarm_lead == m, label).clicked() {
                                    n.alarm_lead = m;
                                }
                            }
                        });
                        // A time that has passed would ring at once. One that
                        // repeats takes its next time instead.
                        let now = Local::now().naive_local();
                        let passed = self
                            .desktop
                            .reminder_date
                            .and_hms_opt(
                                self.desktop.reminder_hour,
                                self.desktop.reminder_minute,
                                0,
                            )
                            .is_none_or(|t| t <= now);
                        ui.add_space(4.);
                        let mut remove = None;
                        for (k, t) in n.alarm_more.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("추가 알람 {}", t.format("%-m월 %-d일 %H:%M")));
                                if ui.small_button("삭제").clicked() {
                                    remove = Some(k);
                                }
                            });
                        }
                        if let Some(k) = remove {
                            n.alarm_more.remove(k);
                        }
                        add_extra = ui
                            .add_enabled(!passed, egui::Button::new("＋ 이 시각에도 알림"))
                            .on_hover_text(
                                "고른 날짜와 시각을 알람으로 하나 더 넣어요. 여러 개 둘 수 있어요",
                            )
                            .clicked();
                        ui.add_space(4.);
                        let repeats = n.alarm_repeat != 0;
                        let mut out = (false, false);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let usable = !passed || repeats;
                            out.0 = ui
                                .add_enabled_ui(usable, |ui| crate::ui::primary(ui, "설정"))
                                .inner
                                .clicked();
                            if !usable {
                                crate::ui::hint(ui, "이미 지난 시각이에요");
                            }
                            let n = &self.data.notes[i];
                            if n.reminder.is_some() || !n.alarm_more.is_empty() {
                                out.1 = ui.button("알람 해제").clicked();
                            }
                        });
                        (applied, cleared) = out;
                    });
                },
            );
            if applied {
                let n = &mut self.data.notes[i];
                n.reminder = self.desktop.reminder_date.and_hms_opt(
                    self.desktop.reminder_hour,
                    self.desktop.reminder_minute,
                    0,
                );
                n.alarm_day = chrono::Datelike::day(&self.desktop.reminder_date) as u8;
                n.alarm_early_done = None;
                let now = Local::now().naive_local();
                if let Some(at) = n.reminder.filter(|t| *t <= now) {
                    n.reminder = crate::alarm::next_repeat(at, n.alarm_repeat, n.alarm_day, now);
                }
                open = false;
            }
            if add_extra {
                if let Some(t) = self.desktop.reminder_date.and_hms_opt(
                    self.desktop.reminder_hour,
                    self.desktop.reminder_minute,
                    0,
                ) {
                    let n = &mut self.data.notes[i];
                    if !n.alarm_more.contains(&t) && n.reminder != Some(t) {
                        n.alarm_more.push(t);
                        n.alarm_more.sort();
                    }
                }
            }
            if cleared {
                let n = &mut self.data.notes[i];
                n.reminder = None;
                n.alarm_repeat = 0;
                n.alarm_lead = 0;
                n.alarm_more.clear();
                open = false;
            }
            if !open {
                self.desktop.reminder_target = None;
            }
        }
        self.schedule_dialog(ctx);
        self.vacation_dialog(ctx);
        self.date_drop_dialog(ctx);
        self.shelve_dialog(ctx);
        let now = ctx.input(|i| i.time);
        if self.desktop.purge_save.is_some() && now - self.saving.checked >= 2. {
            self.save_purge(now);
        }
        if self.desktop.purge_save.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        if let Some(mut request) = self.desktop.purge_target.take() {
            let mut open = true;
            let title = match request.kind {
                PurgeKind::Memo => "메모 영구삭제",
                PurgeKind::Tab => "본문 탭 영구삭제",
                PurgeKind::Selection => "선택 항목 영구삭제",
                PurgeKind::Empty => "휴지통 비우기",
            };
            let description = self.trash_purge_title(&request);
            let decision = crate::ui::dialog(
                ctx,
                "purge_dialog",
                title,
                [420., 215.],
                true,
                &mut open,
                |ui| {
                    let (enter, escape) = purge_dialog_keys(ui.ctx(), request.opened);
                    ui.label(
                        RichText::new(format!("‘{description}’을(를) 영구삭제할까요?"))
                            .strong()
                            .size(15.),
                    );
                    ui.add_space(4.);
                    crate::ui::hint(
                        ui,
                        if request.kind == PurgeKind::Empty {
                            "접힌 그룹과 삭제된 본문 탭까지 모두 삭제돼요. 삭제한 항목은 복원할 수 없어요."
                        } else {
                            "선택한 항목의 본문과 첨부가 삭제돼요. 삭제한 항목은 복원할 수 없어요."
                        },
                    );
                    let (ok, cancel) = crate::ui::dialog_buttons(ui, "영구삭제", "취소");
                    (ok || enter, cancel || escape)
                },
            );
            match decision {
                _ if !open => {}
                Some((_, true)) => {}
                Some((true, false)) => {
                    self.desktop.purge_save = self.confirm_trash_purge(request);
                    if self.desktop.purge_save.is_some() {
                        self.save_purge(now);
                    }
                }
                _ => {
                    request.opened |= decision.is_some();
                    self.desktop.purge_target = Some(request);
                }
            }
        }
    }
    fn save_purge(&mut self, now: f64) {
        self.autosave(now, true);
        if self.saving.error.is_empty() {
            if let Some(message) = self.desktop.purge_save.take() {
                self.toast = message;
            }
        }
    }
    /// A typed data location differs from the applied one.
    pub(crate) fn data_path_pending(&self) -> bool {
        self.desktop
            .data_path_draft
            .as_deref()
            .is_some_and(|draft| draft.trim() != self.prefs.data_path.trim())
    }

    /// The data location field: what is typed stays a draft until Enter or
    /// 적용 (Esc drops it); a folder picked with 폴더 선택 is applied at once.
    /// Only an applied location moves where the data is saved.
    pub(crate) fn data_location_field(&mut self, ui: &mut egui::Ui) {
        let mut apply = false;
        ui.horizontal(|ui| {
            let draft = self
                .desktop
                .data_path_draft
                .get_or_insert_with(|| self.prefs.data_path.clone());
            let field = ui.add(
                egui::TextEdit::singleline(draft)
                    .id(egui::Id::new("data_location_field"))
                    .desired_width((ui.available_width() - 170.).max(120.))
                    .margin(egui::Margin::symmetric(8, 5))
                    .hint_text("데이터 저장 폴더"),
            );
            let (enter, escape) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if field.lost_focus() && escape {
                self.desktop.data_path_draft = None;
            } else if field.lost_focus() && enter {
                apply = true;
            }
            let pending = self.data_path_pending();
            if ui
                .add_enabled(pending, egui::Button::new("적용"))
                .on_hover_text("입력한 폴더를 데이터 위치로 써요 (Enter)")
                .clicked()
            {
                apply = true;
            }
            if ui.button("폴더 선택").clicked() {
                let dialog = rfd::FileDialog::new().set_directory(&self.prefs.data_path);
                self.ask_file(ui.ctx(), crate::files::Pick::Folder, dialog, |app, path| {
                    app.desktop.data_path_draft = None;
                    app.change_folder(&path.display().to_string());
                });
            }
        });
        if apply {
            if let Some(draft) = self.desktop.data_path_draft.take() {
                self.change_folder(&draft);
            }
        }
        // Shown as applied again when nothing differs.
        if !self.data_path_pending() {
            self.desktop.data_path_draft = None;
        }
    }
}

impl Desktop {
    /// The color the next new memo is shown with.
    pub fn next_new_color(&self) -> Color32 {
        if self.cycle_color {
            PALETTE[self.color_turn % PALETTE.len()]
        } else {
            self.default_color
        }
    }
    /// The color for a memo made now; with colors in turn, the next memo
    /// takes the one after it.
    pub fn take_new_color(&mut self) -> Color32 {
        let c = self.next_new_color();
        if self.cycle_color {
            self.color_turn = (self.color_turn + 1) % PALETTE.len();
        }
        c
    }
}

pub fn color_choices(ui: &mut egui::Ui, color: &mut Color32) {
    let key = ui.make_persistent_id("custom_color_open");
    // All on one line where they fit.
    let gap = 5.;
    let n = PALETTE.len() as f32 + 1.;
    let side = ((ui.available_width() - gap * (n - 1.)) / n)
        .floor()
        .clamp(18., 24.);
    let r = side * 0.5 - 1.;
    let dot = |ui: &mut egui::Ui, fill: Color32, chosen: bool, name: &str| {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, chosen, name)
        });
        let p = ui.painter();
        p.circle_filled(rect.center(), r, fill);
        let line = egui::Stroke::new(1.0_f32, Color32::from_black_alpha(36));
        p.circle_stroke(rect.center(), r, line);
        if chosen || response.has_focus() {
            let ring = egui::Stroke::new(2.0_f32, crate::ui::accent(ui));
            p.circle_stroke(rect.center(), r + 1.5, ring);
        }
        (
            rect,
            response.on_hover_cursor(egui::CursorIcon::PointingHand),
        )
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        for (k, c) in PALETTE.into_iter().enumerate() {
            if dot(ui, c, *color == c, &format!("색 {}", k + 1))
                .1
                .clicked()
            {
                *color = c;
            }
        }
        // Other colors: the picker opens here, inside the same menu. egui's
        // color button opened it as a popup of its own, and a click in it
        // was a click outside the color menu, which then closed.
        let open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        let custom = !PALETTE.contains(color);
        let fill = if custom { *color } else { Color32::WHITE };
        let (rect, response) = dot(ui, fill, custom || open, "다른 색");
        if !custom {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "+",
                egui::FontId::proportional(side * 0.62),
                Color32::from_gray(90),
            );
        }
        if response.on_hover_text("다른 색").clicked() {
            ui.data_mut(|d| d.insert_temp(key, !open));
        }
    });
    if ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        ui.add_space(4.);
        egui::color_picker::color_picker_color32(ui, color, egui::color_picker::Alpha::Opaque);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The first line of a memo becomes its title, and that is often a whole
    /// sentence: it made the dialogs about the memo wider than their windows,
    /// with "적용" and the end of the week out of sight.
    #[test]
    fn a_long_title_leaves_everything_in_a_dialog_in_sight() {
        let mut a = App::sample(Local::now().date_naive());
        a.data.notes[0].title = "다음 주까지 정리해서 보내야 하는 자료와 담당자 목록 ".repeat(2);
        let drop: fn(&mut App, usize) = |a, i| a.pending_date_drop = Some((i, a.day));
        // Also with the smallest and the largest letters of the program.
        for letters in [8., 10., 13., 16.] {
            a.desktop.font_size = letters;
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::program_fonts());
            for (button, open) in [
                ("적용", App::open_schedule as fn(&mut App, usize)),
                ("설정", App::open_reminder),
                ("잠그기", App::ask_lock),
                ("취소", drop),
            ] {
                open(&mut a, 0);
                let draw = |ctx: &egui::Context| {
                    a.look().set_for_program(ctx);
                    a.desktop_dialogs(ctx);
                };
                let windows = crate::ui::tests::windows_with_texts(&ctx, draw);
                let [(size, texts)] = &windows[..] else {
                    panic!("one dialog");
                };
                assert!(texts.iter().any(|t| t.0 == button), "{button}: {texts:?}");
                for (text, at) in texts {
                    let inside = at.right() <= size.x - 12. && at.bottom() <= size.y - 8.;
                    assert!(inside, "{text:?} at {at:?} of {size:?}, {letters}");
                }
                a.desktop.schedule = None;
                a.desktop.reminder_target = None;
                a.desktop.lock_target = None;
                a.pending_date_drop = None;
            }
        }
    }

    /// The wiki shows two memos side by side, each less than 250 points wide
    /// in a small window: the buttons for the text and those for the memo lay
    /// on one another.
    #[test]
    fn preview_selection_opens_sticker_tools_and_clears_host_flags() {
        let mut a = App::sample(Local::now().date_naive());
        let i = a.blank_note();
        a.data.notes[i].body = "abcdef".into();
        a.data.notes[i].document.requested_selection = Some(6..6);
        let ctx = egui::Context::default();
        let key = egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        };
        for events in [vec![], vec![key], vec![]] {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(450., 600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.inline_note(ui, i));
                },
            );
        }
        let key = egui::Id::new("eframe_stable_hover_rects").with(egui::ViewportId::ROOT);
        assert!(ctx
            .data(|d| d.get_temp::<std::sync::Arc<Vec<egui::Rect>>>(key))
            .is_some_and(|r| r.len() >= 7));
        assert!(ctx
            .data(|d| d.get_temp::<bool>(egui::Id::new(crate::composer::HOST_MENU)))
            .is_none());
    }
    #[test]
    fn no_button_of_a_preview_lies_on_another() {
        let cases = (200..=460)
            .step_by(10)
            .flat_map(|w| [(w, 1), (w, 2), (w, 4)]);
        for (width, tabs) in cases {
            let mut a = App::sample(Local::now().date_naive());
            for _ in 1..tabs {
                a.data.notes[0].document.add_tab();
            }
            let ctx = egui::Context::default();
            for _ in 0..3 {
                let size = Vec2::new(width as f32, 420.);
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| a.inline_note(ui, 0));
                });
            }
            let buttons: Vec<egui::Rect> = ctx.viewport(|v| {
                let all = v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter());
                all.filter(|w| w.sense.senses_click() && w.rect.width() < 100.)
                    .map(|w| w.rect)
                    .filter(|r| r.top() > 260. && r.is_positive())
                    .collect()
            });
            // Seven for the text, four for the memo, a tab and a new one.
            assert!(buttons.len() >= 13, "{} at {width}", buttons.len());
            for (k, a) in buttons.iter().enumerate() {
                assert!(a.right() <= width as f32, "{a:?} at {width}, {tabs}");
                for b in &buttons[..k] {
                    let both = a.intersect(*b);
                    let apart = both.width() < 0.5 || both.height() < 0.5;
                    assert!(apart, "{a:?} and {b:?} at {width}, {tabs}");
                }
            }
        }
    }

    fn purge_key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn purge_dialog_accepts_one_fresh_enter_and_consumes_escape() {
        for (focused, opened, key, repeat, expected) in [
            (true, false, egui::Key::Enter, false, (false, false)),
            (true, true, egui::Key::Enter, false, (true, false)),
            (true, true, egui::Key::Enter, true, (false, false)),
            (false, true, egui::Key::Enter, false, (false, false)),
            (true, true, egui::Key::Escape, false, (false, true)),
        ] {
            let ctx = egui::Context::default();
            if repeat {
                let _ = ctx.run(
                    egui::RawInput {
                        events: vec![purge_key(key)],
                        ..Default::default()
                    },
                    |_| {},
                );
            }
            let _ = ctx.run(
                egui::RawInput {
                    focused,
                    events: vec![purge_key(key)],
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(
                        purge_dialog_keys(ctx, opened),
                        expected,
                        "{key:?}, 반복 {repeat}, 활성 {focused}, 열림 {opened}"
                    );
                    assert!(!ctx.input(|input| input.key_pressed(key)));
                },
            );
        }
    }
    #[test]
    fn other_colors_are_picked_inside_the_color_menu_itself() {
        let ctx = egui::Context::default();
        let mut color = PALETTE[0];
        let run = |open: bool, color: &mut Color32| {
            let mut height = 0.;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(300., 600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(220.);
                        let key = ui.make_persistent_id("custom_color_open");
                        ui.data_mut(|d| d.insert_temp(key, open));
                        let top = ui.cursor().top();
                        color_choices(ui, color);
                        height = ui.cursor().top() - top;
                    });
                },
            );
            let popups = ctx.memory(|m| m.any_popup_open());
            (height, popups)
        };
        let (closed, _) = run(false, &mut color);
        let (open, popups) = run(true, &mut color);
        // The picker is laid out in the menu (it grows), not in a popup
        // of its own, whose clicks would close the menu.
        assert!(open > closed + 100., "{closed} -> {open}");
        assert!(!popups);
    }
    #[test]
    fn settings_content_stacks_vertically_inside_its_navigation_row() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1000., 760.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.ppt_settings(ui));
            },
        );
        let find = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        if t.galley.job.text == label {
                            Some(t.pos)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .unwrap()
        };
        let first = find("Windows 시작 시 자동 실행");
        let second = find("첫 화면");
        assert!(second.y > first.y + 5.);
        assert!(second.x < 850.);
    }
    #[test]
    fn a_typed_data_location_applies_only_with_enter_or_the_button() {
        let mut app = App::sample(Local::now().date_naive());
        app.desktop.settings_tab = 6;
        app.prefs.data_path = "C:\\원래".into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let run = |app: &mut App, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1000., 760.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.ppt_settings(ui));
                },
            )
        };
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        let field = egui::Id::new("data_location_field");
        let type_in = |app: &mut App, text: &str| {
            run(app, vec![]);
            ctx.memory_mut(|m| m.request_focus(field));
            run(app, vec![]);
            run(app, vec![egui::Event::Text(text.into())]);
        };
        // Typing moves nothing: the setting waits for Enter or 적용.
        type_in(&mut app, "새");
        assert_eq!(app.prefs.data_path, "C:\\원래", "typing applies nothing");
        assert!(app
            .desktop
            .data_path_draft
            .as_deref()
            .is_some_and(|d| d.contains('새')));
        // Esc drops what was typed.
        run(&mut app, key(egui::Key::Escape));
        run(&mut app, vec![]);
        assert_eq!(app.prefs.data_path, "C:\\원래");
        assert!(
            app.desktop.data_path_draft.is_none(),
            "shown as applied again"
        );
        // Enter applies it.
        type_in(&mut app, "2");
        run(&mut app, key(egui::Key::Enter));
        assert!(app.prefs.data_path.contains('2'), "{}", app.prefs.data_path);
        // So does 적용.
        let applied = app.prefs.data_path.clone();
        type_in(&mut app, "3");
        let out = run(&mut app, vec![]);
        let at = out
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, n)| n.label().is_some_and(|l| l == "적용"))
            .and_then(|(_, n)| n.bounds())
            .map(|b| egui::pos2((b.x0 + b.x1) as f32 / 2., (b.y0 + b.y1) as f32 / 2.))
            .expect("the 적용 button");
        assert_eq!(app.prefs.data_path, applied);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(&mut app, vec![egui::Event::PointerMoved(at), press(true)]);
        run(&mut app, vec![press(false)]);
        assert!(app.prefs.data_path.contains('3'), "{}", app.prefs.data_path);
        assert!(app.desktop.data_path_draft.is_none());
    }

    #[test]
    fn settings_show_inside_the_main_window_and_close_when_another_page_is_chosen() {
        let mut app = App::sample(Local::now().date_naive());
        let ctx = egui::Context::default();
        let texts = |app: &mut App| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1400., 900.),
                    )),
                    ..Default::default()
                },
                |ctx| app.main_ui(ctx),
            );
            let viewports = output.viewport_output.len();
            let text: Vec<String> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect();
            (text, viewports)
        };
        app.settings = true;
        let (text, viewports) = texts(&mut app);
        assert!(text.iter().any(|t| t == "Windows 시작 시 자동 실행"));
        assert_eq!(viewports, 1, "no separate window for the settings");
        app.page = 1;
        let (text, _) = texts(&mut app);
        assert!(!app.settings, "choosing another page leaves the settings");
        assert!(!text.iter().any(|t| t == "Windows 시작 시 자동 실행"));
    }
    #[test]
    fn first_real_line_becomes_title_without_consuming_project_directive() {
        let mut title = String::new();
        let body = "#프로젝트 \n\n첫 제목\n본문이에요".to_owned();
        infer_title(&mut title, &body);
        assert_eq!(title, "첫 제목");
        assert_eq!(
            body, "#프로젝트 \n\n첫 제목\n본문이에요",
            "the line stays in the body"
        );
        infer_title(&mut title, &body);
        assert_eq!(title, "첫 제목");
    }
    #[test]
    fn a_first_line_list_item_gives_the_title_without_its_marker_and_stays_in_the_body() {
        let mut title = String::new();
        let mut body = "1. 첫 항목\n2. 둘째".to_owned();
        infer_title(&mut title, &body);
        assert_eq!(title, "첫 항목");
        assert_eq!(body, "1. 첫 항목\n2. 둘째");
        // a title that is there is left alone, even when the body changes
        body = "  1. 바뀜\n".into();
        infer_title(&mut title, &body);
        assert_eq!(title, "첫 항목");
        // marker-only lines are skipped; bullets and indentation do not matter
        let mut title = String::new();
        let body = "  1. \n    - 글머리 항목\n".to_owned();
        infer_title(&mut title, &body);
        assert_eq!(title, "글머리 항목");
        assert_eq!(body, "  1. \n    - 글머리 항목\n");
        // an ordinary first line is copied up too and stays in the body
        let mut title = String::new();
        let body = "그냥 제목\n1. 항목".to_owned();
        infer_title(&mut title, &body);
        assert_eq!(
            (title.as_str(), body.as_str()),
            ("그냥 제목", "그냥 제목\n1. 항목")
        );
    }
    #[test]
    fn trash_restore_keeps_original_identity_and_body() {
        let mut app = App::sample(Local::now().date_naive());
        let body = app.data.notes[0].body.clone();
        app.trash_note(0);
        assert!(app.data.notes[0].deleted);
        app.restore_note(0);
        assert!(!app.data.notes[0].deleted);
        assert_eq!(app.data.notes[0].body, body);
    }
}
