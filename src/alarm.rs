//! Memo alarms: when a memo's alarm time comes (or was missed while the app
//! was closed), play the Windows notification sound and show a Windows
//! notification or an always-on-top popup at the bottom right of the screen.
//! Each alarm is answered there: open the memo, snooze 5 minutes, or confirm.
//!
//! A memo has its main alarm (`reminder`), which may repeat (daily, on
//! weekdays, weekly, monthly) and may come with an early reminder some
//! minutes before, plus any number of extra one-time alarms.
use crate::*;
use chrono::{Datelike, NaiveDateTime, Weekday};
use egui::{Rect, Sense, Stroke};
use std::collections::HashMap;

/// Which of a memo's alarms is showing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The main alarm, set for this time.
    Main(NaiveDateTime),
    /// The early reminder before the main alarm at this time.
    Early(NaiveDateTime),
    /// An extra one-time alarm.
    Extra(NaiveDateTime),
}

impl Kind {
    /// The letter carried by the notification's buttons.
    pub fn letter(self) -> char {
        match self {
            Kind::Main(_) => 'm',
            Kind::Early(_) => 'p',
            Kind::Extra(_) => 'x',
        }
    }
    /// The time it is about.
    pub fn at(self) -> NaiveDateTime {
        match self {
            Kind::Main(t) | Kind::Early(t) | Kind::Extra(t) => t,
        }
    }
    /// The memo still has this alarm.
    fn set_in(self, n: &Note) -> bool {
        match self {
            Kind::Main(t) | Kind::Early(t) => n.reminder == Some(t),
            Kind::Extra(t) => n.alarm_more.contains(&t),
        }
    }
}

/// Repeat choices of the main alarm (`Note::alarm_repeat`).
pub const REPEATS: [&str; 5] = ["안 함", "매일", "평일", "매주", "매월"];
/// Early reminder choices, minutes before (`Note::alarm_lead`).
pub const LEADS: [(u16, &str); 6] = [
    (0, "없음"),
    (5, "5분 전"),
    (10, "10분 전"),
    (30, "30분 전"),
    (60, "1시간 전"),
    (1440, "하루 전"),
];

#[derive(Default)]
pub struct Alarms {
    /// Memos whose alarm is showing, in the order they came due.
    pub due: Vec<usize>,
    /// Which alarm of each memo in `due` it is.
    pub kind: HashMap<usize, Kind>,
    /// Due alarms shown as Windows notifications (not in the popup).
    pub toasted: Vec<usize>,
    /// Reminders of "내 기념일" that are showing.
    days: Vec<DayAlarm>,
    /// When they were looked at last: by the clock of the frames, and by
    /// that of the user.
    checked: f64,
    looked: Option<NaiveDateTime>,
}

struct DayAlarm {
    /// [`crate::anniversary::MyDay::id`].
    id: u32,
    name: String,
    day: NaiveDate,
    toasted: bool,
}

/// In notifications the numbers from here on are those of 내 기념일, with
/// this letter; below are the memos.
const DAYS: usize = 1 << 31;
const DAY: char = 'd';

/// A line of the popup.
#[derive(Clone, Copy)]
enum Row {
    Memo(usize),
    Day(u32),
}

impl Alarms {
    /// Some wait for an answer in the program's own popup.
    pub fn waiting(&self) -> bool {
        self.due.iter().any(|i| !self.toasted.contains(i)) || self.days.iter().any(|d| !d.toasted)
    }
}

/// The next time of a repeating alarm after `now` (`rule` as `REPEATS`).
/// `day`: the day of the month that was chosen, which a short month does not
/// change (0: that of `at`).
pub fn next_repeat(
    at: NaiveDateTime,
    rule: u8,
    day: u8,
    now: NaiveDateTime,
) -> Option<NaiveDateTime> {
    if rule == 0 {
        return None;
    }
    let day = if day == 0 { at.day() } else { day.into() };
    let step = |t: NaiveDateTime| -> NaiveDateTime {
        match rule {
            1 => t + chrono::Duration::days(1),
            2 => {
                let mut n = t + chrono::Duration::days(1);
                while matches!(n.weekday(), Weekday::Sat | Weekday::Sun) {
                    n += chrono::Duration::days(1);
                }
                n
            }
            3 => t + chrono::Duration::days(7),
            _ => {
                // Same day next month, or that month's last day.
                let (y, m) = if t.month() == 12 {
                    (t.year() + 1, 1)
                } else {
                    (t.year(), t.month() + 1)
                };
                let mut d = day.clamp(1, 31);
                loop {
                    if let Some(date) = NaiveDate::from_ymd_opt(y, m, d) {
                        break date.and_time(t.time());
                    }
                    d -= 1;
                }
            }
        }
    };
    let mut t = step(at);
    while t <= now {
        t = step(t);
    }
    Some(t)
}
/// The last time of a repeating alarm up to `now`: one that nobody answered
/// goes on with today's.
fn last_repeat(n: &Note, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let mut at = n.reminder.filter(|t| *t <= now)?;
    while let Some(next) = next_repeat(at, n.alarm_repeat, n.alarm_day, at).filter(|t| *t <= now) {
        at = next;
    }
    Some(at)
}

/// The alarm of each memo that has come due (the main one first, then an
/// extra one, then the early reminder).
pub fn due_now(notes: &[Note], now: NaiveDateTime) -> Vec<(usize, Kind)> {
    notes
        .iter()
        .enumerate()
        .filter(|(_, n)| !n.deleted)
        .filter_map(|(i, n)| {
            if let Some(t) = n.reminder.filter(|t| *t <= now) {
                return Some((i, Kind::Main(t)));
            }
            if let Some(t) = n.alarm_more.iter().copied().filter(|t| *t <= now).min() {
                return Some((i, Kind::Extra(t)));
            }
            let at = n.reminder?;
            let lead = chrono::Duration::minutes(i64::from(n.alarm_lead));
            (n.alarm_lead > 0 && at - lead <= now && n.alarm_early_done != Some(at))
                .then_some((i, Kind::Early(at)))
        })
        .collect()
}

impl App {
    /// Seconds until the next alarm comes due (`None`: no alarm is waiting).
    pub fn next_alarm_in(&self, now: NaiveDateTime) -> Option<f64> {
        if self.desktop.mute && self.alarms.due.is_empty() {
            return None;
        }
        // They are looked at once a second: what came due since is still to
        // be seen, when that second is over. It may be by now, if this frame
        // took long. (A clock that was set back: nothing is known.)
        let ago = |t: NaiveDateTime| (now - t).num_milliseconds() as f64 / 1000.;
        let looked = self.alarms.looked.filter(|t| *t <= now);
        let since = looked.unwrap_or(now);
        self.data
            .notes
            .iter()
            .filter(|n| !n.deleted)
            .flat_map(|n| {
                let early = n
                    .reminder
                    .filter(|at| n.alarm_lead > 0 && n.alarm_early_done != Some(*at));
                // One that is showing: when it comes again.
                let again = n
                    .reminder
                    .and_then(|at| next_repeat(at, n.alarm_repeat, n.alarm_day, since));
                n.reminder
                    .into_iter()
                    .chain(again)
                    .chain(early.map(|at| at - chrono::Duration::minutes(i64::from(n.alarm_lead))))
                    .chain(n.alarm_more.iter().copied())
            })
            .chain(self.extra.my_days.iter().filter_map(|d| d.next(since)))
            .map(|t| (t - since).num_milliseconds() as f64 / 1000. + 0.05)
            .filter(|s| *s > 0.)
            .reduce(f64::min)
            .filter(|_| !self.desktop.mute)
            .map(|s| looked.map_or(s, |t| s.max(1.05) - ago(t)))
    }
    /// "11월 18일 09:00" for the alarm showing for `i`, and what it is.
    fn alarm_text(&self, i: usize, kind: Kind) -> String {
        let n = &self.data.notes[i];
        match kind {
            Kind::Main(at) => {
                let when = at.format("%-m월 %-d일 %H:%M").to_string();
                if n.alarm_repeat > 0 {
                    format!("{when} · {} 반복", REPEATS[n.alarm_repeat as usize])
                } else {
                    when
                }
            }
            Kind::Early(at) => format!("{} 알람 · 미리 알림", at.format("%-m월 %-d일 %H:%M")),
            Kind::Extra(at) => format!("{} · 추가 알람", at.format("%-m월 %-d일 %H:%M")),
        }
    }
    /// An alarm answered (from a notification or the popup): 0 open, 1 in
    /// five minutes, 2 done. `which`: the alarm the notification was for;
    /// without it, the one that is showing.
    pub fn answer_alarm(
        &mut self,
        i: usize,
        what: u8,
        which: Option<(char, Option<NaiveDateTime>)>,
    ) {
        let Some(n) = self.data.notes.get(i) else {
            return;
        };
        let now = Local::now().naive_local();
        let shown = self.alarms.kind.get(&i).copied();
        let kind = match which {
            Some((letter, Some(at))) => Some(match letter {
                'p' => Kind::Early(at),
                'x' => Kind::Extra(at),
                _ => Kind::Main(at),
            }),
            // An older notification, or the program was started for it and
            // does not know yet which alarm is due.
            _ => shown.or_else(|| match which.map(|w| w.0) {
                Some('p') => n.reminder.map(Kind::Early),
                Some('x') => {
                    let past = n.alarm_more.iter().copied().filter(|t| *t <= now);
                    past.min().map(Kind::Extra)
                }
                _ => n.reminder.map(Kind::Main),
            }),
        };
        if shown.is_none() || shown == kind {
            self.alarms.kind.remove(&i);
            self.alarms.due.retain(|&d| d != i);
            self.alarms.toasted.retain(|&d| d != i);
            crate::toast::remove(i);
        }
        // The alarm was set anew since: only the old notification goes.
        if let Some(kind) = kind.filter(|k| k.set_in(n)) {
            self.settle_alarm(i, what, kind, now);
        }
        if what == 0 {
            self.open_sticker(i, None);
        }
    }
    fn settle_alarm(&mut self, i: usize, what: u8, kind: Kind, now: NaiveDateTime) {
        // Saved right away, like a change made by hand.
        crate::storage::INPUT.store(true, std::sync::atomic::Ordering::Relaxed);
        let later = now + chrono::Duration::minutes(5);
        let n = &mut self.data.notes[i];
        match kind {
            Kind::Main(at) => {
                // A repeating alarm moves on to its next time; a snooze is
                // then an extra alarm, so the schedule keeps its hour.
                let next = next_repeat(at, n.alarm_repeat, n.alarm_day, now);
                if what == 1 {
                    if next.is_some() {
                        n.alarm_more.push(later);
                    } else {
                        n.reminder = Some(later);
                    }
                }
                if what != 1 || next.is_some() {
                    n.reminder = next;
                }
            }
            Kind::Early(at) => {
                n.alarm_early_done = Some(at);
                if what == 1 {
                    n.alarm_more.push(later);
                }
            }
            Kind::Extra(at) => {
                n.alarm_more.retain(|t| *t != at);
                if what == 1 {
                    n.alarm_more.push(later);
                }
            }
        }
    }
    /// As [`Self::answer_alarm`], for one of 내 기념일 and the day it told of.
    fn answer_day(&mut self, ctx: &egui::Context, id: u32, what: u8, day: NaiveDate) {
        self.alarms.days.retain(|d| d.id != id);
        crate::toast::remove(DAYS + id as usize);
        crate::storage::INPUT.store(true, std::sync::atomic::Ordering::Relaxed);
        if what == 1 {
            let later = Local::now().naive_local() + chrono::Duration::minutes(5);
            if let Some(d) = self.extra.my_days.iter_mut().find(|d| d.id == id) {
                d.again = Some((later, day));
            }
        }
        if what == 0 {
            self.day = day;
            self.month = day.with_day(1).unwrap_or(day);
            self.settings = false;
            self.page = 5;
            self.main_open = true;
            for wish in [
                egui::ViewportCommand::Minimized(false),
                egui::ViewportCommand::Focus,
            ] {
                ctx.send_viewport_cmd_to(main_viewport(), wish);
            }
        }
    }
    /// The reminders of 내 기념일 that have come due, each marked as told.
    /// Returns whether one waits in the popup.
    fn ring_days(&mut self, now: NaiveDateTime) -> bool {
        let days = &self.extra.my_days;
        self.alarms.days.retain(|a| {
            let there = days.iter().any(|d| d.id == a.id && !d.off);
            if !there {
                crate::toast::remove(DAYS + a.id as usize);
            }
            there
        });
        if self.desktop.mute {
            return false;
        }
        let mut waits = false;
        for d in &mut self.extra.my_days {
            let Some(day) = d.ring(now) else {
                continue;
            };
            // Written down before anything else can happen: it is not told
            // again after the next start.
            crate::storage::INPUT.store(true, std::sync::atomic::Ordering::Relaxed);
            let token = format!(
                "{}{DAY}{}000000",
                DAYS + d.id as usize,
                day.format("%Y%m%d")
            );
            let text = crate::anniversary::day_text(day, now.date());
            let (note, sound) = (DAYS + d.id as usize, self.desktop.sound);
            let toasted = self.desktop.toast_center
                && crate::toast::show(note, &token, &d.name, &text, sound).is_ok();
            waits |= !toasted;
            self.alarms.days.retain(|a| a.id != d.id);
            self.alarms.days.push(DayAlarm {
                id: d.id,
                name: d.name.clone(),
                day,
                toasted,
            });
        }
        waits
    }
    /// Run about once a second from `update`.
    pub fn check_alarms(&mut self, ctx: &egui::Context) {
        self.alarms_frame(ctx, crate::toast::take_answers());
    }
    fn alarms_frame(&mut self, ctx: &egui::Context, answers: Vec<crate::toast::Answer>) {
        for a in answers {
            let (i, what, which) = match a {
                crate::toast::Answer::Open(i, k) => (i, 0, k),
                crate::toast::Answer::Snooze(i, k) => (i, 1, k),
                crate::toast::Answer::Done(i, k) => (i, 2, k),
            };
            match which {
                Some((DAY, day)) => {
                    if let (Some(id), Some(day)) = (i.checked_sub(DAYS), day) {
                        self.answer_day(ctx, id as u32, what, day.date());
                    }
                }
                _ => self.answer_alarm(i, what, which),
            }
        }
        let t = ctx.input(|i| i.time);
        // Already overdue alarms have no future wake-up of their own.
        if self.alarms.looked.is_none() || t - self.alarms.checked >= 1. {
            self.alarms.checked = t;
            // A repeating alarm that nobody answered rings again when it is
            // due again.
            let now = Local::now().naive_local();
            self.alarms.looked = Some(now);
            for i in 0..self.data.notes.len() {
                let n = &self.data.notes[i];
                let last = last_repeat(n, now).filter(|_| n.alarm_repeat > 0 && !n.deleted);
                if last.is_some() && last != n.reminder {
                    self.data.notes[i].reminder = last;
                }
            }
            // A showing alarm that was changed meanwhile goes away.
            let gone: Vec<usize> = self
                .alarms
                .due
                .iter()
                .copied()
                .filter(|i| {
                    let n = self.data.notes.get(*i).filter(|n| !n.deleted);
                    let kind = self.alarms.kind.get(i);
                    !n.zip(kind).is_some_and(|(n, k)| k.set_in(n))
                })
                .collect();
            for i in gone {
                self.alarms.kind.remove(&i);
                self.alarms.due.retain(|d| *d != i);
                self.alarms.toasted.retain(|d| *d != i);
                crate::toast::remove(i);
            }
            // While all alarms are off nothing fires; turning them back on
            // shows the alarms that came due meanwhile.
            let mut new = self.ring_days(now);
            if !self.desktop.mute {
                for (i, kind) in due_now(&self.data.notes, now) {
                    // Another alarm of the same memo rings too: the main one
                    // after its early reminder, tomorrow's after today's.
                    if self.alarms.kind.insert(i, kind) == Some(kind) {
                        continue;
                    }
                    self.alarms.due.retain(|d| *d != i);
                    self.alarms.toasted.retain(|d| *d != i);
                    self.alarms.due.push(i);
                    // As a Windows notification when it can be (it has its
                    // own sound); otherwise the popup below.
                    let when = self.alarm_text(i, kind);
                    let n = &self.data.notes[i];
                    let id = format!("{i}{}{}", kind.letter(), kind.at().format("%Y%m%d%H%M%S"));
                    if self.desktop.toast_center
                        && crate::toast::show(i, &id, &n.title, &when, self.desktop.sound).is_ok()
                    {
                        self.alarms.toasted.push(i);
                    } else {
                        new = true;
                    }
                }
            }
            if new && self.desktop.sound {
                crate::system::alert_sound();
            }
        }
        // Alarms on screen as notifications wait for their answer there.
        if !self.alarms.waiting() {
            return;
        }
        // An alarm nobody would see is shown whatever the setting says.
        if self.desktop.popup || !self.main_open {
            self.alarm_popup(ctx);
        } else {
            // Without the popup, the alarm is a notice in the main window.
            let due = self.alarms.due.iter();
            let mut titles: Vec<String> = due.map(|&i| self.data.notes[i].title.clone()).collect();
            let today = Local::now().date_naive();
            self.alarms.days.retain(|a| {
                if !a.toasted {
                    let when = crate::anniversary::day_text(a.day, today);
                    titles.push(format!("{} ({when})", a.name));
                }
                a.toasted
            });
            self.toast = format!("알람 · {}", titles.join(", "));
            for i in self.alarms.due.clone() {
                if !self.alarms.toasted.contains(&i) {
                    self.answer_alarm(i, 2, None);
                }
            }
        }
    }
    fn alarm_popup(&mut self, ctx: &egui::Context) {
        let days = self.alarms.days.iter().filter(|d| !d.toasted);
        let shown: Vec<Row> = (self.alarms.due.iter())
            .filter(|i| !self.alarms.toasted.contains(i))
            .map(|&i| Row::Memo(i))
            .chain(days.map(|d| Row::Day(d.id)))
            .collect();
        let rows = shown.len().min(5);
        let size = Vec2::new(360., 58. + rows as f32 * 66.);
        let id = egui::ViewportId::from_hash_of("alarm_popup");
        crate::native_window::keep_in_corner(ctx, id, size);
        let builder = egui::ViewportBuilder::default()
            .with_title("OhMemoJang · 알람")
            // It comes by itself: whoever is typing goes on typing.
            .with_active(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_transparent(true)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let mut action: Option<(Row, u8)> = None;
        let mut all = false;
        let now = Local::now().naive_local();
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            self.theme(ctx);
            crate::win_style::shape(ctx, 1.);
            let tone = self.app_tone();
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(tone.bg)
                        .stroke(Stroke::new(1.0_f32, tone.line))
                        .inner_margin(egui::Margin::symmetric(14, 10)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        icons::paint_icon(
                            ui.painter(),
                            Rect::from_min_size(ui.cursor().min, Vec2::splat(20.)),
                            icons::Icon::Bell,
                            ui::accent(ui),
                        );
                        ui.add_space(26.);
                        ui.label(
                            RichText::new(format!("알람 {}개", shown.len()))
                                .strong()
                                .size(14.),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("모두 확인").clicked() {
                                all = true;
                            }
                        });
                    });
                    ui.add_space(6.);
                    // Keep the popup at most five rows tall, but allow each
                    // alarm to be answered without dismissing earlier ones.
                    ui.spacing_mut().item_spacing.y = 6.;
                    egui::ScrollArea::vertical()
                        .id_salt("pending_alarms")
                        .min_scrolled_height(0.)
                        .show_rows(ui, 60., shown.len(), |ui, range| {
                            for &row in &shown[range] {
                                let (title, color, text, late) = self.alarm_row(ui, row, now);
                                let (rect, response) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 60.),
                                    Sense::click(),
                                );
                                ui.painter().rect_filled(rect, 8., tone.sidebar);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        rect.min + Vec2::new(6., 10.),
                                        Vec2::new(4., 40.),
                                    ),
                                    2.,
                                    color,
                                );
                                let buttons = Rect::from_min_max(
                                    rect.right_top() + Vec2::new(-162., 16.),
                                    rect.right_bottom() - Vec2::new(6., 16.),
                                );
                                let title = if title.trim().is_empty() {
                                    "제목 없음".into()
                                } else {
                                    title
                                };
                                let info =
                                    format!("{text}{}", if late { " · 놓친 알람" } else { "" });
                                let ink = if late { ui::accent(ui) } else { tone.muted };
                                if let Row::Memo(i) = row {
                                    self.memo_list_menu(
                                        &response,
                                        i,
                                        None,
                                        crate::catalog::List::Notes,
                                    );
                                }
                                response.on_hover_text(format!("{title}\n{info}"));
                                let width = (buttons.left() - rect.left() - 22.).max(1.);
                                for (line, y, size, color) in
                                    [(&title, 10., 14., tone.ink), (&info, 32., 11.5, ink)]
                                {
                                    let mut job = egui::text::LayoutJob::simple_singleline(
                                        line.clone(),
                                        egui::FontId::proportional(size),
                                        color,
                                    );
                                    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
                                    let galley = ui.fonts(|f| f.layout_job(job));
                                    ui.painter().galley(
                                        rect.min + Vec2::new(18., y),
                                        galley,
                                        color,
                                    );
                                }
                                // A child of its own: the next row begins below this one.
                                let mut side =
                                    ui.new_child(egui::UiBuilder::new().max_rect(buttons));
                                side.scope(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.;
                                        if ui.small_button("열기").clicked() {
                                            crate::chrome::note_host(ctx);
                                            action = Some((row, 0));
                                        }
                                        if ui.small_button("5분 뒤").clicked() {
                                            action = Some((row, 1));
                                        }
                                        if ui.small_button("확인").clicked() {
                                            action = Some((row, 2));
                                        }
                                    });
                                });
                            }
                        });
                });
        });
        if all {
            for row in shown {
                self.answer_row(ctx, row, 2);
            }
        }
        if let Some((row, what)) = action {
            self.answer_row(ctx, row, what);
        }
    }
    /// Title, colour, what is said below, and whether it comes too late.
    fn alarm_row(
        &self,
        ui: &egui::Ui,
        row: Row,
        now: NaiveDateTime,
    ) -> (String, Color32, String, bool) {
        match row {
            Row::Memo(i) => {
                let n = &self.data.notes[i];
                let kind = self.alarms.kind.get(&i).copied();
                let kind = kind.unwrap_or(Kind::Main(now));
                let when = match kind {
                    Kind::Extra(t) => t,
                    Kind::Early(_) => now,
                    Kind::Main(t) => t,
                };
                let late = now - when > chrono::Duration::minutes(1);
                (n.title.clone(), n.color, self.alarm_text(i, kind), late)
            }
            Row::Day(id) => {
                let day = self.alarms.days.iter().find(|d| d.id == id);
                let (name, text) = day.map_or(Default::default(), |d| {
                    let text = crate::anniversary::day_text(d.day, now.date());
                    (d.name.clone(), text)
                });
                (name, ui::blue(ui), text, false)
            }
        }
    }
    fn answer_row(&mut self, ctx: &egui::Context, row: Row, what: u8) {
        match row {
            Row::Memo(i) => self.answer_alarm(i, what, None),
            Row::Day(id) => {
                if let Some(day) = self.alarms.days.iter().find(|d| d.id == id) {
                    self.answer_day(ctx, id, what, day.day);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(d: &str, h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }
    #[test]
    fn repeating_alarms_move_to_their_next_time() {
        let t = at("2026-11-20", 9, 0); // a Friday
        let now = at("2026-11-20", 9, 1);
        assert_eq!(next_repeat(t, 0, 0, now), None);
        assert_eq!(next_repeat(t, 1, 0, now), Some(at("2026-11-21", 9, 0)));
        assert_eq!(
            next_repeat(t, 2, 0, now),
            Some(at("2026-11-23", 9, 0)),
            "평일: over the weekend"
        );
        assert_eq!(next_repeat(t, 3, 0, now), Some(at("2026-11-27", 9, 0)));
        assert_eq!(
            next_repeat(at("2026-01-31", 9, 0), 4, 0, at("2026-01-31", 9, 1)),
            Some(at("2026-02-28", 9, 0))
        );
        // Missed for days: the first time after now.
        assert_eq!(
            next_repeat(t, 1, 0, at("2026-11-25", 12, 0)),
            Some(at("2026-11-26", 9, 0))
        );
    }
    #[test]
    fn early_reminders_extra_alarms_and_answers() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut a = App::sample(d);
        for n in a.data.notes.iter_mut() {
            n.reminder = None;
        }
        let main = at("2026-11-11", 10, 0);
        a.data.notes[0].reminder = Some(main);
        a.data.notes[0].alarm_lead = 10;
        a.data.notes[0].alarm_repeat = 1;
        a.data.notes[1].alarm_more = vec![at("2026-11-11", 8, 0)];
        // 9:50: the early reminder of memo 0, the extra alarm of memo 1.
        let due = due_now(&a.data.notes, at("2026-11-11", 9, 51));
        assert_eq!(
            due,
            vec![
                (0, Kind::Early(main)),
                (1, Kind::Extra(at("2026-11-11", 8, 0)))
            ]
        );
        // Confirming the early reminder keeps the main alarm.
        a.alarms.kind.insert(0, Kind::Early(main));
        a.answer_alarm(0, 2, None);
        assert_eq!(a.data.notes[0].reminder, Some(main));
        assert!(due_now(&a.data.notes, at("2026-11-11", 9, 55))
            .iter()
            .all(|(i, _)| *i != 0));
        // Confirming the extra alarm removes it.
        a.alarms.kind.insert(1, Kind::Extra(at("2026-11-11", 8, 0)));
        a.answer_alarm(1, 2, None);
        assert!(a.data.notes[1].alarm_more.is_empty());
        // The main alarm of a daily alarm: done moves it to tomorrow.
        a.alarms.kind.insert(0, Kind::Main(main));
        a.answer_alarm(0, 2, None);
        let next = a.data.notes[0].reminder.unwrap();
        assert!(next > main && next.time() == main.time());
        // The old notification, answered only now, changes nothing.
        a.answer_alarm(0, 2, Some(('m', Some(main))));
        assert_eq!(a.data.notes[0].reminder, Some(next));
        // Snoozing a repeating alarm: an extra alarm in five minutes.
        a.alarms.kind.insert(0, Kind::Main(next));
        a.answer_alarm(0, 1, None);
        assert_eq!(a.data.notes[0].alarm_more.len(), 1);
        // Started for an answer: the letter tells which alarm.
        a.data.notes[2].reminder = Some(main);
        a.answer_alarm(2, 2, Some(('m', None)));
        assert_eq!(a.data.notes[2].reminder, None);
    }
    #[test]
    fn an_unanswered_alarm_rings_again_and_keeps_its_day_of_the_month() {
        let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        let n = &mut a.data.notes[0];
        n.reminder = Some(at("2026-01-31", 9, 0));
        n.alarm_repeat = 4;
        n.alarm_day = 31;
        let now = |s: &str| at(s, 12, 0);
        // Nobody answered since January: it goes on with this month's.
        assert_eq!(
            last_repeat(n, now("2026-03-30")),
            Some(at("2026-02-28", 9, 0))
        );
        assert_eq!(
            last_repeat(n, now("2026-03-31")),
            Some(at("2026-03-31", 9, 0))
        );
        // February's last day does not become the day.
        let next = next_repeat(at("2026-02-28", 9, 0), 4, 31, now("2026-02-28"));
        assert_eq!(next, Some(at("2026-03-31", 9, 0)));
        // The early reminder and the main alarm are two alarms.
        n.alarm_lead = 10;
        n.alarm_repeat = 0;
        n.reminder = Some(at("2026-05-04", 10, 0));
        let at_time = |m| due_now(std::slice::from_ref(n), at("2026-05-04", 9, 50) + m);
        let early = at_time(chrono::Duration::zero());
        let main = at_time(chrono::Duration::minutes(10));
        assert_ne!(early, main);
        assert_eq!(main, vec![(0, Kind::Main(at("2026-05-04", 10, 0)))]);
    }
    /// One of 내 기념일 rings like a memo's alarm: once, also after a
    /// restart, and again only when it is asked to.
    #[test]
    fn a_day_reminds_once_also_after_a_restart() {
        let now = Local::now().naive_local();
        let today = now.date();
        let mut a = App::sample(today);
        a.desktop.toast_center = false;
        a.desktop.popup = true;
        a.desktop.sound = false;
        for n in a.data.notes.iter_mut() {
            n.reminder = None;
        }
        a.extra.my_days.push(crate::anniversary::MyDay {
            id: 100,
            name: "어머니 생신".into(),
            date: today + chrono::Duration::days(3),
            lead: vec![7],
            ..Default::default()
        });
        let mut cam = crate::picture::Camera::new(egui::vec2(100., 100.));
        let mut frames = |a: &mut App, n: usize| {
            // The clock of the frames: a check a second.
            for _ in 0..n {
                a.alarms.checked = -9.;
                cam.frame(vec![], |ctx| a.alarms_frame(ctx, vec![]));
            }
        };
        frames(&mut a, 3);
        assert!(a.alarms.waiting() && a.alarms.days.len() == 1);
        assert!(a.extra.my_days[5].told.is_some_and(|t| t <= now));
        // Restarted without an answer: it was shown.
        let saved = serde_json::to_string(&a.extra.my_days).unwrap();
        let mut b = App::sample(today);
        b.desktop.toast_center = false;
        for n in b.data.notes.iter_mut() {
            n.reminder = None;
        }
        b.extra.my_days =
            crate::anniversary::loaded(&serde_json::from_str::<Vec<_>>(&saved).unwrap());
        frames(&mut b, 2);
        assert!(!b.alarms.waiting());
        // In five minutes: the program wakes for it.
        let ctx = egui::Context::default();
        a.answer_row(&ctx, Row::Day(100), 1);
        assert!(!a.alarms.waiting());
        let wait = a.next_alarm_in(Local::now().naive_local()).unwrap();
        assert!((wait - 300.).abs() < 5., "{wait}");
        // Opened, the calendar shows the day.
        a.alarms.days.push(DayAlarm {
            id: 100,
            name: String::new(),
            day: today + chrono::Duration::days(3),
            toasted: false,
        });
        a.answer_row(&ctx, Row::Day(100), 0);
        assert_eq!((a.page, a.day), (5, today + chrono::Duration::days(3)));
        // The buttons of its notification: later, although the alarm was not
        // showing any more (the program was started for the answer).
        a.extra.my_days[5].again = None;
        let which = Some((DAY, today.and_hms_opt(0, 0, 0)));
        let answer = crate::toast::Answer::Snooze(DAYS + 100, which);
        a.alarms_frame(&ctx, vec![answer]);
        assert_eq!(a.extra.my_days[5].again.map(|x| x.1), Some(today));
        a.desktop.mute = true;
        assert_eq!(a.next_alarm_in(now), None);
    }
    #[test]
    #[ignore]
    fn popup_picture() {
        let today = Local::now().date_naive();
        let mut a = App::sample(today);
        a.data.notes[0].reminder = Some(Local::now().naive_local());
        a.alarms.due.push(0);
        a.alarms.days.push(DayAlarm {
            id: 100,
            name: "어머니 생신".into(),
            day: today + chrono::Duration::days(1),
            toasted: false,
        });
        let mut cam = crate::picture::Camera::new(egui::vec2(100., 100.));
        for _ in 0..3 {
            cam.frame(vec![], |ctx| a.alarm_popup(ctx));
        }
        cam.save("OhMemoJang · 알람", "alarm_popup");
    }
    #[test]
    fn the_program_sleeps_until_the_next_alarm_that_is_still_ahead() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut a = App::sample(d);
        let at = |h: u32, m: u32| d.and_hms_opt(h, m, 0).unwrap();
        for n in a.data.notes.iter_mut() {
            n.reminder = None;
        }
        assert_eq!(a.next_alarm_in(at(9, 0)), None, "no alarm: no wake-up");
        a.data.notes[0].reminder = Some(at(9, 30));
        a.data.notes[1].reminder = Some(at(9, 10));
        a.data.notes[2].reminder = Some(at(8, 0));
        let wait = a.next_alarm_in(at(9, 0)).unwrap();
        assert!((wait - 600.).abs() < 1., "the nearest alarm ahead: {wait}");
        a.data.notes[1].deleted = true;
        let wait = a.next_alarm_in(at(9, 0)).unwrap();
        assert!(
            (wait - 1800.).abs() < 1.,
            "a deleted memo's alarm is ignored"
        );
        a.desktop.mute = true;
        assert_eq!(
            a.next_alarm_in(at(9, 0)),
            None,
            "muted: nothing to wait for"
        );
    }
    /// Alarms are looked at once a second: one that comes due before that
    /// second is over is seen right after it, not half a minute later.
    #[test]
    fn an_alarm_is_not_late_because_something_was_drawn_just_before() {
        let mut a = App::sample(Local::now().date_naive());
        for n in a.data.notes.iter_mut() {
            n.reminder = None;
        }
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            a.alarms.checked = -9.;
            a.alarms_frame(ctx, vec![]);
        });
        let looked = Local::now().naive_local();
        let after = |ms| looked + chrono::Duration::milliseconds(ms);
        a.data.notes[0].reminder = Some(after(10));
        // The frame that was asked for its time came too soon to look.
        let wait = a.next_alarm_in(after(110));
        assert!(wait.is_some_and(|s| s > 0. && s < 1.), "{wait:?}");
        // The same for one of 내 기념일.
        a.data.notes[0].reminder = None;
        let day = crate::anniversary::MyDay {
            id: 100,
            again: Some((after(10), looked.date())),
            ..Default::default()
        };
        a.extra.my_days = vec![day];
        let wait = a.next_alarm_in(after(110));
        assert!(wait.is_some_and(|s| s > 0. && s < 1.), "{wait:?}");
        // The same when that frame took long: the second was not over yet
        // when it began.
        let wait = a.next_alarm_in(after(1400));
        assert!(wait.is_some_and(|s| s < 1.), "{wait:?}");
        // A clock that was set back tells nothing of what was seen.
        let wait = a.next_alarm_in(after(-60_000)).unwrap();
        assert!((wait - 60.).abs() < 1., "{wait}");
    }
    #[test]
    fn the_program_sleeps_until_a_memo_has_to_lock_again() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut a = App::sample(d);
        a.desktop.auto_lock = 0;
        assert_eq!(a.next_relock_in(), None);
        a.desktop.unlocked_at.insert(0, std::time::Instant::now());
        let wait = a.next_relock_in().unwrap();
        assert!(wait > 50. && wait <= 61., "one minute: {wait}");
        a.desktop.auto_lock = 3; // never
        assert_eq!(a.next_relock_in(), None);
    }
    #[test]
    fn only_reached_alarms_of_live_memos_are_due() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut a = App::sample(d);
        let at = |h: u32, m: u32| d.and_hms_opt(h, m, 0).unwrap();
        a.data.notes[0].reminder = Some(at(9, 0));
        a.data.notes[1].reminder = Some(at(9, 30));
        a.data.notes[2].reminder = Some(at(8, 0));
        a.data.notes[2].deleted = true;
        let ids = |v: Vec<(usize, Kind)>| v.into_iter().map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!(ids(due_now(&a.data.notes, at(9, 10))), vec![0]);
        assert_eq!(ids(due_now(&a.data.notes, at(9, 30))), vec![0, 1]);
    }
}
