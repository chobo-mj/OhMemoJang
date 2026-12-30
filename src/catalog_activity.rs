//! Recorded activity times of memos (M5-4): when the user last changed
//! what a memo says, opened it, or filed it elsewhere. Each is stamped only
//! by that event — never filled in for older memos, never by drawing, by a
//! session restoring its windows, by renaming groups or ordering memos —
//! and is kept with the memo (`Note`/`NoteRec`, absent when never
//! recorded). The development build stamps; the shipping build keeps what
//! it reads. Also here: the "최근 작업" smart groups' settings.
use super::*;
use serde::{Deserialize, Serialize};

/// Repeated opening of the same memo within this many seconds is one.
pub(super) const ACCESS_COALESCE: f64 = 30.;

/// What the activity stamps need between saves, per workspace.
#[derive(Default)]
pub(crate) struct Tracker {
    /// Fingerprint of every memo's content (title, body, tabs) as last
    /// seen by a save: a change of it is a content change.
    content: Vec<Option<u64>>,
    /// When each memo was last stamped as opened (`ctx` time).
    opened: HashMap<usize, f64>,
    /// Counts stamps: the times are written past the memo list's own
    /// change count, so caches of what reads them include this.
    pub(super) revision: u64,
    /// The workspace's memos have been seen (read or saved in full): a memo
    /// without a print since then is new.
    ready: bool,
}

/// The content of a memo as saved: title, body, its tabs (text, formatting,
/// blocks, pictures, tables) and its removed tabs. Window settings (font
/// size, zoom, opacity) and the active tab are not content.
pub(crate) fn content_print(rec: &crate::storage::NoteRec) -> u64 {
    crate::storage::print(&(
        &rec.title,
        &rec.body,
        &rec.document.tabs,
        &rec.document.trash,
    ))
}

impl App {
    /// A save looked at memo `i` (as `rec`): its content changed since the
    /// last look stamps it. A memo made since the workspace was read (no
    /// look yet) is new content and stamped too; one that was read is
    /// stamped only when it changes. Returns whether it was stamped (the
    /// record then has to be made again).
    pub(crate) fn revamp_stamp_content(&mut self, i: usize, rec: &crate::storage::NoteRec) -> bool {
        let print = content_print(rec);
        let ready = self.catalog.activity.ready;
        let seen = &mut self.catalog.activity.content;
        if seen.len() <= i {
            seen.resize(i + 1, None);
        }
        match seen[i].replace(print) {
            Some(before) if before == print => return false,
            // Nothing seen of this workspace yet: only the baseline.
            None if !ready => return false,
            _ => {}
        }
        self.revamp_queue_rule_check(i);
        // Written with the record this save is making.
        self.data.notes.untracked_mut()[i].content_modified_at = Some(Local::now().naive_local());
        self.catalog.activity.revision += 1;
        true
    }

    /// What was just loaded is the content seen (no stamps).
    #[cfg(test)]
    pub(crate) fn revamp_activity_loaded(&mut self) {
        let content = self
            .data
            .notes
            .iter()
            .map(|n| content_print(&crate::storage::note_record(n)))
            .collect();
        self.revamp_activity_seen(content);
    }

    /// The content prints of a workspace just read (or saved in full).
    pub(crate) fn revamp_activity_seen(&mut self, content: Vec<u64>) {
        self.catalog.activity = Tracker {
            content: content.into_iter().map(Some).collect(),
            opened: HashMap::new(),
            revision: self.catalog.activity.revision + 1,
            ready: true,
        };
    }

    /// The user opened or selected memo `i` (not a restore): stamped once
    /// per `ACCESS_COALESCE` seconds.
    pub(crate) fn revamp_touch_access(&mut self, i: usize, now: f64) {
        if self.data.notes.get(i).is_none_or(|n| n.deleted || n.purged) {
            return;
        }
        if self
            .catalog
            .activity
            .opened
            .get(&i)
            .is_some_and(|&at| now - at < ACCESS_COALESCE)
        {
            return;
        }
        self.catalog.activity.opened.insert(i, now);
        self.data.notes.quiet_mut(i).last_accessed_at = Some(Local::now().naive_local());
        self.catalog.activity.revision += 1;
        self.saving.request();
    }

    /// Memos whose folder or project place really changed (a command, its
    /// undo or redo).
    pub(super) fn revamp_stamp_membership(&mut self, ids: impl IntoIterator<Item = usize>) {
        let now = Local::now().naive_local();
        for i in ids {
            if self.data.notes.get(i).is_some() {
                self.data.notes.quiet_mut(i).membership_changed_at = Some(now);
                self.catalog.activity.revision += 1;
            }
        }
    }
}

/// The periods of the "최근 작업" smart groups (workspace data, `m5.recent`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Recent {
    /// Groups worked out (bits by `Smart::RECENT` order). Which are listed
    /// is `M5Store::smart_shown`; older versions read it here.
    pub shown: u8,
    /// 최근 열어본: how many.
    pub opened: u16,
    /// 최근 수정한 / 분류한 / 완료한: the last N days (today included).
    pub days: u16,
    /// 오래 방치된: no change for more than N days.
    pub stale: u16,
}

impl Default for Recent {
    fn default() -> Self {
        Self {
            // 최근 열어본 and 최근 수정한 (SPEC 4).
            shown: 0b0000_0011,
            opened: 20,
            days: 7,
            stale: 30,
        }
    }
}

impl Recent {
    /// Every group shown (tests).
    #[cfg(test)]
    pub(super) fn all() -> Self {
        Self {
            shown: 0b0011_1111,
            ..Self::default()
        }
    }

    pub(super) fn shows(&self, k: usize) -> bool {
        self.shown & (1 << k) != 0
    }

    pub(super) fn sanitized(mut self) -> Self {
        self.opened = self.opened.clamp(1, 100);
        self.days = self.days.clamp(1, 366);
        self.stale = self.stale.clamp(1, 3650);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::super::appearance::tests::app;
    use super::super::index::Bucket;
    use super::super::nav::{kinds, Smart};
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    /// An app saving into its own temp folder, first save done.
    fn saving_app(tag: &str) -> (App, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("ohmemojang-m54-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = app();
        app.prefs.data_path = dir.display().to_string();
        app.autosave(0., true);
        app.revamp_activity_loaded();
        (app, dir)
    }

    fn saved(dir: &std::path::Path) -> Vec<crate::storage::NoteRec> {
        crate::storage::read(dir).unwrap().unwrap().notes
    }

    fn stamps(app: &App) -> Vec<(bool, bool, bool)> {
        app.data
            .notes
            .iter()
            .map(|n| {
                (
                    n.content_modified_at.is_some(),
                    n.last_accessed_at.is_some(),
                    n.membership_changed_at.is_some(),
                )
            })
            .collect()
    }

    fn none(app: &App) -> Vec<(bool, bool, bool)> {
        vec![(false, false, false); app.data.notes.len()]
    }

    #[test]
    fn t01_records_without_times_read_and_write_as_they_were() {
        let mut rec = crate::storage::note_record(&app().data.notes[0]);
        let json = serde_json::to_value(&rec).unwrap();
        for key in [
            "content_modified_at",
            "last_accessed_at",
            "membership_changed_at",
        ] {
            assert!(json.get(key).is_none(), "{key} absent when never recorded");
        }
        let back: crate::storage::NoteRec = serde_json::from_value(json).unwrap();
        assert!(back == rec);
        rec.content_modified_at = Some(today().and_hms_opt(9, 15, 0).unwrap());
        let back: crate::storage::NoteRec =
            serde_json::from_value(serde_json::to_value(&rec).unwrap()).unwrap();
        assert_eq!(back.content_modified_at, rec.content_modified_at);
        assert_eq!(back.created, rec.created);
        assert_eq!(back.completed, rec.completed);
    }

    #[test]
    fn t02_t04_looking_borrowing_and_saving_never_stamp() {
        let (mut app, dir) = saving_app("look");
        // A borrow for writing without a change, a texture-like change.
        let _ = &mut app.data.notes[1];
        app.data.notes.untracked_mut()[2].fold = 1;
        app.saving.request();
        app.autosave(10., false);
        assert_eq!(stamps(&app), none(&app));
        assert!(saved(&dir).iter().all(|r| r.content_modified_at.is_none()));
        // Loading again stamps nothing either.
        app.revamp_activity_loaded();
        app.saving.request();
        app.autosave(20., false);
        assert_eq!(stamps(&app), none(&app));
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t03_t08_a_real_change_is_stamped_and_saved_with_it() {
        let (mut app, dir) = saving_app("edit");
        app.data.notes[1].title = "고친 제목".into();
        app.data.notes[3].body = "새 본문".into();
        app.saving.request();
        app.autosave(10., false);
        let changed: Vec<usize> = (0..app.data.notes.len())
            .filter(|&i| app.data.notes[i].content_modified_at.is_some())
            .collect();
        assert_eq!(changed, [1, 3]);
        assert!(
            app.data.notes[1].last_accessed_at.is_none(),
            "other times untouched"
        );
        // The time is in the saved memo, also after a forced save on exit.
        app.data.notes[4].title = "마지막 편집".into();
        app.autosave(11., true);
        let recs = saved(&dir);
        assert!(recs[1].content_modified_at.is_some() && recs[4].content_modified_at.is_some());
        // An undo of the text is a change too.
        let before = app.data.notes[1].content_modified_at;
        app.data.notes[1].title = "메모 1".into();
        app.saving.request();
        app.autosave(30., false);
        assert!(app.data.notes[1].content_modified_at >= before);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t03_t09_formats_tables_count_window_settings_do_not_and_a_failed_save_keeps_the_time() {
        use crate::composer::{Block, Format, Span, Table};
        let (mut app, dir) = saving_app("blocks");
        let save = |app: &mut App, at: f64| {
            app.saving.request();
            app.autosave(at, false);
        };
        app.data.notes[2].document.font_size = 20.;
        app.data.notes[2].document.zoom = 1.5;
        save(&mut app, 10.);
        assert_eq!(stamps(&app), none(&app), "window settings are no content");
        let step = |app: &mut App, at: f64, change: &dyn Fn(&mut crate::composer::Tab)| {
            app.data.notes[2].content_modified_at = None;
            change(&mut app.data.notes[2].document.tabs[0]);
            save(app, at);
            app.data.notes[2].content_modified_at.is_some()
        };
        assert!(step(&mut app, 20., &|t| t.body = "굵게 쓸 글".into()));
        assert!(step(&mut app, 30., &|t| t.spans.push(Span {
            range: 0..2,
            format: Format {
                bold: true,
                ..Default::default()
            },
        })));
        assert!(step(&mut app, 40., &|t| t
            .blocks
            .push(Block::Table(Table::new(2, 2)))));
        assert!(step(
            &mut app,
            50.,
            &|t| if let Block::Table(table) = &mut t.blocks[0] {
                table.cells[0][0].text = "칸".into();
            }
        ));
        assert!(!step(&mut app, 60., &|_| {}), "nothing changed");
        // A save that fails keeps the time with the memo for the next save.
        // A rejected directory switch now saves to the old folder. Fail
        // an actual transaction on that connection instead.
        let db = rusqlite::Connection::open(dir.join("data.db")).unwrap();
        db.execute_batch("CREATE TRIGGER fail_write BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT, 'test'); END;").unwrap();
        app.data.notes[5].title = "저장 실패 중 편집".into();
        save(&mut app, 70.);
        assert!(!app.saving.error.is_empty(), "the usual save error");
        let stamped = app.data.notes[5].content_modified_at;
        assert!(stamped.is_some());
        db.execute_batch("DROP TRIGGER fail_write").unwrap();
        drop(db);
        app.autosave(80., true);
        assert!(app.saving.error.is_empty());
        assert_eq!(saved(&dir)[5].content_modified_at, stamped);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m55_r4_unreadable_times_are_unrecorded_and_new_memos_are_stamped() {
        // A value no build wrote: the memo reads, the time is "not recorded".
        let rec: crate::storage::NoteRec = serde_json::from_str(
            r#"{"title":"살아남는 메모","content_modified_at":"어제쯤","last_accessed_at":5,"membership_changed_at":null}"#,
        )
        .unwrap();
        assert_eq!(rec.title, "살아남는 메모");
        assert_eq!(
            (
                rec.content_modified_at,
                rec.last_accessed_at,
                rec.membership_changed_at
            ),
            (None, None, None)
        );
        // A memo made and written in before the first save is new content.
        let (mut app, dir) = saving_app("new");
        let id = app.add_note(None);
        app.data.notes[id].title = "바로 쓴 메모".into();
        app.saving.request();
        app.autosave(10., false);
        assert!(app.data.notes[id].content_modified_at.is_some());
        assert!(saved(&dir)[id].content_modified_at.is_some());
        let others = (0..id)
            .filter(|&i| app.data.notes[i].content_modified_at.is_some())
            .count();
        assert_eq!(others, 0, "the memos that were read stay unstamped");
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m55_r6_restoring_a_backup_stamps_no_memo() {
        let (mut app, dir) = saving_app("restore");
        // Another workspace (a backup) with other texts at the same places.
        let mut other = super::super::appearance::tests::app();
        for (i, n) in other.data.notes.untracked_mut().iter_mut().enumerate() {
            n.title = format!("백업의 메모 {i}");
            n.body = "다른 본문".into();
        }
        let backup = other.snapshot(&dir);
        app.restore(&backup);
        app.saving.rewrite();
        app.autosave(0., true);
        assert_eq!(stamps(&app), none(&app), "nothing made up");
        assert!(saved(&dir).iter().all(|r| r.content_modified_at.is_none()));
        // A real change after the restore is still a change.
        app.data.notes[2].title = "복원 뒤 고침".into();
        app.saving.request();
        app.autosave(10., false);
        assert!(app.data.notes[2].content_modified_at.is_some());
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t05_opening_is_an_access_once_per_30_seconds() {
        let mut app = app();
        app.revamp_touch_access(2, 100.);
        let first = app.data.notes[2].last_accessed_at;
        assert!(first.is_some());
        app.data.notes[2].last_accessed_at = None;
        app.revamp_touch_access(2, 110.);
        assert_eq!(app.data.notes[2].last_accessed_at, None, "within 30 s: one");
        app.revamp_touch_access(2, 131.);
        assert!(app.data.notes[2].last_accessed_at.is_some());
        // Restoring a session's windows is no access.
        let mut b = super::super::appearance::tests::app();
        b.studio.open(3, None);
        assert_eq!(b.data.notes[3].last_accessed_at, None);
    }

    #[test]
    fn t05_selecting_in_the_view_is_an_access_the_automatic_next_one_is_not() {
        let mut app = app();
        app.catalog.assignments.remove(&3);
        app.catalog.assignments.remove(&4);
        for f in &mut app.catalog.folders {
            f.open = false;
        }
        let ctx = egui::Context::default();
        let run = |app: &mut App| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1200., 800.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.catalog_ui(ui));
                },
            )
        };
        run(&mut app);
        app.catalog.selected = Some(4);
        run(&mut app);
        assert!(app.data.notes[4].last_accessed_at.is_some(), "selected");
        // Filed away: the preview moves to the next memo by itself.
        app.catalog_batch_action(vec![4], BatchAction::Folder(Some(4)));
        run(&mut app);
        assert_eq!(app.catalog.selected, Some(5));
        assert!(
            app.data.notes[5].last_accessed_at.is_none(),
            "not opened by the user"
        );
    }

    #[test]
    fn stamps_are_saved_but_are_no_change_of_the_memo_list() {
        let (mut app, dir) = saving_app("quiet");
        let revision = app.data.notes.revision();
        app.revamp_touch_access(4, 0.);
        app.revamp_stamp_membership([5]);
        assert_eq!(app.data.notes.revision(), revision, "list caches keep");
        app.autosave(5., false);
        let recs = saved(&dir);
        assert!(recs[4].last_accessed_at.is_some() && recs[5].membership_changed_at.is_some());
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t06_moves_and_their_undo_and_redo_stamp_the_memos_moved() {
        let mut app = app();
        app.catalog_batch_action(vec![5], BatchAction::Folder(Some(1)));
        assert!(app.data.notes[5].membership_changed_at.is_some());
        let first = app.data.notes[5].membership_changed_at;
        app.data.notes[5].membership_changed_at = None;
        app.catalog_history(false);
        assert!(
            app.data.notes[5].membership_changed_at.is_some(),
            "undo too"
        );
        app.catalog_move_to_project(&[4], super::super::projects::ProjectLocation::root(Some(1)));
        assert!(app.data.notes[4].membership_changed_at.is_some());
        assert!(first.is_some());
        let others: Vec<usize> = (0..4)
            .filter(|&i| app.data.notes[i].membership_changed_at.is_some())
            .collect();
        assert!(others.is_empty(), "only the memos moved");
    }

    #[test]
    fn t07_t09_renames_hiding_orders_and_refused_moves_do_not_stamp() {
        let mut app = app();
        app.catalog.folders[0].title = "새 이름".into();
        app.revamp_hide_folders(&[3]);
        app.catalog_batch_action(vec![5], BatchAction::Folder(Some(3)));
        assert_eq!(
            app.catalog.assignments.get(&5),
            None,
            "into a hidden folder: refused"
        );
        app.catalog.folder_manual = true;
        app.catalog_reorder(crate::catalog::OrderScope::Folder(Some(0)), 0, false, &[0]);
        assert_eq!(stamps(&app), none(&app));
    }

    #[test]
    fn t10_t11_recent_groups_count_days_and_never_guess() {
        let at = |days: i64| {
            Some(
                (today() - chrono::Duration::days(days))
                    .and_hms_opt(9, 0, 0)
                    .unwrap(),
            )
        };
        let all = Recent::all();
        let has =
            |n: &Note, b: Bucket, s: Smart| kinds(n, b, today(), false, all) & (1 << s.code()) != 0;
        let mut n = Note::new("메모", Some(today()), 0);
        // Only a part of a period done: not 최근 완료한.
        n.occurrence_completed
            .insert(today(), today().and_hms_opt(8, 0, 0).unwrap());
        assert!(!has(&n, Bucket::Active, Smart::RecentCompleted));
        n.done = true;
        n.completed = at(0);
        assert!(has(&n, Bucket::Completed, Smart::RecentCompleted));
        assert!(!has(&n, Bucket::Wiki, Smart::RecentCompleted), "wiki first");
        // 오래 방치: more than 30 days, only with a recorded time.
        let mut m = Note::new("방치", None, 1);
        m.content_modified_at = at(30);
        assert!(!has(&m, Bucket::Active, Smart::Neglected));
        m.content_modified_at = at(31);
        assert!(has(&m, Bucket::Active, Smart::Neglected));
        assert!(!has(&m, Bucket::Active, Smart::RecentModified));
        m.content_modified_at = None;
        assert!(!has(&m, Bucket::Active, Smart::Neglected), "never guessed");
        assert!(has(&m, Bucket::Active, Smart::Unrecorded));
        // 최근 7일 includes today and the six days before.
        m.content_modified_at = at(6);
        assert!(has(&m, Bucket::Active, Smart::RecentModified));
        m.content_modified_at = at(7);
        assert!(!has(&m, Bucket::Active, Smart::RecentModified));
        // Groups not shown take nobody.
        let none = Recent {
            shown: 0,
            ..Recent::default()
        };
        let recent_bits: u32 = Smart::RECENT.iter().map(|s| 1 << s.code()).sum();
        assert_eq!(
            kinds(&m, Bucket::Active, today(), false, none) & recent_bits,
            0
        );
    }

    #[test]
    fn t12_recent_groups_sort_by_time_follow_stamps_and_reset_with_the_workspace() {
        let mut app = app();
        app.catalog.tab = FOLDER_TAB;
        app.catalog.nav.views[FOLDER_TAB].fold_smart = false;
        app.catalog.m5.show_smart(Smart::bits(&Smart::RECENT[..2]));
        let rows = |app: &mut App| -> Vec<(Smart, usize)> {
            let (_, p) = app.revamp_projection(today());
            p.rows
                .iter()
                .filter_map(|r| match *r {
                    super::super::revamp::Row::Smart(s, n) if s.recent().is_some() => Some((s, n)),
                    _ => None,
                })
                .collect()
        };
        // Nothing recorded yet: no 최근 열어본, no 최근 수정한.
        assert!(rows(&mut app).is_empty());
        app.revamp_touch_access(3, 0.);
        app.revamp_touch_access(1, 0.);
        app.data.notes[1].last_accessed_at = app.data.notes[3]
            .last_accessed_at
            .map(|t| t + chrono::Duration::minutes(5));
        assert_eq!(rows(&mut app), [(Smart::RecentOpened, 2)]);
        app.catalog.revamp.smart[FOLDER_TAB] = Some(Smart::RecentOpened);
        app.catalog.revamp.three[FOLDER_TAB] = true;
        let (_, p) = app.revamp_projection(today());
        assert_eq!(p.order, [1, 3], "newest first");
        // Another workspace: the tracker starts over.
        app.revamp_touch_access(2, 0.);
        app.revamp_activity_loaded();
        assert!(app.catalog.activity.opened.is_empty());
    }
}
