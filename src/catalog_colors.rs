//! The color of a project. Choosing one gives it to every memo the project
//! has; memos made in it start with it. Whatever color a memo is given on
//! its own afterwards stays. Every place where a project's color can be
//! chosen goes through [`App::color_project`].
use super::batch::Edit;
use super::style::{self, ProjectColorCommands, ProjectColors, Rgb, PALETTE};
use super::*;
use crate::icons::{self, Icon};

/// Colors besides those of the memos: the palette without what looks the
/// same on a memo.
const MORE: [usize; 20] = [
    0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 22, 23,
];
const PER_ROW: usize = 10;
const DOT: f32 = 22.;
/// Width of the popup with the colors.
const WIDTH: f32 = PER_ROW as f32 * DOT + 14.;

/// The project color as it was and is, and the memos that took it, each with
/// the color it had.
pub(super) struct Recolor {
    project: usize,
    was: Option<Rgb>,
    now: Option<Rgb>,
    memos: Vec<(usize, Color32)>,
}

/// The color of a memo not looked at yet: the one it was made with, and the
/// one it was given since by its project.
#[derive(Clone, Copy)]
pub(super) struct NewColor {
    made: Color32,
    given: Color32,
}

impl App {
    /// Sets the color of a project (`None`: takes it away). Its memos all
    /// get exactly that color; the message takes both back.
    pub(crate) fn color_project(&mut self, project: usize, color: Option<Rgb>) {
        if self.catalog.view_read_only() {
            self.toast = "더 새 버전에서 저장한 보기 설정이라 여기서는 색을 바꿀 수 없어요".into();
            return;
        }
        let now = color.map(style::paper);
        let was = self.catalog.project_color(project);
        let memos: Vec<(usize, Color32)> = match now.map(style::rgb) {
            None => Vec::new(),
            Some(now) => (self.data.notes.iter().enumerate())
                .filter(|(_, n)| n.project == Some(project) && !n.purged && n.color != now)
                .map(|(id, n)| (id, n.color))
                .collect(),
        };
        if was == now && memos.is_empty() {
            return;
        }
        self.catalog_apply_new(Edit::ProjectColor(Box::new(Recolor {
            project,
            was,
            now,
            memos,
        })));
        // The list has a button of its own for its commands.
        #[cfg(not(feature = "catalog-revamp"))]
        self.say_undoable(self.toast.clone(), crate::message::Undo::ProjectColor);
    }

    #[cfg(not(feature = "catalog-revamp"))]
    pub(crate) fn take_back_project_color(&mut self) {
        self.catalog_history(false);
    }

    /// Carries a color change out, or takes it back. A memo that got another
    /// color in between keeps it.
    pub(super) fn apply_project_color(&mut self, change: &Recolor, forward: bool) -> bool {
        let p = change.project;
        let (from, to) = if forward {
            (change.was, change.now)
        } else {
            (change.now, change.was)
        };
        let gone = p >= self.data.projects.len() || self.extra.deleted_projects.contains(&p);
        if gone || self.catalog.view_read_only() || self.catalog.project_color(p) != from {
            return false;
        }
        self.catalog.set_project_color(p, to);
        if let Some(now) = change.now.map(style::rgb) {
            for &(id, was) in &change.memos {
                let (from, to) = if forward { (was, now) } else { (now, was) };
                self.give_color(id, from, to);
            }
        }
        let name = &self.data.projects[p];
        let n = change.memos.len();
        self.toast = match (forward, change.now.is_some()) {
            (false, _) => format!("‘{name}’ 색을 되돌렸어요"),
            (true, false) => format!("‘{name}’ 색을 없앴어요"),
            (true, true) if n == 0 => format!("‘{name}’ 색을 정했어요"),
            (true, true) => format!("‘{name}’ 메모 {n}개를 같은 색으로 바꿨어요"),
        };
        self.catalog_changed();
        true
    }

    /// The color of a memo that follows its project; one it got since stays.
    pub(super) fn give_color(&mut self, id: usize, from: Color32, to: Color32) {
        let same = |n: &Note| !n.purged && n.color == from;
        if !self.data.notes.get(id).is_some_and(same) {
            return;
        }
        self.data.notes[id].color = to;
        let new = self.catalog.new_colors.get_mut(&id);
        if let Some(new) = new.filter(|new| new.given == from) {
            new.given = to;
        }
    }

    /// `edit` with the colors new memos took from the project it just filed
    /// them in, to be taken back with it.
    pub(super) fn with_new_colors(&mut self, edit: Edit) -> Edit {
        let filed: Vec<usize> = match &edit {
            Edit::Project(changes) => changes.iter().map(|c| c.0).collect(),
            #[cfg(feature = "catalog-revamp")]
            Edit::Classify(changes) => changes.iter().map(|c| c.id).collect(),
            _ => return edit,
        };
        let mut colors = Vec::new();
        for id in filed {
            let was = self.data.notes[id].color;
            self.take_project_color(id);
            let now = self.data.notes[id].color;
            if was != now {
                colors.push((id, was, now));
            }
        }
        if colors.is_empty() {
            return edit;
        }
        Edit::Filed(Box::new(edit), colors)
    }

    /// Remembers the color a memo was just made with.
    pub(crate) fn note_new_color(&mut self, id: usize) {
        let made = self.data.notes[id].color;
        let color = NewColor { made, given: made };
        self.catalog.new_colors.insert(id, color);
    }

    /// A memo that is still new takes the color of the project it is in now,
    /// unless the user has given it one. An older memo keeps its own.
    pub(crate) fn take_project_color(&mut self, id: usize) {
        let Some(color) = self.catalog.new_colors.get_mut(&id) else {
            return;
        };
        let note = &self.data.notes[id];
        let age = Local::now().naive_local() - note.created;
        if note.color != color.given || age > chrono::Duration::hours(1) {
            self.catalog.new_colors.remove(&id);
            return;
        }
        let own = note.project.and_then(|p| {
            let colors = &self.catalog.styles.project_colors;
            colors.get(&p).map(|&c| style::rgb(style::paper(c)))
        });
        color.given = own.unwrap_or(color.made);
        if note.color != color.given {
            self.data.notes[id].color = color.given;
        }
    }

    /// Project `source` was merged into `target`, which keeps a color of its
    /// own.
    pub(crate) fn merge_project_color(&mut self, source: usize, target: usize) {
        if let Some(color) = self.catalog.project_color(source) {
            self.catalog.set_project_color(source, None);
            if self.catalog.project_color(target).is_none() {
                self.catalog.set_project_color(target, Some(color));
            }
        }
    }

    /// A project's own color, deep enough to be seen on `bg`.
    pub(crate) fn project_mark(&self, project: usize, bg: Color32) -> Option<Color32> {
        let own = self.catalog.project_color(project)?;
        Some(style::mark(style::rgb(own), bg))
    }

    /// The button with a project's color; it opens the colors to choose from.
    pub(crate) fn project_color_button(&mut self, ui: &mut egui::Ui, project: usize) {
        let color = self.catalog.project_color(project);
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(26.), Sense::click());
        let name = format!("‘{}’ 색", self.data.projects[project]);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
        let tone = ui::t(ui);
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 6., tone.hover);
        }
        match color {
            Some(c) => paint_dot(ui, rect.center(), 8., style::rgb(c), false),
            None => icons::paint_icon(ui.painter(), rect.shrink(5.), Icon::Palette, tone.faint),
        }
        let r = r
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("색 고르기");
        let popup = ui.make_persistent_id(("project_color", project));
        if r.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        let mut picked = None;
        crate::float::popup(ui, popup, &r, WIDTH, |ui| {
            picked = project_colors(ui, color);
            if picked.is_some() {
                ui.memory_mut(|m| m.close_popup());
            }
        });
        if let Some(color) = picked {
            self.color_project(project, color);
        }
    }
}

/// The colors a project can have: those of memos first, then more, and none.
/// Dark letters are read well on all of them. Returns what was picked.
pub(super) fn project_colors(ui: &mut egui::Ui, current: Option<Rgb>) -> Option<Option<Rgb>> {
    let memo = crate::PALETTE.map(|c| [c.r(), c.g(), c.b()]);
    let more = MORE.map(|k| style::paper(PALETTE[k]));
    let mut picked = None;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    for (caption, colors) in [("메모 색", &memo[..]), ("더 진한 색", &more[..])] {
        ui::caption(ui, caption);
        ui.add_space(3.);
        for row in colors.chunks(PER_ROW) {
            ui.horizontal(|ui| {
                for &color in row {
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(DOT), Sense::click());
                    let on = current == Some(color);
                    r.widget_info(|| {
                        let name = format!("색 {}", style::hex(color));
                        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name)
                    });
                    let large = r.hovered() || r.has_focus();
                    let size = if large { 9.5 } else { 8.5 };
                    paint_dot(ui, rect.center(), size, style::rgb(color), on);
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.clicked() {
                        picked = Some(Some(color));
                    }
                }
            });
        }
        ui.add_space(7.);
    }
    let none = icons::menu_item(ui, Icon::Circle, "없음", Some(current.is_none()));
    if none.on_hover_text("메모의 색은 그대로 둬요").clicked() {
        picked = Some(None);
    }
    picked
}

/// A dot of a color with an edge that shows light ones on light ground.
fn paint_dot(ui: &egui::Ui, at: egui::Pos2, r: f32, color: Color32, on: bool) {
    let p = ui.painter();
    p.circle_filled(at, r, color);
    let edge = if ui.visuals().dark_mode {
        Color32::from_white_alpha(50)
    } else {
        Color32::from_black_alpha(46)
    };
    p.circle_stroke(at, r, Stroke::new(1_f32, edge));
    if on {
        let tick = egui::Rect::from_center_size(at, Vec2::splat(r * 1.35));
        icons::paint_icon(p, tick, Icon::Check, crate::INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Camera;

    const RED: Rgb = [0xE5, 0x73, 0x73];
    const BLUE: Rgb = [0x72, 0xA7, 0xE8];

    /// 알파: memos 0, 1 (done) and 2 (in the trash); 베타: memo 3; 4 and 5
    /// in none.
    fn app() -> App {
        let mut a = App::sample(Local::now().date_naive());
        a.data.projects = vec!["알파".into(), "베타".into()];
        for (id, p) in [Some(0), Some(0), Some(0), Some(1), None, None]
            .into_iter()
            .enumerate()
        {
            a.data.notes[id].project = p;
            a.data.notes[id].color = crate::PALETTE[id];
        }
        a.data.notes[1].done = true;
        a.data.notes[2].deleted = true;
        a
    }

    fn colors(a: &App) -> Vec<Color32> {
        a.data.notes.iter().map(|n| n.color).collect()
    }

    /// Presses the button of the message now shown.
    fn take_back(a: &mut App) {
        #[cfg(feature = "catalog-revamp")]
        {
            assert_eq!(a.catalog_toast_button(), Some("되돌리기"));
            a.catalog_toast_press();
        }
        #[cfg(not(feature = "catalog-revamp"))]
        a.take_back_project_color();
    }

    #[test]
    fn a_project_color_goes_to_all_its_memos_and_is_taken_back_with_them() {
        let mut a = app();
        let before = colors(&a);
        a.color_project(0, Some(RED));
        assert_eq!(a.catalog.project_color(0), Some(RED));
        let red = style::rgb(RED);
        assert_eq!(colors(&a)[..3], [red; 3], "done and thrown away ones too");
        assert_eq!(colors(&a)[3..], before[3..], "nobody else's");
        // One colored since keeps its color, whatever becomes of the others.
        a.data.notes[1].color = Color32::WHITE;
        take_back(&mut a);
        assert_eq!(a.catalog.project_color(0), None);
        assert_eq!(
            colors(&a),
            [
                before[0],
                Color32::WHITE,
                before[2],
                before[3],
                before[4],
                before[5]
            ]
        );
        // None: only the project has none any more.
        a.color_project(0, Some(BLUE));
        a.data.notes[0].color = Color32::WHITE;
        let after = colors(&a);
        a.color_project(0, None);
        assert_eq!(a.catalog.project_color(0), None);
        assert_eq!(colors(&a), after);
        take_back(&mut a);
        assert_eq!(a.catalog.project_color(0), Some(BLUE));
        assert_eq!(colors(&a), after);
        // Chosen again: all of them once more.
        a.color_project(0, Some(BLUE));
        assert_eq!(a.data.notes[0].color, style::rgb(BLUE));
    }

    #[test]
    fn it_is_saved_in_both_builds_with_the_memos() {
        let mut a = app();
        a.color_project(1, Some(BLUE));
        let saved = a.snapshot(&std::env::temp_dir());
        let mut b = app();
        b.restore(&saved);
        assert_eq!(b.catalog.project_color(1), Some(BLUE));
        assert_eq!(b.data.notes[3].color, style::rgb(BLUE));
        assert_eq!(b.data.notes[0].color, crate::PALETTE[0]);
    }

    #[test]
    fn new_memos_start_in_the_color_of_their_project() {
        let mut a = app();
        a.color_project(0, Some(RED));
        let red = style::rgb(RED);
        // An old choice of the list's look no longer stands in the way.
        a.catalog.styles.views[PROJECT_TAB].project_color_new_memos = false;
        let id = a.new_memo_in(ProjectBranch::Project(0)).unwrap();
        assert_eq!(a.data.notes[id].color, red);
        // One from the relation board, or for a calendar day.
        let id = a.add_note(None);
        a.assign_project(id, Some(0));
        assert_eq!(a.data.notes[id].color, red);
        // A sticker filed while it is new: by its text, or in its menu.
        let id = a.new_sticker();
        let made = a.data.notes[id].color;
        a.data.notes[id].body = "#알파 장보기".into();
        a.consume_body_project(id);
        assert_eq!(a.data.notes[id].body, "장보기");
        assert_eq!(a.data.notes[id].color, red);
        // Out of it again, or into one without a color: as it was made.
        a.assign_project(id, Some(1));
        assert_eq!(a.data.notes[id].color, made);
        a.assign_project(id, Some(0));
        assert_eq!(a.data.notes[id].color, red);
        // Given a color by the user: that one stays.
        let id = a.new_sticker();
        a.data.notes[id].color = crate::PALETTE[4];
        a.assign_project(id, Some(0));
        assert_eq!(a.data.notes[id].color, crate::PALETTE[4]);
    }

    #[test]
    fn an_older_memo_moved_into_a_project_keeps_its_color() {
        let mut a = app();
        a.color_project(0, Some(RED));
        let own = a.data.notes[4].color;
        a.assign_project(4, Some(0));
        assert_eq!(a.data.notes[4].color, own);
        // Also one made in this session, but long ago.
        let id = a.new_sticker();
        let made = a.data.notes[id].color;
        a.data.notes[id].created -= chrono::Duration::hours(3);
        a.assign_project(id, Some(0));
        assert_eq!(a.data.notes[id].color, made);
    }

    #[test]
    fn dark_letters_are_read_on_every_color_offered() {
        let memo = crate::PALETTE.map(|c| [c.r(), c.g(), c.b()]);
        for c in memo.into_iter().chain(PALETTE).chain([[0; 3], [255, 0, 0]]) {
            let paper = style::rgb(style::paper(c));
            let contrast = style::contrast(crate::INK, paper);
            assert!(contrast >= style::MIN_CONTRAST, "{c:?}: {contrast}");
        }
        assert_eq!(style::paper(RED), RED, "one that is light enough stays");
        // The pale ones are still seen as a mark in the lists.
        for bg in [ui::light_tone(0).bg, ui::theme_tone(true, false).bg] {
            for c in memo {
                let mark = style::mark(style::rgb(c), bg);
                assert!(style::contrast(mark, bg) >= 1.4, "{c:?} on {bg:?}");
            }
        }
        // A dark one, by its number say, is lightened for the project too.
        let mut a = app();
        a.color_project(0, Some([20, 20, 60]));
        let color = a.catalog.project_color(0).unwrap();
        assert_eq!(a.data.notes[0].color, style::rgb(color));
        assert!(color[0] > 100);
    }

    #[test]
    fn hints_are_seen_on_a_memo_of_any_color_and_differ_from_its_text() {
        let mut a = app();
        for dark in [false, true] {
            a.dark = dark;
            let ctx = egui::Context::default();
            let _ = ctx.run(Default::default(), |ctx| {
                a.theme(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    for c in PALETTE.map(|c| style::rgb(style::paper(c))) {
                        crate::studio::paper_ink(ui, c);
                        let hint = ui.visuals().weak_text_color();
                        assert!(style::contrast(hint, c) >= 1.8, "{c:?} {dark}");
                        assert!(style::contrast(hint, crate::INK) >= 1.8, "{c:?} {dark}");
                    }
                });
            });
        }
    }

    #[test]
    fn merged_projects_keep_the_color_of_the_one_that_stays() {
        let mut a = app();
        a.color_project(0, Some(RED));
        a.rename_project(0, "베타");
        assert_eq!(a.catalog.project_color(1), Some(RED));
        assert_eq!(a.catalog.project_color(0), None);
    }

    /// The manager with its colors open, drawn as it is.
    fn manager(a: &mut App, cam: &mut Camera) {
        a.extra.project_manager = true;
        for _ in 0..3 {
            cam.frame(vec![], |ctx| {
                a.theme(ctx);
                a.extra_windows(ctx);
            });
        }
    }

    /// What `draw` shows, by name, with a place to click it.
    fn named(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        draw: impl FnMut(&mut egui::Ui),
    ) -> Vec<(String, egui::Pos2)> {
        let mut draw = draw;
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(ui));
        });
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let named = nodes.into_iter().filter_map(|(_, n)| {
            let b = n.bounds()?;
            let at = egui::pos2(b.x0 as f32 + 9., b.y0 as f32 + 9.);
            Some((n.label()?.to_string(), at))
        });
        named.collect()
    }

    fn at(seen: &[(String, egui::Pos2)], name: &str) -> egui::Pos2 {
        let found = seen.iter().find(|(l, _)| l == name);
        found.unwrap_or_else(|| panic!("no {name}: {seen:?}")).1
    }

    #[test]
    fn a_projects_button_opens_the_colors_and_one_click_picks() {
        let mut a = app();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut popup = egui::Id::NULL;
        let mut buttons = |events| {
            named(&ctx, events, |ui| {
                a.project_color_button(ui, 0);
                a.project_color_button(ui, 1);
                popup = ui.make_persistent_id(("project_color", 1));
            })
        };
        buttons(vec![]);
        let seen = buttons(vec![]);
        for events in Camera::click(at(&seen, "‘베타’ 색")) {
            buttons(events);
        }
        assert!(crate::float::is_open(&ctx, popup));

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        for (name, expected) in [("색 #E57373", Some(RED)), ("없음", None)] {
            let mut picked = None;
            let mut colors = |events| {
                named(&ctx, events, |ui| {
                    picked = picked.or(project_colors(ui, Some(BLUE)));
                })
            };
            colors(vec![]);
            let seen = colors(vec![]);
            for events in Camera::click(at(&seen, name)) {
                colors(events);
            }
            assert_eq!(picked, Some(expected), "{name}");
        }
    }

    /// Empty memos and full ones on the deepest colors, where hints and
    /// tools are the hardest to see.
    #[test]
    #[ignore]
    fn memo_color_pictures() {
        for dark in [false, true] {
            let mut a = app();
            a.start_fresh();
            a.dark = dark;
            for (k, c) in [0, 11, 12, 23, 18].into_iter().enumerate() {
                let i = a.new_sticker();
                a.data.notes[i].color = style::rgb(style::paper(PALETTE[c]));
                if k % 2 == 0 {
                    a.data.notes[i].title = format!("제목 {k}");
                    a.data.notes[i].body = "[x] 끝난 일\n본문 https://example.com\n".into();
                }
                let mut cam = Camera::new(egui::vec2(560., 420.));
                for _ in 0..4 {
                    cam.frame(vec![], |ctx| {
                        a.theme(ctx);
                        egui::CentralPanel::default().show(ctx, |ui| a.inline_note(ui, i));
                        a.detached_note(ctx);
                    });
                }
                let name = format!("memo_color_{k}{}", if dark { "_dark" } else { "" });
                cam.save("", &name);
                let windows = cam.windows();
                let sticker = windows.iter().find(|w| !w.is_empty()).unwrap();
                cam.save(sticker, &name.replace("color", "sticker"));
            }
        }
    }

    #[test]
    #[ignore]
    fn color_pictures() {
        for dark in [false, true] {
            let mut a = app();
            a.start_fresh();
            a.dark = dark;
            a.data.projects = ["신제품 출시", "홈페이지 개편", "채용", "개인"]
                .map(String::from)
                .into();
            a.data.notes[1].deleted = false;
            a.data.notes[2].deleted = false;
            for (id, (title, p)) in [
                ("포장 디자인", Some(0)),
                ("출시 일정", Some(0)),
                ("시안 검토", Some(1)),
                ("면접 질문 모음", Some(2)),
                ("장보기", Some(3)),
                ("점심 메뉴", None),
            ]
            .into_iter()
            .enumerate()
            {
                let n = &mut a.data.notes[id];
                (n.title, n.project, n.deleted) = (title.into(), p, false);
                (n.done, n.wiki, n.purged) = (false, false, false);
            }
            a.color_project(0, Some([255, 240, 166]));
            a.color_project(1, Some([203, 226, 250]));
            a.color_project(2, Some([0x6C, 0x8E, 0xE4]));
            let name = |s: &str| format!("color_{s}{}", if dark { "_dark" } else { "" });
            let mut cam = Camera::new(egui::vec2(1240., 760.));
            manager(&mut a, &mut cam);
            cam.save("프로젝트 관리", &name("manager"));
            a.extra.project_manager = false;
            // The popup alone: it is a window of its own.
            let mut small = Camera::new(egui::vec2(WIDTH + 16., 236.));
            for _ in 0..2 {
                small.frame(vec![], |ctx| {
                    a.theme(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        project_colors(ui, Some(style::paper(PALETTE[11])));
                    });
                });
            }
            small.save("", &name("popup"));
            a.page = 4;
            a.catalog.tab = PROJECT_TAB;
            a.catalog.project_expanded = (0..4).map(ProjectBranch::Project).collect();
            a.catalog.selected = Some(2);
            for cards in [false, true] {
                #[cfg(feature = "catalog-revamp")]
                if cards {
                    a.catalog.nav.views[PROJECT_TAB].layout = super::super::nav::LAYOUT_CARDS;
                }
                for _ in 0..4 {
                    cam.frame(vec![], |ctx| {
                        a.theme(ctx);
                        a.main_ui(ctx);
                    });
                }
                cam.save("", &name(if cards { "cards" } else { "list" }));
            }
            #[cfg(feature = "catalog-revamp")]
            {
                a.catalog.project_branch = Some(ProjectBranch::Project(2));
                a.revamp_open_style_dialog();
                for _ in 0..4 {
                    cam.frame(vec![], |ctx| {
                        a.theme(ctx);
                        a.main_ui(ctx);
                    });
                }
                cam.save("프로젝트 색상 및 스타일", &name("dialog"));
            }
        }
    }
}
