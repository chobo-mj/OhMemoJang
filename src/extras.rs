use crate::*;
use chrono::{Duration, Timelike};
use std::collections::{HashMap, HashSet};
#[derive(Clone)]
pub struct Folder {
    pub title: String,
    pub description: String,
    pub parent: Option<usize>,
    /// The wiki tab whose tree holds this folder.
    pub tab: usize,
}
/// What is being renamed in the wiki tree.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WikiRename {
    Tab(usize),
    Folder(usize),
}
pub struct Picker {
    pub owner: egui::ViewportId,
    pub target: usize,
    pub bound_note: Option<(usize, Option<NaiveDate>)>,
    pub date: NaiveDate,
    pub month: NaiveDate,
    pub hour: u32,
    pub minute: u32,
}
impl Picker {
    pub fn new(target: usize, date: NaiveDate, time: chrono::NaiveTime) -> Self {
        Self {
            owner: if target == 0 || target == 8 || target == 9 {
                egui::ViewportId::from_hash_of("note_editor")
            } else {
                main_viewport()
            },
            target,
            bound_note: None,
            date,
            month: date.with_day(1).unwrap(),
            hour: time.hour(),
            minute: time.minute(),
        }
    }
}
pub struct Extra {
    pub scene: egui::Rect,
    pub scene_initialized: bool,
    pub scene_size: Vec2,
    pub zoom: f32,
    pub board_tab: usize,
    pub utilities_tab: usize,
    pub created_basis: bool,
    /// Show completed memos in the memo lists.
    pub show_done: bool,
    pub hidden_projects: HashSet<usize>,
    pub deleted_projects: HashSet<usize>,
    pub project_manager: bool,
    pub delete_project: Option<usize>,
    pub delete_notes: bool,
    pub folders: Vec<Folder>,
    pub folder_selected: Option<usize>,
    /// Wiki tab names; each tab has its own folder tree.
    pub wiki_tabs: Vec<String>,
    pub wiki_tab: usize,
    /// Memos open in wiki area 1 and area 2.
    pub wiki_panes: [Option<usize>; 2],
    /// The area the next picked memo opens in.
    pub wiki_focus: usize,
    /// Area 2 holds a memo opened blank; it stays until area 2 is closed.
    pub wiki_blank: bool,
    pub wiki_comments: [bool; 2],
    pub wiki_rename: Option<WikiRename>,
    pub wiki_rename_focus: bool,
    /// A wiki folder to delete once the tree has been drawn.
    pub wiki_folder_delete: Option<(usize, bool)>,
    pub tree_selected: Option<usize>,
    pub drafts: HashMap<(usize, usize, Option<NaiveDate>), String>,
    pub draft_documents: HashMap<(usize, usize, Option<NaiveDate>), crate::composer::Document>,
    pub folder_open: HashSet<usize>,
    pub completion_scope: Option<(usize, NaiveDate, bool)>,
    pub comment_occurrence: Option<NaiveDate>,
    pub edit_occurrence: Option<NaiveDate>,
    pub journal_open: HashMap<(usize, Option<NaiveDate>), bool>,
    pub scope_owner: egui::ViewportId,
    pub journal_all: bool,
    /// The window that asks what to export of the journal.
    pub journal_export: Option<crate::journal_export::Export>,
    pub picker: Option<Picker>,
    pub search_options: bool,
    pub search_mode: bool,
    pub search_created: bool,
    pub search_scheduled: bool,
    pub created_from: Option<NaiveDate>,
    pub created_to: Option<NaiveDate>,
    pub scheduled_from: Option<NaiveDate>,
    pub scheduled_to: Option<NaiveDate>,
    pub search_project: Option<usize>,
    pub image: bool,
    pub table: bool,
    pub link: bool,
    pub include_hidden: bool,
    pub media_from: Option<NaiveDate>,
    pub media_to: Option<NaiveDate>,
    pub table_search: String,
    pub bookmarks: Vec<(String, String)>,
    pub bookmark_sources: Vec<crate::media::BookmarkSource>,
    pub bookmark_layout: crate::media::BookmarkLayout,
    pub bookmark_ui: crate::media::BookmarkUi,
    /// Pinned tables and pictures of 표 · 이미지 모아보기: (memo, body tab,
    /// block id, picture).
    pub pinned_content: std::collections::BTreeSet<(usize, u64, u32, bool)>,
    /// A bookmark's comment and pin, by its address.
    pub bookmark_marks: std::collections::BTreeMap<String, (String, bool)>,
    pub size_applied: Option<(usize, u8)>,
    /// Custom colors for wiki tabs that have had one picked; tabs without an
    /// entry here use the default accent color.
    pub wiki_tab_colors: HashMap<usize, Color32>,
    /// Wiki tabs hidden from the tab bar (and so unreachable, along with
    /// their folder tree) without actually removing them from `wiki_tabs` -
    /// the same soft-delete approach `deleted_projects` already uses, so
    /// indices into `wiki_tabs` and `Folder::tab` never need reshuffling.
    pub deleted_wiki_tabs: HashSet<usize>,
    /// The tabs in the user's order; those not named come after them.
    pub wiki_tab_order: Vec<usize>,
    /// Tabs the user hid from the bar; their memos are still found.
    pub hidden_wiki_tabs: HashSet<usize>,
    /// Usage guide version the guide memos were written for.
    pub guide_version: u32,
    /// The wiki tab with the usage guide, whatever it is called now.
    pub guide_tab: Option<usize>,
    /// First-run tutorial state (see `tutorial.rs`).
    pub tutorial: u32,
    /// The tutorial's example memos (see `tutorial.rs`).
    pub tutorial_notes: Vec<usize>,
    /// The user's own days off (shown like holidays in the calendar).
    pub my_holidays: Vec<crate::holidays::MyHoliday>,
    /// "내 기념일": days told in the calendar, with reminders.
    pub my_days: Vec<crate::anniversary::MyDay>,
    pub day_form: crate::anniversary::Form,
    pub vacations: crate::vacation::Vacations,
    /// The "내 휴일" form: date text, name, every year.
    pub holiday_form: (String, String, bool),
    /// Width of the wiki's left tree/unfiled column, in pixels. `0.` keeps
    /// the proportional default (22% of the wiki area, clamped 210-280).
    pub wiki_left_width: f32,
    /// Split between the wiki's two content panes, as a fraction of the
    /// space to the right of the tree column. `0.5` is an even split.
    pub wiki_detail_width: f32,
    /// A wiki tab awaiting the user's confirmation in the "탭 삭제" dialog
    /// before it's actually added to `deleted_wiki_tabs` - mirrors
    /// `delete_project`'s pending-confirmation pattern.
    pub delete_wiki_tab: Option<usize>,
}
impl Default for Extra {
    fn default() -> Self {
        Self {
            scene: egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(920., 500.)),
            scene_initialized: false,
            scene_size: Vec2::new(920., 500.),
            zoom: 1.,
            board_tab: 0,
            utilities_tab: 0,
            created_basis: false,
            show_done: false,
            hidden_projects: HashSet::new(),
            deleted_projects: HashSet::new(),
            project_manager: false,
            delete_project: None,
            delete_notes: false,
            folders: vec![Folder {
                title: "내 지식".into(),
                description: "업무 중 쌓인 참고 정보".into(),
                parent: None,
                tab: 0,
            }],
            folder_selected: None,
            wiki_tabs: vec!["위키 1".into()],
            wiki_tab: 0,
            wiki_panes: [None; 2],
            wiki_focus: 0,
            wiki_blank: false,
            wiki_comments: [false; 2],
            wiki_rename: None,
            wiki_rename_focus: false,
            wiki_folder_delete: None,
            tree_selected: None,
            drafts: HashMap::new(),
            draft_documents: HashMap::new(),
            folder_open: HashSet::from([0]),
            completion_scope: None,
            comment_occurrence: None,
            edit_occurrence: None,
            journal_open: HashMap::new(),
            scope_owner: main_viewport(),
            journal_export: None,
            journal_all: false,
            picker: None,
            search_options: false,
            search_mode: false,
            search_created: false,
            search_scheduled: false,
            created_from: None,
            created_to: None,
            scheduled_from: None,
            scheduled_to: None,
            search_project: None,
            image: false,
            table: false,
            link: false,
            include_hidden: false,
            media_from: None,
            media_to: None,
            table_search: String::new(),
            bookmarks: vec![("프로젝트 참고 자료".into(), "https://example.com".into())],
            bookmark_sources: Vec::new(),
            bookmark_layout: Default::default(),
            bookmark_ui: Default::default(),
            pinned_content: Default::default(),
            bookmark_marks: Default::default(),
            size_applied: None,
            wiki_tab_colors: HashMap::new(),
            deleted_wiki_tabs: HashSet::new(),
            wiki_tab_order: vec![],
            hidden_wiki_tabs: HashSet::new(),
            guide_version: 0,
            guide_tab: None,
            tutorial: 0,
            tutorial_notes: vec![],
            my_holidays: vec![],
            my_days: crate::anniversary::ready_made(),
            day_form: Default::default(),
            vacations: Default::default(),
            holiday_form: (String::new(), String::new(), false),
            wiki_left_width: 0.,
            wiki_detail_width: 0.,
            delete_wiki_tab: None,
        }
    }
}
impl Extra {
    pub(crate) fn note_visible(&self, n: &Note) -> bool {
        !n.deleted
            && !n.project.is_some_and(|p| {
                self.hidden_projects.contains(&p) || self.deleted_projects.contains(&p)
            })
    }
}
/// A comment's first line, which names it, and what it says.
pub fn comment_parts(comment: &str) -> (&str, &str) {
    comment.split_once('\n').unwrap_or(("", comment))
}
/// "2026-12-27 14:05", without the seconds.
fn shown_time(when: &str) -> &str {
    when.get(..16).unwrap_or(when)
}

impl Extra {
    /// Any condition of the detailed search is set.
    pub fn search_conditions(&self) -> bool {
        self.search_created
            || self.search_scheduled
            || self.search_project.is_some()
            || self.image
            || self.table
            || self.link
            || self.include_hidden
    }
    pub fn clear_search_conditions(&mut self) {
        self.search_created = false;
        self.search_scheduled = false;
        self.search_project = None;
        self.image = false;
        self.table = false;
        self.link = false;
        self.include_hidden = false;
    }
}
/// The first day of a range was chosen: its last day stays unless it is
/// before that.
fn begin_range(day: NaiveDate, from: &mut Option<NaiveDate>, to: &mut Option<NaiveDate>) {
    *from = Some(day);
    if to.is_none_or(|t| t < day) {
        *to = Some(day);
    }
}

impl App {
    pub fn visible(&self, i: usize) -> bool {
        self.data
            .notes
            .get(i)
            .is_some_and(|n| self.extra.note_visible(n))
    }
    pub fn matches_search(&self, i: usize) -> bool {
        let n = &self.data.notes[i];
        if n.deleted {
            return false;
        }
        if !(self.extra.search_mode && self.extra.include_hidden) && !self.visible(i) {
            return false;
        }
        if !self.extra.search_mode {
            return true;
        }
        let date_matches = |d: Option<NaiveDate>, a: Option<NaiveDate>, b: Option<NaiveDate>| {
            d.is_some_and(|d| a.is_none_or(|a| d >= a) && b.is_none_or(|b| d <= b))
        };
        (self.search.is_empty()
            || n.title.to_lowercase().contains(&self.search.to_lowercase())
            || (!n.locked
                && n.document
                    .plain_text(&n.body)
                    .to_lowercase()
                    .contains(&self.search.to_lowercase())))
            && (!self.extra.search_created
                || date_matches(
                    Some(n.created.date()),
                    self.extra.created_from,
                    self.extra.created_to,
                ))
            && (!self.extra.search_scheduled
                || n.due_between(self.extra.scheduled_from, self.extra.scheduled_to))
            && crate::refinements::project_match(self.extra.search_project, n.project)
            && (!self.extra.image || (!n.locked && (n.has_image || n.document.has_images())))
            && (!self.extra.table || (!n.locked && (n.has_table || n.document.has_tables())))
            && (!self.extra.link || n.has_link || n.body.contains("http"))
    }
    pub fn note_options(&mut self, ui: &mut egui::Ui, i: usize) {
        let color = self.data.notes[i].color;
        let r = crate::ui::icon_menu(ui, crate::icons::Icon::Palette, "메모 색상", |ui| {
            crate::desktop::color_choices(ui, &mut self.data.notes[i].color)
        });
        // Paint the current color over the icon, as a swatch.
        let swatch = egui::Rect::from_center_size(r.rect.center(), Vec2::splat(18.));
        ui.painter().rect_filled(swatch, 5., color);
        ui.painter().rect_stroke(
            swatch,
            5.,
            egui::Stroke::new(1.0_f32, Color32::from_black_alpha(35)),
            egui::StrokeKind::Inside,
        );
    }
    pub fn detached_note(&mut self, ctx: &egui::Context) {
        self.render_note_windows(ctx);
    }
    pub fn date_controls(&mut self, ui: &mut egui::Ui, i: usize) {
        let start = self.data.notes[i].date;
        let time = self.data.notes[i].time;
        let end = start.map(|d| d + Duration::days(self.data.notes[i].duration.max(1) as i64 - 1));
        let end_time = self.data.notes[i].end_time.unwrap_or(time);
        let created = format!(
            "{} 생성",
            self.data.notes[i].created.format("%Y.%m.%d %H:%M")
        );
        // In a narrow window it goes to the next line.
        let small = egui::TextStyle::Small.resolve(ui.style());
        let created_width = ui
            .fonts(|f| f.layout_no_wrap(created.clone(), small, Color32::PLACEHOLDER))
            .size()
            .x;
        let mut fits = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let label = start
                .map(|d| format!("{} {}", d.format("%m.%d"), time.format("%H:%M")))
                .unwrap_or_else(|| "일정 시작".into());
            // Both ends open the same schedule popup the sticker uses.
            let mut schedule =
                crate::icons::text_button(ui, crate::icons::Icon::Calendar, &label, "일정 설정")
                    .clicked();
            ui.label(RichText::new("→").color(crate::ui::t(ui).faint));
            let label = end
                .map(|d| format!("{} {}", d.format("%m.%d"), end_time.format("%H:%M")))
                .unwrap_or_else(|| "일정 완료".into());
            schedule |=
                crate::icons::text_button(ui, crate::icons::Icon::Calendar, &label, "일정 설정")
                    .clicked();
            ui.add_space(4.);
            let n = &mut self.data.notes[i];
            let repeat = match (n.date, n.repeat.is_none()) {
                (Some(d), false) => n.repeat.describe(d),
                _ => "정기 일정".into(),
            };
            schedule |= crate::ui::pill(ui, n.recurring || !n.repeat.is_none(), &repeat)
                .on_hover_text("반복 일정 설정")
                .clicked();
            if crate::ui::pill(ui, n.wiki, "위키").clicked() {
                n.wiki = !n.wiki;
            }
            fits = ui.available_width() > created_width + 8.;
            if fits {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::ui::hint(ui, &created);
                });
            }
            if schedule {
                self.open_schedule(i);
            }
        });
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let mut project = self.data.notes[i].project;
            egui::ComboBox::from_id_salt(("memo_project", i))
                .width(170.)
                .selected_text(format!(
                    "# {}",
                    project
                        .and_then(|p| self.data.projects.get(p).map(String::as_str))
                        .unwrap_or("프로젝트 없음")
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut project, None, "프로젝트 없음");
                    for (p, name) in self.data.projects.iter().enumerate() {
                        if !self.extra.hidden_projects.contains(&p)
                            && !self.extra.deleted_projects.contains(&p)
                        {
                            ui.selectable_value(&mut project, Some(p), name);
                        }
                    }
                });
            self.assign_project(i, project);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(t) = self.editor_completion() {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "완료 시간 : {}",
                                    t.format("%Y.%m.%d %H:%M")
                                ))
                                .small()
                                .color(crate::ui::accent(ui)),
                            )
                            .frame(false),
                        )
                        .on_hover_text("완료 기록 날짜와 시간 수정")
                        .clicked()
                    {
                        let mut p = Picker::new(8, t.date(), t.time());
                        p.owner = ui.ctx().viewport_id();
                        p.bound_note = Some((i, self.extra.edit_occurrence));
                        self.extra.picker = Some(p);
                    }
                }
                if !fits && ui.available_width() > created_width {
                    crate::ui::hint(ui, &created);
                }
            });
        });
    }
    /// The window `owner` is closed, and what is asked in it with it: a
    /// question nobody sees would keep others from being used.
    pub fn drop_questions(&mut self, owner: egui::ViewportId) {
        self.extra.picker.take_if(|p| p.owner == owner);
        if self.extra.scope_owner == owner {
            self.extra.completion_scope = None;
        }
    }
    pub fn picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.extra.picker.take() else {
            return;
        };
        if p.owner != ctx.viewport_id() {
            self.extra.picker = Some(p);
            return;
        }
        if p.bound_note
            .is_some_and(|bound| bound != (self.active, self.extra.edit_occurrence))
        {
            return;
        }
        if p.target == 8 && self.editor_completion().is_none() {
            return;
        }
        let mut open = true;
        let mut applied = false;
        let title = match p.target {
            0 => "일정 시작",
            9 => "일정 종료",
            8 => "완료 시간",
            _ => "날짜 선택",
        };
        let with_time = matches!(p.target, 0 | 8 | 9);
        crate::ui::dialog(
            ctx,
            ("date_picker", p.target),
            title,
            [300., if with_time { 410. } else { 370. }],
            true,
            &mut open,
            |ui| {
                ui.label(RichText::new(title).strong().size(15.));
                ui.add_space(6.);
                let mut day = p.date;
                crate::ui::month_grid(ui, &mut p.month, &mut day);
                p.date = day;
                if with_time {
                    ui.add_space(4.);
                    crate::ui::time_row(ui, &mut p.hour, &mut p.minute);
                }
                ui.add_space(6.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ui::primary(ui, "적용").clicked() {
                        applied = true;
                    }
                    if ui.button("오늘").clicked() {
                        p.date = Local::now().date_naive();
                        p.month = p.date.with_day(1).unwrap();
                    }
                });
            },
        );
        if applied {
            match p.target {
                0 => {
                    let n = &mut self.data.notes[self.active];
                    n.move_start(p.date);
                    n.time = chrono::NaiveTime::from_hms_opt(p.hour, p.minute, 0).unwrap();
                    n.untimed = false;
                    if n.duration == 1 && n.end_time.is_some_and(|t| t < n.time) {
                        n.end_time = Some(n.time);
                    }
                    self.date_edit = p.date.to_string();
                    self.time_edit = n.time.format("%H:%M").to_string();
                }
                9 => {
                    let n = &mut self.data.notes[self.active];
                    let chosen = p.date.and_hms_opt(p.hour, p.minute, 0).unwrap();
                    let current = n.date.unwrap_or(p.date).and_time(n.time);
                    n.set_span(current, chosen);
                }
                1 => self.journal_date = p.date.to_string(),
                2 => begin_range(
                    p.date,
                    &mut self.extra.created_from,
                    &mut self.extra.created_to,
                ),
                3 => {
                    let (a, b) = crate::refinements::ordered_range(
                        self.extra.created_from.unwrap_or(p.date),
                        p.date,
                    );
                    self.extra.created_from = Some(a);
                    self.extra.created_to = Some(b);
                }
                4 => begin_range(
                    p.date,
                    &mut self.extra.scheduled_from,
                    &mut self.extra.scheduled_to,
                ),
                5 => {
                    let (a, b) = crate::refinements::ordered_range(
                        self.extra.scheduled_from.unwrap_or(p.date),
                        p.date,
                    );
                    self.extra.scheduled_from = Some(a);
                    self.extra.scheduled_to = Some(b);
                }
                6 => begin_range(p.date, &mut self.extra.media_from, &mut self.extra.media_to),
                7 => {
                    let (a, b) = crate::refinements::ordered_range(
                        self.extra.media_from.unwrap_or(p.date),
                        p.date,
                    );
                    self.extra.media_from = Some(a);
                    self.extra.media_to = Some(b);
                }
                8 => {
                    let t = p.date.and_hms_opt(p.hour, p.minute, 0).unwrap();
                    self.set_completion_time(t);
                }
                _ => {}
            }
        } else if open {
            self.extra.picker = Some(p);
        }
    }
    pub fn date_filter_button(
        &mut self,
        ui: &mut egui::Ui,
        target: usize,
        side: &str,
        date: Option<NaiveDate>,
    ) {
        let text = match date {
            Some(d) => format!("{}{side}", d.format("%Y.%m.%d")),
            None => format!("언제{side}…"),
        };
        if ui.button(text).clicked() {
            self.extra.picker = Some(Picker::new(
                target,
                date.unwrap_or(Local::now().date_naive()),
                chrono::NaiveTime::MIN,
            ));
        }
    }
}
impl App {
    pub fn comments(&mut self, ui: &mut egui::Ui, i: usize, channel: usize) {
        if self.data.notes[i].locked {
            ui.label("잠긴 메모의 댓글은 표시하지 않아요.");
            return;
        }
        let scope = if channel == 1 {
            self.extra.comment_occurrence
        } else {
            None
        };
        let list = if let Some(d) = scope {
            self.data.notes[i]
                .occurrence_comments
                .get(&d)
                .cloned()
                .unwrap_or_default()
        } else if channel == 0 {
            self.data.notes[i].wiki_comments.clone()
        } else {
            self.data.notes[i].journal_comments.clone()
        };
        for (index, c) in list.into_iter().enumerate() {
            ui.group(|ui| {
                let (timestamp, body) = comment_parts(&c);
                if let Some(doc) = self.data.notes[i].comment_docs.get(timestamp) {
                    ui.label(RichText::new(shown_time(timestamp)).small().color(MUTED));
                    crate::composer::view(
                        ui,
                        body,
                        doc,
                        ("comment_view", channel, i, scope, index),
                    );
                } else {
                    ui.label(format!("{}\n{body}", shown_time(timestamp)));
                }
            });
        }
        let key = (channel, i, scope);
        let mut draft = self.extra.drafts.remove(&key).unwrap_or_default();
        let mut document = self.extra.draft_documents.remove(&key).unwrap_or_default();
        document.toolbar_visible = true;
        crate::composer::show(
            ui,
            &mut draft,
            &mut document,
            ("comment_draft", channel, i, scope),
        );
        if ui.button("댓글 추가").clicked()
            && (!draft.trim().is_empty()
                || document.has_tables()
                || document.has_images()
                || document.tabs.len() > 1)
        {
            // To the second: the first line names the comment.
            let when = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            let c = format!("{when}\n{draft}");
            let n = &mut self.data.notes[i];
            if let Some(d) = scope {
                n.occurrence_comments.entry(d).or_default().push(c);
            } else if channel == 0 {
                n.wiki_comments.push(c);
            } else {
                n.journal_comments.push(c);
            }
            if !document.is_plain() {
                n.comment_docs.insert(when, document);
            }
            document = Default::default();
            draft.clear();
        }
        self.extra.drafts.insert(key, draft);
        self.extra.draft_documents.insert(key, document);
    }
    pub fn relation_tree(&mut self, ui: &mut egui::Ui) {
        ui.columns(2, |cols| {
            let tree = self.relation_index();
            let scroll = |id: &str| {
                egui::ScrollArea::vertical()
                    .id_salt(id.to_owned())
                    .auto_shrink(false)
            };
            scroll("relation_tree").show(&mut cols[0], |ui| {
                for &i in &tree.roots {
                    crate::lists::lazy_row(ui, ("tree_root", i), 22., false, |ui| {
                        self.tree_branch(ui, i, &mut vec![], &tree)
                    });
                }
            });
            let chosen = self.extra.tree_selected;
            let chosen = chosen.filter(|&i| self.board_project_matches(i));
            scroll("relation_memo").show(&mut cols[1], |ui| {
                let Some(i) = chosen else {
                    crate::ui::hint(ui, "제목을 누르면 여기에 내용이 나와요");
                    return;
                };
                let n = &self.data.notes[i];
                ui.heading(n.name());
                let body = crate::composer::strip_pictures(&n.body);
                ui.label(if n.locked { "잠긴 메모" } else { &body });
                if ui.button("열기").clicked() {
                    self.open_note(i);
                }
            });
        });
    }
    /// Roots (connected memos first, then by creation) and children of the
    /// relation tree, reused until input.
    fn relation_index(&mut self) -> std::rc::Rc<RelationIndex> {
        let mut cache = std::mem::take(&mut self.lists);
        let key = crate::lists::key((self.data.notes.len(), self.board_project_filter));
        let index = cache.get("relation_tree", key, || {
            let mut index = RelationIndex::default();
            let mut connected = HashSet::new();
            for (j, n) in self.data.notes.iter().enumerate() {
                if !self.board_project_matches(j) {
                    continue;
                }
                for &p in n.parents.iter().filter(|&&p| self.board_project_matches(p)) {
                    index.children.entry(p).or_default().push(j);
                    connected.insert(p);
                }
                if n.parents.iter().all(|&p| !self.board_project_matches(p)) {
                    index.roots.push(j);
                }
            }
            for &(a, b) in &self.data.links {
                if self.board_project_matches(b) {
                    connected.insert(a);
                }
                if self.board_project_matches(a) {
                    connected.insert(b);
                }
            }
            index
                .roots
                .sort_by_key(|&i| (!connected.contains(&i), self.data.notes[i].created));
            index
        });
        self.lists = cache;
        index
    }
    fn tree_branch(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        path: &mut Vec<usize>,
        tree: &RelationIndex,
    ) {
        if path.contains(&i) {
            return;
        }
        path.push(i);
        let children = tree.children.get(&i).cloned().unwrap_or_default();
        if children.is_empty() {
            if ui
                .selectable_label(
                    self.extra.tree_selected == Some(i),
                    self.data.notes[i].name(),
                )
                .clicked()
            {
                self.extra.tree_selected = Some(i);
            }
        } else {
            egui::CollapsingHeader::new(self.data.notes[i].name())
                .id_salt(("node", path.clone()))
                .default_open(true)
                .show(ui, |ui| {
                    if ui
                        .selectable_label(self.extra.tree_selected == Some(i), "이 메모 보기")
                        .clicked()
                    {
                        self.extra.tree_selected = Some(i);
                    }
                    for c in children {
                        self.tree_branch(ui, c, path, tree);
                    }
                });
        }
        let related: Vec<_> = self
            .data
            .links
            .iter()
            .filter_map(|&(a, b)| {
                if a == i {
                    Some(b)
                } else if b == i {
                    Some(a)
                } else {
                    None
                }
            })
            .filter(|&j| self.board_project_matches(j) && !path.contains(&j))
            .collect();
        if !related.is_empty() {
            ui.indent(("related_refs", path.clone()), |ui| {
                for j in related {
                    if ui
                        .selectable_label(
                            self.extra.tree_selected == Some(j),
                            format!("연결: {}", self.data.notes[j].name()),
                        )
                        .clicked()
                    {
                        self.extra.tree_selected = Some(j);
                    }
                }
            });
        }
        path.pop();
    }
    pub fn auto_layout(&mut self) {
        let ids: Vec<_> = (0..self.data.notes.len())
            .filter(|&i| self.board_project_matches(i))
            .collect();
        for (k, i) in ids.into_iter().enumerate() {
            self.data.notes[i].pos =
                Vec2::new(30. + (k % 3) as f32 * 300., 30. + (k / 3) as f32 * 240.);
        }
        self.drag = None;
        self.extra.scene_initialized = false;
        self.toast = "메모 카드를 격자로 정렬했어요 · 관계는 유지돼요".into();
    }

    pub fn board_project_matches(&self, id: usize) -> bool {
        self.data.notes.get(id).is_some_and(|note| {
            !note.purged
                && self.visible(id)
                && !self.is_guide(id)
                && crate::refinements::project_match(self.board_project_filter, note.project)
        })
    }
    fn project_window(&mut self, ctx: &egui::Context) {
        let mut open = self.extra.project_manager;
        crate::ui::dialog(
            ctx,
            "project_manager",
            "프로젝트 관리",
            [460., 420.],
            false,
            &mut open,
            |ui| {
                ui.label(RichText::new("프로젝트").strong().size(15.));
                crate::ui::hint(ui, "메모 본문 첫 줄에 #이름 + 스페이스로도 만들 수 있어요");
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.project_name)
                            .desired_width(ui.available_width() - 70.)
                            .margin(egui::Margin::symmetric(10, 6))
                            .hint_text("새 프로젝트 이름"),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (crate::ui::primary(ui, "추가").clicked() || enter)
                        && !self.project_name.trim().is_empty()
                    {
                        let name = self.project_name.trim().to_owned();
                        if !self
                            .data
                            .projects
                            .iter()
                            .enumerate()
                            .any(|(p, s)| !self.extra.deleted_projects.contains(&p) && *s == name)
                        {
                            self.data.projects.push(name);
                        }
                        self.project_name.clear();
                    }
                });
                ui.add_space(10.);
                crate::ui::divider(ui);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for p in 0..self.data.projects.len() {
                        if self.extra.deleted_projects.contains(&p) {
                            continue;
                        }
                        let hidden = self.extra.hidden_projects.contains(&p);
                        ui.horizontal(|ui| {
                            ui.set_min_height(34.);
                            let tone = crate::ui::t(ui);
                            self.project_color_button(ui, p);
                            let name = RichText::new(&self.data.projects[p]);
                            crate::ui::row_ends(
                                ui,
                                |ui| {
                                    if crate::icons::small_icon(
                                        ui,
                                        crate::icons::Icon::Trash,
                                        "프로젝트 삭제",
                                    )
                                    .clicked()
                                    {
                                        self.extra.delete_project = Some(p);
                                        self.extra.delete_notes = false;
                                    }
                                    if ui.button("이름 바꾸기").clicked() {
                                        self.project_rename =
                                            Some((p, self.data.projects[p].clone()));
                                    }
                                    if ui
                                        .button(if hidden {
                                            "다시 보이기"
                                        } else {
                                            "숨기기"
                                        })
                                        .on_hover_text("숨기면 관련 메모도 함께 숨겨져요")
                                        .clicked()
                                    {
                                        if hidden {
                                            self.extra.hidden_projects.remove(&p);
                                        } else {
                                            self.extra.hidden_projects.insert(p);
                                            if self.data.notes[self.active].project == Some(p) {
                                                self.editor = false;
                                                self.sticky = false;
                                                self.extra.size_applied = None;
                                            }
                                            self.picked = self
                                                .picked
                                                .iter()
                                                .copied()
                                                .filter(|&i| self.visible(i))
                                                .collect();
                                        }
                                        self.project_filter = None;
                                    }
                                },
                                |ui| {
                                    if hidden {
                                        crate::ui::cut_name(ui, name.color(tone.faint), 50.);
                                        crate::ui::chip(ui, "숨김", tone.field, tone.muted);
                                    } else {
                                        crate::ui::cut_name(ui, name, 0.);
                                    }
                                },
                            );
                        });
                        crate::ui::divider(ui);
                    }
                });
            },
        );
        self.extra.project_manager = open;
        if let Some((p, mut name)) = self.project_rename.take() {
            let mut open = true;
            let mut keep_editing = true;
            crate::ui::dialog(
                ctx,
                "rename_project",
                "프로젝트 이름 바꾸기",
                [380., 220.],
                true,
                &mut open,
                |ui| {
                    let field = ui.text_edit_singleline(&mut name);
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let merge = self.project_with_name(p, name.trim()).is_some();
                    if merge {
                        crate::ui::hint(ui, "기존 프로젝트에 연결된 메모를 합쳐요");
                    }
                    let (ok, cancel) = crate::ui::dialog_buttons(
                        ui,
                        if merge { "합치기" } else { "저장" },
                        "취소",
                    );
                    if (ok || enter) && !name.trim().is_empty() {
                        self.rename_project(p, name.trim());
                        keep_editing = false;
                    }
                    keep_editing &= !cancel;
                },
            );
            if open && keep_editing && self.extra.project_manager {
                self.project_rename = Some((p, name));
            }
        }
        if let Some(p) = self.extra.delete_project {
            let mut open = true;
            crate::ui::dialog(
                ctx,
                "delete_project",
                "프로젝트 삭제",
                [380., 250.],
                true,
                &mut open,
                |ui| {
                    ui.label(
                        RichText::new(format!("‘{}’ 프로젝트를 삭제해요", self.data.projects[p]))
                            .strong()
                            .size(15.),
                    );
                    ui.add_space(8.);
                    ui.radio_value(
                        &mut self.extra.delete_notes,
                        false,
                        "이름만 삭제 · 메모는 유지",
                    );
                    ui.radio_value(
                        &mut self.extra.delete_notes,
                        true,
                        "연관된 메모도 모두 휴지통으로",
                    );
                    let (ok, cancel) = crate::ui::dialog_buttons(ui, "삭제", "취소");
                    if ok {
                        self.delete_project(p, self.extra.delete_notes);
                        self.extra.delete_project = None;
                    }
                    if cancel {
                        self.extra.delete_project = None;
                    }
                },
            );
            if !open {
                self.extra.delete_project = None;
            }
        }
    }
    fn project_with_name(&self, source: usize, name: &str) -> Option<usize> {
        self.data
            .projects
            .iter()
            .enumerate()
            .position(|(p, existing)| {
                p != source && existing == name && !self.extra.deleted_projects.contains(&p)
            })
    }

    pub(crate) fn rename_project(&mut self, source: usize, name: &str) {
        if self.data.projects[source] == name {
            return;
        }
        if let Some(target) = self.project_with_name(source, name) {
            for folder in &mut self.catalog.project_folders {
                if folder.project == source {
                    folder.project = target;
                }
            }
            for note in self.data.notes.iter_mut() {
                if note.project == Some(source) {
                    note.project = Some(target);
                }
            }
            self.extra.deleted_projects.insert(source);
            self.extra.hidden_projects.remove(&source);
            // The development views' data of the source follows it.
            #[cfg(feature = "catalog-revamp")]
            self.catalog_project_merged(source, target);
            self.merge_project_color(source, target);
            self.project_dock.merged(source, target);
            let filter = (!self.extra.hidden_projects.contains(&target)).then_some(target);
            if self.project_filter == Some(source) {
                self.project_filter = filter;
            }
            if self.extra.search_project == Some(source) {
                self.extra.search_project = filter;
            }
            if self.board_project_filter == Some(source) {
                self.board_project_filter = filter;
            }
            self.toast = format!("‘{name}’ 프로젝트에 메모를 합쳤어요");
        } else {
            self.data.projects[source] = name.to_owned();
            self.toast = format!("프로젝트 이름을 ‘{name}’(으)로 바꿨어요");
        }
    }

    pub fn delete_project(&mut self, p: usize, delete_notes: bool) {
        self.extra.deleted_projects.insert(p);
        self.extra.hidden_projects.remove(&p);
        let assigned: Vec<_> = self
            .data
            .notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.project == Some(p))
            .map(|(id, _)| id)
            .collect();
        for id in assigned {
            self.catalog.project_assignments.remove(&id);
            self.data.notes[id].project = None;
            if delete_notes && !self.data.notes[id].deleted {
                self.trash_note(id);
            }
        }
        self.project_filter = None;
        if self.board_project_filter == Some(p) {
            self.board_project_filter = None;
        }
        self.picked.retain(|&i| !self.data.notes[i].deleted);
        if self.data.notes[self.active].deleted {
            self.editor = false;
            self.sticky = false;
        }
        self.toast = "프로젝트 삭제 범위를 반영했어요".into();
    }
    fn search_window(&mut self, ctx: &egui::Context) {
        let mut open = self.extra.search_options;
        crate::ui::dialog(
            ctx,
            "search_options",
            "상세 검색",
            [460., 470.],
            false,
            &mut open,
            |ui| {
                ui.label(RichText::new("상세 검색").strong().size(15.));
                crate::ui::hint(
                    ui,
                    "제목과 본문을 함께 검색해요 · 선택한 조건을 모두 만족해야 해요",
                );
                ui.add_space(8.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(10, 7))
                        .hint_text("검색어"),
                );
                ui.add_space(8.);
                crate::ui::toggle_row(ui, &mut self.extra.search_created, "생성일 범위", "");
                if self.extra.search_created {
                    ui.horizontal(|ui| {
                        self.date_filter_button(ui, 2, "시작", self.extra.created_from);
                        self.date_filter_button(ui, 3, "끝", self.extra.created_to);
                    });
                }
                crate::ui::toggle_row(ui, &mut self.extra.search_scheduled, "일정 범위", "");
                if self.extra.search_scheduled {
                    ui.horizontal(|ui| {
                        self.date_filter_button(ui, 4, "시작", self.extra.scheduled_from);
                        self.date_filter_button(ui, 5, "끝", self.extra.scheduled_to);
                    });
                }
                crate::ui::field(ui, "프로젝트", |ui| {
                    egui::ComboBox::from_id_salt("search_project")
                        .width(180.)
                        .selected_text(crate::refinements::project_label(
                            self.extra.search_project,
                            &self.data.projects,
                        ))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.extra.search_project,
                                None,
                                "모든 프로젝트",
                            );
                            ui.selectable_value(
                                &mut self.extra.search_project,
                                Some(NO_PROJECT),
                                "프로젝트 없음",
                            );
                            for (p, name) in self.data.projects.iter().enumerate() {
                                if !self.extra.deleted_projects.contains(&p) {
                                    ui.selectable_value(
                                        &mut self.extra.search_project,
                                        Some(p),
                                        name,
                                    );
                                }
                            }
                        });
                });
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    for (value, label) in [
                        (&mut self.extra.image, "이미지 있음"),
                        (&mut self.extra.table, "표 있음"),
                        (&mut self.extra.link, "링크 있음"),
                        (&mut self.extra.include_hidden, "숨긴 프로젝트 포함"),
                        (&mut self.extra.created_basis, "생성시간 기준 정렬"),
                    ] {
                        if crate::ui::pill(ui, *value, label).clicked() {
                            *value = !*value;
                        }
                    }
                });
                let invalid = (self.extra.search_created
                    && self
                        .extra
                        .created_from
                        .zip(self.extra.created_to)
                        .is_some_and(|(a, b)| a > b))
                    || (self.extra.search_scheduled
                        && self
                            .extra
                            .scheduled_from
                            .zip(self.extra.scheduled_to)
                            .is_some_and(|(a, b)| a > b));
                if invalid {
                    ui.colored_label(crate::ui::accent(ui), "시작 날짜가 끝 날짜보다 늦어요");
                }
                ui.add_space(8.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !invalid,
                            egui::Button::new(RichText::new("검색").color(Color32::WHITE).strong())
                                .fill(crate::ui::accent(ui)),
                        )
                        .clicked()
                    {
                        self.show_search();
                        self.split = true;
                    }
                });
            },
        );
        self.extra.search_options = open;
    }
    pub fn extra_windows(&mut self, ctx: &egui::Context) {
        self.project_window(ctx);
        self.search_window(ctx);
    }
}
impl App {
    pub fn utilities(&mut self, ui: &mut egui::Ui) {
        let top = ui.cursor().min;
        let previous_tab = self.extra.utilities_tab;
        use crate::icons::Icon;
        ui::workspace_tabs(
            ui,
            &mut self.extra.utilities_tab,
            &[
                ("업무일지", Icon::Book),
                ("표", Icon::Grid),
                ("그림", Icon::Palette),
                ("즐겨찾기", Icon::Star),
                ("휴지통", Icon::Trash),
            ],
        );
        ui.add_space(12.);
        if self.extra.utilities_tab != previous_tab {
            self.content_selection.clear();
            self.content_purge.clear();
            self.desktop.trash_selection.clear();
            self.desktop.trash_selected_groups.clear();
        }
        egui::Frame::NONE
            .fill(ui.visuals().faint_bg_color)
            .stroke(egui::Stroke::new(1_f32, ui::t(ui).line))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                match self.extra.utilities_tab {
                    0 => self.journal(ui),
                    1 => self.content_tables(ui),
                    2 => self.content_images(ui),
                    3 => self.real_bookmark_gallery(ui),
                    _ => self.trash_ui(ui),
                }
            });
        // What the page shows (the tutorial lights it and keeps clear of it).
        let shown = egui::Rect::from_min_max(top, ui.min_rect().max);
        crate::tutorial::mark(
            ui.ctx(),
            crate::tutorial::Spot::Utilities,
            shown.intersect(ui.clip_rect()),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> App {
        App::sample(NaiveDate::from_ymd_opt(2026, 11, 9).unwrap())
    }
    #[test]
    fn hidden_project_is_excluded_but_explicit_search_can_include_it() {
        let mut a = app();
        a.extra.hidden_projects.insert(0);
        assert!(!a.visible(0));
        assert!(!a.matches_search(0));
        a.extra.search_mode = true;
        a.extra.include_hidden = true;
        assert!(a.matches_search(0));
    }
    #[test]
    fn renaming_and_merging_projects_preserve_all_linked_memos() {
        let mut a = app();
        a.data.notes[1].deleted = true;
        a.project_filter = Some(0);
        a.extra.search_project = Some(0);
        a.rename_project(0, "회의");
        assert_eq!(a.data.projects[0], "회의");
        assert_eq!(a.data.notes[0].project, Some(0));

        let target = a.data.projects[1].clone();
        a.rename_project(0, &target);
        assert!(a.extra.deleted_projects.contains(&0));
        assert_eq!(a.project_filter, Some(1));
        assert_eq!(a.extra.search_project, Some(1));
        assert_eq!(a.data.notes[0].project, Some(1));
        assert_eq!(a.data.notes[1].project, Some(1));
        assert!(a.data.notes[1].deleted);
    }

    /// "+ 새 일정" opens the editor window: a project chosen in its head takes
    /// the new memo in as one chosen in a sticker's menu does.
    #[test]
    fn a_project_chosen_in_the_editor_gives_a_new_memo_its_color() {
        let mut a = app();
        a.color_project(0, Some([0xE5, 0x73, 0x73]));
        let project = format!("# {}", a.data.projects[0]);
        let name = a.data.projects[0].clone();
        let i = a.new_schedule(NaiveDate::from_ymd_opt(2026, 11, 9).unwrap());
        let ctx = egui::Context::default();
        let frame = |a: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(700., 500.),
                )),
                events,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| a.date_controls(ui, i));
            });
            crate::date_line::tests::texts(&out)
        };
        for choice in ["# 프로젝트 없음", &name] {
            frame(&mut a, vec![]);
            let shown = frame(&mut a, vec![]);
            let found = shown.iter().find(|t| t.0 == choice);
            let at = found.unwrap_or_else(|| panic!("no {choice}")).1.center();
            for events in crate::picture::Camera::click(at) {
                frame(&mut a, events);
            }
        }
        assert_eq!(a.data.notes[i].project, Some(0));
        assert_eq!(a.data.notes[i].color, Color32::from_rgb(0xE5, 0x73, 0x73));
        assert!(frame(&mut a, vec![]).iter().any(|t| t.0 == project));
    }

    /// The names of projects and memos can be longer than their rows: they are
    /// cut before the buttons at the right end.
    #[test]
    fn a_long_name_never_lies_under_the_buttons_of_its_row() {
        use crate::ui::tests::{assert_apart, windows_with_texts};
        const LONG: &str = "하반기 신제품 출시 준비와 홈페이지 개편을 함께 하는 아주 긴 이름의 ";
        let mut a = app();
        a.data.notes = vec![].into();
        a.data.projects = vec!["짧은 것".into(), LONG.repeat(2), LONG.repeat(2)];
        a.extra.hidden_projects.insert(2);
        a.extra.project_manager = true;
        let ctx = egui::Context::default();
        let windows = windows_with_texts(&ctx, |ctx| a.extra_windows(ctx));
        let [(size, texts)] = &windows[..] else {
            panic!("one window");
        };
        assert_apart(texts, size.x);
        let count = |name: &str| texts.iter().filter(|t| t.0 == name).count();
        assert_eq!((count("이름 바꾸기"), count("숨김")), (3, 1));
        // The field for a new one is empty and says what it is for.
        assert_eq!(count("새 프로젝트 이름"), 1);

        // A memo with a table, completed on one day of its schedule.
        let day = NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
        let mut n = Note::new(&LONG.repeat(2), Some(day), 0);
        n.body.clear();
        n.duration = 2;
        n.occurrence_completed
            .insert(day, day.and_hms_opt(9, 0, 0).unwrap());
        let tab = &mut n.document.tabs[0];
        tab.insert_table(0..0, crate::composer::Table::new(1, 1));
        n.body = tab.body.clone();
        a.data.notes.push(n);
        a.journal_date = day.to_string();
        for page in [0, 1] {
            a.extra.utilities_tab = page;
            let ctx = egui::Context::default();
            let mut texts = vec![];
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(720., 600.),
                    )),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| a.utilities(ui));
                });
                texts = crate::date_line::tests::texts(&out);
            }
            texts.retain(|t| t.1.is_positive());
            assert!(texts.iter().any(|t| t.0.contains("신제품")), "{page}");
            assert_apart(&texts, 720.);
        }
    }

    #[test]
    fn deleting_project_name_preserves_notes_and_comments() {
        let mut a = app();
        a.data.notes[0].wiki_comments.push("댓글".into());
        a.delete_project(0, false);
        assert!(!a.data.notes[0].deleted);
        assert_eq!(a.data.notes[0].project, None);
        assert_eq!(a.data.notes[0].wiki_comments, vec!["댓글"]);
    }
    #[test]
    fn deleting_project_with_notes_does_not_delete_other_projects() {
        let mut a = app();
        a.delete_project(0, true);
        assert!(a.data.notes[0].deleted);
        assert!(a.data.notes[1].deleted);
        assert!(!a.data.notes[2].deleted);
    }
    #[test]
    fn wiki_and_journal_comments_are_independent() {
        let mut a = app();
        a.data.notes[0].wiki_comments.push("위키 댓글".into());
        a.done(0, true);
        assert!(a.data.notes[0].wiki);
        assert!(a.data.notes[0].journal_comments.is_empty());
    }
    #[test]
    fn arranging_cards_preserves_dag_and_related_links() {
        let mut a = app();
        assert!(a.data.reparent(2, 0));
        assert!(a.data.reparent(2, 1));
        let links = a.data.links.clone();
        a.data.notes[0].pos = Vec2::new(800., 900.);
        a.auto_layout();
        assert_eq!(a.data.notes[2].parents, vec![0, 1]);
        assert_eq!(a.data.links, links);
        assert_eq!(a.data.notes[0].pos, Vec2::new(30., 30.));
    }
}

#[cfg(test)]
mod picker_binding_tests {
    use super::*;
    #[test]
    fn time_picker_for_one_completed_occurrence_cannot_edit_another_completed_day() {
        let first = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let next = first + Duration::days(1);
        let mut app = App::sample(first);
        app.data.notes[0].duration = 3;
        let t0 = first.and_hms_opt(10, 0, 0).unwrap();
        let t1 = next.and_hms_opt(11, 0, 0).unwrap();
        app.complete_span(0, first, true, false, t0);
        app.complete_span(0, next, true, false, t1);
        app.open_note_on(0, Some(first));
        let ctx = egui::Context::default();
        let mut picker = Picker::new(8, first, t0.time());
        picker.owner = ctx.viewport_id();
        picker.bound_note = Some((0, Some(first)));
        app.extra.picker = Some(picker);
        app.open_note_on(0, Some(next));
        assert_eq!(app.editor_completion(), Some(t1));
        app.picker_window(&ctx);
        assert!(app.extra.picker.is_none());
        assert_eq!(
            app.data.notes[0].occurrence_completed.get(&first),
            Some(&t0)
        );
        assert_eq!(app.data.notes[0].occurrence_completed.get(&next), Some(&t1));
    }
}

/// Root memos and each memo's children in the relation tree.
#[derive(Default)]
pub struct RelationIndex {
    roots: Vec<usize>,
    children: std::collections::HashMap<usize, Vec<usize>>,
}
#[test]
fn board_project_filter_promotes_notes_with_filtered_out_parents_to_roots() {
    let mut a = App::sample(NaiveDate::from_ymd_opt(2026, 11, 24).unwrap());
    a.data.notes[0].project = Some(0);
    a.data.notes[1].project = Some(1);
    a.data.notes[2].project = None;
    a.data.notes[1].parents = vec![0];
    a.board_project_filter = Some(1);
    assert!(a.board_project_matches(1));
    assert!(!a.board_project_matches(0));
    assert!(a.relation_index().roots.contains(&1));
    a.board_project_filter = Some(NO_PROJECT);
    assert!(a.board_project_matches(2));
    assert!(!a.board_project_matches(1));
}
