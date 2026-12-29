use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use eframe::egui::Vec2;
#[cfg(test)]
mod deadline_tests {
    use super::*;
    #[test]
    fn deadline_uses_end_date_and_completes_as_one_task() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let mut w = Workspace::sample(day);
        let n = &mut w.notes[0];
        n.deadline = true;
        n.set_span(
            day.and_hms_opt(9, 0, 0).unwrap(),
            (day + Duration::days(4)).and_hms_opt(18, 0, 0).unwrap(),
        );
        assert_eq!(n.deadline_date(), Some(day + Duration::days(4)));
        assert!(!n.occurs(day));
        assert!(n.occurs(day + Duration::days(4)));
        assert_eq!(n.dday(day), "D-4");
        assert_eq!(n.dday(day + Duration::days(4)), "D-day");
        assert_eq!(n.dday(day + Duration::days(5)), "D+1");
        w.complete(0, true, Local::now());
        assert!(w.notes[0].done_on(Some(day)));
        w.notes[0].clear_schedule();
        assert_eq!(w.notes[0].date, None);
        assert!(w.notes[0].done);
    }
}
/// A repeating memo is due again within this many days.
const YEAR: i64 = 370;

#[derive(Clone)]
pub struct Note {
    pub title: String,
    pub body: String,
    pub document: crate::composer::Document,
    pub reminder: Option<NaiveDateTime>,
    /// How the main alarm repeats (`alarm::REPEATS`; 0: once).
    pub alarm_repeat: u8,
    /// An early reminder this many minutes before the main alarm (0: none).
    pub alarm_lead: u16,
    /// The day of the month chosen for a monthly alarm (0: that of
    /// `reminder`): February does not make the 31st the 28th for good.
    pub alarm_day: u8,
    /// The main alarm whose early reminder was answered.
    pub alarm_early_done: Option<NaiveDateTime>,
    /// Extra one-time alarms.
    pub alarm_more: Vec<NaiveDateTime>,
    pub locked: bool,
    pub purged: bool,
    pub date: Option<NaiveDate>,
    pub deadline: bool,
    pub duration: u16,
    pub end_time: Option<NaiveTime>,
    pub occurrence_completed: std::collections::BTreeMap<NaiveDate, NaiveDateTime>,
    pub occurrence_comments: std::collections::BTreeMap<NaiveDate, Vec<String>>,
    pub time: NaiveTime,
    /// No time was chosen: `time` is only a default.
    pub untimed: bool,
    pub done: bool,
    pub completed: Option<NaiveDateTime>,
    pub starred: bool,
    pub recurring: bool,
    pub repeat: crate::repeat::Repeat,
    pub project: Option<usize>,
    pub parents: Vec<usize>,
    pub created: NaiveDateTime,
    pub wiki: bool,
    pub folder: Option<usize>,
    /// Wiki tab the memo is filed in (at the tab's root unless `folder`).
    /// `None` with no folder: an unfiled wiki memo.
    pub wiki_tab: Option<usize>,
    /// Comments: when they were written, then what they say.
    pub wiki_comments: Vec<String>,
    pub journal_comments: Vec<String>,
    /// Tables, pictures and formatting of comments, by their first line.
    pub comment_docs: std::collections::BTreeMap<String, crate::composer::Document>,
    pub color: eframe::egui::Color32,
    pub topmost: bool,
    /// The sticker's X button does nothing: only its right-click menu closes it.
    pub close_locked: bool,
    pub fold: u8,
    pub deleted: bool,
    pub has_image: bool,
    pub has_table: bool,
    pub has_link: bool,
    /// When the user last changed what it says (title, body, tabs, tables,
    /// pictures, formatting); `None`: never recorded. Stamped by the
    /// development catalog only (M5-4); never filled in afterwards.
    pub content_modified_at: Option<NaiveDateTime>,
    /// When the user last opened or selected it (repeats within 30 s are
    /// one; a session restoring its windows is not).
    pub last_accessed_at: Option<NaiveDateTime>,
    /// When its general folder or project place last changed (undo and
    /// redo too; reordering, hiding and renaming are not).
    pub membership_changed_at: Option<NaiveDateTime>,
    pub pos: Vec2,
}
impl Note {
    pub fn new(title: &str, date: Option<NaiveDate>, i: usize) -> Self {
        Self {
            title: title.into(),
            body: "아이디어와 준비할 내용을 여기에 정리하세요.".into(),
            document: Default::default(),
            reminder: None,
            alarm_repeat: 0,
            alarm_lead: 0,
            alarm_day: 0,
            alarm_early_done: None,
            alarm_more: vec![],
            locked: false,
            purged: false,
            date,
            deadline: false,
            duration: 1,
            end_time: None,
            occurrence_completed: Default::default(),
            occurrence_comments: Default::default(),
            time: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
            untimed: true,
            done: false,
            completed: None,
            starred: false,
            recurring: false,
            repeat: Default::default(),
            project: None,
            parents: vec![],
            created: Local::now().naive_local(),
            wiki: false,
            folder: None,
            wiki_tab: None,
            wiki_comments: vec![],
            journal_comments: vec![],
            comment_docs: Default::default(),
            color: crate::PALETTE[i % 10],
            topmost: false,
            close_locked: false,
            fold: 0,
            deleted: false,
            has_image: false,
            has_table: false,
            has_link: false,
            content_modified_at: None,
            last_accessed_at: None,
            membership_changed_at: None,
            pos: Vec2::new(30. + (i % 3) as f32 * 300., 30. + (i / 3) as f32 * 240.),
        }
    }
}
impl Note {
    pub fn deadline_date(&self) -> Option<NaiveDate> {
        self.deadline
            .then(|| {
                self.date
                    .map(|d| d + Duration::days(i64::from(self.duration.max(1)) - 1))
            })
            .flatten()
    }
    /// The days the memo's calendar band covers: a 이날까지 업무 shows on its
    /// last day only.
    pub fn span(&self) -> Option<(NaiveDate, NaiveDate)> {
        if let Some(end) = self.deadline_date() {
            return Some((end, end));
        }
        let start = self.date?;
        Some((
            start,
            start + Duration::days(i64::from(self.duration.max(1)) - 1),
        ))
    }
    /// Make the memo a schedule from `start` to `end` (one day: a 당일 일정).
    /// A 이날까지 업무 stops being one, so its band and its due date cannot
    /// disagree. A memo that was done stays done on every day.
    pub fn set_days(&mut self, start: NaiveDate, end: NaiveDate) {
        let (start, end) = (start.min(end), start.max(end));
        let len = ((end - start).num_days() + 1).clamp(1, i64::from(u16::MAX)) as u16;
        let was_multi = self.duration > 1 && !self.deadline && self.date.is_some();
        if self.done && len > 1 {
            let at = self
                .completed
                .unwrap_or_else(|| chrono::Local::now().naive_local());
            for k in 0..i64::from(len) {
                self.occurrence_completed
                    .entry(start + Duration::days(k))
                    .or_insert(at);
            }
        }
        self.deadline = false;
        self.date = Some(start);
        self.duration = len;
        if was_multi && len == 1 {
            // One day left: done when that day was.
            let left = self.occurrence_completed.get(&start).copied();
            self.occurrence_completed.clear();
            self.done = left.is_some();
            self.completed = left;
            return;
        }
        self.refresh_done();
    }
    pub fn dday(&self, today: NaiveDate) -> String {
        match self.deadline_date().map(|d| (d - today).num_days()) {
            Some(0) => "D-day".into(),
            Some(n) if n > 0 => format!("D-{n}"),
            Some(n) => format!("D+{}", -n),
            None => String::new(),
        }
    }
    pub fn clear_schedule(&mut self) {
        self.date = None;
        self.deadline = false;
        self.duration = 1;
        self.end_time = None;
        self.repeat = Default::default();
        self.recurring = false;
    }
    /// Update an explicit schedule as one operation. Completion timestamps record
    /// when work finished; moving a schedule only moves its occurrence date keys.
    pub fn set_span(&mut self, first: NaiveDateTime, last: NaiveDateTime) {
        let (start, end) = if first <= last {
            (first, last)
        } else {
            (last, first)
        };
        let was_single = self.duration <= 1 && self.repeat.is_none();
        let single_completed = if was_single && self.done {
            self.completed
        } else {
            None
        };
        if was_single {
            self.occurrence_completed.clear();
        }
        self.move_start(start.date());
        self.time = start.time();
        self.end_time = Some(end.time());
        self.duration =
            ((end.date() - start.date()).num_days() + 1).clamp(1, u16::MAX as i64) as u16;
        if self.duration > 1 {
            if let Some(completed) = single_completed {
                self.occurrence_completed
                    .entry(start.date())
                    .or_insert(completed);
            }
        }
        self.refresh_done();
    }
    pub fn move_start(&mut self, date: NaiveDate) {
        if let Some(old) = self.date {
            let delta = date - old;
            self.occurrence_completed = std::mem::take(&mut self.occurrence_completed)
                .into_iter()
                .map(|(d, t)| (d + delta, t))
                .collect();
            self.occurrence_comments = std::mem::take(&mut self.occurrence_comments)
                .into_iter()
                .map(|(d, c)| (d + delta, c))
                .collect();
        }
        let was_unassigned = self.date.is_none();
        self.date = Some(date);
        if self.duration > 1 {
            if was_unassigned && self.done {
                if let Some(t) = self.completed {
                    for d in self.days() {
                        self.occurrence_completed.insert(d, t);
                    }
                }
            }
            self.refresh_done();
        }
    }
    pub fn days(&self) -> Vec<NaiveDate> {
        if let Some(end) = self.deadline_date() {
            return vec![end];
        }
        self.date
            .map(|d| {
                (0..self.duration.max(1))
                    .map(|i| d + Duration::days(i as i64))
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn occurs(&self, d: NaiveDate) -> bool {
        if let Some(end) = self.deadline_date() {
            return d == end || (!self.repeat.is_none() && self.repeat.matches(end, d));
        }
        self.date.is_some_and(|start| {
            let len = self.duration.max(1) as i64;
            (d >= start && d < start + Duration::days(len))
                || (!self.repeat.is_none()
                    && (0..len).any(|k| self.repeat.matches(start, d - Duration::days(k))))
        })
    }
    /// Its body and those of its comments: whatever can hold pictures.
    pub fn documents(&self) -> impl Iterator<Item = &crate::composer::Document> {
        std::iter::once(&self.document).chain(self.comment_docs.values())
    }
    pub fn documents_mut(&mut self) -> impl Iterator<Item = &mut crate::composer::Document> {
        std::iter::once(&mut self.document).chain(self.comment_docs.values_mut())
    }
    /// Its time for putting a day's memos in order: without one, first.
    pub fn when(&self) -> NaiveTime {
        if self.untimed {
            NaiveTime::MIN
        } else {
            self.time
        }
    }
    /// "12월 30일 14:00", or only the day.
    pub fn day_text(&self, d: NaiveDate) -> String {
        let day = d.format("%-m월 %-d일");
        if self.untimed {
            day.to_string()
        } else {
            format!("{day} {}", self.time.format("%H:%M"))
        }
    }
    /// Its title, or what it begins with.
    pub fn name(&self) -> &str {
        let title = self.title.trim();
        if !title.is_empty() {
            return title;
        }
        let line = self.body.lines().map(str::trim).find(|l| !l.is_empty());
        line.filter(|_| !self.locked).unwrap_or("제목 없음")
    }
    /// It is completed day by day: a schedule of several days, or a
    /// repeating one. A 이날까지 업무 is one task, however long it is.
    pub fn per_day(&self) -> bool {
        self.date.is_some() && (!self.repeat.is_none() || (self.duration > 1 && !self.deadline))
    }
    /// The first day from `from` on that it is due.
    pub fn next_on(&self, from: NaiveDate) -> Option<NaiveDate> {
        if self.repeat.is_none() {
            return self.days().into_iter().find(|d| *d >= from);
        }
        let from = from.max(self.days().first().copied()?);
        (0..YEAR)
            .map(|k| from + Duration::days(k))
            .find(|d| self.occurs(*d))
    }
    /// The last day up to `until` that it was due.
    fn last_on(&self, until: NaiveDate) -> Option<NaiveDate> {
        let start = self.date?;
        (0..YEAR)
            .map(|k| until - Duration::days(k))
            .take_while(|d| *d >= start)
            .find(|d| self.occurs(*d))
    }
    /// The day that is meant when no day is said: today's, else the last one
    /// before it that is still open, else the next.
    pub fn due_day(&self, today: NaiveDate) -> Option<NaiveDate> {
        let start = self.date?;
        if self.occurs(today) {
            return Some(today);
        }
        let open = |d: &NaiveDate| !self.occurrence_completed.contains_key(d);
        if self.repeat.is_none() {
            return self.days().into_iter().find(open).or(Some(start));
        }
        let last = self.last_on(today);
        last.filter(open).or_else(|| self.next_on(today)).or(last)
    }
    /// The run of days (`first`, `last`) that `d` belongs to.
    pub fn run_of(&self, d: NaiveDate) -> (NaiveDate, NaiveDate) {
        let len = i64::from(self.duration.max(1));
        let start = self.date.unwrap_or(d);
        if self.deadline {
            return (d, d);
        }
        let first = if self.repeat.is_none() {
            start
        } else {
            (0..len)
                .map(|k| d - Duration::days(k))
                .find(|s| self.repeat.matches(start, *s))
                .unwrap_or(d)
        };
        (first, first + Duration::days(len - 1))
    }
    /// The days for which a list shows a row. A repeating memo is shown once,
    /// for the day it is due next.
    pub fn listed(&self, mode: usize, today: NaiveDate) -> Vec<Option<NaiveDate>> {
        if self.date.is_none() {
            return vec![None];
        }
        if self.repeat.is_none() {
            return self.days().into_iter().map(Some).collect();
        }
        let day = match mode {
            2 => Some(today).filter(|d| self.occurs(*d)),
            3 => self.next_on(today + Duration::days(1)),
            _ => self.due_day(today),
        };
        day.into_iter().map(Some).collect()
    }
    /// The day it was due, if that has passed without it being done. One that
    /// repeats comes back by itself.
    pub fn overdue(&self, today: NaiveDate) -> Option<NaiveDate> {
        if self.done || self.recurring || !self.repeat.is_none() {
            return None;
        }
        let last = *self.days().last()?;
        (last < today && !self.done_on(Some(last))).then_some(last)
    }
    /// It is due on a day from `from` to `to`.
    pub fn due_between(&self, from: Option<NaiveDate>, to: Option<NaiveDate>) -> bool {
        let Some(start) = self.date else {
            return false;
        };
        let next = self.next_on(from.unwrap_or(start));
        next.is_some_and(|d| to.is_none_or(|to| d <= to))
    }
    pub fn done_on(&self, d: Option<NaiveDate>) -> bool {
        if self.per_day() {
            d.is_some_and(|d| self.occurrence_completed.contains_key(&d))
        } else {
            self.done
        }
    }
    pub fn refresh_done(&mut self) {
        if !self.repeat.is_none() && self.date.is_some() {
            // It has no end, so it is never done as a whole. One that was
            // (before 3.0 a tick completed all of it) was done that day.
            if std::mem::take(&mut self.done) && self.occurrence_completed.is_empty() {
                let at = self.completed.unwrap_or_else(|| Local::now().naive_local());
                if let Some(day) = self.last_on(at.date()).or(self.date) {
                    self.occurrence_completed.insert(day, at);
                }
            }
            self.completed = self.occurrence_completed.values().max().copied();
            return;
        }
        if self.deadline {
            return;
        }
        let Some(start) = self.date else {
            return;
        };
        let had_occurrences = !self.occurrence_completed.is_empty();
        let expected = self.duration.max(1) as i64;
        self.occurrence_completed.retain(|d, _| {
            let offset = (*d - start).num_days();
            offset >= 0 && offset < expected
        });
        if self.duration <= 1 {
            if had_occurrences {
                self.completed = self.occurrence_completed.get(&start).copied();
                self.done = self.completed.is_some();
                self.occurrence_completed.clear();
            } else if !self.done {
                self.completed = None;
            }
            return;
        }
        // Unique dates inside this inclusive span are complete iff their count
        // equals its length. This stays linear for schedules longer than 255 days.
        self.done = self.occurrence_completed.len() == expected as usize;
        self.completed = self.occurrence_completed.values().max().copied();
    }
}
/// The memos, remembering which ones were handed out for changing so that
/// saving only has to look at those.
#[derive(Default)]
pub struct Notes {
    items: Vec<Note>,
    touched: std::collections::BTreeSet<usize>,
    revision: u64,
    /// Any memo may have changed (the whole list was borrowed for writing).
    all: bool,
    /// The revision at which each memo was last handed out for changing, and
    /// the one at which the whole list was.
    #[cfg(feature = "catalog-revamp")]
    lent: (std::collections::HashMap<usize, u64>, u64),
}
impl Notes {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Whether memo `i` may have changed since the list was at `revision`:
    /// for what is worked out memo by memo.
    #[cfg(feature = "catalog-revamp")]
    pub fn changed_since(&self, i: usize, revision: u64) -> bool {
        let (each, all) = &self.lent;
        revision < *all || each.get(&i).is_some_and(|at| *at > revision)
    }
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    fn lend(&mut self, i: usize) {
        self.changed();
        self.touched.insert(i);
        #[cfg(feature = "catalog-revamp")]
        self.lent.0.insert(i, self.revision);
    }
    pub fn push(&mut self, n: Note) {
        self.lend(self.items.len());
        self.items.push(n);
    }
    pub fn get_mut(&mut self, i: usize) -> Option<&mut Note> {
        self.lend(i);
        self.items.get_mut(i)
    }
    /// The memos for a change that is not part of what is saved (such as
    /// releasing a picture's texture).
    pub fn untracked_mut(&mut self) -> &mut [Note] {
        &mut self.items
    }
    /// A memo to change for the next save only: no change of the list
    /// (its activity times, M5-4; what reads them keeps its own count).
    #[cfg(feature = "catalog-revamp")]
    pub fn quiet_mut(&mut self, i: usize) -> &mut Note {
        self.touched.insert(i);
        &mut self.items[i]
    }
    /// The memos handed out for changing since the last call; `None` when
    /// any of them may have changed.
    pub fn take_touched(&mut self) -> Option<Vec<usize>> {
        let touched = std::mem::take(&mut self.touched);
        if std::mem::take(&mut self.all) {
            None
        } else {
            Some(touched.into_iter().collect())
        }
    }
}
impl From<Vec<Note>> for Notes {
    fn from(items: Vec<Note>) -> Self {
        // Every list counts on from a number of its own: what was worked out
        // for another one (before a backup was restored) never passes for
        // what belongs to this one.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let revision = NEXT.fetch_add(1 << 32, std::sync::atomic::Ordering::Relaxed);
        Self {
            items,
            touched: Default::default(),
            revision,
            all: true,
            #[cfg(feature = "catalog-revamp")]
            lent: (Default::default(), revision),
        }
    }
}
impl std::ops::Deref for Notes {
    type Target = [Note];
    fn deref(&self) -> &[Note] {
        &self.items
    }
}
impl std::ops::DerefMut for Notes {
    fn deref_mut(&mut self) -> &mut [Note] {
        self.changed();
        self.all = true;
        #[cfg(feature = "catalog-revamp")]
        {
            self.lent = (Default::default(), self.revision);
        }
        &mut self.items
    }
}
impl std::ops::Index<usize> for Notes {
    type Output = Note;
    fn index(&self, i: usize) -> &Note {
        &self.items[i]
    }
}
impl std::ops::IndexMut<usize> for Notes {
    fn index_mut(&mut self, i: usize) -> &mut Note {
        self.lend(i);
        &mut self.items[i]
    }
}
pub struct Workspace {
    pub notes: Notes,
    pub projects: Vec<String>,
    pub links: Vec<(usize, usize)>,
}
impl Workspace {
    pub fn sample(today: NaiveDate) -> Self {
        let mut notes = vec![
            Note::new("디자인 방향 정리", Some(today), 0),
            Note::new("화면 흐름 검토", Some(today), 1),
            Note::new("주간 회의 준비", Some(today + Duration::days(1)), 2),
            Note::new("프로토타입 확인", Some(today + Duration::days(3)), 3),
            Note::new("떠오른 아이디어 모으기", None, 4),
            Note::new("하루 마무리 정리", Some(today), 5),
        ];
        notes[0].body = "캘린더 가독성을 높이고 메모와 일정을 자연스럽게 연결해요.".into();
        notes[0].has_image = true;
        notes[1].has_table = true;
        notes[2].has_link = true;
        notes[0].starred = true;
        notes[0].wiki = true;
        notes[0].folder = Some(0);
        notes[0].wiki_tab = Some(0);
        notes[0].project = Some(0);
        notes[1].project = Some(0);
        notes[5].recurring = true;
        Self {
            notes: notes.into(),
            projects: vec!["OhMemoJang".into(), "개인 업무".into()],
            links: vec![(0, 1)],
        }
    }
    pub fn complete(&mut self, i: usize, done: bool, now: DateTime<Local>) {
        let n = &mut self.notes[i];
        if !n.repeat.is_none() && n.date.is_some() {
            let Some(day) = n.due_day(now.date_naive()) else {
                return;
            };
            if done {
                n.occurrence_completed.insert(day, now.naive_local());
            } else {
                n.occurrence_completed.remove(&day);
            }
            n.refresh_done();
        } else if n.duration > 1 && n.date.is_some() && !n.deadline {
            for d in n.days() {
                if done {
                    n.occurrence_completed.entry(d).or_insert(now.naive_local());
                } else {
                    n.occurrence_completed.remove(&d);
                }
            }
            n.refresh_done();
        } else {
            if n.done != done {
                n.done = done;
                n.completed = if done { Some(now.naive_local()) } else { None };
            }
            n.occurrence_completed.clear();
            if !done {
                n.completed = None;
            }
        }
    }

    pub fn connect(&mut self, a: usize, b: usize) {
        let e = (a.min(b), a.max(b));
        if a != b && !self.links.contains(&e) {
            self.links.push(e);
        }
    }
    pub fn reparent(&mut self, c: usize, p: usize) -> bool {
        if c >= self.notes.len() || p >= self.notes.len() {
            return false;
        }
        let mut stack = vec![p];
        let mut visited = std::collections::HashSet::new();
        while let Some(i) = stack.pop() {
            if i == c {
                return false;
            }
            if visited.insert(i) {
                stack.extend(self.notes[i].parents.iter().copied());
            }
        }
        if !self.notes[c].parents.contains(&p) {
            self.notes[c].parents.push(p);
        }

        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_a_band_end_makes_a_stretch_and_back_a_single_day() {
        let d = |n: u32| NaiveDate::from_ymd_opt(2026, 11, n).unwrap();
        let mut n = Note::new("회의", Some(d(10)), 0);
        assert_eq!(n.span(), Some((d(10), d(10))));
        // Right end to the 13th: 10 ~ 13.
        n.set_days(d(10), d(13));
        assert_eq!((n.date, n.duration), (Some(d(10)), 4));
        assert!(n.occurs(d(12)) && !n.occurs(d(14)));
        // Left end past the other end: the days swap round.
        n.set_days(d(13), d(11));
        assert_eq!(n.span(), Some((d(11), d(13))));
        // Back to one day: a 당일 일정.
        n.set_days(d(11), d(11));
        assert_eq!((n.date, n.duration, n.deadline), (Some(d(11)), 1, false));
    }
    #[test]
    fn stretching_a_deadline_memo_makes_it_a_plain_schedule() {
        let d = |n: u32| NaiveDate::from_ymd_opt(2026, 11, n).unwrap();
        let mut n = Note::new("보고서", Some(d(1)), 0);
        n.deadline = true;
        n.duration = 5; // due on the 5th, shown there only
        assert_eq!(n.span(), Some((d(5), d(5))));
        n.set_days(d(5), d(8));
        assert!(!n.deadline, "no longer 이날까지 업무");
        assert!(n.deadline_date().is_none() && n.dday(d(1)).is_empty());
        assert_eq!(n.span(), Some((d(5), d(8))));
        assert!(n.occurs(d(6)) && !n.occurs(d(1)));
        n.set_days(d(5), d(5));
        assert_eq!(n.span(), Some((d(5), d(5))));
        assert!(!n.deadline);
    }
    #[test]
    fn a_repeating_memo_is_completed_day_by_day_and_comes_back() {
        let d = |n: u32| NaiveDate::from_ymd_opt(2026, 11, n).unwrap();
        let at = |n: u32| {
            d(n).and_hms_opt(9, 0, 0)
                .unwrap()
                .and_local_timezone(Local)
                .unwrap()
        };
        let mut w = Workspace::sample(d(11));
        let n = &mut w.notes[0];
        // Every Friday from the 6th.
        n.date = Some(d(6));
        n.repeat = crate::repeat::Repeat::Weekly { every: 1, days: 16 };
        // This Friday's is done; the last one was not.
        w.complete(0, true, at(13));
        let n = &w.notes[0];
        assert!(n.done_on(Some(d(13))) && !n.done_on(Some(d(6))) && !n.done_on(Some(d(20))));
        assert!(!n.done, "it goes on");
        // The day meant without saying one: today's, a missed one, the next.
        assert_eq!(n.due_day(d(20)), Some(d(20)));
        assert_eq!(n.due_day(d(21)), Some(d(20)));
        assert_eq!(n.due_day(d(15)), Some(d(20)));
        // One row in each list, on the day it is due next.
        assert_eq!(n.listed(2, d(20)), vec![Some(d(20))]);
        assert!(n.listed(2, d(19)).is_empty());
        assert_eq!(n.listed(3, d(20)), vec![Some(d(27))]);
        assert!(n.due_between(Some(d(24)), Some(d(28))));
        assert!(!n.due_between(Some(d(21)), Some(d(26))));
        w.complete(0, false, at(13));
        assert!(!w.notes[0].done_on(Some(d(13))));
        // Completed as a whole by an older version: done that day only.
        let n = &mut w.notes[0];
        (n.done, n.completed) = (true, Some(d(14).and_hms_opt(8, 0, 0).unwrap()));
        n.refresh_done();
        assert!(!n.done && n.done_on(Some(d(13))) && !n.done_on(Some(d(20))));
        // Three days every other week: the run a day belongs to.
        n.duration = 3;
        n.repeat = crate::repeat::Repeat::Weekly { every: 2, days: 16 };
        assert_eq!(n.run_of(d(21)), (d(20), d(22)));
    }
    #[test]
    fn a_done_memo_stays_done_when_its_days_change() {
        let d = |n: u32| NaiveDate::from_ymd_opt(2026, 11, n).unwrap();
        let mut n = Note::new("끝난 일", Some(d(3)), 0);
        n.done = true;
        n.completed = Some(d(3).and_hms_opt(9, 0, 0).unwrap());
        n.set_days(d(3), d(5));
        assert!(n.done && (3..=5).all(|k| n.done_on(Some(d(k)))));
        n.set_days(d(3), d(3));
        assert!(n.done && n.done_on(Some(d(3))));
        // Not done: stays not done.
        let mut m = Note::new("할 일", Some(d(3)), 0);
        m.set_days(d(3), d(6));
        assert!(!m.done && !m.done_on(Some(d(4))));
    }
    #[test]
    fn a_repeating_note_occurs_on_each_repetition() {
        let start = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let mut n = Note::new("회의", Some(start), 0);
        assert!(!n.occurs(start + Duration::days(7)));
        n.repeat = crate::repeat::Repeat::Weekly {
            every: 1,
            days: crate::repeat::bit(chrono::Weekday::Wed),
        };
        assert!(n.occurs(start));
        assert!(n.occurs(start + Duration::days(7)));
        assert!(!n.occurs(start + Duration::days(8)));
        // A two-day span repeats as a whole.
        n.duration = 2;
        assert!(n.occurs(start + Duration::days(8)));
    }
    #[test]
    fn nesting_rejects_cycles() {
        let mut w = Workspace::sample(Local::now().date_naive());
        assert!(w.reparent(1, 0));
        assert!(w.reparent(2, 1));
        assert!(!w.reparent(0, 2));
        assert!(!w.reparent(1, 1));
        assert!(w.notes[0].parents.is_empty());
        assert!(w.reparent(2, 0));
        assert_eq!(w.notes[2].parents, vec![1, 0]);
    }
    #[test]
    fn completion_stamps_once_and_reopening_removes_journal_entry() {
        let mut w = Workspace::sample(Local::now().date_naive());
        let now = Local::now();
        w.complete(0, true, now);
        let first = w.notes[0].completed;
        w.complete(0, true, now + Duration::hours(1));
        assert_eq!(w.notes[0].completed, first);
        w.complete(0, false, now);
        assert!(w.notes[0].completed.is_none());
    }
    #[test]
    fn relationships_are_unique() {
        let mut w = Workspace::sample(Local::now().date_naive());
        w.connect(1, 0);
        w.connect(0, 0);
        assert_eq!(w.links, vec![(0, 1)]);
    }
}

#[cfg(test)]
mod dag_extra_tests {
    use super::*;
    #[test]
    fn checks_every_parent_path() {
        let mut w = Workspace::sample(Local::now().date_naive());
        assert!(w.reparent(2, 0));
        assert!(w.reparent(2, 1));
        assert!(!w.reparent(1, 2));
        assert!(!w.reparent(0, 2));
        assert_eq!(w.notes[2].parents, vec![0, 1]);
    }
}

#[cfg(test)]
mod explicit_span_tests {
    use super::*;
    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }
    fn stamp(day: NaiveDate, hour: u32, minute: u32) -> NaiveDateTime {
        day.and_hms_opt(hour, minute, 0).unwrap()
    }
    #[test]
    fn explicit_span_exceeds_five_and_255_days_without_truncating_dates() {
        let start = date(2026, 12, 25);
        let end = start + Duration::days(399);
        let mut n = Note::new("장기간 일정", Some(start), 0);
        n.set_span(stamp(start, 9, 10), stamp(end, 18, 40));
        assert_eq!(n.duration, 400);
        assert_eq!(n.days().len(), 400);
        assert_eq!(n.days().first(), Some(&start));
        assert_eq!(n.days().last(), Some(&end));
        assert!(n.occurs(start + Duration::days(255)));
        assert!(n.occurs(end));
        assert!(!n.occurs(start - Duration::days(1)));
        assert!(!n.occurs(end + Duration::days(1)));
        assert_eq!(n.time, NaiveTime::from_hms_opt(9, 10, 0).unwrap());
        assert_eq!(
            n.end_time,
            Some(NaiveTime::from_hms_opt(18, 40, 0).unwrap())
        );
    }
    #[test]
    fn completing_a_long_span_is_idempotent_and_reopens_all_days() {
        let start = date(2026, 12, 25);
        let mut w = Workspace::sample(start);
        w.notes[0].set_span(
            stamp(start, 8, 0),
            stamp(start + Duration::days(399), 18, 0),
        );
        let now = Local::now();
        w.complete(0, true, now);
        assert!(w.notes[0].done);
        assert_eq!(w.notes[0].occurrence_completed.len(), 400);
        assert!(w.notes[0]
            .occurrence_completed
            .values()
            .all(|&t| t == now.naive_local()));
        w.complete(0, true, now + Duration::hours(1));
        assert!(w.notes[0]
            .occurrence_completed
            .values()
            .all(|&t| t == now.naive_local()));
        w.complete(0, false, now + Duration::hours(2));
        assert!(!w.notes[0].done);
        assert!(w.notes[0].completed.is_none());
        assert!(w.notes[0].occurrence_completed.is_empty());
        assert_eq!(w.notes[0].duration, 400);
        assert_eq!(
            w.notes[0].end_time,
            Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap())
        );
    }
    #[test]
    fn moving_a_long_span_shifts_occurrence_identity_but_keeps_actual_completion_clock() {
        let old = date(2026, 12, 20);
        let mut n = Note::new("연말 작업", Some(old), 0);
        n.set_span(stamp(old, 8, 30), stamp(old + Duration::days(20), 17, 45));
        let created = n.created;
        let body = n.body.clone();
        let completed_day = old + Duration::days(12);
        let completed_at = stamp(date(2027, 1, 5), 14, 23);
        n.occurrence_completed.insert(completed_day, completed_at);
        n.occurrence_comments
            .insert(completed_day, vec!["작업 완료 후 보충".into()]);
        n.refresh_done();
        let new = old - Duration::days(35);
        n.move_start(new);
        let moved_day = new + Duration::days(12);
        assert_eq!(n.occurrence_completed.get(&moved_day), Some(&completed_at));
        assert_eq!(
            n.occurrence_comments.get(&moved_day),
            Some(&vec!["작업 완료 후 보충".to_owned()])
        );
        assert!(!n.occurrence_completed.contains_key(&completed_day));
        assert_eq!(n.completed, Some(completed_at));
        assert!(!n.done);
        assert_eq!(n.created, created);
        assert_eq!(n.body, body);
        assert_eq!(n.duration, 21);
        assert_eq!(n.time, NaiveTime::from_hms_opt(8, 30, 0).unwrap());
        assert_eq!(
            n.end_time,
            Some(NaiveTime::from_hms_opt(17, 45, 0).unwrap())
        );
    }
    #[test]
    fn changing_only_single_day_end_time_keeps_its_completed_state_and_clock() {
        let d = date(2026, 11, 10);
        let mut n = Note::new("완료한 단일 작업", Some(d), 0);
        let completed = stamp(d, 12, 21);
        n.done = true;
        n.completed = Some(completed);
        n.set_span(stamp(d, 9, 0), stamp(d, 18, 30));
        n.refresh_done();
        assert!(n.done);
        assert_eq!(n.completed, Some(completed));
        assert!(n.occurrence_completed.is_empty());
        assert_eq!(n.duration, 1);
        assert_eq!(
            n.end_time,
            Some(NaiveTime::from_hms_opt(18, 30, 0).unwrap())
        );
    }
    #[test]
    fn expanding_a_completed_single_day_keeps_only_its_first_occurrence_completed() {
        let old = date(2026, 11, 10);
        let new = old + Duration::days(3);
        let mut n = Note::new("기간으로 연장", Some(old), 0);
        let completed = stamp(old, 16, 5);
        n.done = true;
        n.completed = Some(completed);
        n.journal_comments.push("기존 완료 댓글".into());
        n.set_span(stamp(new, 9, 0), stamp(new + Duration::days(8), 17, 0));
        assert_eq!(n.duration, 9);
        assert!(!n.done);
        assert_eq!(n.occurrence_completed.len(), 1);
        assert_eq!(n.occurrence_completed.get(&new), Some(&completed));
        assert_eq!(n.completed, Some(completed));
        assert!(!n.done_on(Some(new + Duration::days(1))));
        assert_eq!(n.journal_comments, vec!["기존 완료 댓글"]);
    }
    #[test]
    fn shrinking_to_one_day_and_unchecking_cannot_resurrect_removed_completion() {
        let start = date(2026, 11, 10);
        let mut w = Workspace::sample(start);
        let completed = stamp(start, 12, 30);
        w.notes[0].set_span(stamp(start, 9, 0), stamp(start + Duration::days(9), 18, 0));
        w.notes[0].occurrence_completed.insert(start, completed);
        w.notes[0].occurrence_completed.insert(
            start + Duration::days(8),
            stamp(start + Duration::days(8), 17, 0),
        );
        w.notes[0].refresh_done();
        w.notes[0].set_span(stamp(start, 9, 0), stamp(start, 17, 0));
        assert!(w.notes[0].done);
        assert_eq!(w.notes[0].completed, Some(completed));
        assert!(w.notes[0].occurrence_completed.is_empty());
        w.complete(0, false, Local::now());
        w.notes[0].set_span(stamp(start, 9, 0), stamp(start, 19, 0));
        assert!(!w.notes[0].done);
        assert!(w.notes[0].completed.is_none());
        assert!(w.notes[0].occurrence_completed.is_empty());
    }
    #[test]
    fn reversed_explicit_datetimes_normalize_without_changing_completion_clock() {
        let old = date(2026, 11, 10);
        let mut n = Note::new("역순 선택", Some(old), 0);
        let completed = stamp(old, 10, 15);
        n.done = true;
        n.completed = Some(completed);
        let early = old - Duration::days(7);
        n.set_span(stamp(old, 18, 0), stamp(early, 8, 0));
        assert_eq!(n.date, Some(early));
        assert_eq!(n.duration, 8);
        assert_eq!(n.time, NaiveTime::from_hms_opt(8, 0, 0).unwrap());
        assert_eq!(n.end_time, Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()));
        assert_eq!(n.occurrence_completed.get(&early), Some(&completed));
    }
}

#[cfg(test)]
mod notes_tests {
    use super::*;
    #[test]
    fn notes_remember_which_memos_were_handed_out_for_changing() {
        let mut notes = Notes::from(vec![Note::new("a", None, 0), Note::new("b", None, 1)]);
        assert_eq!(notes.take_touched(), None);
        let _ = notes[0].title.len();
        let _ = notes.iter().count();
        assert_eq!(notes.take_touched(), Some(vec![]));
        notes[1].title = "c".into();
        notes.push(Note::new("d", None, 2));
        notes.untracked_mut()[0].fold = 1;
        assert_eq!(notes.take_touched(), Some(vec![1, 2]));
        for n in notes.iter_mut() {
            n.done = true;
        }
        assert_eq!(notes.take_touched(), None);
    }
}

/// Checked and all checkboxes (☑ and ☐) in a memo's text, if it has any.
pub fn check_progress(body: &str) -> Option<(usize, usize)> {
    let done = body.chars().filter(|c| *c == '☑').count();
    let all = done + body.chars().filter(|c| *c == '☐').count();
    (all > 0).then_some((done, all))
}

#[cfg(test)]
mod check_progress_tests {
    #[test]
    fn counts_checked_and_all_boxes() {
        assert_eq!(
            super::check_progress(
                "☑ a
☐ b
☑ c"
            ),
            Some((2, 3))
        );
        assert_eq!(super::check_progress("없음"), None);
    }
}
