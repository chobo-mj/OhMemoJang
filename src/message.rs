//! Short messages about what was just done, shown in the window where it was
//! done, with a button that takes it back where that is possible.
use crate::*;
use model::Note;
use std::collections::BTreeMap;

/// When a memo is due: everything a drop or "일정 빼기" can change.
#[derive(Clone, Debug, PartialEq)]
pub struct Schedule {
    date: Option<NaiveDate>,
    deadline: bool,
    duration: u16,
    time: chrono::NaiveTime,
    untimed: bool,
    end_time: Option<chrono::NaiveTime>,
    repeat: repeat::Repeat,
    recurring: bool,
    done: bool,
    completed: Option<chrono::NaiveDateTime>,
    occurrence_completed: BTreeMap<NaiveDate, chrono::NaiveDateTime>,
    occurrence_comments: BTreeMap<NaiveDate, Vec<String>>,
}
impl Schedule {
    pub fn of(n: &Note) -> Self {
        Self {
            date: n.date,
            deadline: n.deadline,
            duration: n.duration,
            time: n.time,
            untimed: n.untimed,
            end_time: n.end_time,
            repeat: n.repeat,
            recurring: n.recurring,
            done: n.done,
            completed: n.completed,
            occurrence_completed: n.occurrence_completed.clone(),
            occurrence_comments: n.occurrence_comments.clone(),
        }
    }
    pub fn give(self, n: &mut Note) {
        n.date = self.date;
        n.deadline = self.deadline;
        n.duration = self.duration;
        n.time = self.time;
        n.untimed = self.untimed;
        n.end_time = self.end_time;
        n.repeat = self.repeat;
        n.recurring = self.recurring;
        n.done = self.done;
        n.completed = self.completed;
        n.occurrence_completed = self.occurrence_completed;
        n.occurrence_comments = self.occurrence_comments;
    }
}

/// The name of the button.
pub(crate) const TAKE_BACK: &str = "되돌리기";

/// What "되돌리기" takes back.
pub enum Undo {
    Schedule(usize, Box<Schedule>),
    /// Memos that went to the trash; with whether each was open.
    Trash(Vec<(usize, bool)>),
    /// The wiki's folders, and where every wiki memo was in them.
    Folders(Box<WikiPlaces>),
    /// One of "내 휴일", and one of "내 기념일" with its place.
    DayOff(holidays::MyHoliday),
    MyDay(usize, Box<anniversary::MyDay>),
    /// All vacations, as they were.
    Vacations(Vec<vacation::Vacation>),
    /// The calendar or the notebook hides at an edge.
    Panel(Box<studio::edge::PanelWas>),
    /// A project's color, and that of its memos.
    #[cfg(not(feature = "catalog-revamp"))]
    ProjectColor,
    /// The last step in the history of the old views.
    #[cfg(not(feature = "catalog-revamp"))]
    Catalog,
}

/// The wiki as it was before a folder or a tab was deleted.
pub struct WikiPlaces {
    folders: Vec<extras::Folder>,
    open: std::collections::HashSet<usize>,
    /// Memo, folder, tab, in the trash.
    memos: Vec<(usize, Option<usize>, Option<usize>, bool)>,
    /// The tabs deleted and hidden, and the one shown.
    deleted_tabs: std::collections::HashSet<usize>,
    hidden_tabs: std::collections::HashSet<usize>,
    tab: usize,
    /// How it was left: changed since, it is not put back any more.
    after: u64,
}

impl App {
    pub fn wiki_places(&self) -> WikiPlaces {
        let notes = self.data.notes.iter().enumerate();
        WikiPlaces {
            folders: self.extra.folders.clone(),
            open: self.extra.folder_open.clone(),
            memos: notes
                .filter(|(_, n)| n.wiki && !n.purged)
                .map(|(i, n)| (i, n.folder, n.wiki_tab, n.deleted))
                .collect(),
            deleted_tabs: self.extra.deleted_wiki_tabs.clone(),
            hidden_tabs: self.extra.hidden_wiki_tabs.clone(),
            tab: self.extra.wiki_tab,
            after: 0,
        }
    }
    /// What a deletion in the wiki changes.
    fn wiki_print(&self) -> u64 {
        let folders = self.extra.folders.iter();
        let notes = self.data.notes.iter().enumerate();
        let mut tabs: Vec<_> = self.extra.deleted_wiki_tabs.iter().collect();
        tabs.sort_unstable();
        lists::key((
            folders
                .map(|f| (&f.title, f.parent, f.tab))
                .collect::<Vec<_>>(),
            notes
                .filter(|(_, n)| n.wiki)
                .map(|(i, n)| (i, n.folder, n.wiki_tab, n.deleted, n.purged))
                .collect::<Vec<_>>(),
            tabs,
        ))
    }
    /// `say_undoable` for a deletion in the wiki.
    pub(crate) fn say_wiki_undoable(&mut self, text: String, mut was: WikiPlaces) {
        was.after = self.wiki_print();
        self.say_undoable(text, Undo::Folders(Box::new(was)));
    }
    /// Takes back what the message on the screen offers to, if it is a
    /// matter of its own (not of the lists' history).
    pub(crate) fn take_back_said(&mut self) -> bool {
        let said = (self.undo.as_ref()).is_some_and(|(text, _)| *text == self.toast);
        if !said || self.toast.is_empty() {
            return false;
        }
        self.message_pressed();
        true
    }
    /// Ctrl+Z that nothing else wanted: what the message offers to take
    /// back. On the wiki page also later, as long as nothing was moved there
    /// since.
    pub(crate) fn undo_key(&mut self, ctx: &egui::Context) {
        let ctrl = egui::Modifiers::CTRL;
        // A folder of the wiki that was clicked has the keyboard for Delete.
        let row = ctx.data(|d| d.get_temp::<egui::Id>(refinements::wiki_row_id()));
        let busy =
            |m: &egui::Memory| m.focused().is_some_and(|id| Some(id) != row) || m.any_popup_open();
        if ctx.memory(busy) || !ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::Z)) {
            return;
        }
        // "다시 실행" is not for Ctrl+Z: twice is not to and fro.
        if !self.toast.is_empty() && self.message_button() == Some(TAKE_BACK) {
            self.message_pressed();
            return;
        }
        let later =
            |undo: &Undo| matches!(undo, Undo::Folders(was) if was.after == self.wiki_print());
        if self.page == 1 && self.undo.as_ref().is_some_and(|(_, undo)| later(undo)) {
            if let Some((_, undo)) = self.undo.take() {
                self.take_back(undo);
            }
        }
    }
    /// Tells what was done; the button beside it takes it back.
    pub fn say_undoable(&mut self, text: String, undo: Undo) {
        self.undo = Some((text.clone(), undo));
        self.toast = text;
        // The same words again are a new message.
        self.toast_shown = (String::new(), 0.);
    }
    pub(crate) fn take_back(&mut self, undo: Undo) {
        match undo {
            Undo::Schedule(i, was) => {
                if let Some(n) = self.data.notes.get_mut(i) {
                    was.give(n);
                }
            }
            #[cfg(not(feature = "catalog-revamp"))]
            Undo::ProjectColor => self.take_back_project_color(),
            #[cfg(not(feature = "catalog-revamp"))]
            Undo::Catalog => self.catalog_history(false),
            Undo::Folders(was) if was.after != self.wiki_print() => {
                self.toast = "그 뒤에 위키가 바뀌어 되돌릴 수 없어요".into();
                return;
            }
            Undo::Folders(was) => {
                self.extra.folders = was.folders;
                self.extra.folder_open = was.open;
                self.extra.folder_selected = None;
                self.extra.deleted_wiki_tabs = was.deleted_tabs;
                self.extra.hidden_wiki_tabs = was.hidden_tabs;
                self.extra.wiki_tab = was.tab;
                for (i, folder, tab, deleted) in was.memos {
                    if self.data.notes.get(i).is_none_or(|n| n.purged) {
                        continue;
                    }
                    if !deleted {
                        self.desktop.deleted_at.remove(&i);
                    }
                    let n = &mut self.data.notes[i];
                    (n.folder, n.wiki_tab, n.deleted) = (folder, tab, deleted);
                }
            }
            Undo::DayOff(day) => {
                self.extra.my_holidays.push(day);
                self.extra.my_holidays.sort_by_key(|h| h.date);
                self.own_days_changed();
            }
            Undo::MyDay(at, mut day) => {
                let days = &mut self.extra.my_days;
                // One added since may have its number.
                if days.iter().any(|d| d.id == day.id) {
                    day.id = anniversary::free_id(days);
                }
                days.insert(at.min(days.len()), *day);
                self.own_days_changed();
            }
            Undo::Vacations(was) => {
                self.extra.vacations.rest();
                self.extra.vacations.list = was;
                self.own_days_changed();
            }
            Undo::Panel(was) => self.take_back_panel(*was),
            Undo::Trash(memos) => {
                for (i, open) in memos {
                    if self.data.notes.get(i).is_none_or(|n| !n.deleted) {
                        continue;
                    }
                    self.restore_note(i);
                    if let Some(w) = self.studio.windows.get_mut(&i).filter(|_| open) {
                        w.bring_back();
                    }
                }
            }
        }
        lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.saving.request();
    }

    /// The name of the message's button, if it has one.
    fn message_button(&self) -> Option<&'static str> {
        #[cfg(feature = "catalog-revamp")]
        if let Some(name) = self.catalog_toast_button() {
            return Some(name);
        }
        let mine = self.undo.as_ref().is_some_and(|(t, _)| *t == self.toast);
        mine.then_some(TAKE_BACK)
    }
    fn message_pressed(&mut self) {
        #[cfg(feature = "catalog-revamp")]
        if self.catalog_toast_button().is_some() {
            self.catalog_toast_press();
            return;
        }
        if let Some((_, undo)) = self.undo.take() {
            self.toast.clear();
            self.take_back(undo);
        }
    }

    /// Shows the message in a window of its own, over the lower edge of the
    /// window the user is working in, or below it if it is a small one.
    pub fn message_window(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.toast.is_empty() {
            return;
        }
        if self.toast_shown.0 != self.toast {
            self.toast_shown = (self.toast.clone(), now);
        }
        let button = self.message_button();
        let life = if button.is_some() { 7. } else { 3.2 };
        let left = life - (now - self.toast_shown.1);
        if left <= 0. {
            self.toast.clear();
            return;
        }
        let font = egui::FontId::proportional(13.);
        let width = |s: &str| {
            ctx.fonts(|f| f.layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE))
                .size()
                .x
        };
        let text = shorten(&self.toast, 70);
        let size = Vec2::new(
            (width(&text) + button.map_or(0., |b| width(b) + 22.) + 30.).ceil(),
            36.,
        );
        let (mut pressed, mut hovered) = (false, false);
        let mut draw = |ui: &mut egui::Ui, rect: egui::Rect| {
            let fill = Color32::from_rgb(44, 43, 41);
            ui.painter().rect_filled(rect, 9., fill);
            ui.painter().text(
                rect.left_center() + Vec2::new(15., 0.),
                egui::Align2::LEFT_CENTER,
                &text,
                font.clone(),
                Color32::WHITE,
            );
            let Some(name) = button else {
                return;
            };
            let place = egui::Rect::from_min_max(
                egui::pos2(rect.right() - width(name) - 26., rect.top() + 4.),
                rect.max - Vec2::splat(4.),
            );
            let r = ui.interact(place, ui.id().with("undo"), egui::Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            if r.hovered() {
                ui.painter()
                    .rect_filled(place, 6., Color32::from_white_alpha(28));
            }
            ui.painter().text(
                place.center(),
                egui::Align2::CENTER_CENTER,
                name,
                font.clone(),
                Color32::from_rgb(255, 196, 120),
            );
            pressed = r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            hovered = ui.rect_contains_pointer(rect);
        };
        if cfg!(test) {
            // Without windows of their own.
            let at = ctx.screen_rect().center_bottom() - Vec2::new(size.x * 0.5, 64.);
            egui::Area::new(egui::Id::new("message"))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .show(ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    draw(ui, rect);
                });
        } else {
            // A window that has just hidden at an edge says so on its monitor.
            let said = self.said_at();
            let host = || {
                let hwnd = chrome::host(ctx)?.hwnd;
                let r = win_style::rect_of(hwnd);
                Some((r?, win_style::scale_of(hwnd)))
            };
            let Some((over, scale)) = said.or_else(host) else {
                // Nobody is looking: gone when its time is over.
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
                return;
            };
            let small = over.height() < 420. * scale;
            let below = if small { -8. } else { size.y + 26. };
            let at = egui::pos2(
                over.center().x - size.x * scale * 0.5,
                over.bottom() - below * scale,
            );
            let at = native_window::screen_at(over.center()).map_or(at, |s| {
                native_window::fit_position(at, size * scale, s.work)
            });
            let id = egui::ViewportId::from_hash_of("message");
            native_window::keep_at(ctx, id, at, size);
            let builder = egui::ViewportBuilder::default()
                .with_title("OhMemoJang · 알림")
                .with_decorations(false)
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_transparent(true)
                .with_window_level(egui::WindowLevel::AlwaysOnTop);
            ctx.show_viewport_immediate(id, builder, |ctx, _| {
                win_style::shape(ctx, (left / 0.3).min(1.) as f32);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| draw(ui, ui.max_rect()));
            });
        }
        if pressed {
            self.message_pressed();
            ctx.request_repaint();
            return;
        }
        // It stays while the pointer is on it.
        if hovered && button.is_some() {
            self.toast_shown.1 = now - (life - 1.5);
        }
        // Drawn again only to fade away.
        let wait = if left > 0.3 { left - 0.3 } else { 0.05 };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_taken_out_comes_back_whole() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let mut a = App::sample(day);
        let n = &mut a.data.notes[0];
        n.duration = 3;
        n.occurrence_completed
            .insert(day, day.and_hms_opt(9, 0, 0).unwrap());
        n.repeat = repeat::Repeat::default();
        n.recurring = true;
        let was = Schedule::of(&a.data.notes[0]);
        a.unschedule(0);
        assert_ne!(Schedule::of(&a.data.notes[0]), was);
        assert_eq!(a.message_button(), Some("되돌리기"));
        a.message_pressed();
        assert_eq!(Schedule::of(&a.data.notes[0]), was);
        assert_eq!(a.message_button(), None);
        // Another message has no such button.
        a.unschedule(0);
        a.toast = "저장했어요".into();
        assert_eq!(a.message_button(), None);
    }

    #[test]
    fn a_day_comes_back_beside_one_added_since() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let mut a = App::sample(today);
        let day = |name: &str| anniversary::MyDay {
            id: 100,
            name: name.into(),
            ..Default::default()
        };
        a.extra.my_days.push(day("새 기념일"));
        a.take_back(Undo::MyDay(5, Box::new(day("지운 기념일"))));
        let ids: Vec<u32> = a.extra.my_days.iter().map(|d| d.id).collect();
        assert_eq!(ids, [1, 2, 3, 4, 5, 101, 100]);
    }

    #[test]
    fn a_memo_in_the_trash_comes_back_with_its_window() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let mut a = App::sample(day);
        a.open_sticker(1, None);
        a.trash_note(1);
        assert!(a.data.notes[1].deleted && !a.studio.windows[&1].open);
        a.message_pressed();
        assert!(!a.data.notes[1].deleted && a.studio.windows[&1].open);
    }
}
