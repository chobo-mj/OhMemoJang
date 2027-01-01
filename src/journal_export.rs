//! The work journal as a Markdown document: what was completed between two
//! days, with everything a memo says about it. It is made to be read by
//! someone who does not know the program, a language model for instance.
use crate::composer::{placeholder, strip_pictures, Block, Document, Span, Table};
use crate::extras::comment_parts;
use crate::*;
use chrono::{Duration, NaiveDateTime};
use std::fmt::Write;

/// The days chosen in the export window.
pub struct Export {
    from: NaiveDate,
    to: NaiveDate,
    /// The month grid chooses the first (0) or the last day (1).
    field: usize,
    month: NaiveDate,
    /// Memos of projects that are hidden in the lists as well.
    hidden: bool,
}

impl Export {
    /// The year of `day`: what one looks back on.
    pub fn new(day: NaiveDate) -> Self {
        let (from, to) = year(day);
        Self {
            from,
            to,
            field: 0,
            month: from,
            hidden: true,
        }
    }
    fn set(&mut self, (from, to): (NaiveDate, NaiveDate)) {
        (self.from, self.to) = (from, to);
        self.show_month();
    }
    fn show_month(&mut self) {
        let day = [self.from, self.to][self.field];
        self.month = day.with_day(1).unwrap_or(day);
    }
}

fn year(day: NaiveDate) -> (NaiveDate, NaiveDate) {
    let on = |m, d| NaiveDate::from_ymd_opt(day.year(), m, d).unwrap_or(day);
    (on(1, 1), on(12, 31))
}
fn month(day: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = day.with_day(1).unwrap_or(day);
    let next = first + Duration::days(32);
    let last = next.with_day(1).unwrap_or(next) - Duration::days(1);
    (first, last)
}

/// Something completed: the memo, the day of its schedule if it is completed
/// day by day, and when.
type Done = (usize, Option<NaiveDate>, NaiveDateTime);

/// One line: a line break would end a heading or a list entry.
fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn day(d: NaiveDate) -> String {
    format!("{} ({})", d.format("%Y-%m-%d"), ui::weekday(d))
}
fn quoted(out: &mut String, indent: &str, text: &str) {
    for l in text.trim_matches('\n').lines() {
        let l = l.trim_end();
        let gap = if l.is_empty() { "" } else { " " };
        let _ = writeln!(out, "{indent}>{gap}{l}");
    }
}

fn table(t: &Table) -> String {
    let mut out = String::new();
    for (r, row) in t.cells.iter().enumerate() {
        out.push('|');
        for cell in row {
            let text = cell.text.trim().replace('|', "\\|").replace('\n', "<br>");
            let sign = if cell.format.strike && !text.is_empty() {
                "~~"
            } else {
                ""
            };
            let _ = write!(out, " {sign}{text}{sign} |");
        }
        out.push('\n');
        if r == 0 {
            out.push_str(&format!("|{}\n", "---|".repeat(row.len())));
        }
    }
    out
}

/// `body` with the signs for what is struck out in it, which tells what was
/// done or dropped. They count only right beside letters and within a line.
fn with_strikes(body: &str, spans: &[Span]) -> String {
    let mut struck = vec![false; body.chars().count()];
    for s in spans.iter().filter(|s| s.format.strike) {
        let end = s.range.end.min(struck.len());
        struck[s.range.start.min(end)..end].fill(true);
    }
    let mut out = String::with_capacity(body.len());
    let mut run = String::new();
    let finish = |out: &mut String, run: &mut String| {
        let letters = run.trim();
        if letters.is_empty() {
            out.push_str(run);
        } else {
            let signed = format!("~~{letters}~~");
            out.push_str(&run.replacen(letters, &signed, 1));
        }
        run.clear();
    };
    for (c, struck) in body.chars().zip(struck) {
        // A letter that stands for a picture or a table is none of the text.
        if struck && c != '\n' && !strip_pictures(c.encode_utf8(&mut [0; 4])).is_empty() {
            run.push(c);
        } else {
            finish(&mut out, &mut run);
            out.push(c);
        }
    }
    finish(&mut out, &mut run);
    out
}

/// What a text says, with its tables where they stand and its pictures named.
fn written(body: &str, spans: &[Span], blocks: &[Block]) -> String {
    let body = with_strikes(body, spans);
    let mut out = String::new();
    let block = |c: char| {
        blocks.iter().find(|b| match b {
            Block::Picture(p) => placeholder(p.id) == c,
            Block::Table(t) => t.positioned && placeholder(t.id) == c,
        })
    };
    for c in body.chars() {
        match block(c) {
            Some(Block::Picture(p)) => {
                let _ = write!(out, "[그림: {}]", line(&p.name));
            }
            Some(Block::Table(t)) => {
                // A table is one only with free lines around it.
                let _ = write!(out, "\n\n{}\n", table(t));
            }
            None => out.push(c),
        }
    }
    for b in blocks {
        if let Block::Table(t) = b {
            if !t.positioned {
                let _ = write!(out, "\n\n{}", table(t));
            }
        }
    }
    // Two free lines are as good as five.
    let mut text = strip_pictures(&out);
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    text
}

/// Every tab of a text: `first` is what its first one says.
fn all_tabs(first: &str, doc: &Document) -> Vec<(String, String)> {
    let mut out = vec![];
    for (k, tab) in doc.tabs.iter().enumerate() {
        let body = if k == 0 { first } else { &tab.body };
        let text = written(body, &tab.spans, &tab.blocks);
        if !text.trim().is_empty() {
            out.push((line(&tab.title), text));
        }
    }
    out
}

fn color_name(c: Color32) -> String {
    let names = [
        "노랑",
        "주황",
        "분홍",
        "보라",
        "파랑",
        "초록",
        "연두",
        "베이지",
        "회색",
        "흰색",
    ];
    match PALETTE.iter().position(|p| *p == c) {
        Some(k) => names[k].into(),
        None => format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b()),
    }
}

impl App {
    /// What was completed in these days, in the order it was. Memos of
    /// hidden projects count apart: `hidden` says whether to take them.
    fn completed_between(&self, from: NaiveDate, to: NaiveDate, hidden: bool) -> Vec<Done> {
        let inside = |t: &NaiveDateTime| (from..=to).contains(&t.date());
        let mut found = vec![];
        for (i, n) in self.data.notes.iter().enumerate() {
            let shown = self.extra.note_visible(n);
            let gone =
                n.deleted || (n.project).is_some_and(|p| self.extra.deleted_projects.contains(&p));
            if gone || (!shown && !hidden) {
                continue;
            }
            if n.per_day() {
                let days = n.occurrence_completed.iter().filter(|(_, t)| inside(t));
                found.extend(days.map(|(d, t)| (i, Some(*d), *t)));
            } else if n.done {
                found.extend(n.completed.filter(inside).map(|t| (i, None, t)));
            }
        }
        found.sort_by_key(|(i, d, t)| (*t, *i, *d));
        found
    }

    fn project_text(&self, i: usize) -> Option<String> {
        let p = self.data.notes[i].project?;
        let mut path = vec![];
        let mut folder = self.catalog.project_assignments.get(&i).copied();
        while let Some(f) = folder.and_then(|f| self.catalog.project_folders.get(f)) {
            path.push(line(&f.title));
            folder = f.parent;
            if path.len() > self.catalog.project_folders.len() {
                break;
            }
        }
        path.push(line(self.data.projects.get(p)?));
        path.reverse();
        Some(path.join(" › "))
    }
    fn folder_text(&self, i: usize) -> Option<String> {
        let mut path = vec![];
        let mut folder = self.catalog.assignments.get(&i).copied();
        while let Some(f) = folder.and_then(|f| self.catalog.folders.get(f)) {
            path.push(line(&f.title));
            folder = f.parent;
            if path.len() > self.catalog.folders.len() {
                break;
            }
        }
        path.reverse();
        (!path.is_empty()).then(|| path.join(" › "))
    }
    fn wiki_text(&self, i: usize) -> Option<String> {
        let n = self.data.notes[i].wiki.then_some(&self.data.notes[i])?;
        let mut path = vec![];
        let mut tab = n.wiki_tab;
        let mut folder = n.folder;
        while let Some(f) = folder.and_then(|f| self.extra.folders.get(f)) {
            path.push(line(&f.title));
            tab = Some(f.tab);
            folder = f.parent;
            if path.len() > self.extra.folders.len() {
                break;
            }
        }
        path.extend(
            tab.and_then(|t| self.extra.wiki_tabs.get(t))
                .map(|t| line(t)),
        );
        path.reverse();
        Some(if path.is_empty() {
            "미분류".into()
        } else {
            path.join(" › ")
        })
    }
    /// The names of other memos; those that are gone have none.
    fn memo_names(&self, ids: impl Iterator<Item = usize>) -> Option<String> {
        let mut names: Vec<_> = ids
            .filter_map(|i| self.data.notes.get(i))
            .filter(|n| !n.deleted && !n.purged)
            .map(|n| format!("‘{}’", line(n.name())))
            .collect();
        names.dedup();
        (!names.is_empty()).then(|| names.join(", "))
    }

    /// All that is known of a memo, name by name.
    fn known_of(&self, i: usize) -> Vec<(&'static str, String)> {
        let n = &self.data.notes[i];
        let mut out: Vec<(&str, String)> = vec![];
        out.extend(self.project_text(i).map(|t| ("프로젝트", t)));
        out.extend(self.folder_text(i).map(|t| ("폴더", t)));
        if let Some(start) = n.date {
            let end = start + Duration::days(i64::from(n.duration.max(1)) - 1);
            let at = |t: chrono::NaiveTime| format!(" {}", t.format("%H:%M"));
            let mut text = day(start);
            if !n.untimed {
                text += &at(n.time);
            }
            if end > start {
                text += &format!(" – {}", day(end));
                text += &n
                    .end_time
                    .filter(|_| !n.untimed)
                    .map(at)
                    .unwrap_or_default();
            } else if let Some(t) = n.end_time.filter(|t| !n.untimed && *t != n.time) {
                text += &format!(" –{}", at(t));
            }
            out.push(("일정", text));
            if let Some(due) = n.deadline_date() {
                out.push(("마감", day(due)));
            }
            if !n.repeat.is_none() {
                out.push(("반복", n.repeat.describe(start)));
            }
        }
        let stamp = |t: NaiveDateTime| t.format("%Y-%m-%d %H:%M").to_string();
        out.push(("작성", stamp(n.created)));
        out.extend(n.content_modified_at.map(|t| ("마지막 수정", stamp(t))));
        let main = n.reminder.map(|at| {
            let every = alarm::REPEATS.get(n.alarm_repeat as usize);
            match every.filter(|_| n.alarm_repeat > 0) {
                Some(every) => format!("{} · {every} 반복", stamp(at)),
                None => stamp(at),
            }
        });
        let more = n.alarm_more.iter().map(|at| stamp(*at));
        let alarms: Vec<String> = main.into_iter().chain(more).collect();
        if !alarms.is_empty() {
            out.push(("알람", alarms.join(", ")));
        }
        out.extend(self.wiki_text(i).map(|t| ("위키", t)));
        if n.starred {
            out.push(("별표", "예".into()));
        }
        out.push(("색", color_name(n.color)));
        let above = self.memo_names(n.parents.iter().copied());
        out.extend(above.map(|t| ("상위 메모", t)));
        let notes = self.data.notes.iter().enumerate();
        let below = notes.filter(|(_, o)| o.parents.contains(&i));
        out.extend(
            self.memo_names(below.map(|(j, _)| j))
                .map(|t| ("하위 메모", t)),
        );
        let linked = self.data.links.iter().filter_map(|(a, b)| match () {
            _ if *a == i => Some(*b),
            _ if *b == i => Some(*a),
            _ => None,
        });
        out.extend(self.memo_names(linked).map(|t| ("연결된 메모", t)));
        out
    }

    fn comments_to(&self, out: &mut String, i: usize, name: &str, comments: &[String]) {
        if comments.is_empty() {
            return;
        }
        let _ = writeln!(out, "\n#### {name}\n");
        for c in comments {
            let (when, body) = comment_parts(c);
            let _ = writeln!(out, "- {}\n", when.get(..16).unwrap_or(when));
            let plain = Document::default();
            let doc = self.data.notes[i].comment_docs.get(when);
            for (k, (tab, text)) in all_tabs(body, doc.unwrap_or(&plain)).iter().enumerate() {
                if k > 0 {
                    let _ = writeln!(out, "\n  탭: {tab}\n");
                }
                quoted(out, "  ", text);
            }
            out.push('\n');
        }
        while out.ends_with("\n\n") {
            out.pop();
        }
    }

    /// Comments no record has: written before the memo became a schedule of
    /// several days, or one of a single day, or on a day not completed now.
    fn other_comments(&self, out: &mut String, i: usize) {
        let n = &self.data.notes[i];
        if n.per_day() {
            self.comments_to(out, i, "댓글 (메모 전체)", &n.journal_comments);
        }
        for (d, comments) in &n.occurrence_comments {
            if !n.per_day() || !n.occurrence_completed.contains_key(d) {
                let name = format!("댓글 (일정 날짜 {})", day(*d));
                self.comments_to(out, i, &name, comments);
            }
        }
    }

    /// The journal of these days, and how many things were completed.
    pub fn journal_markdown(
        &self,
        from: NaiveDate,
        to: NaiveDate,
        hidden: bool,
    ) -> (String, usize) {
        let done = self.completed_between(from, to, hidden);
        let finished = self.completed_projects_between(from, to, hidden);
        let total = done.len() + finished.len();
        let mut out = format!("# 업무일지 {from} ~ {to}\n\n");
        let _ = writeln!(
            out,
            "이 기간에 완료한 일을 완료한 순서로 적었어요. 제목마다 완료한 일 하나예요.\n"
        );
        let now = Local::now().format("%Y-%m-%d %H:%M");
        let _ = writeln!(out, "- 내보낸 때: {now}\n- 완료한 일: {}건", total);
        if !finished.is_empty() {
            out += "\n## 완료한 프로젝트\n\n";
            for (p, t) in finished {
                let _ = writeln!(
                    out,
                    "- {} · {}",
                    t.format("%Y-%m-%d %H:%M"),
                    line(&self.data.projects[p])
                );
            }
            out += "\n## 완료한 메모\n";
        }
        // Projects by how much was done in them.
        let mut projects: Vec<(String, usize, NaiveDate, NaiveDate)> = vec![];
        for (i, _, t) in &done {
            let p = self.data.notes[*i].project;
            let name = p.and_then(|p| self.data.projects.get(p));
            let name = name.map_or("프로젝트 없음".into(), |p| line(p));
            match projects.iter_mut().find(|p| p.0 == name) {
                Some(p) => (p.1, p.3) = (p.1 + 1, t.date()),
                None => projects.push((name, 1, t.date(), t.date())),
            }
        }
        projects.sort_by_key(|p| std::cmp::Reverse(p.1));
        if !projects.is_empty() {
            out += "\n| 프로젝트 | 완료 | 처음 | 마지막 |\n|---|---:|---|---|\n";
            for (name, count, first, last) in projects {
                let name = name.replace('|', "\\|");
                let _ = writeln!(out, "| {name} | {count} | {first} | {last} |");
            }
        }
        let mut month = None;
        // Where a memo completed day by day was written out.
        let mut told = std::collections::HashMap::<usize, NaiveDateTime>::new();
        for (i, on, t) in &done {
            let n = &self.data.notes[*i];
            let this = (t.year(), t.month());
            if month != Some(this) {
                month = Some(this);
                let same = done.iter().filter(|d| (d.2.year(), d.2.month()) == this);
                let _ = writeln!(out, "\n## {}년 {}월 ({}건)", this.0, this.1, same.count());
            }
            let _ = writeln!(out, "\n### {}\n", line(n.name()));
            let _ = writeln!(out, "- 완료: {} {}", day(t.date()), t.format("%H:%M"));
            if let Some(d) = on {
                let _ = writeln!(out, "- 이 기록의 일정 날짜: {}", day(*d));
            }
            let before = told.get(i).copied();
            if let Some(before) = before {
                let before = before.format("%Y-%m-%d %H:%M");
                let _ = writeln!(out, "- 나머지 정보와 본문: {before}에 완료한 기록과 같아요");
            } else {
                told.insert(*i, *t);
                for (name, text) in self.known_of(*i) {
                    let _ = writeln!(out, "- {name}: {text}");
                }
            }
            if n.locked {
                let _ = writeln!(out, "- 잠긴 메모라 본문과 댓글은 넣지 않았어요");
                continue;
            }
            if before.is_none() {
                for (k, (tab, text)) in all_tabs(&n.body, &n.document).iter().enumerate() {
                    if k == 0 && tab == "본문" {
                        out += "\n#### 본문\n\n";
                    } else {
                        let _ = writeln!(out, "\n#### 탭: {tab}\n");
                    }
                    quoted(&mut out, "", text);
                }
                self.comments_to(&mut out, *i, "위키 댓글", &n.wiki_comments);
            }
            let comments = match on {
                Some(d) => n.occurrence_comments.get(d),
                None => Some(&n.journal_comments),
            };
            if let Some(comments) = comments {
                self.comments_to(&mut out, *i, "댓글", comments);
            }
            if before.is_none() {
                self.other_comments(&mut out, *i);
            }
        }
        (out, total)
    }

    pub(crate) fn journal_export_window(&mut self, ctx: &egui::Context) {
        let Some(mut x) = self.extra.journal_export.take() else {
            return;
        };
        let today = Local::now().date_naive();
        let all = self.completed_between(x.from, x.to, true).len()
            + self.completed_projects_between(x.from, x.to, true).len();
        let shown = self.completed_between(x.from, x.to, false).len()
            + self.completed_projects_between(x.from, x.to, false).len();
        let count = if x.hidden { all } else { shown };
        let (mut open, mut copy) = (true, false);
        let size = [320., if all > shown { 452. } else { 424. }];
        ui::dialog(
            ctx,
            "journal_export",
            "업무일지 내보내기",
            size,
            true,
            &mut open,
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    let last_year = NaiveDate::from_ymd_opt(today.year() - 1, 1, 1);
                    let last_month = month(today).0 - Duration::days(1);
                    for (name, days) in [
                        ("올해", year(today)),
                        ("작년", year(last_year.unwrap_or(today))),
                        ("이번 달", month(today)),
                        ("지난달", month(last_month)),
                    ] {
                        if ui::pill(ui, (x.from, x.to) == days, name).clicked() {
                            x.set(days);
                        }
                    }
                });
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    let ends = [x.from, x.to].map(|d| format!("{}", d.format("%Y.%m.%d")));
                    for (k, text) in ends.iter().enumerate() {
                        if k == 1 {
                            ui.label("~");
                        }
                        if ui::pill(ui, x.field == k, text).clicked() {
                            x.field = k;
                            x.show_month();
                        }
                    }
                });
                ui.add_space(8.);
                let mut chosen = [x.from, x.to][x.field];
                let before = chosen;
                ui::month_grid(ui, &mut x.month, &mut chosen);
                if chosen != before {
                    if x.field == 0 {
                        // The last day is chosen next.
                        (x.from, x.to, x.field) = (chosen, x.to.max(chosen), 1);
                    } else {
                        (x.from, x.to) = (x.from.min(chosen), chosen);
                    }
                }
                ui.add_space(8.);
                if all > shown {
                    let text = format!("숨긴 프로젝트의 {}건도 넣기", all - shown);
                    ui.checkbox(&mut x.hidden, text);
                    ui.add_space(4.);
                }
                let mut save = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("완료한 일 {count}건")).strong());
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| {
                        ui.add_enabled_ui(count > 0, |ui| {
                            save = ui::primary(ui, "저장").clicked();
                            copy = ui.button("복사").clicked();
                        });
                    });
                });
                if save {
                    let (text, count) = self.journal_markdown(x.from, x.to, x.hidden);
                    let dialog = rfd::FileDialog::new()
                        .add_filter("마크다운 문서", &["md"])
                        .set_file_name(format!("업무일지 {} ~ {}.md", x.from, x.to));
                    // From in here: it belongs to this window and opens over it.
                    self.ask_file(ui.ctx(), files::Pick::Save, dialog, move |app, path| {
                        app.journal_exported(std::fs::write(path, text), count);
                    });
                }
            },
        );
        if copy {
            let (text, count) = self.journal_markdown(x.from, x.to, x.hidden);
            ctx.copy_text(text);
            self.toast = format!("완료한 일 {count}건을 복사했어요");
            return;
        }
        // Without a file it was not exported: the days chosen stay.
        if open {
            self.extra.journal_export = Some(x);
        }
    }

    fn journal_exported(&mut self, written: std::io::Result<()>, count: usize) {
        self.toast = match written {
            Ok(()) => {
                self.extra.journal_export = None;
                format!("완료한 일 {count}건을 저장했어요")
            }
            Err(e) => format!("저장 실패: {e}"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composer::Picture;
    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }
    /// A year of work: a task with everything, a schedule of several days, a
    /// weekly one, a locked memo, and things that do not belong in it.
    fn worked() -> App {
        let mut a = App::sample(d("2026-12-27"));
        a.data.notes = vec![].into();
        a.data.projects = vec!["개편".into(), "숨김".into(), "지움".into()];
        a.data.links.clear();
        a.extra.hidden_projects = [1].into();
        a.extra.deleted_projects = [2].into();
        let mut add = |title: &str, body: &str, done: Option<&str>, project: Option<usize>| {
            let mut n = Note::new(title, None, 0);
            n.body = body.into();
            n.document.tabs[0].body = body.into();
            n.created = at("2026-01-02 09:00");
            n.project = project;
            n.completed = done.map(at);
            n.done = done.is_some();
            a.data.notes.push(n);
            a.data.notes.len() - 1
        };
        let full = add(
            "검색 | 고치기",
            "# 제목처럼 보이는 줄\n둘째 줄",
            Some("2026-03-04 17:30"),
            Some(0),
        );
        let trip = add("출장", "준비물", None, None);
        let weekly = add("주간 보고", "양식", None, Some(0));
        let locked = add("연봉", "비밀 글", Some("2026-05-01 10:00"), None);
        add("숨긴 일", "", Some("2026-06-01 10:00"), Some(1));
        add("지운 프로젝트의 일", "", Some("2026-06-01 10:00"), Some(2));
        add("작년 일", "", Some("2025-12-31 23:59"), Some(0));
        add("아직", "", None, Some(0));
        let trashed = add("버린 일", "", Some("2026-06-02 10:00"), None);
        a.data.notes[trashed].deleted = true;
        a.data.notes[locked].locked = true;
        a.data.notes[locked].journal_comments = vec!["2026-05-01 10:01:00\n비밀 댓글".into()];

        let n = &mut a.data.notes[full];
        n.date = Some(d("2026-03-02"));
        (n.time, n.untimed) = (chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap(), false);
        n.end_time = chrono::NaiveTime::from_hms_opt(10, 30, 0);
        n.reminder = Some(at("2026-03-02 08:50"));
        n.journal_comments = vec!["2026-03-04 17:31:09\n칭찬받음".into()];
        let mut table = Table::new(2, 2);
        for (k, text) in ["항목", "값", "속도", "2배\n빨라짐"]
            .into_iter()
            .enumerate()
        {
            table.cells[k / 2][k % 2].text = text.into();
        }
        let end = n.body.chars().count();
        n.document.tabs[0].insert_table(end..end, table);
        n.body = n.document.tabs[0].body.clone();
        a.catalog.folders.push(catalog::Folder {
            title: "성과".into(),
            parent: None,
            open: true,
            deleted: false,
        });
        a.catalog.assignments.insert(full, 0);
        a.data.links.push((full, trip));

        let n = &mut a.data.notes[trip];
        n.set_days(d("2026-04-01"), d("2026-04-02"));
        n.occurrence_completed
            .insert(d("2026-04-01"), at("2026-04-01 18:00"));
        n.occurrence_completed
            .insert(d("2026-04-02"), at("2026-04-02 18:00"));
        n.occurrence_comments.insert(
            d("2026-04-02"),
            vec!["2026-04-02 18:01:00\n둘째 날 후기".into()],
        );
        let n = &mut a.data.notes[weekly];
        n.date = Some(d("2026-01-05"));
        n.repeat = repeat::Repeat::Weekly { every: 1, days: 1 };
        for day in ["2025-12-29", "2026-01-05", "2026-01-12"] {
            n.occurrence_completed
                .insert(d(day), d(day).and_hms_opt(9, 5, 0).unwrap());
        }
        a
    }

    #[test]
    fn everything_known_of_a_completed_memo_is_told() {
        let a = worked();
        let (text, count) = a.journal_markdown(d("2026-01-01"), d("2026-12-31"), false);
        assert_eq!(count, 6, "{text}");
        for wanted in [
            "# 업무일지 2026-01-01 ~ 2026-12-31",
            "- 완료한 일: 6건",
            "| 개편 | 3 | 2026-01-05 | 2026-03-04 |",
            "## 2026년 3월 (1건)\n\n### 검색 | 고치기\n",
            "- 완료: 2026-03-04 (수) 17:30",
            "- 프로젝트: 개편",
            "- 폴더: 성과",
            "- 일정: 2026-03-02 (월) 09:00 – 10:30",
            "- 작성: 2026-01-02 09:00",
            "- 알람: 2026-03-02 08:50",
            "- 색: 노랑",
            "- 연결된 메모: ‘출장’",
            // What the memo says cannot be taken for the document's own.
            "#### 본문\n\n> # 제목처럼 보이는 줄\n> 둘째 줄\n",
            "> | 항목 | 값 |\n> |---|---|\n> | 속도 | 2배<br>빨라짐 |",
            "#### 댓글\n\n- 2026-03-04 17:31\n\n  > 칭찬받음",
            "- 이 기록의 일정 날짜: 2026-04-02 (목)",
            "  > 둘째 날 후기",
            "- 반복: 매주 월요일",
        ] {
            assert!(text.contains(wanted), "without {wanted:?}:\n{text}");
        }
        // A table needs a free line before it.
        assert!(text.contains(">\n> | 항목"), "{text}");
        for unwanted in [
            "숨긴 일",
            "지운 프로젝트",
            "작년 일",
            "아직",
            "버린 일",
            "비밀",
            "2025-12-29",
        ] {
            assert!(!text.contains(unwanted), "with {unwanted:?}:\n{text}");
        }
        assert!(
            text.contains("### 연봉"),
            "a locked memo's title is no secret"
        );
        assert!(text.contains("잠긴 메모라 본문과 댓글은"));
        // In the order it was done, and a repeated memo is told once.
        let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("no {s}"));
        assert!(at("### 주간 보고") < at("### 검색") && at("### 검색") < at("### 출장"));
        assert_eq!(text.matches("> 양식").count(), 1);
        assert!(text.contains("- 나머지 정보와 본문: 2026-01-05 09:05에 완료한 기록과 같아요"));
    }

    /// Comments stay with a memo whose schedule becomes another one; so they
    /// do in the document. Each is there once.
    #[test]
    fn no_comment_is_left_out() {
        let mut a = worked();
        let whole = |a: &App| {
            a.journal_markdown(d("2026-01-01"), d("2026-12-31"), false)
                .0
        };
        // Completed on a day, then made longer.
        a.data.notes[0].set_days(d("2026-03-02"), d("2026-03-04"));
        // The second day of the journey is not done after all; the days of a
        // weekly memo were commented on, one of them last year.
        a.data.notes[1]
            .occurrence_completed
            .remove(&d("2026-04-02"));
        let weekly = &mut a.data.notes[2].occurrence_comments;
        weekly.insert(d("2025-12-29"), vec!["2025-12-29 10:00:00\n작년 것".into()]);
        weekly.insert(d("2026-01-12"), vec!["2026-01-12 10:00:00\n올해 것".into()]);
        let text = whole(&a);
        for (comment, times) in [
            ("칭찬받음", 1),
            ("둘째 날 후기", 1),
            ("올해 것", 1),
            ("작년 것", 0),
        ] {
            assert_eq!(text.matches(comment).count(), times, "{comment}\n{text}");
        }
        assert!(text.contains("#### 댓글 (일정 날짜 2026-04-02 (목))"));
        // A schedule of several days made one of a single day again.
        a.data.notes[1].set_days(d("2026-04-01"), d("2026-04-01"));
        assert_eq!(whole(&a).matches("둘째 날 후기").count(), 1);
        // All records of a memo point to the one that has its text.
        let third = d("2026-01-19");
        let n = &mut a.data.notes[2];
        n.occurrence_completed
            .insert(third, third.and_hms_opt(9, 5, 0).unwrap());
        assert_eq!(
            whole(&a)
                .matches("2026-01-05 09:05에 완료한 기록과")
                .count(),
            2
        );
    }

    #[test]
    fn the_window_stays_until_the_file_is_written() {
        let mut a = worked();
        a.extra.journal_export = Some(Export::new(d("2026-12-31")));
        let failed = std::io::Error::other("디스크가 가득 찼어요");
        a.journal_exported(Err(failed), 3);
        assert!(a.extra.journal_export.is_some() && a.toast.contains("가득"));
        a.journal_exported(Ok(()), 3);
        assert!(a.extra.journal_export.is_none() && a.toast.contains("3건"));
    }

    #[test]
    fn hidden_projects_are_counted_apart() {
        let a = worked();
        let (from, to) = year(d("2026-07-07"));
        assert_eq!((from, to), (d("2026-01-01"), d("2026-12-31")));
        assert_eq!(a.completed_between(from, to, false).len(), 6);
        assert_eq!(a.completed_between(from, to, true).len(), 7);
        let (text, _) = a.journal_markdown(from, to, true);
        assert!(text.contains("### 숨긴 일") && text.contains("| 숨김 | 1 |"));
        // The last day counts to its last minute.
        assert_eq!(
            a.completed_between(d("2025-12-31"), d("2025-12-31"), false)
                .len(),
            1
        );
        assert_eq!(month(d("2026-02-14")), (d("2026-02-01"), d("2026-02-28")));
        assert_eq!(month(d("2026-12-14")), (d("2026-12-01"), d("2026-12-31")));
    }

    /// Striking something out is how one says that it is done or dropped: who
    /// reads the document has to know.
    #[test]
    fn what_is_struck_out_is_marked() {
        let mut a = worked();
        let n = &mut a.data.notes[1];
        n.body = "- 우유\n- 계란 두 판 \n식빵 😀 끝".into();
        let strike = |range| Span {
            range,
            format: crate::composer::Format {
                strike: true,
                ..Default::default()
            },
        };
        let mut table = Table::new(1, 2);
        table.cells[0][0].text = "버린 안".into();
        table.cells[0][0].format.strike = true;
        table.cells[0][1].text = "남은 안".into();
        let tab = &mut n.document.tabs[0];
        tab.body = n.body.clone();
        // Over a line's end with its space, twice over the same letters, and
        // one that reaches past the end.
        tab.spans = vec![strike(2..4), strike(7..19), strike(10..14), strike(20..99)];
        tab.insert_table(21..21, table);
        n.body = tab.body.clone();
        let (text, _) = a.journal_markdown(d("2026-04-01"), d("2026-04-30"), false);
        for wanted in [
            "> - ~~우유~~\n> - ~~계란 두 판~~\n> ~~식빵 😀~~ ~~끝~~\n",
            "> | ~~버린 안~~ | 남은 안 |",
        ] {
            assert!(text.contains(wanted), "without {wanted:?}:\n{text}");
        }
    }

    #[test]
    fn tabs_pictures_and_odd_folders_do_no_harm() {
        let mut a = worked();
        let picture = Picture::from_rgba(0, "화면\n캡처".into(), vec![0; 4], [1, 1], 1., true);
        let n = &mut a.data.notes[0];
        let mut second = n.document.tabs[0].clone();
        (second.title, second.body) = ("회의록".into(), "정한 것".into());
        second.blocks.clear();
        second.insert_picture(0..0, picture);
        n.document.tabs.push(second);
        // Folders that name each other as their parent.
        a.catalog.folders[0].parent = Some(0);
        let (text, _) = a.journal_markdown(d("2026-03-01"), d("2026-03-31"), false);
        assert!(
            text.contains("#### 탭: 회의록\n\n> [그림: 화면 캡처]정한 것"),
            "{text}"
        );
        assert!(!text.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)));
        let (text, count) = a.journal_markdown(d("2020-01-01"), d("2020-01-31"), true);
        assert!(count == 0 && text.contains("완료한 일: 0건"));
    }

    /// The window as it opens on the journal page.
    #[test]
    #[ignore]
    fn journal_export_pictures() {
        use crate::picture::Camera;
        for dark in [false, true] {
            let mut a = worked();
            (a.dark, a.page) = (dark, 6);
            a.journal_date = "2026-03-04".into();
            a.extra.journal_export = Some(Export::new(d("2026-12-27")));
            let mut cam = Camera::new(Vec2::new(1100., 640.));
            for _ in 0..4 {
                cam.frame(vec![], |ctx| {
                    a.theme(ctx);
                    a.main_ui(ctx);
                });
            }
            let name = |n: &str| format!("{n}{}", if dark { "_dark" } else { "" });
            cam.save("", &name("journal"));
            cam.save("업무일지 내보내기", &name("journal_export"));
        }
        let (text, _) = worked().journal_markdown(d("2026-01-01"), d("2026-12-31"), true);
        println!("{text}");
    }
}
