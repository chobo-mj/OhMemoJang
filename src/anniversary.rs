//! "내 기념일": days that are told in the calendar without being holidays.
//! Some come ready-made and follow a rule (payday is the 21st, or the last
//! working day before it); the others are the user's own. Each can remind of
//! itself on the day or some days before.
use crate::*;
use chrono::{Datelike, Duration, NaiveDateTime};
use serde::{Deserialize, Serialize};

/// The ready-made ones, by [`MyDay::id`].
const PAYDAY: u32 = 1;
const LEAVE_PAY: u32 = 2;
const OPI: u32 = 3;
const TAI: u32 = 4;
/// 패데: the Friday marked blue.
pub const BLUE: u32 = 5;
const READY: [(u32, &str, &str); 5] = [
    (PAYDAY, "월급", "매월 21일"),
    (LEAVE_PAY, "연차수당", "매년 3월 10일"),
    (OPI, "OPI", "매년 1월 31일"),
    (TAI, "TAI", "매년 7월 8일 · 12월 24일"),
    (BLUE, "패데", "매월 21일이 있는 주 금요일"),
];
/// Numbers below this are kept for ready-made days, also those of a later
/// version, which are saved again as they were.
const FIRST_OWN: u32 = 100;

/// How often a day comes ([`MyDay::every`]).
const EVERY: [&str; 3] = ["매년", "매월", "한 번"];
const MONTHLY: u8 = 1;
const ONCE: u8 = 2;
/// When to be reminded, in days before.
const LEADS: [(u16, &str); 4] = [(0, "당일"), (1, "전날"), (3, "3일 전"), (7, "일주일 전")];
/// No reminder comes earlier, whatever was saved.
const LONGEST_LEAD: u16 = 31;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MyDay {
    pub id: u32,
    pub name: String,
    /// The day itself, or the first of those that come again.
    pub date: NaiveDate,
    /// Which of [`EVERY`].
    pub every: u8,
    /// A ready-made one that is not wanted.
    pub off: bool,
    /// Days before, for each reminder.
    pub lead: Vec<u16>,
    /// Minutes of the day at which reminders come.
    pub at: u16,
    /// The last reminder that was shown, or when they were changed: only
    /// those after it are still to come.
    pub told: Option<NaiveDateTime>,
    /// "5분 뒤": once more then, and the day it is about.
    pub again: Option<(NaiveDateTime, NaiveDate)>,
}

impl Default for MyDay {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            date: NaiveDate::default(),
            every: ONCE,
            off: false,
            lead: vec![],
            at: 9 * 60,
            told: None,
            again: None,
        }
    }
}

/// That day of the month, or its last day if it has fewer.
fn in_month(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    (28..=day.max(28))
        .rev()
        .map(|d| d.min(day))
        .find_map(|d| NaiveDate::from_ymd_opt(year, month, d))
}

impl MyDay {
    fn ready(&self) -> Option<&'static (u32, &'static str, &'static str)> {
        READY.iter().find(|r| r.0 == self.id)
    }
    /// Made by a later version of the program.
    fn unknown(&self) -> bool {
        self.id < FIRST_OWN && self.ready().is_none()
    }

    pub fn on(&self, date: NaiveDate) -> bool {
        // The 21st of every month; the 10th of March.
        let paid = |month: Option<u32>, day: u32| {
            let next = (date.with_day(1)).and_then(|d| d.checked_add_signed(Duration::days(31)));
            // Many days off can take one of the next month into this one.
            [Some(date), next].into_iter().flatten().any(|d| {
                month.is_none_or(|m| m == d.month())
                    && NaiveDate::from_ymd_opt(d.year(), d.month(), day)
                        .is_some_and(|d| crate::holidays::working_day(d) == date)
            })
        };
        match self.id {
            PAYDAY => paid(None, 21),
            LEAVE_PAY => paid(Some(3), 10),
            OPI => paid(Some(1), 31),
            TAI => paid(Some(7), 8) || paid(Some(12), 24),
            BLUE => crate::holidays::is_blue_friday(date),
            _ if self.unknown() => false,
            _ => match self.every {
                0 if self.date.month() == date.month() => {
                    in_month(date.year(), date.month(), self.date.day()) == Some(date)
                }
                0 => false,
                MONTHLY => in_month(date.year(), date.month(), self.date.day()) == Some(date),
                _ => self.date == date,
            },
        }
    }

    fn when(&self) -> String {
        match (self.ready(), self.every) {
            (Some(ready), _) => ready.2.into(),
            (_, 0) => self.date.format("매년 %-m월 %-d일").to_string(),
            (_, MONTHLY) => self.date.format("매월 %-d일").to_string(),
            _ => self.date.format("%Y년 %-m월 %-d일").to_string(),
        }
    }

    fn leads(&self) -> impl Iterator<Item = i64> + '_ {
        let known = self.lead.iter().filter(|l| **l <= LONGEST_LEAD);
        known.map(|l| i64::from(*l))
    }
    fn moment(&self, date: NaiveDate) -> NaiveDateTime {
        let at = u32::from(self.at.min(24 * 60 - 1));
        date.and_hms_opt(at / 60, at % 60, 0).unwrap_or_default()
    }

    /// The day to remind of now, if any; it is marked as told. "5분 뒤" and a
    /// reminder that come at the same time are one.
    pub fn ring(&mut self, now: NaiveDateTime) -> Option<NaiveDate> {
        if self.off {
            return None;
        }
        let today = now.date();
        // A little past midnight it is still worth telling.
        let again = self.again.take_if(|a| a.0 <= now).map(|a| a.1);
        let again = again.filter(|d| *d >= today || d.succ_opt() == Some(today));
        let due = self.due(now);
        if let Some((_, at)) = due {
            self.told = Some(at);
        }
        let days = again.into_iter().chain(due.map(|d| d.0));
        days.min_by_key(|d| (*d < today, *d))
    }

    /// The reminder that has come: the day it is about, and its time. One
    /// that was missed still comes while that day is not over.
    fn due(&self, now: NaiveDateTime) -> Option<(NaiveDate, NaiveDateTime)> {
        if self.off {
            return None;
        }
        let today = now.date();
        // The clock was ahead then: that says nothing.
        let told = self.told.filter(|t| *t <= now + Duration::days(1));
        let mut due: Option<(NaiveDate, NaiveDateTime)> = None;
        for lead in self.leads() {
            for ahead in 0..=lead {
                let day = today + Duration::days(ahead);
                let at = self.moment(day - Duration::days(lead));
                if at <= now && told.is_none_or(|t| at > t) && self.on(day) {
                    // The nearest day; what was missed before is told with it.
                    due = Some(due.map_or((day, at), |(d, t)| (d.min(day), t.max(at))));
                }
            }
        }
        due
    }

    /// The next reminder that comes today or tomorrow: the program does not
    /// sleep longer than that.
    pub fn next(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        if self.off {
            return None;
        }
        let soon = self.leads().flat_map(|lead| {
            (0..2).filter_map(move |ahead| {
                let date = now.date() + Duration::days(ahead);
                let at = self.moment(date);
                (at > now && self.on(date + Duration::days(lead))).then_some(at)
            })
        });
        let again = self.again.map(|a| a.0).filter(|t| *t > now);
        soon.chain(again).min()
    }
}

pub fn ready_made() -> Vec<MyDay> {
    let make = |&(id, name, _): &(u32, &str, &str)| MyDay {
        id,
        name: name.into(),
        every: 0,
        ..Default::default()
    };
    READY.iter().map(make).collect()
}

/// The days as saved, with the ready-made ones a save does not know yet.
pub fn loaded(saved: &[MyDay]) -> Vec<MyDay> {
    let mut all = ready_made();
    for day in &mut all {
        if let Some(s) = saved.iter().find(|s| s.id == day.id) {
            *day = MyDay {
                name: std::mem::take(&mut day.name),
                ..s.clone()
            };
        }
    }
    for s in saved.iter().filter(|s| s.ready().is_none()) {
        let mut day = s.clone();
        let taken = all.iter().any(|d| d.id == day.id);
        if day.id == 0 || taken || day.id >= u32::MAX / 2 {
            day.id = free_id(&all);
        }
        all.push(day);
    }
    all
}

pub fn free_id(all: &[MyDay]) -> u32 {
    let last = all.iter().map(|d| d.id).max().unwrap_or(0);
    last.max(FIRST_OWN - 1) + 1
}

/// A date as people write it: 2026-12-31, 2026.12.31, 12/31, 12월 31일, or
/// only the 21 of every month. Without a year it is this year's, or the next
/// one that comes if it is there `once`.
pub fn read_date(text: &str, once: bool, today: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim();
    let digits = |c: char| c.is_ascii_digit();
    if text.starts_with('-') || text.is_empty() {
        return None;
    }
    let parts: Vec<&str> = text
        .split(|c| !digits(c))
        .filter(|p| !p.is_empty())
        .collect();
    let packed = |s: &str| -> Option<Vec<u32>> {
        let at = match s.len() {
            8 => vec![&s[..4], &s[4..6], &s[6..]],
            4 => vec![&s[..2], &s[2..]],
            _ => vec![s],
        };
        at.into_iter().map(|p| p.parse().ok()).collect()
    };
    let numbers = match parts.as_slice() {
        [one] => packed(one)?,
        more => more
            .iter()
            .map(|p| p.parse().ok())
            .collect::<Option<Vec<u32>>>()?,
    };
    match *numbers.as_slice() {
        [y, m, d] => {
            let y = if y < 100 { y + 2000 } else { y };
            let y = i32::try_from(y).ok().filter(|y| (1900..=2200).contains(y));
            NaiveDate::from_ymd_opt(y?, m, d)
        }
        [m, d] => {
            // A leap day too, in a year that has it.
            let mut years = (today.year()..today.year() + 9).filter_map(|y| {
                let date = NaiveDate::from_ymd_opt(y, m, d)?;
                (!once || date >= today).then_some(date)
            });
            years.next()
        }
        [d] => (0..12).find_map(|k| {
            let month = today.with_day(1)? + chrono::Months::new(k);
            let date = month.with_day(d)?;
            (!once || date >= today).then_some(date)
        }),
        _ => None,
    }
}

/// The line that adds a day, and the day whose reminders are being chosen.
#[derive(Default)]
pub struct Form {
    date: String,
    name: String,
    every: u8,
    open: Option<u32>,
}

#[cfg(test)]
impl Form {
    pub fn open_for(id: u32) -> Self {
        Self {
            open: Some(id),
            ..Default::default()
        }
    }
}

/// "내일 · 12월 28일 (월)"
pub fn day_text(day: NaiveDate, today: NaiveDate) -> String {
    let date = format!("{} ({})", day.format("%-m월 %-d일"), ui::weekday(day));
    match (day - today).num_days() {
        0 => format!("오늘 · {date}"),
        1 => format!("내일 · {date}"),
        2 => format!("모레 · {date}"),
        n if n > 0 => format!("{n}일 뒤 · {date}"),
        _ => date,
    }
}

impl App {
    /// The calendars show the user's days from here on as they are now.
    pub fn own_days_changed(&self) {
        let e = &self.extra;
        crate::holidays::set_own(&e.my_holidays, &e.my_days, &e.vacations.list);
    }

    pub fn my_days_settings(&mut self, ui: &mut egui::Ui) {
        let tip = "빨간 날로 바꾸지 않고 이름만 표시해요.\n월급 · 연차수당 · OPI · TAI는 쉬는 날이면 바로 전 평일에, 패데는 그 전 금요일에 표시해요.";
        crate::settings::group_with_tip(ui, "내 기념일", tip, |ui| {
            let mut remove = None;
            let mut changed = false;
            for k in 0..self.extra.my_days.len() {
                if !self.extra.my_days[k].unknown() {
                    let (gone, new) = self.my_day_row(ui, k);
                    changed |= new;
                    remove = remove.or(gone.then_some(k));
                }
            }
            if let Some(k) = remove {
                let day = self.extra.my_days.remove(k);
                changed = true;
                self.say_undoable(
                    format!("‘{}’ 기념일을 지웠어요", shorten(&day.name, 20)),
                    crate::message::Undo::MyDay(k, Box::new(day)),
                );
            }
            if self.desktop.mute
                && self
                    .extra
                    .my_days
                    .iter()
                    .any(|d| !d.off && !d.lead.is_empty())
            {
                ui::hint(ui, "알람 받기가 꺼져 있어 알려 드리지 못해요");
            }
            changed |= self.my_day_form(ui);
            if changed {
                self.own_days_changed();
            }
        });
    }

    /// Returns whether to delete it, and whether it changed.
    fn my_day_row(&mut self, ui: &mut egui::Ui, k: usize) -> (bool, bool) {
        let tone = ui::t(ui);
        let (mut remove, mut changed) = (false, false);
        let day = &mut self.extra.my_days[k];
        let id = day.id;
        let open = &mut self.extra.day_form.open;
        ui.horizontal(|ui| {
            ui.set_min_height(26.);
            let ink = if day.off { tone.faint } else { tone.ink };
            let name = RichText::new(shorten(&day.name, 24)).strong().color(ink);
            let room = (ui.available_width() - 225.).clamp(56., 230.);
            ui.add_sized([room, 24.], egui::Label::new(name).truncate())
                .on_hover_text(&day.name);
            ui.label(RichText::new(day.when()).color(if day.off { ink } else { tone.muted }));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if day.ready().is_some() {
                    let mut on = !day.off;
                    changed = ui::switch(ui, &mut on).changed();
                    day.off = !on;
                    if changed && on {
                        // Switched on, it has nothing to make up for.
                        day.told = Some(Local::now().naive_local());
                    }
                } else {
                    // As wide as the switches above it.
                    let size = Vec2::new(32., 22.);
                    ui.allocate_ui_with_layout(
                        size,
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.set_min_size(size);
                            remove = icons::small_icon(ui, icons::Icon::Close, "삭제").clicked();
                        },
                    );
                }
                if day.off {
                    return;
                }
                let on = *open == Some(id) || !day.lead.is_empty();
                if icons::toggle_icon_sized(ui, icons::Icon::Bell, "미리 알림", on, 24.).clicked()
                {
                    *open = (*open != Some(id)).then_some(id);
                }
                if !day.lead.is_empty() && *open != Some(id) {
                    let leads = LEADS.iter().filter(|l| day.lead.contains(&l.0));
                    let leads: Vec<&str> = leads.map(|l| l.1).collect();
                    let text = format!(
                        "{} {}",
                        leads.join(", "),
                        day.moment(day.date).format("%H:%M")
                    );
                    ui.add(
                        egui::Label::new(RichText::new(text).size(11.5).color(ui::accent(ui)))
                            .truncate(),
                    );
                }
            });
        });
        if *open == Some(id) && !day.off {
            let was = (day.lead.clone(), day.at);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                for (lead, name) in LEADS {
                    let on = day.lead.contains(&lead);
                    if ui::pill(ui, on, name).clicked() {
                        if on {
                            day.lead.retain(|l| *l != lead);
                        } else {
                            day.lead.push(lead);
                            day.lead.sort_unstable();
                        }
                    }
                }
                if !day.lead.is_empty() {
                    ui.add_space(6.);
                    let at = u32::from(day.at.min(24 * 60 - 1));
                    let (mut hour, mut minute) = (at / 60, at % 60);
                    ui::time_input(ui, ("my_day", id), &mut hour, &mut minute);
                    day.at = (hour * 60 + minute) as u16;
                }
            });
            if was != (day.lead.clone(), day.at) {
                // What would have come before now is not made up for.
                day.told = Some(Local::now().naive_local());
                changed = true;
            }
        }
        (remove, changed)
    }

    fn my_day_form(&mut self, ui: &mut egui::Ui) -> bool {
        let form = &mut self.extra.day_form;
        let mut add = false;
        ui.horizontal_wrapped(|ui| {
            let name_width = (ui.available_width() - 328.).clamp(80., 150.);
            let entered = |ui: &egui::Ui, r: &egui::Response| {
                r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            };
            let date = ui.add(
                egui::TextEdit::singleline(&mut form.date)
                    .desired_width(100.)
                    .hint_text("12-31"),
            );
            let name = ui.add(
                egui::TextEdit::singleline(&mut form.name)
                    .desired_width(name_width)
                    .hint_text("결혼기념일"),
            );
            add = entered(ui, &date) || entered(ui, &name);
            let mut every = usize::from(form.every);
            ui::segmented(ui, &mut every, &EVERY);
            form.every = every as u8;
            add |= icons::icon_button(ui, icons::Icon::Plus, "추가").clicked();
        });
        if !add {
            return false;
        }
        let now = Local::now().naive_local();
        let name = form.name.trim();
        let Some(date) = read_date(&form.date, form.every == ONCE, now.date()) else {
            self.desktop.last_action = "날짜는 12-31이나 2026-12-31처럼 적어 주세요".into();
            return false;
        };
        if name.is_empty() {
            self.desktop.last_action = "기념일 이름을 적어 주세요".into();
            return false;
        }
        let all = &mut self.extra.my_days;
        let day = MyDay {
            id: free_id(all),
            name: crate::whole_prefix(name, 60).to_owned(),
            date,
            every: form.every,
            told: Some(now),
            ..Default::default()
        };
        // Its reminders can be chosen right away.
        *form = Form {
            open: Some(day.id),
            ..Default::default()
        };
        all.push(day);
        // The ready-made ones first, then by day.
        all.sort_by_key(|d| match d.ready() {
            Some(_) => (d.id, NaiveDate::MIN),
            None => (FIRST_OWN, d.date),
        });
        self.desktop.last_action.clear();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }
    fn days_of(id: u32, year: i32) -> Vec<String> {
        let day = ready_made().into_iter().find(|r| r.id == id).unwrap();
        let first = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
        let all = first.iter_days().take_while(|x| x.year() == year);
        all.filter(|x| day.on(*x))
            .map(|x| x.format("%m-%d").to_string())
            .collect()
    }

    #[test]
    fn ready_made_days_move_to_the_working_day_before() {
        crate::holidays::set_own(&[], &[], &[]);
        assert_eq!(
            days_of(PAYDAY, 2026),
            [
                // The 21st of February is a Saturday, of March too; of June a
                // Sunday; of November a Saturday.
                "01-21", "02-20", "03-20", "04-21", "05-21", "06-19", "07-21", "08-21", "09-21",
                "10-21", "11-20", "12-21"
            ]
        );
        // 추석 연휴 2029 is from the 21st (a Friday) to the 23rd.
        assert!(days_of(PAYDAY, 2029).contains(&"09-20".to_owned()));
        assert_eq!(days_of(LEAVE_PAY, 2026), ["03-10"]);
        assert_eq!(days_of(LEAVE_PAY, 2029), ["03-09"]);
        // A Saturday in 2026, a Sunday in 2027. In 2033 it is 설날, and the
        // 30th is a holiday and a Sunday, the 29th a Saturday.
        assert_eq!(days_of(OPI, 2026), ["01-30"]);
        assert_eq!(days_of(OPI, 2027), ["01-29"]);
        assert_eq!(days_of(OPI, 2033), ["01-28"]);
        assert_eq!(days_of(TAI, 2026), ["07-08", "12-24"]);
        assert_eq!(days_of(TAI, 2028), ["07-07", "12-22"]);
        assert_eq!(days_of(BLUE, 2026).len(), 12);
        assert_eq!(days_of(BLUE, 2026)[11], "12-18");
    }

    #[test]
    fn a_day_off_of_ones_own_moves_them_too() {
        let mine = crate::holidays::MyHoliday {
            date: d("2026-12-24"),
            name: "창립기념일".into(),
            yearly: false,
        };
        crate::holidays::set_own(&[mine], &ready_made(), &[]);
        assert_eq!(days_of(TAI, 2026), ["07-08", "12-23"]);
        let day = crate::holidays::day(d("2026-12-23"));
        assert_eq!(
            (day.holiday.as_deref(), day.names().as_str()),
            (None, "TAI")
        );
        let day = crate::holidays::day(d("2026-12-18"));
        assert!(day.blue && day.names() == "패데");
        // Turned off, nothing is left of it.
        let mut all = ready_made();
        all[4].off = true;
        crate::holidays::set_own(&[], &all, &[]);
        let day = crate::holidays::day(d("2026-12-18"));
        assert!(!day.blue && day.names().is_empty());
        assert_eq!(crate::holidays::day(d("2026-12-24")).names(), "TAI");
        crate::holidays::set_own(&[], &[], &[]);
    }

    fn own(date: &str, every: u8) -> MyDay {
        MyDay {
            id: FIRST_OWN,
            name: "생신".into(),
            date: d(date),
            every,
            ..Default::default()
        }
    }

    #[test]
    fn own_days_come_every_year_every_month_or_once() {
        let day = own("1960-05-03", 0);
        assert!(day.on(d("2027-05-03")) && !day.on(d("2027-06-03")));
        // A leap day is told on the last of February in other years.
        let day = own("2024-02-29", 0);
        assert!(day.on(d("2028-02-29")) && !day.on(d("2028-02-28")) && day.on(d("2027-02-28")));
        let day = own("2026-01-31", MONTHLY);
        assert!(day.on(d("2026-04-30")) && day.on(d("2026-02-28")) && !day.on(d("2026-03-30")));
        let day = own("2026-12-31", ONCE);
        assert!(day.on(d("2026-12-31")) && !day.on(d("2027-12-31")));
    }

    #[test]
    fn a_reminder_comes_once_and_late_only_until_the_day_is_over() {
        let mut day = own("2026-12-31", 0);
        day.lead = vec![0, 1, 7];
        assert_eq!(day.due(t("2026-12-24 08:59")), None);
        assert_eq!(day.next(t("2026-12-24 08:59")), Some(t("2026-12-24 09:00")));
        assert_eq!(day.next(t("2026-12-23 20:00")), Some(t("2026-12-24 09:00")));
        assert_eq!(day.next(t("2026-12-25 10:00")), None);
        let due = day.due(t("2026-12-24 09:00")).unwrap();
        assert_eq!(due, (d("2026-12-31"), t("2026-12-24 09:00")));
        day.told = Some(due.1);
        assert_eq!(day.due(t("2026-12-24 09:01")), None);
        assert_eq!(day.due(t("2026-12-30 08:00")), None);
        // The PC was off on the day before: told in the morning of the day,
        // and once more at its own time.
        let late = day.due(t("2026-12-31 07:00")).unwrap();
        assert_eq!(late, (d("2026-12-31"), t("2026-12-30 09:00")));
        day.told = Some(late.1);
        assert_eq!(day.due(t("2026-12-31 08:00")), None);
        let last = day.due(t("2026-12-31 23:00")).unwrap();
        day.told = Some(last.1);
        assert_eq!(day.due(t("2026-12-31 23:59")), None);
        // Missed altogether: nothing is said of a day that is over.
        assert_eq!(day.due(t("2027-01-01 00:10")), None);
        // Everything missed at once is one reminder.
        day.told = None;
        assert_eq!(
            day.due(t("2026-12-31 12:00")),
            Some((d("2026-12-31"), t("2026-12-31 09:00")))
        );
        day.off = true;
        assert_eq!(day.due(t("2026-12-31 12:00")), None);
        assert_eq!(day.next(t("2026-12-24 08:00")), None);
    }

    #[test]
    fn five_minutes_later_and_the_next_reminder_ring_once_each() {
        // "5분 뒤" was pressed and the PC switched off; it is on again for
        // the next month's day.
        let mut day = own("2026-01-31", MONTHLY);
        day.lead = vec![0];
        day.told = Some(t("2026-10-31 09:00"));
        day.again = Some((t("2026-10-31 09:05"), d("2026-10-31")));
        assert_eq!(day.ring(t("2026-11-30 09:00")), Some(d("2026-11-30")));
        assert_eq!(day.ring(t("2026-11-30 09:01")), None, "once");
        // Asked to come again just when the next one is due: one reminder.
        let mut day = own("2026-12-31", 0);
        day.lead = vec![0, 1];
        day.told = Some(t("2026-12-30 09:00"));
        day.again = Some((t("2026-12-31 08:59"), d("2026-12-31")));
        assert_eq!(day.ring(t("2026-12-31 09:00")), Some(d("2026-12-31")));
        assert_eq!(day.ring(t("2026-12-31 09:01")), None);
        // Past midnight it still comes, a day later no more.
        for (now, want) in [
            ("2027-01-01 00:03", Some(d("2026-12-31"))),
            ("2027-01-02 09:00", None),
        ] {
            day.again = Some((t("2027-01-01 00:03"), d("2026-12-31")));
            assert_eq!(day.ring(t(now)), want);
            assert_eq!((day.ring(t(now)), day.again), (None, None));
        }
    }

    /// A clock that runs, with the PC off now and then: every reminder comes
    /// once, or not at all if the PC was off until the day was over.
    #[test]
    fn reminders_come_once_whatever_the_pc_does() {
        crate::holidays::set_own(&[], &[], &[]);
        let mut dice = 88172645463325252_u64;
        let mut roll = |n: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice >> 16) % n
        };
        for id in [PAYDAY, TAI, BLUE] {
            let mut day = ready_made().into_iter().find(|r| r.id == id).unwrap();
            day.lead = vec![0, 1, 7];
            day.told = Some(t("2026-01-01 00:00"));
            let mut now = t("2026-01-01 00:00");
            let mut on_since = now;
            let mut rang: std::collections::BTreeMap<NaiveDate, usize> = Default::default();
            while now.year() == 2026 {
                if let Some(about) = day.ring(now) {
                    assert!(about >= now.date(), "{now} {about}");
                    assert!(day.on(about));
                    *rang.entry(about).or_default() += 1;
                    assert_eq!(day.ring(now), None);
                }
                // Always on at the time itself: it does not come late.
                let today = now.date();
                if now.time() >= day.moment(today).time() && day.on(today) {
                    assert!(rang.contains_key(&today), "{now} {on_since}");
                }
                let off = roll(20) == 0;
                now += Duration::minutes(if off { roll(4 * 1440) } else { roll(90) } as i64);
                if off {
                    on_since = now;
                    // It was saved and read again.
                    let saved = serde_json::to_string(&day).unwrap();
                    day = serde_json::from_str(&saved).unwrap();
                }
            }
            assert!(rang.values().all(|n| *n <= 3), "{rang:?}");
        }
    }

    #[test]
    fn dates_are_read_as_people_write_them() {
        let today = d("2026-12-27");
        let read = |s| read_date(s, false, today).map(|x| x.to_string());
        for s in [
            "2026-12-31",
            "2026.12.31",
            "20261231",
            "26/12/31",
            "12-31",
            "12월 31일",
            "1231",
        ] {
            assert_eq!(read(s).as_deref(), Some("2026-12-31"), "{s}");
        }
        assert_eq!(read("21").as_deref(), Some("2026-12-21"));
        assert_eq!(read("2/29").as_deref(), Some("2028-02-29"));
        for s in [
            "",
            "-",
            "13-45",
            "99999999999",
            "2026-2-30",
            "99999-1-1",
            "내일",
            "0",
        ] {
            assert_eq!(read(s), None, "{s}");
        }
        // Once: the one that comes next.
        assert_eq!(read_date("1/5", true, today), Some(d("2027-01-05")));
    }

    /// Written into the line and Enter: it is in the list and the calendar,
    /// and its reminders are there to choose; the past ones do not ring.
    #[test]
    fn a_day_is_added_in_one_line() {
        use egui::{Event, Key, PointerButton};
        let today = Local::now().date_naive();
        let mut a = App::sample(today);
        let ctx = egui::Context::default();
        let frame = |a: &mut App, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(520., 600.),
                )),
                events,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| a.my_days_settings(ui));
            });
            crate::date_line::tests::texts(&out)
        };
        let click = |a: &mut App, text: &str| {
            let texts = frame(a, vec![]);
            let found = texts.iter().rev().find(|t| t.0 == text);
            let pos = found.unwrap_or_else(|| panic!("no {text}")).1.center();
            frame(a, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let button = Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(a, vec![button]);
            }
        };
        let day = today + Duration::days(1);
        frame(&mut a, vec![]);
        click(&mut a, "12-31");
        frame(&mut a, vec![Event::Text(day.format("%m/%d").to_string())]);
        click(&mut a, "결혼기념일");
        frame(&mut a, vec![Event::Text("이사한 날".into())]);
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        frame(&mut a, vec![enter]);
        assert_eq!(a.extra.my_days.len(), 6);
        assert!(crate::holidays::day(day).names().contains("이사한 날"));
        // A week before it is over: set now, it has nothing to say.
        click(&mut a, "일주일 전");
        assert_eq!(a.extra.my_days[5].lead, [7]);
        assert_eq!(a.extra.my_days[5].due(Local::now().naive_local()), None);
    }

    #[test]
    fn saves_from_before_have_the_ready_made_days_and_odd_ones_do_no_harm() {
        assert_eq!(loaded(&[]), ready_made());
        let saved: Vec<MyDay> = serde_json::from_str(
            r#"[{"id":3,"off":true},{"id":42,"name":"later","new":1},
                {"id":0,"name":"a","lead":[60000,1],"at":65535},
                {"id":4294967295,"date":"0001-01-01","every":9}]"#,
        )
        .unwrap();
        let all = loaded(&saved);
        assert_eq!(all.len(), 8);
        assert!(all[2].off && all[2].name == "OPI");
        assert_eq!((all[5].id, all[5].name.as_str()), (42, "later"));
        let mut ids: Vec<u32> = all.iter().map(|x| x.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 8);
        for day in &all {
            let _ = (
                day.clone().ring(t("2026-12-31 12:00")),
                day.next(t("2026-12-31 12:00")),
            );
            assert!(!day.when().is_empty());
        }
        // Nothing changes by being saved and read again.
        assert_eq!(loaded(&all), all);
    }
}
