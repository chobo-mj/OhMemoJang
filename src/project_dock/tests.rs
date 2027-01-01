use super::notebook::{day_text, panes, reveal};
use super::*;
use crate::catalog::ProjectFolder;
use crate::desktop::Unlocked;
use chrono::{Days, NaiveDate};

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

/// Memo 0 is in project 1, which is in the notebook; memo 1 in project 0,
/// which is not.
fn app() -> App {
    let mut a = App::sample(day(5));
    for n in a.data.notes.iter_mut() {
        n.project = None;
    }
    a.data.notes[0].project = Some(1);
    a.data.notes[1].project = Some(0);
    a.data.notes[0].done = false;
    a.data.notes[1].done = false;
    a.choose_dock_project(1, true);
    a
}

fn draw(a: &mut App, ctx: &egui::Context, size: Vec2, events: Vec<egui::Event>) -> Vec<Drawn> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| {
        a.theme(ctx);
        egui::CentralPanel::default().show(ctx, |ui| a.dock_contents(ui));
    });
    let mut texts = vec![];
    for s in &out.shapes {
        if let egui::Shape::Text(t) = &s.shape {
            texts.push(Drawn {
                text: t.galley.job.text.clone(),
                rect: t.visual_bounding_rect(),
                clip: s.clip_rect,
            });
        }
    }
    texts
}
struct Drawn {
    text: String,
    rect: Rect,
    clip: Rect,
}
fn find<'a>(texts: &'a [Drawn], what: &str) -> Option<&'a Drawn> {
    texts.iter().find(|t| t.text.contains(what))
}
fn click(at: Pos2) -> [Vec<egui::Event>; 2] {
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    [
        vec![egui::Event::PointerMoved(at), press(true)],
        vec![press(false)],
    ]
}

#[test]
fn what_was_saved_without_it_and_by_the_older_build_is_read() {
    let old: crate::storage::SettingsRec = serde_json::from_str("{}").unwrap();
    assert_eq!(old.project_dock, Preferences::default());
    let saved: crate::storage::SettingsRec = serde_json::from_str(
        r#"{"project_dock":{"open":true,"inline_edit":false,"pinned":true,"projects":[1],
            "expanded":[{"Project":1},{"Folder":0}],"show_completed":true,
            "place":[-400.0,50.0,370.0,630.0]}}"#,
    )
    .unwrap();
    let mut a = app();
    a.project_dock.restore(saved.project_dock);
    let p = &a.project_dock.prefs;
    assert!(p.open && p.pinned && p.show_completed && !p.inline_edit);
    assert_eq!(p.projects, BTreeSet::from([1]));
    assert!(p.expanded.contains(&ProjectBranch::Folder(0)));
    // Points of the main monitor became pixels; its size stays in points.
    let scale = crate::studio::edge::main_scale();
    assert_eq!(p.at, Some([-400. * scale, 50. * scale, 370., 630.]));
    assert_eq!(p.place, None);
}

#[test]
fn it_comes_back_as_it_was_left() {
    let mut a = app();
    a.open_project_dock();
    a.project_dock.prefs.pinned = true;
    a.project_dock.prefs.at = Some([-400., 50., 370., 630.]);
    a.project_dock.prefs.split = [0.5, 0.7];
    a.select_dock_note(0);
    let kept = a.project_dock.prefs.clone();
    let snapshot = a.snapshot(&std::env::temp_dir());
    let mut b = App::sample(day(5));
    b.restore(&snapshot);
    assert_eq!(b.project_dock.prefs, kept);
    assert_eq!(b.project_dock.selected, None);
    // A place that is no number is none.
    b.project_dock.restore(Preferences {
        at: Some([f32::NAN, 0., 300., 300.]),
        ..kept
    });
    assert_eq!(b.project_dock.prefs.at, None);
}

#[test]
fn one_choice_controls_listing_and_hiding() {
    let mut a = app();
    a.select_dock_note(0);
    assert_eq!(a.project_dock.selected, Some(0));
    assert!(a.studio.windows.is_empty());
    a.choose_dock_project(1, false);
    assert!(a.project_dock.selected.is_none());
    assert!(!a.in_project_dock(1));
    assert_eq!(a.data.notes[0].project, Some(1), "only the view changes");
    a.select_dock_note(0);
    assert!(a.project_dock.selected.is_none());
}

#[test]
fn a_project_merged_into_another_keeps_its_place() {
    let mut a = app();
    let name = a.data.projects[0].clone();
    a.rename_project(1, &name);
    assert!(a.in_project_dock(0) && !a.in_project_dock(1));
    assert!(a.dock_note_available(0), "its memos are still there");
    // One that was not there does not bring the other in.
    let mut a = app();
    a.data.projects.push("셋째".into());
    a.rename_project(0, "셋째");
    assert!(!a.in_project_dock(2) && a.in_project_dock(1));
}

#[test]
fn a_sticker_comes_out_once_and_a_locked_memo_asks_first() {
    let mut a = app();
    a.project_dock.prefs.inline_edit = false;
    a.select_dock_note(0);
    a.select_dock_note(0);
    assert!(a.project_dock.selected.is_none());
    assert!(a.studio.windows[&0].open);
    assert_eq!(a.studio.windows.len(), 1);
    a.studio.windows.clear();
    a.data.notes[0].locked = true;
    a.select_dock_note(0);
    assert_eq!(
        a.desktop.lock_target,
        Some((0, false, Unlocked::Sticker)),
        "it comes out once the password was right"
    );
    assert!(a.studio.windows.is_empty());
    // Written in right there, it opens right there.
    a.desktop.lock_target = None;
    a.project_dock.prefs.inline_edit = true;
    a.select_dock_note(0);
    assert_eq!(a.desktop.lock_target, Some((0, false, Unlocked::Here)));
    assert_eq!(a.project_dock.selected, Some(0));
    // Taken out as a sticker, it is no longer open there as well.
    a.data.notes[0].locked = false;
    a.take_out_dock_note(0);
    assert_eq!(a.project_dock.selected, None);
    assert!(a.studio.windows[&0].open);
}

#[test]
fn the_open_memo_is_let_go_when_it_no_longer_belongs_there() {
    let mut a = app();
    a.select_dock_note(0);
    a.data.notes[0].project = Some(0);
    a.reconcile_dock_editor();
    assert!(a.project_dock.selected.is_none());
    a.data.notes[0].project = Some(1);
    a.data.notes[0].locked = true;
    a.desktop.hide_locked = true;
    assert!(!a.dock_note_available(0));
    a.desktop.hide_locked = false;
    assert!(a.dock_note_available(0));
    a.extra.hidden_projects.insert(1);
    assert!(!a.dock_note_available(0));
    a.extra.hidden_projects.clear();
    a.data.notes[0].deleted = true;
    assert!(!a.dock_note_available(0));
    a.data.notes[0].deleted = false;
    a.data.notes[0].purged = true;
    assert!(!a.dock_note_available(0));
    // Done, it stays only while done ones are shown.
    let mut a = app();
    a.select_dock_note(0);
    a.data.notes[0].done = true;
    a.project_dock.prefs.show_completed = true;
    a.reconcile_dock_editor();
    assert_eq!(a.project_dock.selected, Some(0));
    a.project_dock.prefs.show_completed = false;
    a.reconcile_dock_editor();
    assert_eq!(a.project_dock.selected, None);
}

#[test]
fn only_the_chosen_projects_are_listed_what_is_due_first() {
    let mut a = app();
    a.catalog.project_folders = vec![ProjectFolder {
        project: 1,
        parent: None,
        title: "폴더".into(),
        deleted: false,
    }];
    a.catalog.project_assignments.insert(0, 0);
    let rows = |a: &mut App| -> Vec<TreeRow> {
        crate::lists::CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        a.dock_rows(day(5)).to_vec()
    };
    a.project_dock
        .prefs
        .expanded
        .insert(ProjectBranch::Folder(0));
    assert!(matches!(
        rows(&mut a)[..],
        [
            TreeRow::Branch(ProjectBranch::Project(1), 0, (0, 1)),
            TreeRow::Branch(ProjectBranch::Folder(0), 1, _),
            TreeRow::Memo(0, 2)
        ]
    ));
    a.data.notes[0].done = true;
    assert_eq!(rows(&mut a).len(), 2, "a done memo is left out");
    a.project_dock.prefs.show_completed = true;
    assert_eq!(rows(&mut a).len(), 3);
    a.data.notes[0].locked = true;
    a.desktop.hide_locked = true;
    assert_eq!(rows(&mut a).len(), 2, "and so is a locked one");
    // Order: the days they are due, then those without one, the new before
    // the old, and what is done at the end.
    let mut a = app();
    for (i, d) in [(1, Some(9)), (2, None), (3, Some(6)), (4, None)] {
        a.data.notes[i].project = Some(1);
        a.data.notes[i].clear_schedule();
        a.data.notes[i].date = d.map(day);
        a.data.notes[i].done = false;
    }
    a.data.notes[0].clear_schedule();
    a.data.notes[0].done = true;
    a.project_dock.prefs.show_completed = true;
    let order: Vec<usize> = rows(&mut a)
        .iter()
        .filter_map(|r| match r {
            TreeRow::Memo(id, _) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(order, [3, 1, 4, 2, 0]);
}

#[test]
fn every_state_fits_the_least_size_in_light_and_dark() {
    for dark in [false, true] {
        for size in [Vec2::new(320., 354.), Vec2::new(900., 560.)] {
            let mut a = app();
            a.dark = dark;
            a.data.projects[1] = "아주 긴 프로젝트 이름이라서 좁은 창에서는 잘려야 해요".into();
            a.data.notes[0].title =
                "이 메모의 제목도 아주 길어서 한 줄에 다 들어가지 않아요".into();
            a.data.notes[0].date = Some(day(5));
            let ctx = egui::Context::default();
            for case in 0..5 {
                match case {
                    0 => a.choose_dock_project(1, false),
                    1 => a.put_in_project_dock(1, true),
                    2 => a.select_dock_note(0),
                    3 => a.data.notes[0].locked = true,
                    _ => a.project_dock.selected = None,
                }
                let _ = draw(&mut a, &ctx, size, vec![]);
                let texts = draw(&mut a, &ctx, size, vec![]);
                assert!(!texts.is_empty());
                for t in &texts {
                    let seen = t.rect.intersect(t.clip);
                    assert!(
                        !seen.is_positive()
                            || t.rect.right() <= size.x + 1.
                            || t.clip.right() <= size.x,
                        "{:?} reaches out of the window",
                        t.text
                    );
                }
                let body = find(&texts, &a.data.notes[0].body);
                assert_eq!(
                    body.is_some(),
                    case == 2,
                    "case {case}: the text of the memo"
                );
                if case == 0 {
                    assert!(find(&texts, "펼쳐둘까요").is_some());
                }
            }
        }
    }
}

#[test]
fn typing_there_changes_the_memo_itself_and_is_saved() {
    let mut a = app();
    a.data.notes[0].body = "Quarterly draft".into();
    a.select_dock_note(0);
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 660.);
    let _ = draw(&mut a, &ctx, size, vec![]);
    let texts = draw(&mut a, &ctx, size, vec![]);
    let at = find(&texts, "Quarterly draft").expect("the text is there");
    let at = at.rect.min + Vec2::new(5., 6.);
    for events in click(at) {
        let _ = draw(&mut a, &ctx, size, events);
    }
    let _ = draw(&mut a, &ctx, size, vec![egui::Event::Text("수정".into())]);
    assert!(a.data.notes[0].body.contains("수정"));
    let snapshot = a.snapshot(&std::env::temp_dir());
    let mut restored = app();
    restored.restore(&snapshot);
    assert_eq!(restored.data.notes[0].body, a.data.notes[0].body);
    assert_eq!(
        restored.project_dock.prefs.projects,
        a.project_dock.prefs.projects
    );
    assert!(restored.studio.windows.is_empty());
}

/// The text has what it has in a sticker: its menu, the find bar and Escape.
/// Below it there are the tabs, and no tools for letters.
#[test]
fn the_text_is_that_of_a_sticker_without_the_row_of_tools() {
    let mut a = app();
    a.data.notes[0].body = "Quarterly draft".into();
    a.select_dock_note(0);
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 660.);
    let _ = draw(&mut a, &ctx, size, vec![]);
    let texts = draw(&mut a, &ctx, size, vec![]);
    assert!(find(&texts, "본문").is_some(), "its tabs");
    assert!(!texts.iter().any(|t| t.text == "10"), "the size of letters");
    let at = find(&texts, "Quarterly draft").unwrap().rect.min + Vec2::new(5., 6.);
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Default::default(),
    };
    for events in [
        vec![egui::Event::PointerMoved(at), press(true)],
        vec![press(false)],
    ] {
        let _ = draw(&mut a, &ctx, size, events);
    }
    let _ = draw(&mut a, &ctx, size, vec![]);
    let menu = draw(&mut a, &ctx, size, vec![]);
    for entry in ["글꼴…", "일정 설정…", "알람 설정…", "스티커로 꺼내기"] {
        assert!(find(&menu, entry).is_some(), "{entry}");
    }
    for entry in ["투명도", "스티커 정렬"] {
        assert!(find(&menu, entry).is_none(), "{entry} is about a sticker");
    }
    // What was chosen there: the menu is a window of its own.
    let chosen = egui::Id::new(crate::composer::HOST_ACTION);
    let take_out = crate::composer::HostAction::TakeOut;
    ctx.data_mut(|d| d.insert_temp(chosen, take_out));
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert!(a.studio.windows.get(&0).is_some_and(|w| w.open));
    assert_eq!(a.project_dock.selected, None);

    // The find bar opens over the text, and Escape closes it.
    a.select_dock_note(0);
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let ctx = egui::Context::default();
    let _ = draw(&mut a, &ctx, size, vec![]);
    let search = vec![key(egui::Key::F, egui::Modifiers::CTRL)];
    let _ = draw(&mut a, &ctx, size, search);
    assert!(a.project_dock.find.is_some());
    let texts = draw(&mut a, &ctx, size, vec![]);
    let (bar, text) = (find(&texts, "찾을 말"), find(&texts, "Quarterly draft"));
    assert!(bar.unwrap().rect.bottom() < text.unwrap().rect.top());
    let escape = vec![key(egui::Key::Escape, egui::Modifiers::NONE)];
    let _ = draw(&mut a, &ctx, size, escape);
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert!(a.project_dock.find.is_none());
    assert_eq!(a.project_dock.selected, Some(0), "the memo stays");
}

#[test]
fn blank_and_project_right_clicks_open_their_menus() {
    for blank in [true, false] {
        let mut a = app();
        let ctx = egui::Context::default();
        let size = Vec2::new(390., 560.);
        draw(&mut a, &ctx, size, vec![]);
        let text = draw(&mut a, &ctx, size, vec![]);
        assert!(find(&text, "[0/1]").is_some());
        #[cfg(feature = "catalog-revamp")]
        assert!(find(&text, "[진행중]").is_some());
        let at = if blank {
            Pos2::new(120., 420.)
        } else {
            find(&text, &a.data.projects[1]).unwrap().rect.center()
        };
        for mut events in click(at) {
            for e in &mut events {
                if let egui::Event::PointerButton { button, .. } = e {
                    *button = egui::PointerButton::Secondary;
                }
            }
            draw(&mut a, &ctx, size, events);
        }
        assert!(
            crate::float::right_click_claimed(&ctx) || crate::float::was_open_in(&ctx),
            "blank={blank}"
        );
    }
}
#[test]
fn a_row_opens_its_memo_and_its_check_completes_it() {
    let mut a = app();
    a.data.notes[0].clear_schedule();
    let title = a.data.notes[0].title.clone();
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 560.);
    let _ = draw(&mut a, &ctx, size, vec![]);
    let texts = draw(&mut a, &ctx, size, vec![]);
    let at = find(&texts, &title).unwrap().rect.left_center();
    for events in click(at + Vec2::new(8., 0.)) {
        let _ = draw(&mut a, &ctx, size, events);
    }
    assert_eq!(a.project_dock.selected, Some(0));
    assert!(!a.data.notes[0].done);
    // The check is left of the title.
    a.project_dock.selected = None;
    for events in click(at - Vec2::new(16., 0.)) {
        let _ = draw(&mut a, &ctx, size, events);
    }
    assert!(a.data.notes[0].done);
    assert_eq!(a.project_dock.selected, None);
}

#[test]
fn several_projects_can_be_ticked_before_it_unfolds() {
    let mut a = app();
    a.choose_dock_project(1, false);
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 560.);
    let tap = |a: &mut App, what: &str| {
        let _ = draw(a, &ctx, size, vec![]);
        let texts = draw(a, &ctx, size, vec![]);
        let at = find(&texts, what).unwrap().rect.center();
        for events in click(at) {
            let _ = draw(a, &ctx, size, events);
        }
    };
    // The button does nothing while there is no tick.
    tap(&mut a, "펼치기");
    assert!(a.project_dock.choosing);
    let names = [a.data.projects[0].clone(), a.data.projects[1].clone()];
    for name in &names {
        tap(&mut a, name);
        assert!(a.project_dock.choosing, "there may be more of them");
    }
    assert!(a.in_project_dock(0) && a.in_project_dock(1));
    tap(&mut a, &names[0]);
    assert!(!a.in_project_dock(0), "and one can be taken back");
    tap(&mut a, "펼치기");
    assert!(!a.project_dock.choosing);
    let texts = draw(&mut a, &ctx, size, vec![]);
    assert!(find(&texts, &a.data.notes[0].title).is_some());
}

#[test]
fn another_memo_takes_the_place_of_the_open_one_in_the_same_frame() {
    let mut a = app();
    a.data.notes[1].project = Some(1);
    for (i, body) in [(0, "첫째 글"), (1, "둘째 글")] {
        a.data.notes[i].clear_schedule();
        a.data.notes[i].body = body.into();
    }
    a.select_dock_note(0);
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 560.);
    let _ = draw(&mut a, &ctx, size, vec![]);
    let texts = draw(&mut a, &ctx, size, vec![]);
    assert!(find(&texts, "첫째 글").is_some());
    let title = a.data.notes[1].title.clone();
    let at = find(&texts, &title).unwrap().rect.center();
    for events in click(at) {
        // Never a frame without a memo: that would be a blink.
        let texts = draw(&mut a, &ctx, size, events);
        assert!(find(&texts, "첫째 글").is_some() != find(&texts, "둘째 글").is_some());
    }
    assert_eq!(a.project_dock.selected, Some(1));
}

/// A click opens the memo below the list, maybe right over the row that was
/// clicked: the second click of a double click still means that row.
#[test]
fn a_double_click_takes_out_a_row_the_open_memo_covers() {
    let mut a = app();
    for i in 0..14 {
        let id = a.new_memo_in(ProjectBranch::Project(1)).unwrap();
        a.data.notes[id].title = format!("줄 {i}");
    }
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 560.);
    let mut time = 0.;
    let mut frame = |a: &mut App, events: Vec<egui::Event>, later: f64| {
        time += later;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            a.theme(ctx);
            egui::CentralPanel::default().show(ctx, |ui| a.dock_contents(ui));
        });
    };
    frame(&mut a, vec![], 0.);
    frame(&mut a, vec![], 0.1);
    // Low in the list, where the memo will be.
    let at = Pos2::new(150., 430.);
    for events in click(at) {
        frame(&mut a, events, 0.02);
    }
    let id = a.project_dock.selected.expect("one click opens it there");
    frame(&mut a, vec![], 0.02);
    let before = a.data.notes[id].clone();
    for events in click(at) {
        frame(&mut a, events, 0.02);
    }
    assert!(a.studio.windows[&id].open, "the second takes it out");
    assert_eq!(a.project_dock.selected, None);
    assert_eq!(a.data.notes[id].title, before.title);
    // Later on a click there is one on the memo.
    a.studio.windows.clear();
    a.select_dock_note(id);
    for _ in 0..3 {
        frame(&mut a, vec![], 0.3);
    }
    for events in click(at) {
        frame(&mut a, events, 0.02);
    }
    assert_eq!(a.project_dock.selected, Some(id));
    assert!(a.studio.windows.is_empty());
}

#[test]
fn a_memo_filed_by_its_first_word_stays_open() {
    let mut a = app();
    a.new_dock_memo(ProjectBranch::Project(1));
    let id = a.data.notes.len() - 1;
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 560.);
    let _ = draw(&mut a, &ctx, size, vec![]);
    a.data.notes[id].body = "#여행 짐".into();
    let _ = draw(&mut a, &ctx, size, vec![]);
    let _ = draw(&mut a, &ctx, size, vec![]);
    let p = a.data.notes[id].project.unwrap();
    assert_eq!(a.data.projects[p], "여행");
    assert_eq!(a.data.notes[id].body, "짐");
    assert_eq!(a.project_dock.selected, Some(id), "writing goes on");
    assert!(a.in_project_dock(p), "and it is seen where it went");
}

#[test]
fn closing_it_drops_the_question_it_asked() {
    let mut a = app();
    a.extra.completion_scope = Some((0, day(5), true));
    a.extra.scope_owner = window::viewport();
    a.close_project_dock();
    assert!(a.extra.completion_scope.is_none());
    // The question of another window stays.
    a.extra.completion_scope = Some((0, day(5), true));
    a.extra.scope_owner = crate::main_viewport();
    a.close_project_dock();
    assert!(a.extra.completion_scope.is_some());
}

#[test]
fn a_new_memo_with_an_alarm_is_not_blank() {
    let mut a = app();
    a.project_dock.prefs.open = true;
    let now = day(5).and_hms_opt(9, 0, 0).unwrap();
    type Make = fn(&mut App, usize, chrono::NaiveDateTime);
    let made: [Make; 4] = [
        |a, id, now| a.data.notes[id].reminder = Some(now),
        |a, id, _| a.data.notes[id].wiki_comments = vec!["말".into()],
        |a, id, _| a.data.notes[id].parents = vec![0],
        |a, id, _| a.data.notes[0].parents = vec![id],
    ];
    for make in made {
        a.new_dock_memo(ProjectBranch::Project(1));
        let id = a.data.notes.len() - 1;
        make(&mut a, id, now);
        a.open_in_dock(None);
        a.drop_blank_drafts();
        assert!(!a.data.notes[id].purged);
        assert!(a.drafts.is_empty(), "nor is it looked at again");
    }
}

#[test]
fn a_new_memo_goes_into_the_project_and_away_again_if_left_blank() {
    let mut a = app();
    let before = a.data.notes.len();
    a.new_dock_memo(ProjectBranch::Project(1));
    let id = a.data.notes.len() - 1;
    assert_eq!((id, a.project_dock.selected), (before, Some(before)));
    assert_eq!(a.data.notes[id].project, Some(1));
    assert!(a.project_dock.write_title);
    assert!(a.studio.windows.is_empty(), "no window opens");
    a.project_dock.prefs.open = true;
    a.drop_blank_drafts();
    assert!(!a.data.notes[id].purged, "it is still open");
    a.project_dock.selected = None;
    a.drop_blank_drafts();
    assert!(a.data.notes[id].purged);
    // With a title it stays.
    a.new_dock_memo(ProjectBranch::Project(1));
    let id = a.data.notes.len() - 1;
    a.data.notes[id].title = "회의".into();
    a.project_dock.selected = None;
    a.drop_blank_drafts();
    assert!(!a.data.notes[id].purged);
    // Quitting closes a blank one as well.
    a.new_dock_memo(ProjectBranch::Project(1));
    let id = a.data.notes.len() - 1;
    a.close_blank_drafts();
    assert!(a.data.notes[id].purged && a.project_dock.selected.is_none());
    // Not into a project that is hidden.
    a.extra.hidden_projects.insert(1);
    let count = a.data.notes.len();
    a.new_dock_memo(ProjectBranch::Project(1));
    assert_eq!(a.data.notes.len(), count);
}

#[test]
fn the_first_line_becomes_the_title_unless_it_was_emptied_by_hand() {
    let mut a = app();
    a.new_dock_memo(ProjectBranch::Project(1));
    let id = a.data.notes.len() - 1;
    a.data.notes[id].body = "- 우유 사기".into();
    a.select_dock_note(0);
    assert_eq!(a.data.notes[id].title, "우유 사기");
    assert_eq!(a.data.notes[id].body, "- 우유 사기", "the line stays");
    // While it is written: with the second line, or in another window.
    let ctx = egui::Context::default();
    let size = Vec2::new(390., 560.);
    a.data.notes[id].title.clear();
    a.select_dock_note(id);
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert_eq!(a.data.notes[id].title, "");
    a.data.notes[id].body.push('\n');
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert_eq!(a.data.notes[id].title, "우유 사기");
    // In another window: when this one is left, not while the other is
    // written in.
    a.data.notes[id].title.clear();
    a.data.notes[id].body = "빵".into();
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert_eq!(a.data.notes[id].title, "");
    let _ = draw(&mut a, &ctx, size, vec![egui::Event::WindowFocused(false)]);
    assert_eq!(a.data.notes[id].title, "빵");
    // Emptied by hand it stays empty.
    a.data.notes[id].body = "빵\n우유".into();
    a.data.notes[id].title.clear();
    a.title_edited(id);
    let _ = draw(&mut a, &ctx, size, vec![]);
    a.select_dock_note(0);
    assert_eq!(a.data.notes[id].title, "");
    a.select_dock_note(id);
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert_eq!(a.data.notes[id].title, "", "also when it is opened again");
    // Nor does a memo with a password: that line would stand in every list.
    a.data.notes[id].title = "빵".into();
    a.title_edited(id);
    a.data.notes[id].title.clear();
    a.desktop.passwords.insert(id, "…".into());
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert_eq!(a.data.notes[id].title, "");
    a.desktop.passwords.clear();
    a.desktop.lock_target = Some((id, true, Unlocked::Here));
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert_eq!(
        a.data.notes[id].title, "",
        "while its password is asked for"
    );
    a.desktop.lock_target = None;
    let _ = draw(&mut a, &ctx, size, vec![]);
    assert_eq!(a.data.notes[id].title, "빵");
}

#[test]
fn opening_it_brings_it_to_the_front_and_adding_to_it_does_not_unpin_it() {
    let mut a = app();
    a.project_dock.prefs.open = true;
    a.project_dock.prefs.pinned = true;
    a.put_in_project_dock(0, true);
    assert!(a.in_project_dock(0) && a.project_dock.prefs.pinned);
    assert!(!a.toast.is_empty(), "it is told where it went");
    a.put_in_project_dock(0, false);
    assert!(!a.in_project_dock(0) && !a.project_dock.focus);
    a.open_project_dock();
    assert!(!a.project_dock.prefs.pinned && a.project_dock.focus);
}

#[test]
fn list_and_memo_share_the_window() {
    for (size, beside) in [
        (Vec2::new(320., 340.), false),
        (Vec2::new(390., 550.), false),
        (Vec2::new(600., 340.), true),
        (Vec2::new(1400., 900.), true),
    ] {
        let full = Rect::from_min_size(Pos2::new(12., 46.), size);
        for share in [0., 0.1, 0.5, 0.6, 0.9, 1.] {
            let (list, border, memo) = panes(full, beside, share);
            assert!(full.contains_rect(list) && full.contains_rect(memo));
            assert!(!list.intersects(memo));
            let (a, b, c) = if beside {
                (list.width(), border.width(), memo.width())
            } else {
                (list.height(), border.height(), memo.height())
            };
            assert!(a >= 90. && c >= 190., "{size:?} {share}: {a} {c}");
            let whole = if beside { size.x } else { size.y };
            assert!((a + b + c - whole).abs() < 0.01);
        }
    }
}

#[test]
fn an_open_memo_scrolls_its_row_into_sight() {
    // Rows of 30 with 2 between them, 100 high, from the top.
    assert_eq!(reveal(0, 0., 100.), None);
    assert_eq!(reveal(2, 0., 100.), None);
    assert_eq!(reveal(3, 0., 100.), Some(26.));
    assert_eq!(reveal(1, 200., 100.), Some(32.));
}

#[test]
fn days_are_written_short() {
    let today = day(30);
    let in_days = |n: u64| day_text(today + Days::new(n), today);
    assert_eq!(in_days(0), "오늘");
    assert_eq!(in_days(1), "내일");
    assert_eq!(in_days(2), "1/1");
    assert_eq!(in_days(400), "2028/2/3");
    assert_eq!(day_text(day(29), today), "어제");
    assert_eq!(day_text(day(4), today), "12/4");
}

#[cfg(feature = "catalog-revamp")]
#[test]
fn finished_projects_are_hidden_until_requested_without_removing_them() {
    let mut a = app();
    let ctx = egui::Context::default();
    let size = Vec2::new(380., 540.);
    a.mark_project_done_for_test(1);
    let texts = draw(&mut a, &ctx, size, vec![]);
    assert!(find(&texts, &a.data.projects[1]).is_none());
    assert!(a.in_project_dock(1));
    let at = find(&texts, "완료 프로젝트 보기").unwrap().rect.center();
    for events in click(at) {
        draw(&mut a, &ctx, size, events);
    }
    let texts = draw(&mut a, &ctx, size, vec![]);
    assert!(find(&texts, "[완료]").is_some());
    assert!(find(&texts, &a.data.projects[1]).is_some());
    assert!(!a.data.notes[0].done);
}
