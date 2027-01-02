use super::*;
use crate::composer::{Document, Format, Picture, Span, Table};

fn setup() -> (App, usize, usize) {
    let mut a = App::sample(Local::now().date_naive());
    let src = a.new_sticker();
    let dst = a.new_sticker();
    let n = &mut a.data.notes[src];
    n.title = "목록 👍🏽".into();
    n.body = "첫줄".into();
    n.project = Some(1);
    n.folder = Some(2);
    n.reminder = Some(Local::now().naive_local());
    n.document.add_tab();
    n.document.tabs[1].body = "둘째".into();
    n.document.tabs[1].title = "계획".into();
    let n = &mut a.data.notes[dst];
    n.title = "받는 메모".into();
    n.body = "기존".into();
    n.project = Some(0);
    (a, src, dst)
}

#[test]
fn reorder_both_directions_and_persist_first_body() {
    let (mut a, i, _) = setup();
    let id = a.data.notes[i].document.tabs[1].id;
    let before = Slot { note: i, index: 0 };
    assert!(a.move_tabs(i, Some(id), before, 1.));
    let rec = crate::storage::note_record(&a.data.notes[i]);
    assert_eq!(rec.body, "둘째");
    assert_eq!(rec.document.tabs[1].body, "첫줄");
    assert_eq!(rec.document.tabs[0].id, id);
    assert!(!a.move_tabs(i, Some(id), before, 2.));
    assert!(a.move_tabs(i, Some(id), Slot { note: i, index: 2 }, 3.));
    assert_eq!(a.data.notes[i].body, "첫줄");
    assert_eq!(a.data.notes[i].document.active, 1);
}

#[test]
fn merge_preserves_unicode_offsets_attachments_hidden_tabs_and_target_settings() {
    let (mut a, i, j) = setup();
    let n = &mut a.data.notes[i];
    n.document.tabs[1].hidden = true;
    let tab = &mut n.document.tabs[0];
    tab.body = n.body.clone();
    tab.spans.push(Span {
        range: 0..2,
        format: Format {
            bold: true,
            ..Default::default()
        },
    });
    tab.insert_table(2..2, Table::new(2, 2));
    tab.insert_picture(
        2..2,
        Picture::from_rgba(0, "사진".into(), vec![255; 4], [1, 1], 1., true),
    );
    n.body = tab.body.clone();
    let original = n.body.clone();
    let shift = n.title.chars().count() + 1;
    assert!(a.move_tabs(i, None, Slot { note: j, index: 0 }, 1.));
    assert!(a.data.notes[i].deleted);
    assert!(!a.studio.windows[&i].open);
    let n = &a.data.notes[j];
    assert_eq!(n.title, "받는 메모");
    assert_eq!((n.project, n.folder, n.reminder), (Some(0), None, None));
    assert_eq!(n.body, format!("목록 👍🏽\n{original}"));
    assert!(n.document.has_images() && n.document.has_tables());
    assert_eq!(n.document.tabs[0].spans[0].range, shift..shift + 2);
    assert!(n.document.tabs[1].hidden);
    assert_eq!(n.document.tabs[2].body, "기존");
    assert_eq!(n.document.tabs[2].id, 1);
    assert_ne!(n.document.tabs[0].id, 1);
    a.restore_note(i);
    assert_eq!(a.data.notes[i].body, original);
}

#[test]
fn move_one_then_last_keeps_title_and_hidden_sibling_accessible() {
    let (mut a, i, j) = setup();
    let n = &mut a.data.notes[i];
    n.document.tabs[1].hidden = true;
    let id = n.document.tabs[0].id;
    let slot = Slot { note: j, index: 1 };
    assert!(a.move_tabs(i, Some(id), slot, 1.));
    let n = &a.data.notes[i];
    assert!(!n.deleted && !n.document.tabs[0].hidden);
    assert_eq!(n.body, "둘째");
    assert_eq!(a.data.notes[j].document.tabs[1].body, "첫줄");
    let id = n.document.tabs[0].id;
    assert!(a.move_tabs(i, Some(id), slot, 2.));
    assert!(a.data.notes[i].deleted);
    assert_eq!(a.data.notes[j].document.tabs[1].title, "계획");
    assert_eq!(a.data.notes[j].document.tabs[1].body, "목록 👍🏽\n둘째");
}

#[test]
fn tear_off_preserves_pins_and_only_creates_one_new_window() {
    let (mut a, i, _) = setup();
    let count = a.data.notes.len();
    let n = &mut a.data.notes[i];
    let tab = &mut n.document.tabs[1];
    let id = tab.id;
    tab.insert_table(0..0, Table::new(1, 1));
    a.extra.pinned_content.insert((i, id, 0, false));
    a.detach_tab(i, id, Pos2::new(-800., 300.), 1.5, 2., false);
    let n = &a.data.notes[count];
    assert_eq!(n.title, "계획");
    assert!(n.body.ends_with("둘째"));
    assert!(n.document.has_tables());
    assert!(a
        .extra
        .pinned_content
        .contains(&(count, n.document.tabs[0].id, 0, false)));
    assert!(!a.extra.pinned_content.contains(&(i, id, 0, false)));
    assert!(a.studio.windows[&count].place.unwrap().x < 0.);
    let last = a.data.notes[i].document.tabs[0].id;
    a.detach_tab(i, last, Pos2::ZERO, 1., 3., false);
    assert_eq!(a.data.notes.len(), count + 1);
}

#[test]
fn locked_deleted_or_stale_drop_never_changes_either_document() {
    let (mut a, i, j) = setup();
    let slot = Slot { note: j, index: 1 };
    a.data.notes[j].locked = true;
    assert!(!a.move_tabs(i, None, slot, 1.));
    a.data.notes[j].locked = false;
    assert!(!a.move_tabs(i, Some(999), slot, 1.));
    a.data.notes[i].close_locked = true;
    assert!(!a.move_tabs(i, None, slot, 1.));
    a.data.notes[i].close_locked = false;
    a.data.notes[j].deleted = true;
    assert!(!a.move_tabs(i, None, slot, 1.));
    assert_eq!(a.data.notes[i].document.tabs.len(), 2);
    assert_eq!(a.data.notes[j].document.tabs.len(), 1);
    assert!(!a.data.notes[i].deleted);
}

#[test]
fn ctrl_drop_duplicates_in_place_across_notes_and_outside() {
    let (mut app, i, j) = setup();
    let id = app.data.notes[i].document.tabs[1].id;
    assert!(app.drop_tab(i, id, Slot { note: i, index: 0 }, true, 1.));
    assert_eq!(app.data.notes[i].body, "둘째");
    assert_eq!(app.data.notes[i].document.tabs[0].title, "계획 2");
    assert_eq!(app.data.notes[i].document.tabs[2].id, id);
    assert!(app.drop_tab(i, id, Slot { note: j, index: 1 }, true, 2.));
    assert_eq!(app.data.notes[j].document.tabs[1].title, "계획");
    assert_eq!(app.data.notes[i].document.tabs.len(), 3);
    assert_eq!(app.data.notes[j].project, Some(0));
    let k = app.new_sticker();
    let only = app.data.notes[k].document.tabs[0].id;
    app.data.notes[k].body = "하나".into();
    app.detach_tab(k, only, Pos2::ZERO, 1., 3., true);
    assert_eq!(app.data.notes[k + 1].body, "하나");
    assert!(!app.data.notes[k].deleted);
    assert_eq!(app.data.notes[k].body, "하나");
}

#[test]
fn real_footer_detects_drag_without_mutating_before_release() {
    let ctx = egui::Context::default();
    let mut doc = Document::default();
    doc.add_tab();
    let second = doc.tabs[1].id;
    let mut frame = |events| {
        let mut out = TabStrip::default();
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    out = crate::composer::footer(ui, &mut doc, "test", 30., false).1;
                });
            },
        );
        out
    };
    let bar = frame(vec![]);
    let start = bar.chips[1].1.center();
    let end = bar.chips[0].1.left_center();
    assert_eq!(bar.slot(end), Some(0));
    assert_eq!(bar.slot(start), Some(2));
    assert_eq!(bar.slot(start - Vec2::new(0., 60.)), None);
    let press = egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    };
    assert_eq!(
        frame(vec![egui::Event::PointerMoved(start), press]).dragged,
        None
    );
    assert_eq!(
        frame(vec![egui::Event::PointerMoved(end)]).dragged,
        Some(second)
    );
    assert_eq!(doc.tabs[1].id, second);
}
