//! Vacations: green boxes over the date line of the calendar's days. A
//! stretch of days is one box, whose ends and place are changed with the
//! pointer like those of a schedule; its word is written in place.
use crate::date_line::{Grid, LINE};
use crate::*;
use calendar_dock::StandFeature;
use egui::{pos2, Color32, FontId, Rect, Sense, Stroke};
use serde::{Deserialize, Serialize};

pub const GREEN: Color32 = Color32::from_rgb(0, 112, 74);
const WORD: &str = "휴가";
/// The width in which a word can be written.
const WRITING: f32 = 120.;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vacation {
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub name: String,
}

impl Vacation {
    fn new(a: NaiveDate, b: NaiveDate, name: &str) -> Self {
        Self {
            first: a.min(b),
            last: a.max(b),
            name: name.into(),
        }
    }
    pub fn has(&self, day: NaiveDate) -> bool {
        (self.first..=self.last).contains(&day)
    }
    pub fn word(&self) -> &str {
        match self.name.trim() {
            "" => WORD,
            name => name,
        }
    }
    /// As messages call it: "휴가", "‘제주도’ 휴가".
    fn called(&self) -> String {
        match self.word() {
            WORD => WORD.into(),
            word => format!("‘{}’ 휴가", shorten(word, 16)),
        }
    }
    fn days(&self) -> String {
        let first = self.first.format("%-m월 %-d일");
        if self.first == self.last {
            first.to_string()
        } else {
            format!("{first} ~ {}", self.last.format("%-m월 %-d일"))
        }
    }
}

/// `list` with `it` where it lies: the others lose those days.
fn placed(list: &[Vacation], it: Vacation) -> Vec<Vacation> {
    let mut out = vec![];
    for v in list {
        if v.last < it.first || it.last < v.first {
            out.push(v.clone());
            continue;
        }
        if let Some(last) = it.first.pred_opt().filter(|d| *d >= v.first) {
            out.push(Vacation { last, ..v.clone() });
        }
        if let Some(first) = it.last.succ_opt().filter(|d| *d <= v.last) {
            out.push(Vacation { first, ..v.clone() });
        }
    }
    out.push(it);
    out.sort_by_key(|v| v.first);
    out
}

/// Boxes that touch and say the same are one.
fn joined(list: Vec<Vacation>) -> Vec<Vacation> {
    let mut out: Vec<Vacation> = vec![];
    for v in list {
        match out.last_mut() {
            Some(o) if o.last.succ_opt() == Some(v.first) && o.word() == v.word() => {
                o.last = v.last;
            }
            _ => out.push(v),
        }
    }
    out
}

/// As saved: whatever order the days are in, none belongs to two.
pub fn loaded(saved: &[Vacation]) -> Vec<Vacation> {
    let each = saved
        .iter()
        .map(|v| Vacation::new(v.first, v.last, &v.name));
    each.fold(vec![], |list, v| placed(&list, v))
}

#[derive(Default)]
pub struct Vacations {
    pub list: Vec<Vacation>,
    edit: Option<Edit>,
    asked: Option<Asked>,
    drag: Option<Drag>,
    /// The day whose buttons are shown below its line, not to cover the word.
    below: Option<(egui::ViewportId, NaiveDate)>,
}

/// A word being written.
struct Edit {
    viewport: egui::ViewportId,
    /// The first day of its box, and the one whose row it is written in.
    first: NaiveDate,
    at: NaiveDate,
    before: String,
    fresh: bool,
}

/// A word being written in a window of its own.
struct Asked {
    /// The first day of its box.
    first: NaiveDate,
    name: String,
    fresh: bool,
}

struct Drag {
    viewport: egui::ViewportId,
    kind: Kind,
    was: Vacation,
    before: Vec<Vacation>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Carried by this day.
    Move(NaiveDate),
    /// An end; the other one stays.
    End(NaiveDate),
}

impl Vacations {
    pub fn on(&self, day: NaiveDate) -> Option<&Vacation> {
        self.list.iter().find(|v| v.has(day))
    }
    /// Nothing is being written or dragged any more.
    pub fn rest(&mut self) {
        self.edit = None;
        self.asked = None;
        self.drag = None;
        self.below = None;
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// Something is carried, or written in this window.
    pub fn busy(&self, viewport: egui::ViewportId) -> bool {
        self.dragging() || self.edit.as_ref().is_some_and(|e| e.viewport == viewport)
    }
    /// A word is being written on this day.
    pub fn writing(&self, viewport: egui::ViewportId, day: NaiveDate) -> bool {
        (self.edit.as_ref()).is_some_and(|e| e.viewport == viewport && e.at == day)
    }
}

/// A word is written over right away, as when a file is renamed.
fn select_all(ui: &egui::Ui, mut field: egui::text_edit::TextEditOutput, text: &str) {
    field.response.request_focus();
    let all = egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(text.chars().count()),
    );
    field.state.cursor.set_char_range(Some(all));
    field.state.store(ui.ctx(), field.response.id);
}

/// The part of a box in one row of the calendar.
pub struct Strip {
    pub first: NaiveDate,
    /// The first and the last slot it covers.
    pub from: usize,
    to: usize,
    rect: Rect,
    response: egui::Response,
    /// Where the word stands, once it was drawn.
    pub word: Option<Rect>,
    /// It has told something about the place under the pointer.
    told: bool,
}

impl Strip {
    pub fn covers(&self, slot: usize) -> bool {
        (self.from..=self.to).contains(&slot)
    }
    pub fn ends_at(&self, slot: usize) -> bool {
        self.to == slot
    }
    /// The word is under the pointer.
    pub fn pointed(&self) -> bool {
        let at = self.response.hover_pos();
        self.word.zip(at).is_some_and(|(w, p)| w.contains(p))
    }
    /// A tooltip while the pointer is at `place`.
    pub fn tell(&mut self, place: Rect, text: &str) {
        if self.response.hover_pos().is_some_and(|p| place.contains(p)) {
            self.response.clone().on_hover_text(text);
            self.told = true;
        }
    }
}

impl App {
    /// The list is another one now; `undo` takes it back.
    fn vacations_now(&mut self, list: Vec<Vacation>, said: Option<String>) {
        let before = std::mem::replace(&mut self.extra.vacations.list, list);
        self.own_days_changed();
        match said {
            Some(text) => self.say_undoable(text, message::Undo::Vacations(before)),
            None => self.forget_vacation_undo(),
        }
    }
    /// What would be taken back is not how it was before the last change.
    fn forget_vacation_undo(&mut self) {
        if matches!(self.undo, Some((_, message::Undo::Vacations(_)))) {
            self.undo = None;
        }
    }

    /// [휴] on a day: a vacation, or none any more.
    pub fn toggle_vacation(&mut self, day: NaiveDate) {
        let list = &self.extra.vacations.list;
        let one = Vacation::new(day, day, WORD);
        let mut new = placed(list, one.clone());
        if self.extra.vacations.on(day).is_some() {
            new.retain(|v| *v != one);
            let text = format!("{}을 휴가에서 뺐어요", day.format("%-m월 %-d일"));
            self.vacations_now(new, Some(text));
        } else {
            self.vacations_now(joined(new), None);
        }
    }

    fn delete_vacation(&mut self, first: NaiveDate) {
        let mut list = self.extra.vacations.list.clone();
        if let Some(k) = list.iter().position(|v| v.first == first) {
            let gone = list.remove(k);
            let text = format!("{}를 지웠어요 ({})", gone.called(), gone.days());
            self.vacations_now(list, Some(text));
        }
    }

    /// The boxes of the grid, under the numbers of its days.
    pub(crate) fn vacation_strips(&mut self, ui: &mut egui::Ui, grid: Grid) -> Vec<Strip> {
        self.vacation_drag_step(ui, grid);
        let viewport = ui.ctx().viewport_id();
        let can_move = self.stand_allows(StandFeature::Move);
        let can_ask = self.stand_allows(StandFeature::Band);
        let tiles = ui::variant(ui) == 2;
        let mut strips = vec![];
        let mut start = None;
        let mut delete = None;
        let mut rename = None;
        let moving = match &self.extra.vacations.drag {
            Some(d) if matches!(d.kind, Kind::Move(_)) => Some(d.was.first),
            _ => None,
        };
        for v in &self.extra.vacations.list {
            for row in 0..grid.rows {
                let (sunday, _) = grid.cell(row * 7);
                let saturday = sunday + chrono::Duration::days(6);
                if v.last < sunday || saturday < v.first {
                    continue;
                }
                let column = |day: NaiveDate| (day - sunday).num_days().clamp(0, 6) as usize;
                let (from, to) = (row * 7 + column(v.first), row * 7 + column(v.last));
                let (opens, closes) = (v.first >= sunday, v.last <= saturday);
                let whole = grid.cell(from).1.union(grid.cell(to).1);
                let inset = if tiles { 2. } else { 1. };
                let rect = Rect::from_min_max(
                    pos2(
                        whole.left() + if opens { inset } else { 0. },
                        whole.top() + inset,
                    ),
                    pos2(
                        whole.right() - if closes { inset } else { 0. },
                        whole.top() + LINE - 1.5,
                    ),
                );
                // The corners of the grid itself are round too.
                let r = |round: bool| if round { 7 } else { 0 };
                let corners = egui::CornerRadius {
                    nw: r(opens || from == 0),
                    sw: r(opens),
                    ne: r(closes || to == 6),
                    se: r(closes),
                };
                let response = ui
                    .interact(
                        rect,
                        ui.id().with(("vacation", v.first, row)),
                        if can_move {
                            Sense::click_and_drag()
                        } else {
                            Sense::click()
                        },
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if can_ask {
                    crate::float::context_menu(&response, 150., |ui| {
                        if ui.button("이름 바꾸기").clicked() {
                            rename = Some((v.first, grid.cell(from).0));
                            ui.close_menu();
                        }
                        if ui.button("휴가 삭제").clicked() {
                            delete = Some(v.first);
                            ui.close_menu();
                        }
                    });
                }
                let other = |slot: usize| {
                    self.prefs.cal_weeks == 0 && grid.cell(slot).0.month() != self.month.month()
                };
                let fade = if other(from) && other(to) { 0.6 } else { 1. };
                let mut painter = ui.painter().clone();
                if moving == Some(v.first) {
                    painter.multiply_opacity(0.35);
                }
                let fill = if response.hovered() {
                    ui::lerp_color(GREEN, Color32::BLACK, 0.08)
                } else {
                    GREEN
                };
                let fill = ui::lerp_color(ui.visuals().panel_fill, fill, fade);
                painter.rect_filled(rect, corners, fill);
                if response.drag_started_by(egui::PointerButton::Primary) {
                    let at = ui.input(|i| i.pointer.press_origin());
                    if let Some(at) = at {
                        start = Some((v.clone(), Kind::Move(grid.day(at))));
                    }
                }
                // Its ends, as those of a schedule.
                for (open, left) in [(opens, true), (closes, false)] {
                    if !open || !can_move {
                        continue;
                    }
                    let mut edge = rect;
                    if left {
                        edge.max.x = rect.left() + 7.;
                    } else {
                        edge.min.x = rect.right() - 7.;
                    }
                    let id = ui.id().with(("vacation_end", v.first, left));
                    let r = ui
                        .interact(edge, id, Sense::drag())
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    if r.hovered() || r.dragged() {
                        let x = if left {
                            edge.left() + 2.5
                        } else {
                            edge.right() - 2.5
                        };
                        ui.painter().line_segment(
                            [pos2(x, rect.top() + 7.), pos2(x, rect.bottom() - 7.)],
                            Stroke::new(2_f32, Color32::from_white_alpha(150)),
                        );
                    }
                    if r.drag_started() {
                        start = Some((v.clone(), Kind::End(if left { v.last } else { v.first })));
                    }
                }
                strips.push(Strip {
                    first: v.first,
                    from,
                    to,
                    rect,
                    response,
                    word: None,
                    told: false,
                });
            }
        }
        if let Some((was, kind)) = start {
            self.finish_word();
            // The box may have been joined to another by its new word.
            let day = was.first;
            if let Some(was) = self.extra.vacations.on(day).cloned() {
                self.extra.vacations.drag = Some(Drag {
                    viewport,
                    kind,
                    was,
                    before: self.extra.vacations.list.clone(),
                });
            }
        }
        if let Some((first, at)) = rename {
            self.finish_word();
            self.write_word(viewport, first, at);
        }
        if let Some(first) = delete {
            self.finish_word();
            self.delete_vacation(first);
        }
        strips
    }

    /// The pointer holds a box or one of its ends.
    fn vacation_drag_step(&mut self, ui: &egui::Ui, grid: Grid) {
        let viewport = ui.ctx().viewport_id();
        let Some(drag) = self
            .extra
            .vacations
            .drag
            .take_if(|d| d.viewport == viewport)
        else {
            return;
        };
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.extra.vacations.list = drag.before;
            self.own_days_changed();
            return;
        }
        let at = ui.input(|i| i.pointer.interact_pos());
        let over = at.filter(|p| grid.all.intersect(ui.clip_rect()).contains(*p));
        let down = ui.input(|i| i.pointer.primary_down());
        let was = &drag.was;
        let target = match drag.kind {
            Kind::Move(grab) => over.and_then(|p| {
                let by = grid.day(p) - grab;
                let first = was.first.checked_add_signed(by)?;
                Some(Vacation::new(
                    first,
                    was.last.checked_add_signed(by)?,
                    &was.name,
                ))
            }),
            // An end goes along the edge of the grid too.
            Kind::End(anchor) => at.map(|p| Vacation::new(anchor, grid.day(p), &was.name)),
        };
        let without = drag.before.iter().filter(|v| *v != was).cloned();
        let others: Vec<Vacation> = without.collect();
        if !down {
            let new = target.unwrap_or_else(|| was.clone());
            let changed = (new != *was).then(|| {
                let what = new.called();
                match drag.kind {
                    Kind::Move(_) => format!("{what}를 {}로 옮겼어요", new.days()),
                    Kind::End(_) => format!("{what}를 {}로 바꿨어요", new.days()),
                }
            });
            self.extra.vacations.list = drag.before;
            if changed.is_some() {
                self.vacations_now(joined(placed(&others, new)), changed);
            } else {
                self.own_days_changed();
            }
            return;
        }
        match (drag.kind, target) {
            (Kind::End(_), Some(new)) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                let list = placed(&others, new);
                if self.extra.vacations.list != list {
                    self.extra.vacations.list = list;
                    self.own_days_changed();
                }
            }
            (Kind::Move(_), Some(new)) => {
                for slot in 0..grid.rows * 7 {
                    let (day, cell) = grid.cell(slot);
                    if new.has(day) {
                        let mut strip = cell;
                        strip.max.y = cell.top() + LINE - 1.5;
                        let hint = GREEN.gamma_multiply(0.22);
                        ui.painter().rect_filled(strip, 0., hint);
                    }
                    if at.is_some_and(|p| cell.contains(p)) {
                        ui.painter().rect_stroke(
                            cell.shrink(2.),
                            4.,
                            Stroke::new(2.0_f32, ui::accent(ui)),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            _ => ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing),
        }
        self.extra.vacations.drag = Some(drag);
    }

    /// After the days were drawn: clicks on the boxes, the one that is
    /// carried, and the word being written.
    pub(crate) fn vacation_words(&mut self, ui: &mut egui::Ui, grid: Grid, strips: &[Strip]) {
        self.word_editor(ui, grid, strips);
        let viewport = ui.ctx().viewport_id();
        let can_ask = self.stand_allows(StandFeature::Band);
        let can_move = self.stand_allows(StandFeature::Move);
        for strip in strips {
            if strip.pointed() && can_ask && !self.extra.vacations.dragging() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            } else if !strip.told && can_move {
                let tip = "끌어서 옮기고, 끝을 끌어 늘려요";
                strip.response.clone().on_hover_text(tip);
            }
            let Some(at) = strip.response.interact_pointer_pos() else {
                continue;
            };
            if strip.response.clicked() {
                if strip.word.is_some_and(|w| w.contains(at)) && can_ask {
                    self.finish_word();
                    let day = grid.cell(strip.from).0;
                    self.write_word(viewport, strip.first, day);
                } else {
                    self.day = grid.day(at);
                }
            }
        }
        let Some(drag) = &self.extra.vacations.drag else {
            return;
        };
        let Kind::Move(grab) = drag.kind else { return };
        let held = |s: &&Strip| {
            s.first == drag.was.first && (grid.cell(s.from).0..=grid.cell(s.to).0).contains(&grab)
        };
        let from = ui.input(|i| i.pointer.press_origin());
        let at = ui.input(|i| i.pointer.interact_pos());
        if let Some(((strip, from), at)) = strips.iter().find(held).zip(from).zip(at) {
            let rect = strip.rect.translate(at - from);
            let floating = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                ui.id().with("moving_vacation"),
            ));
            floating.rect_filled(rect, 7., GREEN);
            let mut job = egui::text::LayoutJob::simple_singleline(
                drag.was.word().into(),
                FontId::proportional(11.),
                Color32::WHITE,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 14.);
            let word = ui.fonts(|f| f.layout_job(job));
            let at = rect.left_center() + Vec2::new(9., -word.size().y / 2.);
            floating.galley(at, word, Color32::WHITE);
        }
    }

    fn write_word(&mut self, viewport: egui::ViewportId, first: NaiveDate, at: NaiveDate) {
        let own = self.extra.vacations.on(first).filter(|v| v.first == first);
        let Some(name) = own.map(|v| v.name.clone()) else {
            return;
        };
        let fresh = true;
        if self.cal.painting && self.cal.standing_active() {
            // The calendar on the desktop never has the keyboard.
            self.extra.vacations.asked = Some(Asked { first, name, fresh });
            self.desktop.focus_dialog = true;
            return;
        }
        self.extra.vacations.edit = Some(Edit {
            viewport,
            first,
            at,
            before: name,
            fresh,
        });
    }
    /// The word stays as it is now written, in its place or in its window.
    fn finish_word(&mut self) {
        if let Some(asked) = self.extra.vacations.asked.take() {
            let mut list = self.extra.vacations.list.clone();
            let own = list.iter_mut().find(|v| v.first == asked.first);
            if let Some(v) = own.filter(|v| v.name != asked.name) {
                v.name = asked.name;
                v.name = v.word().to_owned();
                self.vacations_now(joined(list), None);
            }
        }
        let Some(edit) = self.extra.vacations.edit.take() else {
            return;
        };
        let list = &mut self.extra.vacations.list;
        if let Some(v) = list.iter_mut().find(|v| v.first == edit.first) {
            v.name = v.word().to_owned();
            if v.name != edit.before {
                let list = joined(list.clone());
                self.vacations_now(list, None);
            }
        }
    }
    /// The window a word is written in for the calendar on the desktop.
    pub(crate) fn vacation_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut asked) = self.extra.vacations.asked.take() else {
            return;
        };
        let (mut open, mut answer) = (true, None);
        // Its two rows grow with the letters more than its width has to.
        let larger = (self.desktop.font_size - 10.).max(0.);
        let size = [280., 92. + 2. * larger];
        ui::dialog(
            ctx,
            "vacation",
            "휴가 이름",
            size,
            true,
            &mut open,
            |ui| {
                let field = egui::TextEdit::singleline(&mut asked.name)
                    .hint_text(WORD)
                    .char_limit(60)
                    .margin(egui::Margin::symmetric(10, 7))
                    .desired_width(f32::INFINITY);
                let out = field.show(ui);
                if std::mem::take(&mut asked.fresh) {
                    select_all(ui, out, &asked.name);
                } else if out.response.lost_focus() {
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    answer = enter.then_some(true);
                }
                let (save, cancel) = ui::dialog_buttons(ui, "저장", "취소");
                answer = match (save, cancel) {
                    (true, _) => Some(true),
                    (_, true) => Some(false),
                    _ => answer,
                };
            },
        );
        if open && answer != Some(false) {
            self.extra.vacations.asked = Some(asked);
        }
        if answer == Some(true) {
            self.finish_word();
        }
    }
    fn word_editor(&mut self, ui: &mut egui::Ui, grid: Grid, strips: &[Strip]) {
        let viewport = ui.ctx().viewport_id();
        let Some(edit) = self
            .extra
            .vacations
            .edit
            .take_if(|e| e.viewport == viewport)
        else {
            return;
        };
        let (first, before) = (edit.first, edit.before.clone());
        let strip = (strips.iter()).find(|s| s.first == first && grid.cell(s.from).0 == edit.at);
        let list = &mut self.extra.vacations.list;
        let own = list.iter_mut().find(|v| v.first == first);
        let Some((v, strip)) = own.zip(strip) else {
            // Another month is shown, or the box is gone.
            self.extra.vacations.edit = Some(edit);
            self.finish_word();
            return;
        };
        let left = strip.word.map_or(strip.rect.left() + 28., |w| w.left());
        let left = left
            .min(grid.all.right() - WRITING - 2.)
            .max(grid.all.left());
        let middle = strip.word.map_or(strip.rect.center().y, |w| w.center().y);
        let rect = Rect::from_min_size(pos2(left - 3., middle - 10.), Vec2::new(WRITING, 20.));
        ui.painter().rect(
            rect,
            4.,
            ui::lerp_color(GREEN, Color32::BLACK, 0.3),
            Stroke::new(1.0_f32, Color32::from_white_alpha(190)),
            egui::StrokeKind::Inside,
        );
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("vacation_word")
                .max_rect(rect.shrink2(Vec2::new(5., 0.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let look = inside.visuals_mut();
        look.text_cursor.stroke.color = Color32::WHITE;
        look.selection.bg_fill = Color32::from_white_alpha(70);
        look.selection.stroke.color = Color32::WHITE;
        let out = egui::TextEdit::singleline(&mut v.name)
            .id_salt(("vacation_word", first))
            .font(FontId::proportional(11.5))
            .text_color(Color32::WHITE)
            .hint_text(RichText::new(WORD).color(Color32::from_white_alpha(130)))
            .frame(false)
            .margin(egui::Margin::ZERO)
            .char_limit(60)
            .desired_width(f32::INFINITY)
            .show(&mut inside);
        let id = out.response.id;
        if edit.fresh {
            select_all(ui, out, &v.name);
        } else if out.response.lost_focus() || !ui.memory(|m| m.has_focus(id)) {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                v.name = before;
            } else {
                self.extra.vacations.edit = Some(edit);
                self.finish_word();
            }
            return;
        }
        self.extra.vacations.edit = Some(Edit {
            fresh: false,
            ..edit
        });
    }

    /// Where the buttons of a day go, `side` wide each: beside each other at
    /// the right end of its line, or below it if they would cover the number
    /// or the word.
    pub(crate) fn button_places(
        &mut self,
        ui: &egui::Ui,
        day: NaiveDate,
        rect: Rect,
        side: f32,
        strip: Option<&Strip>,
        ends: bool,
    ) -> Option<[Rect; 2]> {
        let me = (ui.ctx().viewport_id(), day);
        let pointer = ui.input(|i| i.pointer.hover_pos())?;
        let gap = 2.;
        // An end of a box stays free to be pulled.
        let row = |top: f32, right: f32| {
            let plus = Rect::from_min_size(pos2(right - side, top), Vec2::splat(side));
            [plus.translate(Vec2::new(-side - gap, 0.)), plus]
        };
        let beside = row(rect.top() + 5., rect.right() - if ends { 10. } else { 4. });
        let word = strip.and_then(|s| s.word).filter(|w| rect.intersects(*w));
        let number = crate::date_line::number_at(ui, rect).x + 9.;
        let taken = word.map_or(number, |w| number.max(w.right() + 2.));
        if taken <= beside[0].left() {
            return Some(beside);
        }
        // They come when the pointer is on the line, and stay while it is on
        // them: a band below is not covered when one goes for that.
        let below = row(rect.top() + LINE, rect.right() - 4.);
        let line = pointer.y < rect.top() + LINE;
        let on_them = below[0].union(below[1]).expand(2.).contains(pointer);
        let shown = &mut self.extra.vacations.below;
        if line || (on_them && *shown == Some(me)) {
            *shown = Some(me);
            return Some(below);
        }
        if *shown == Some(me) {
            *shown = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date_line::tests::grid_frame;
    use egui::{Event, Key, PointerButton, Pos2};

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn v(a: &str, b: &str, name: &str) -> Vacation {
        Vacation::new(d(a), d(b), name)
    }

    #[test]
    fn no_day_belongs_to_two_vacations() {
        let long = [v("2026-12-07", "2026-12-18", "여행")];
        let new = placed(&long, v("2026-12-10", "2026-12-11", "교육"));
        assert_eq!(
            new,
            [
                v("2026-12-07", "2026-12-09", "여행"),
                v("2026-12-10", "2026-12-11", "교육"),
                v("2026-12-12", "2026-12-18", "여행"),
            ]
        );
        // One that is covered is gone.
        assert_eq!(placed(&new, v("2026-12-01", "2026-12-31", "")).len(), 1);
        // Touching ones with the same word become one, others do not.
        let touch = vec![
            v("2026-12-30", "2026-12-31", "휴가"),
            v("2027-01-01", "2027-01-01", " "),
            v("2027-01-02", "2027-01-02", "집"),
        ];
        assert_eq!(joined(touch).len(), 2);
    }

    #[test]
    fn odd_saves_do_no_harm() {
        let saved: Vec<Vacation> = serde_json::from_str(
            r#"[{"first":"2026-12-24","last":"2026-12-20"},{"first":"2026-12-22","new":true},
                {"first":"-262143-01-01","last":"+262142-12-31","name":"x"}]"#,
        )
        .unwrap();
        let list = loaded(&saved);
        assert_eq!(list.len(), 1, "{list:?}");
        assert!(loaded(&saved[..1])[0].has(d("2026-12-22")));
        let mut a = App::sample(d("2026-12-21"));
        a.extra.vacations.list = list;
        a.toggle_vacation(d("2026-12-21"));
        assert_eq!(a.extra.vacations.list.len(), 2);
    }

    /// The calendar with the pointer on it.
    struct Hand {
        app: App,
        ctx: egui::Context,
        texts: Vec<(String, Rect)>,
    }
    const SIZE: Vec2 = Vec2::new(900., 760.);
    impl Hand {
        fn new() -> Self {
            let mut app = App::sample(d("2026-12-16"));
            app.month = d("2026-12-01");
            app.day = d("2026-12-01");
            app.data.notes = vec![].into();
            app.data.links.clear();
            let ctx = egui::Context::default();
            let mut hand = Self {
                app,
                ctx,
                texts: vec![],
            };
            hand.frame(vec![]);
            hand.frame(vec![]);
            hand
        }
        fn frame(&mut self, events: Vec<Event>) {
            self.texts = grid_frame(&mut self.app, &self.ctx, SIZE, events);
        }
        fn cell(&self, day: &str) -> Rect {
            let (_, cells) = self.app.cal_cells.values().next().unwrap();
            cells.iter().find(|c| c.1 == d(day)).unwrap().0
        }
        fn button(&mut self, at: Pos2, button: PointerButton, pressed: bool) {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: Default::default(),
            }]);
        }
        fn go(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![]);
        }
        fn click(&mut self, at: Pos2) {
            self.go(at);
            self.button(at, PointerButton::Primary, true);
            self.button(at, PointerButton::Primary, false);
            self.frame(vec![]);
        }
        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.go(from);
            self.button(from, PointerButton::Primary, true);
            self.go(from + (to - from) * 0.5);
            self.go(to);
        }
        fn drop(&mut self, at: Pos2) {
            self.button(at, PointerButton::Primary, false);
            self.frame(vec![]);
        }
        fn key(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]);
            self.frame(vec![]);
        }
        fn at(&self, text: &str) -> Pos2 {
            let found = self.texts.iter().find(|t| t.0 == text);
            found.unwrap_or_else(|| panic!("no {text}")).1.center()
        }
        fn list(&self) -> Vec<String> {
            let list = &self.app.extra.vacations.list;
            list.iter()
                .map(|v| format!("{}~{} {}", v.first.day(), v.last.day(), v.name))
                .collect()
        }
    }
    use chrono::Datelike;

    #[test]
    fn the_button_makes_vacations_and_takes_them_away() {
        let mut h = Hand::new();
        for day in ["2026-12-16", "2026-12-18", "2026-12-17"] {
            h.go(h.cell(day).center());
            h.click(h.at("휴"));
            assert_eq!(h.app.day, d(day));
        }
        assert_eq!(h.list(), ["16~18 휴가"], "one box");
        // The word is there once, in the first of the days.
        assert_eq!(h.texts.iter().filter(|t| t.0 == "휴가").count(), 1);
        assert!(h.cell("2026-12-16").contains(h.at("휴가")));
        assert_eq!(crate::holidays::day(d("2026-12-17")).names(), "휴가");
        // The middle day out of it; and back.
        h.go(h.cell("2026-12-17").center());
        h.click(h.at("휴"));
        assert_eq!(h.list(), ["16~16 휴가", "18~18 휴가"]);
        let (_, undo) = h.app.undo.take().unwrap();
        assert!(matches!(&undo, message::Undo::Vacations(was) if was.len() == 1));
    }

    #[test]
    fn the_word_is_written_in_place() {
        let mut h = Hand::new();
        h.app.toggle_vacation(d("2026-12-16"));
        h.frame(vec![]);
        let word = h.at("휴가");
        // Beside the word it is a click on the day.
        h.click(h.cell("2026-12-16").center_top() + Vec2::new(0., 15.));
        assert_eq!(h.app.day, d("2026-12-16"));
        assert!(h.app.extra.vacations.edit.is_none());
        h.click(word);
        assert!(h.app.extra.vacations.edit.is_some());
        h.frame(vec![Event::Text("제주도".into())]);
        h.key(Key::Enter);
        assert_eq!(h.list(), ["16~16 제주도"]);
        assert!(h.app.extra.vacations.edit.is_none());
        // Escape: as it was.
        h.click(h.at("제주도"));
        h.frame(vec![Event::Text("x".into())]);
        h.key(Key::Escape);
        assert_eq!(h.list(), ["16~16 제주도"]);
        // A click elsewhere keeps it; an empty one is a vacation again.
        h.click(h.at("제주도"));
        h.key(Key::Backspace);
        h.click(h.cell("2026-12-02").center());
        assert_eq!(h.list(), ["16~16 휴가"]);
        assert!(h.app.extra.vacations.edit.is_none());
    }

    #[test]
    fn a_box_is_pulled_and_carried_like_a_schedule() {
        let mut h = Hand::new();
        h.app.toggle_vacation(d("2026-12-16"));
        h.app.toggle_vacation(d("2026-12-22"));
        h.app.extra.vacations.list[1].name = "교육".into();
        h.frame(vec![]);
        // The right end, over the week's end into the next row.
        let line = |r: Rect| pos2(r.center().x, r.top() + 15.);
        let end = |r: Rect| pos2(r.right() - 4., r.top() + 15.);
        let (from, to) = (end(h.cell("2026-12-16")), line(h.cell("2026-12-22")));
        h.drag(from, to);
        assert_eq!(h.list(), ["16~22 휴가"], "shown while it is pulled");
        h.key(Key::Escape);
        assert_eq!(h.list(), ["16~16 휴가", "22~22 교육"]);
        h.drop(to);
        assert_eq!(h.list().len(), 2, "given up");
        let to = line(h.cell("2026-12-21"));
        h.drag(from, to);
        h.drop(to);
        assert_eq!(h.list(), ["16~21 휴가", "22~22 교육"]);
        assert!(h.app.drag.is_none() && h.app.range_drag.is_none());
        // Carried by its fourth day to the day before: the other gives way.
        let (from, to) = (line(h.cell("2026-12-17")), line(h.cell("2026-12-19")));
        h.drag(from, to);
        assert_eq!(h.list(), ["16~21 휴가", "22~22 교육"], "not yet");
        h.drop(to);
        assert_eq!(h.list(), ["18~23 휴가"]);
        let (_, undo) = h.app.undo.take().unwrap();
        assert!(matches!(&undo, message::Undo::Vacations(was) if was.len() == 2));
        // Let go outside, it stays.
        let from = line(h.cell("2026-12-18"));
        h.drag(from, pos2(400., 5.));
        h.drop(pos2(400., 5.));
        assert_eq!(h.list(), ["18~23 휴가"]);
    }

    /// The end of a schedule, let go with Escape, is where it was.
    #[test]
    fn escape_gives_up_pulling_a_schedule() {
        let mut h = Hand::new();
        let mut memo = Note::new("일정", Some(d("2026-12-15")), 0);
        memo.duration = 2;
        h.app.data.notes.push(memo);
        h.app.desktop.calendar_basis = 1;
        h.frame(vec![]);
        let line = |r: Rect| pos2(r.right() - 8., r.top() + LINE + 6.);
        let (from, to) = (line(h.cell("2026-12-16")), line(h.cell("2026-12-18")));
        h.drag(from, to);
        assert_eq!(h.app.data.notes[0].duration, 4);
        h.key(Key::Escape);
        h.drop(to);
        assert_eq!(h.app.data.notes[0].duration, 2);
        h.drag(from, to);
        h.drop(to);
        assert_eq!(h.app.data.notes[0].duration, 4);
        let undo = &h.app.undo;
        assert!(matches!(undo, Some((_, message::Undo::Schedule(0, _)))));
    }

    /// In narrow days the buttons make room for the word and the number.
    #[test]
    fn the_buttons_never_cover_the_word() {
        for width in [296., 340., 400., 440., 480., 560., 700., 1200.] {
            let mut h = Hand::new();
            h.app.toggle_vacation(d("2026-12-16"));
            let mut memo = Note::new("일정", Some(d("2026-12-15")), 0);
            memo.duration = 4;
            h.app.data.notes.push(memo);
            let size = Vec2::new(width, 700.);
            let press = |h: &mut Hand, at: Pos2| {
                let button = |pressed| Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                for events in [
                    vec![Event::PointerMoved(at)],
                    vec![],
                    vec![button(true)],
                    vec![button(false)],
                ] {
                    grid_frame(&mut h.app, &h.ctx, size, events);
                }
            };
            let mut texts = vec![];
            for _ in 0..3 {
                let cells = h.app.cal_cells.values().next().unwrap();
                let cell = cells.1.iter().find(|c| c.1 == d("2026-12-16")).unwrap().0;
                let at = pos2(cell.left() + 20., cell.top() + 20.);
                texts = grid_frame(&mut h.app, &h.ctx, size, vec![Event::PointerMoved(at)]);
            }
            let find = |s: &str| texts.iter().find(|t| t.0 == s).unwrap().1;
            assert!(!find("휴").expand(3.).intersects(find("휴가")), "{width}");
            assert!(!find("휴").expand(3.).intersects(find("16")), "{width}");
            // Also where a memo's band is: it is the button that is pressed.
            press(&mut h, find("휴").center());
            assert!(h.app.extra.vacations.list.is_empty(), "{width}");
            assert!(!h.app.studio.windows.values().any(|w| w.open));
            // A day without one: the button makes room for the number, and
            // can be reached.
            let cells = h.app.cal_cells.values().next().unwrap();
            let cell = cells.1.iter().find(|c| c.1 == d("2026-12-23")).unwrap().0;
            let at = pos2(cell.left() + 20., cell.top() + 20.);
            let moved = vec![Event::PointerMoved(at)];
            let texts = grid_frame(&mut h.app, &h.ctx, size, moved);
            let find = |s: &str| texts.iter().find(|t| t.0 == s).unwrap().1;
            assert!(!find("휴").expand(3.).intersects(find("23")), "{width}");
            press(&mut h, find("휴").center());
            assert_eq!(h.app.extra.vacations.list.len(), 1, "{width}");
        }
    }

    /// Any sequence of clicks, pulls, moves, words and undos leaves what a
    /// simple list of days says, and no memo is touched.
    #[test]
    fn whatever_is_done_the_days_are_right() {
        type Days = std::collections::BTreeMap<NaiveDate, String>;
        fn days(app: &App) -> Days {
            let mut all = Days::new();
            let mut last = None;
            for v in &app.extra.vacations.list {
                assert!(v.first <= v.last && last < Some(v.first), "{last:?} {v:?}");
                last = Some(v.last);
                for d in v.first.iter_days().take_while(|d| *d <= v.last) {
                    all.insert(d, v.word().to_owned());
                }
            }
            all
        }
        for seed in 1..=12_u64 {
            let mut dice = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut roll = |n: usize| {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                (dice >> 20) as usize % n
            };
            let mut h = Hand::new();
            let mut memo = Note::new("일정", Some(d("2026-12-15")), 0);
            memo.duration = 9;
            h.app.data.notes.push(memo);
            h.frame(vec![]);
            let mut model = Days::new();
            let mut before = None;
            for step in 0..40 {
                let cells = h.app.cal_cells.values().next().unwrap().1.clone();
                let (cell, day) = cells[roll(cells.len())];
                let (over, target) = cells[roll(cells.len())];
                let line = |r: Rect| pos2(r.right() - 14., r.top() + 26.);
                let here = h.app.extra.vacations.on(day).cloned();
                let what = roll(6);
                let was = model.clone();
                let mut said = false;
                match (what, here) {
                    (0 | 1, here) => {
                        h.go(cell.center());
                        h.click(h.at("휴"));
                        if here.is_some() {
                            model.remove(&day);
                            said = true;
                        } else {
                            model.insert(day, WORD.into());
                        }
                    }
                    (2, Some(v)) => {
                        h.drag(line(cell), line(over));
                        h.drop(line(over));
                        for d in v.first.iter_days().take_while(|d| *d <= v.last) {
                            model.remove(&d);
                        }
                        for d in v.first.iter_days().take_while(|d| *d <= v.last) {
                            model.insert(d + (target - day), v.word().into());
                        }
                        said = target != day;
                    }
                    (3, Some(v)) => {
                        let left = roll(2) == 0;
                        let at = if left { v.first } else { v.last };
                        let Some((r, _)) = cells.iter().find(|c| c.1 == at) else {
                            continue;
                        };
                        let x = if left { r.left() + 4. } else { r.right() - 4. };
                        h.drag(pos2(x, r.top() + 26.), line(over));
                        h.drop(line(over));
                        for d in v.first.iter_days().take_while(|d| *d <= v.last) {
                            model.remove(&d);
                        }
                        let keep = if left { v.last } else { v.first };
                        let (a, b) = (keep.min(target), keep.max(target));
                        for d in a.iter_days().take_while(|d| *d <= b) {
                            model.insert(d, v.word().into());
                        }
                        said = target != at;
                    }
                    (4, Some(v)) if cells.iter().any(|c| c.1 == v.first) => {
                        let r = cells.iter().find(|c| c.1 == v.first).unwrap().0;
                        h.click(pos2(r.left() + 36., r.top() + 20.));
                        assert!(h.app.extra.vacations.edit.is_some(), "{seed} {step}");
                        let word = ["집", "여행", " ", "휴가"][roll(4)];
                        h.frame(vec![Event::Text(word.into())]);
                        h.key(Key::Enter);
                        let word = if word == " " { WORD } else { word };
                        for d in v.first.iter_days().take_while(|d| *d <= v.last) {
                            model.insert(d, word.into());
                        }
                        if word == v.word() {
                            continue;
                        }
                    }
                    (5, _) => {
                        let mine = matches!(h.app.undo, Some((_, message::Undo::Vacations(_))));
                        assert_eq!(mine, before.is_some(), "{seed} {step}");
                        if let Some((_, undo)) = h.app.undo.take() {
                            h.app.take_back(undo);
                            model = before.take().unwrap();
                        }
                        assert_eq!(days(&h.app), model, "{seed} {step}");
                        continue;
                    }
                    _ => continue,
                }
                assert_eq!(days(&h.app), model, "{seed} {step} {what} {day} {target}");
                if model != was || said {
                    before = said.then_some(was);
                }
                assert_eq!(h.app.data.notes.len(), 1);
                let n = &h.app.data.notes[0];
                assert_eq!((n.date, n.duration), (Some(d("2026-12-15")), 9));
                assert!(h.app.range_drag.is_none() && h.app.band_resize.is_none());
            }
        }
    }

    /// The month turned while a box is carried or its end is pulled, over
    /// the year's end.
    #[test]
    fn a_box_goes_into_a_month_turned_to_meanwhile() {
        let line = |r: Rect| pos2(r.center().x, r.top() + 26.);
        for (end, want) in [
            (false, ("2027-01-14", "2027-01-15")),
            (true, ("2026-12-28", "2027-01-15")),
        ] {
            let mut h = Hand::new();
            h.app.toggle_vacation(d("2026-12-28"));
            h.app.toggle_vacation(d("2026-12-29"));
            h.frame(vec![]);
            let r = h.cell("2026-12-29");
            let from = if end {
                pos2(r.right() - 4., r.top() + 26.)
            } else {
                line(r)
            };
            h.drag(from, line(h.cell("2026-12-30")));
            h.app.month = d("2027-01-01");
            h.frame(vec![]);
            let to = line(h.cell("2027-01-15"));
            h.go(to);
            h.drop(to);
            assert_eq!(h.app.extra.vacations.list, [v(want.0, want.1, WORD)]);
        }
    }

    /// With two weeks on the screen, [휴] in the second one does not move
    /// the days away from under the pointer.
    #[test]
    fn days_off_can_be_marked_one_after_the_other_in_two_weeks() {
        let mut h = Hand::new();
        h.app.prefs.cal_weeks = 2;
        h.frame(vec![]);
        for day in ["2026-12-09", "2026-12-10", "2026-12-11"] {
            let at = h.cell(day).center();
            h.go(at);
            h.click(h.at("휴"));
            assert_eq!(h.cell(day).center(), at);
        }
        assert_eq!(h.list(), ["9~11 휴가"]);
    }

    #[test]
    fn vacations_and_days_are_saved_with_the_memos() {
        let mut a = App::sample(d("2026-12-16"));
        a.extra.vacations.list = vec![v("2026-12-30", "2027-01-02", "여행")];
        a.extra.my_days[3].off = true;
        a.extra.my_days[0].lead = vec![1];
        a.extra.my_days[0].told = d("2026-12-16").and_hms_opt(9, 0, 0);
        let saved =
            serde_json::to_string(&a.snapshot(&std::env::temp_dir().join("ohmemojang-vacations")))
                .unwrap();
        let mut b = App::sample(d("2026-12-16"));
        b.restore(&serde_json::from_str(&saved).unwrap());
        assert_eq!(b.extra.vacations.list, a.extra.vacations.list);
        assert_eq!(b.extra.my_days, a.extra.my_days);
        assert_eq!(crate::holidays::day(d("2026-12-24")).names(), "");
        // One from before has neither.
        let mut old: serde_json::Value = serde_json::from_str(&saved).unwrap();
        old.as_object_mut().unwrap().remove("vacations");
        old.as_object_mut().unwrap().remove("my_days");
        b.restore(&serde_json::from_value(old).unwrap());
        assert!(b.extra.vacations.list.is_empty());
        assert_eq!(b.extra.my_days, crate::anniversary::ready_made());
    }
}
