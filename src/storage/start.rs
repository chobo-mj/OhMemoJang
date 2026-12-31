//! What can be in the way of the memos, settled with the user in the main
//! window: a folder that is away, in use or damaged; memos that could not be
//! saved at the end of the last run; another data folder.
use super::*;
use crate::icons::Icon;
use eframe::egui::{self, RichText};
use std::{
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

/// Why the memos cannot be shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    InUse(String),
    /// A synchronized folder that another PC had open.
    Elsewhere(String),
    /// There were memos before, and now there is nothing.
    Missing,
    Unreadable(String),
}

pub struct Problem {
    pub what: Trouble,
    dir: PathBuf,
    /// Looked at again by itself until then, before the user is bothered:
    /// at sign-in a network drive takes a while to be there.
    quiet_until: Option<Instant>,
    checked: Instant,
    /// The newest backup that can be opened, once it was looked for.
    backup: Option<Option<(PathBuf, usize, chrono::DateTime<Local>)>>,
    note: String,
}
impl Problem {
    pub fn new(what: Trouble, dir: PathBuf) -> Self {
        Self {
            what,
            dir,
            quiet_until: None,
            checked: Instant::now(),
            backup: None,
            note: String::new(),
        }
    }
    /// Started by Windows: gives a drive or a server time to appear.
    pub fn wait_quietly(&mut self) {
        self.quiet_until = Some(Instant::now() + Duration::from_secs(120));
    }
}

/// Memos kept on this PC because the data folder could not be written to.
pub struct Rescue {
    dir: PathBuf,
    memos: usize,
    when: chrono::DateTime<Local>,
}

/// Another data folder, chosen in the settings.
pub enum Change {
    /// It holds memos of its own: which are to be used?
    Ask {
        text: String,
        dir: PathBuf,
        memos: usize,
        when: chrono::DateTime<Local>,
    },
    /// The pictures are copied there; then the memos follow.
    Copying {
        text: String,
        dir: PathBuf,
        how: Arc<Copying>,
        end: mpsc::Receiver<std::io::Result<()>>,
    },
}

fn day(when: chrono::DateTime<Local>) -> String {
    when.format("%-m월 %-d일 %H:%M").to_string()
}

fn rescue_root() -> PathBuf {
    if cfg!(test) {
        // Tests run side by side, each on a thread of its own.
        let test = std::thread::current().id();
        return std::env::temp_dir()
            .join(format!("ohmemojang-rescue-{}-{test:?}", std::process::id()));
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("OhMemoJang")
        .join("rescue")
}

/// Memos kept by an earlier run, if any.
pub fn left_rescue() -> Option<Rescue> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(rescue_root())
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    found.sort();
    found.into_iter().rev().find_map(|dir| {
        let (memos, when) = look_into(&dir.join(DB))?;
        Some(Rescue { dir, memos, when })
    })
}

/// A local copy of the database. Newly pasted pictures are separate files.
pub(super) struct RescueCopy {
    pub(super) dir: PathBuf,
    complete: bool,
}

/// Asks whether to try saving once more.
pub(super) fn ask_to_retry(error: &str, kept: Option<&RescueCopy>) -> bool {
    if cfg!(test) || crate::system::sandboxed() {
        return false;
    }
    let kept = match kept {
        Some(copy) if !copy.complete => "메모는 이 PC에 따로 보관했지만 일부 그림을 저장하지 못했어요. ‘취소’를 누르면 해당 그림 없이 종료해요.",
        Some(_) => "‘취소’를 누르면 지금 메모를 이 PC에 따로 보관하고 종료해요. 다음에 켤 때 되살릴 수 있어요.",
        None => "‘취소’를 누르면 저장하지 않고 종료해요.",
    };
    let text = format!(
        "{error}\n\n네트워크나 USB 연결, 디스크 공간을 확인하고 ‘다시 시도’를 눌러 주세요.\n{kept}"
    );
    // The program is not taken for stuck while the user reads this.
    crate::quit::QUIT.hold(true);
    let again = crate::system::retry_box("OhMemoJang · 메모를 저장하지 못했어요", &text);
    crate::quit::QUIT.hold(false);
    again
}

/// The newest backup that can be opened.
fn newest_backup(dir: &Path) -> Option<(PathBuf, usize, chrono::DateTime<Local>)> {
    let mut all: Vec<_> = backups(dir)
        .into_iter()
        .filter_map(|(_, db)| Some((std::fs::metadata(&db).ok()?.modified().ok()?, db)))
        .collect();
    all.sort();
    all.into_iter().rev().find_map(|(_, db)| {
        let (memos, when) = look_into(&db)?;
        Some((db, memos, when))
    })
}

/// Puts a backup in the place of a database that cannot be opened, which is
/// kept in `damaged`.
fn put_back(dir: &Path, backup: &Path) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    let aside = dir
        .join("damaged")
        .join(Local::now().format("%Y%m%d-%H%M%S").to_string());
    std::fs::create_dir_all(&aside).map_err(err)?;
    let tmp = dir.join(format!("{DB}.tmp"));
    std::fs::copy(backup, &tmp).map_err(err)?;
    for ending in ["", "-wal", "-shm", "-journal"] {
        let name = format!("{DB}{ending}");
        let from = dir.join(&name);
        if from.exists() {
            rename(&from, &aside.join(&name)).map_err(err)?;
        }
    }
    rename(&tmp, &dir.join(DB)).map_err(err)
}

/// Takes the folder for this program.
pub(super) fn own(dir: &Path, anyway: bool) -> Result<place::Owner, Trouble> {
    place::Owner::take(dir, anyway).map_err(|r| match r {
        place::Refused::InUse(who) => Trouble::InUse(who),
        place::Refused::Elsewhere(who) => Trouble::Elsewhere(who),
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Again,
    Anyway,
    Folder,
    Backup,
    New,
}

impl App {
    /// Tries again by itself while the memos cannot be shown. Returns whether
    /// the main window should say so.
    pub fn problem_frame(&mut self) {
        let Some(p) = &mut self.saving.problem else {
            return;
        };
        if p.checked.elapsed() >= Duration::from_secs(4) {
            p.checked = Instant::now();
            // Only what can pass by itself.
            if matches!(p.what, Trouble::InUse(_) | Trouble::Missing) {
                self.settle(Choice::Again);
            }
        }
        if let Some(p) = &mut self.saving.problem {
            if p.quiet_until.is_some_and(|t| Instant::now() >= t) {
                p.quiet_until = None;
                self.main_open = true;
            }
        }
    }

    fn settle(&mut self, choice: Choice) {
        let Some(p) = &mut self.saving.problem else {
            return;
        };
        let dir = p.dir.clone();
        let result = match choice {
            Choice::Again => self.load(&dir, false),
            Choice::Anyway => self.load(&dir, true),
            Choice::New => own(&dir, false).and_then(|owner| {
                self.start_here(&dir, owner)?;
                self.page = self.prefs.start_page;
                Ok(())
            }),
            Choice::Backup => {
                let db = p.backup.take().flatten().map(|b| b.0);
                own(&dir, false).and_then(|_owner| {
                    let db = db.ok_or_else(|| Trouble::Unreadable("백업이 없어요".into()))?;
                    put_back(&dir, &db).map_err(Trouble::Unreadable)?;
                    self.load(&dir, false)
                })
            }
            // A window for it is opened by `problem_page`.
            Choice::Folder => return,
        };
        match result {
            Ok(()) => {
                self.saving.problem = None;
                // They came with the memos.
                self.apply_shortcuts();
            }
            Err(what) => {
                if let Some(p) = &mut self.saving.problem {
                    if p.what != what {
                        p.backup = None;
                    }
                    p.what = what;
                    p.dir = dir;
                }
            }
        }
    }

    /// The user picked another folder while the own one cannot be used.
    fn use_folder(&mut self, picked: PathBuf) {
        let Some(p) = &mut self.saving.problem else {
            return;
        };
        // Also the folder above it, as one sees it in the Explorer.
        let has = |d: &Path| d.join(DB).exists() || d.join(FILE).exists();
        let below = picked.join("data");
        let Some(found) = [picked, below].into_iter().find(|d| has(d)) else {
            p.note = "그 폴더에는 메모가 없어요. data.db 파일이 있는 폴더를 골라 주세요.".into();
            return;
        };
        let before = std::mem::replace(&mut self.prefs.data_path, found.display().to_string());
        match self.load(&found, false) {
            Ok(()) => {
                self.prefs.save();
                self.saving.problem = None;
                self.apply_shortcuts();
            }
            Err(what) => {
                self.prefs.data_path = before;
                if let Some(p) = &mut self.saving.problem {
                    p.note = match &what {
                        Trouble::InUse(who) => format!("그 폴더의 메모는 {who}에서 쓰고 있어요."),
                        _ => "그 폴더의 메모는 열 수 없어요.".into(),
                    };
                }
            }
        }
    }

    /// The main window's content while the memos cannot be shown.
    pub fn problem_page(&mut self, ui: &mut egui::Ui) {
        let Some(p) = &mut self.saving.problem else {
            return;
        };
        let (title, text, choices): (String, String, Vec<(Choice, String)>) = match &p.what {
            Trouble::InUse(who) => (
                format!("{who}에서 메모를 쓰고 있어요"),
                "그쪽 OhMemoJang을 종료하면 여기서 바로 열려요.\n두 곳에서 함께 쓰면 메모가 서로 덮어써져요.".into(),
                vec![
                    (Choice::Again, "다시 시도".into()),
                    (Choice::Folder, "다른 폴더 열기".into()),
                ],
            ),
            Trouble::Elsewhere(who) => (
                format!("{who}에서 아직 열어 둔 것 같아요"),
                "여러 PC가 함께 쓰는(동기화되는) 폴더예요. 그쪽을 종료하고 동기화가 끝난 뒤에 여세요.\n이미 종료했다면 그냥 열어도 괜찮아요.".into(),
                vec![
                    (Choice::Again, "다시 시도".into()),
                    (Choice::Anyway, "그냥 열기".into()),
                    (Choice::Folder, "다른 폴더 열기".into()),
                ],
            ),
            Trouble::Missing | Trouble::Unreadable(_) => {
                let backup = p
                    .backup
                    .get_or_insert_with(|| newest_backup(&p.dir))
                    .as_ref()
                    .map(|(_, n, when)| format!("{} 백업 열기 · 메모 {n}개", day(*when)));
                let mut choices = vec![(Choice::Again, "다시 시도".into())];
                choices.extend(backup.map(|b| (Choice::Backup, b)));
                choices.push((Choice::Folder, "다른 폴더 열기".into()));
                if p.what == Trouble::Missing {
                    choices.push((Choice::New, "새로 시작".into()));
                    (
                        "저장해 둔 메모를 찾지 못했어요".into(),
                        "네트워크 드라이브나 USB가 연결되면 바로 열려요.\n폴더를 옮겼다면 ‘다른 폴더 열기’로 골라 주세요.".into(),
                        choices,
                    )
                } else {
                    (
                        "메모 파일을 열 수 없어요".into(),
                        "원래 파일은 그대로 두었어요. 백업을 열면 원래 파일은 damaged 폴더에 보관해요.".into(),
                        choices,
                    )
                }
            }
        };
        let detail = match &p.what {
            Trouble::Unreadable(e) => format!("{}\n{e}", p.dir.display()),
            _ => p.dir.display().to_string(),
        };
        let note = p.note.clone();
        let mut chosen = None;
        let area = ui.available_rect_before_wrap();
        let card = egui::Rect::from_center_size(area.center(), Vec2::new(560., 300.));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card), |ui| {
            let tone = crate::ui::t(ui);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(44.), egui::Sense::hover());
                crate::icons::paint_icon(ui.painter(), r, Icon::Folder, crate::ui::accent(ui));
                ui.add_space(10.);
                ui.label(RichText::new(title).size(20.).strong().color(tone.ink));
                ui.add_space(6.);
                ui.label(RichText::new(text).color(tone.muted));
                ui.add_space(16.);
            });
            let gap = 8.;
            let widths: Vec<f32> = choices
                .iter()
                .map(|(_, name)| {
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let g = ui.painter().layout_no_wrap(name.clone(), font, tone.ink);
                    g.size().x + 28.
                })
                .collect();
            let total = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.add_space(((ui.available_width() - total) * 0.5).max(0.));
                for (k, ((choice, name), width)) in choices.into_iter().zip(widths).enumerate() {
                    let mut text = RichText::new(name);
                    let mut fill = tone.field;
                    if k == 0 {
                        (text, fill) = (text.color(Color32::WHITE), crate::ui::accent(ui));
                    }
                    let button = egui::Button::new(text)
                        .fill(fill)
                        .min_size(Vec2::new(width, 32.));
                    if ui.add(button).clicked() {
                        chosen = Some(choice);
                    }
                }
            });
            ui.add_space(14.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(detail).small().color(tone.faint));
                if !note.is_empty() {
                    ui.add_space(6.);
                    ui.colored_label(crate::ui::accent(ui), note);
                }
            });
        });
        match chosen {
            Some(Choice::Folder) => {
                let dialog = rfd::FileDialog::new();
                let pick = crate::files::Pick::Folder;
                self.ask_file(ui.ctx(), pick, dialog, |app, picked| app.use_folder(picked));
            }
            Some(choice) => self.settle(choice),
            None => {}
        }
    }

    /// No edits are possible during the modal exit retry. Keep the first
    /// database safe even if a later retry runs out of space.
    pub(super) fn keep_rescue(&mut self, previous: Option<RescueCopy>) -> Option<RescueCopy> {
        if previous.as_ref().is_some_and(|copy| copy.complete) {
            return previous;
        }
        let pictures = self.new_pictures().0;
        let dir = if let Some(copy) = previous {
            copy.dir
        } else {
            let stamp = Local::now().format("%Y%m%d-%H%M%S-%f").to_string();
            let dir = rescue_root().join(stamp);
            let mut saved = self.meta();
            saved.notes = self.data.notes.iter().map(note_rec).collect();
            write_all(&dir, &saved).ok()?;
            dir
        };
        let mut complete = true;
        for p in pictures {
            complete &= write_picture(&dir, &p).is_ok();
        }
        Some(RescueCopy { dir, complete })
    }

    /// Offers the memos that could not be saved at the end of the last run.
    pub fn rescue_dialog(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.saving.rescue else {
            return;
        };
        let text = format!(
            "저장 폴더에 쓰지 못한 메모 {}개를 이 PC에 따로 보관해 두었어요 ({}).",
            r.memos,
            day(r.when)
        );
        let mut open = true;
        let mut answer = None;
        crate::ui::dialog(
            ctx,
            "rescue",
            "저장하지 못한 메모가 있어요",
            [440., 150.],
            true,
            &mut open,
            |ui| {
                ui.label(text);
                crate::ui::hint(ui, "되살려도 지금 메모는 백업으로 남아요.");
                let (yes, no) = crate::ui::dialog_buttons(ui, "되살리기", "지금 메모 그대로");
                if yes {
                    answer = Some(true);
                } else if no {
                    answer = Some(false);
                }
            },
        );
        let Some(back) = answer else {
            if !open {
                // Asked again at the next start.
                self.saving.rescue = None;
            }
            return;
        };
        let Some((r, dir)) = self.saving.rescue.take().zip(self.saving_dir()) else {
            return;
        };
        let told = if back {
            self.restore_backup_file(&dir, &r.dir.join(DB))
        } else {
            "지금 메모를 그대로 써요".into()
        };
        if back && !told.starts_with("복원했어요") {
            self.toast = told;
            return;
        }
        self.toast = if back {
            "저장하지 못했던 메모를 되살렸어요".into()
        } else {
            told
        };
        // Not thrown away: it joins the backups.
        let name = r.dir.file_name().unwrap_or_default().to_string_lossy();
        let kept = dir.join("backups").join(format!("rescue-{name}"));
        let moved = std::fs::create_dir_all(&kept)
            .and_then(|()| std::fs::copy(r.dir.join(DB), kept.join(DB)))
            .is_ok();
        let copied = copy_images(
            &r.dir.join("images"),
            &dir.join("images"),
            &Default::default(),
        )
        .is_ok();
        if moved && copied {
            let _ = std::fs::remove_dir_all(&r.dir);
        }
    }

    /// Uses another data folder, chosen in the settings.
    pub fn change_folder(&mut self, text: &str) {
        let text = text.trim().trim_matches('"').trim();
        if !text.is_empty() && !Path::new(text).is_absolute() {
            self.desktop.last_action = "드라이브부터 전체 경로를 적어 주세요 · 예: D:\\메모".into();
            return;
        }
        let dir = data_dir(text);
        let text = text.to_owned();
        match self.saving_dir() {
            // Not saved anywhere yet, or the same folder spelled differently.
            None => self.prefs.data_path = text,
            Some(here) if here == dir => {
                self.saving.applied_path = Some(text.clone());
                self.prefs.data_path = text;
            }
            Some(_) => match look_into(&dir.join(DB)) {
                Some((memos, when)) => {
                    self.saving.change = Some(Change::Ask {
                        text,
                        dir,
                        memos,
                        when,
                    });
                }
                None if dir.join(DB).exists() && !holds_nothing(&dir.join(DB)) => {
                    self.desktop.last_action =
                        "그 폴더의 메모 파일을 열 수 없어서 바꾸지 않았어요".into();
                }
                None => self.copy_over(text, dir),
            },
        }
    }
    /// Copies the pictures in the background; the memos follow when they are
    /// there.
    fn copy_over(&mut self, text: String, dir: PathBuf) {
        let Some(from) = self.saving_dir() else {
            return;
        };
        let how = Arc::new(Copying::default());
        let (tell, end) = mpsc::channel();
        let (to, seen) = (dir.join("images"), how.clone());
        std::thread::spawn(move || {
            let _ = tell.send(copy_images(&from.join("images"), &to, &seen));
            crate::wake::now();
        });
        self.saving.change = Some(Change::Copying {
            text,
            dir,
            how,
            end,
        });
    }
    /// Goes on once the pictures are copied.
    pub fn folder_frame(&mut self, now: f64) {
        let Some(Change::Copying { end, .. }) = &self.saving.change else {
            return;
        };
        let result = match end.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(e) => Err(std::io::Error::other(e)),
        };
        let Some(Change::Copying { text, dir, .. }) = self.saving.change.take() else {
            return;
        };
        match result {
            Ok(()) => {
                self.prefs.data_path = text;
                self.autosave(now, true);
                if self.saving_dir().as_deref() == Some(&dir) {
                    self.prefs.save();
                }
            }
            Err(e) => {
                self.desktop.last_action = format!("데이터 위치를 바꾸지 않았어요: {e}");
            }
        }
    }
    /// Opens the memos of another folder instead of these.
    fn open_folder(&mut self, text: String, dir: &Path) {
        self.autosave(0., true);
        if !self.saving.error.is_empty() {
            self.desktop.last_action = format!(
                "지금 메모를 저장하지 못해서 바꾸지 않았어요: {}",
                self.saving.error
            );
            return;
        }
        let before = std::mem::replace(&mut self.prefs.data_path, text);
        match self.load(dir, false) {
            Ok(()) => {
                self.prefs.save();
                self.settings = true;
                self.apply_shortcuts();
                self.desktop.last_action = format!("메모를 열었어요: {}", dir.display());
            }
            Err(e) => {
                self.prefs.data_path = before;
                let why = match e {
                    Trouble::InUse(who) | Trouble::Elsewhere(who) => {
                        format!("{who}에서 쓰고 있어요")
                    }
                    Trouble::Missing => "메모가 없어요".into(),
                    Trouble::Unreadable(e) => e,
                };
                self.desktop.last_action = format!("그 폴더를 열지 못했어요: {why}");
            }
        }
    }
    /// The question or the progress of a change of the data folder, in the
    /// settings. Returns whether there is one.
    pub fn folder_change_ui(&mut self, ui: &mut egui::Ui) -> bool {
        match &self.saving.change {
            None => false,
            Some(Change::Copying { how, .. }) => {
                let (done, all) = (
                    how.done.load(Ordering::Relaxed),
                    how.all.load(Ordering::Relaxed),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::ProgressBar::new(done as f32 / all.max(1) as f32)
                            .desired_width(220.)
                            .text(format!("그림 옮기는 중 {done} / {all}")),
                    );
                    if ui.button("취소").clicked() {
                        how.stop.store(true, Ordering::Relaxed);
                    }
                });
                ui.ctx().request_repaint_after(Duration::from_millis(200));
                true
            }
            Some(Change::Ask { memos, when, .. }) => {
                ui.label(
                    RichText::new(format!(
                        "그 폴더에 이미 메모 {memos}개가 있어요 ({}). 어떻게 할까요?",
                        day(*when)
                    ))
                    .strong(),
                );
                let mut chosen = None;
                ui.horizontal(|ui| {
                    if crate::ui::primary(ui, "그 메모 열기").clicked() {
                        chosen = Some(1);
                    }
                    if ui
                        .button("지금 메모로 바꾸기")
                        .on_hover_text("그 폴더에 있던 메모는 backups 폴더에 남겨요")
                        .clicked()
                    {
                        chosen = Some(2);
                    }
                    if ui.button("취소").clicked() {
                        chosen = Some(0);
                    }
                });
                if let Some(what) = chosen {
                    if let Some(Change::Ask { text, dir, .. }) = self.saving.change.take() {
                        match what {
                            1 => self.open_folder(text, &dir),
                            2 => self.copy_over(text, dir),
                            _ => {}
                        }
                    }
                }
                true
            }
        }
    }

    /// Another PC wrote to the folder meanwhile: its memos are opened. Those
    /// of here are kept, and offered right after.
    fn open_replaced(&mut self) {
        let Some(dir) = self.saving_dir() else {
            return;
        };
        if !self.keep_rescue(None).is_some_and(|copy| copy.complete) {
            self.toast = "여기서 쓴 내용을 따로 보관하지 못해서 열지 않았어요".into();
            return;
        }
        self.saving.settled();
        self.tray.say(None);
        let page = self.page;
        match self.load(&dir, false) {
            Ok(()) => {
                self.apply_shortcuts();
                self.page = page;
            }
            Err(what) => self.saving.problem = Some(Problem::new(what, dir)),
        }
    }

    /// Shown on top of the main window for as long as saving fails.
    pub fn save_banner(&mut self, ui: &mut egui::Ui) {
        if self.saving.error.is_empty() {
            return;
        }
        let red = Color32::from_rgb(196, 62, 52);
        let replaced = self.saving.replaced;
        let text = if replaced {
            "다른 곳에서 메모가 바뀌었어요".to_owned()
        } else {
            self.saving.error.clone()
        };
        let (mut again, mut place) = (false, false);
        egui::Frame::NONE
            .fill(red)
            .corner_radius(8.)
            .inner_margin(egui::Margin::symmetric(14, 6))
            .show(ui, |ui| {
                ui.set_height(26.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = |ui: &mut egui::Ui, name: &str| {
                        let text = RichText::new(name).color(red).strong();
                        ui.add(egui::Button::new(text).fill(Color32::WHITE))
                    };
                    if replaced {
                        again = button(ui, "다시 열기")
                            .on_hover_text(
                                "바뀐 메모를 열어요. 여기서 쓴 내용은 따로 보관하고, 되살릴지 물어봐요",
                            )
                            .clicked();
                    } else {
                        again = button(ui, "다시 시도").clicked();
                        place = button(ui, "저장 위치").clicked();
                    }
                    // What is left of the line.
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let text = RichText::new(text).color(Color32::WHITE);
                        ui.add(egui::Label::new(text).truncate());
                    });
                });
            });
        if again && replaced {
            self.open_replaced();
        } else if again {
            self.saving.try_now();
        }
        if place {
            self.settings = true;
            self.settings_from = self.page;
            self.desktop.settings_tab = crate::settings::DATA;
        }
        ui.add_space(6.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: u32) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ohmemojang-start-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }
    fn app_in(dir: &Path, title: &str) -> App {
        let mut app = App::sample(chrono::NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
        app.prefs.data_path = dir.display().to_string();
        app.prefs.first_run_done = true;
        app.data.notes[0].title = title.into();
        app
    }

    #[test]
    fn a_missing_database_is_asked_about_and_nothing_is_written() {
        let dir = temp(line!());
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app_in(&dir, "x");
        app.load_or_start();
        assert_eq!(
            app.saving.problem.as_ref().map(|p| p.what.clone()),
            Some(Trouble::Missing)
        );
        app.autosave(100., true);
        assert!(!dir.join(DB).exists(), "nothing is written meanwhile");
        // It is there again (a drive came back): loaded by itself.
        let mut other = app_in(&dir, "돌아온 메모");
        other.autosave(0., true);
        drop(other);
        app.settle(Choice::Again);
        assert!(app.saving.problem.is_none());
        assert_eq!(app.data.notes[0].title, "돌아온 메모");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_database_can_be_replaced_by_the_newest_backup() {
        let dir = temp(line!());
        let mut app = app_in(&dir, "백업된 메모");
        app.autosave(0., true);
        backup(&dir).unwrap();
        drop(app);
        let _ = std::fs::remove_file(dir.join(format!("{DB}-wal")));
        std::fs::write(dir.join(DB), b"damaged").unwrap();
        let mut app = app_in(&dir, "x");
        app.load_or_start();
        let p = app.saving.problem.as_mut().expect("a problem");
        assert!(matches!(p.what, Trouble::Unreadable(_)));
        p.backup = Some(newest_backup(&dir));
        assert!(p.backup.as_ref().unwrap().is_some());
        app.settle(Choice::Backup);
        assert!(app.saving.problem.is_none());
        assert_eq!(app.data.notes[0].title, "백업된 메모");
        let kept = std::fs::read_dir(dir.join("damaged")).unwrap().next();
        let kept = kept.unwrap().unwrap().path().join(DB);
        assert_eq!(std::fs::read(kept).unwrap(), b"damaged");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn retrying_a_rescue_keeps_the_database_and_retries_missing_pictures() {
        let mut app = app_in(&temp(line!()), "남겨야 할 메모");
        let mut pic = Picture::from_rgba(0, "점".into(), vec![255, 0, 0, 255], [1, 1], 1., true);
        // A missing subdirectory makes only the picture write fail.
        pic.file = "missing/dot.png".into();
        app.data.notes[0].document.tabs[0]
            .blocks
            .push(Block::Picture(pic));
        let first = app.keep_rescue(None).unwrap();
        assert!(!first.complete);
        let dir = first.dir.clone();
        let original = base(&dir).unwrap();
        let second = app.keep_rescue(Some(first)).unwrap();
        assert!(!second.complete);
        assert_eq!(title_of(&dir), "남겨야 할 메모");
        std::fs::create_dir_all(dir.join("images/missing")).unwrap();
        let third = app.keep_rescue(Some(second)).unwrap();
        assert!(third.complete);
        assert!(dir.join("images/missing/dot.png").is_file());
        let last = app.keep_rescue(Some(third)).unwrap();
        assert_eq!(last.dir, dir);
        assert_eq!(base(&dir).unwrap(), original);
        let _ = std::fs::remove_dir_all(rescue_root());
    }

    #[test]
    fn memos_that_cannot_be_saved_at_the_end_are_offered_at_the_next_start() {
        let dir = temp(line!());
        let mut app = app_in(&dir, "처음");
        app.autosave(0., true);
        assert!(app.saving.error.is_empty(), "{}", app.saving.error);
        // The folder goes away: a file is in its place.
        app.saving.writer = None;
        let away = dir.with_extension("away");
        let _ = std::fs::remove_dir_all(&away);
        std::fs::rename(&dir, &away).unwrap();
        std::fs::write(&dir, b"").unwrap();
        app.data.notes[0].title = "저장 못 한 제목".into();
        app.save_for_good(false);
        assert!(!app.saving.error.is_empty());
        drop(app);
        std::fs::remove_file(&dir).unwrap();
        std::fs::rename(&away, &dir).unwrap();
        let mut app = app_in(&dir, "x");
        app.load_or_start();
        assert_eq!(app.data.notes[0].title, "처음");
        let r = app.saving.rescue.as_ref().expect("offered");
        let told = app.restore_backup_file(&dir, &r.dir.join(DB));
        assert!(told.starts_with("복원했어요"), "{told}");
        assert_eq!(app.data.notes[0].title, "저장 못 한 제목");
        drop(app);
        let _ = std::fs::remove_dir_all(rescue_root());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn title_of(dir: &Path) -> String {
        read(dir).unwrap().unwrap().notes[0].title.clone()
    }

    #[test]
    fn the_folder_stays_taken_even_when_nothing_is_changed() {
        let dir = temp(line!());
        let mut app = app_in(&dir, "하나");
        app.autosave(0., true);
        drop(app);
        let mark = dir.join("in-use.txt");
        assert!(!mark.exists());
        let mut app = app_in(&dir, "x");
        app.load_or_start();
        assert_eq!(app.data.notes[0].title, "하나");
        // An hour in the tray.
        app.backup_daily();
        app.autosave(3600., false);
        #[cfg(windows)]
        assert!(mark.exists());
        drop(app);
        assert!(!mark.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_another_pc_wrote_meanwhile_is_not_written_over() {
        let dir = temp(line!());
        let mut app = app_in(&dir, "처음");
        app.autosave(0., true);
        drop(app);
        // Read, but nothing written yet; and with the database open.
        for written_before in [false, true] {
            let mut app = app_in(&dir, "x");
            app.load_or_start();
            assert!(app.saving.problem.is_none());
            if written_before {
                app.data.notes[0].title = "여기서 먼저".into();
                app.autosave(0., true);
                assert!(app.saving.error.is_empty(), "{}", app.saving.error);
            }
            let count = app.data.notes.len();
            let other = rusqlite::Connection::open(dir.join(DB)).unwrap();
            let rec: String = other
                .query_row("SELECT rec FROM notes WHERE id = 0", [], |r| r.get(0))
                .unwrap();
            other
                .execute(
                    "INSERT OR REPLACE INTO notes(id, rec) VALUES (?1, ?2)",
                    rusqlite::params![count as i64, rec],
                )
                .unwrap();
            other
                .execute("UPDATE meta SET value = 'other' WHERE key = 'rev'", [])
                .unwrap();
            drop(other);
            app.data.notes[0].title = "여기서 나중에".into();
            app.autosave(10., true);
            assert!(app.saving.replaced, "{}", app.saving.error);
            assert_ne!(title_of(&dir), "여기서 나중에");
            assert_eq!(read(&dir).unwrap().unwrap().notes.len(), count + 1);
            // The own version is kept beside it: at the end of the program,
            // or when the other one is opened right away.
            if written_before {
                app.open_replaced();
            } else {
                app.save_for_good(true);
                drop(app);
                app = app_in(&dir, "x");
                app.load_or_start();
            }
            assert!(app.saving.error.is_empty() && app.saving.problem.is_none());
            assert_eq!(app.data.notes.len(), count + 1);
            let r = app.saving.rescue.take().expect("kept");
            assert_eq!(
                read_file(&r.dir.join(DB)).unwrap().notes[0].title,
                "여기서 나중에"
            );
            drop(app);
            let _ = std::fs::remove_dir_all(r.dir);
        }
        let _ = std::fs::remove_dir_all(rescue_root());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_write_that_takes_long_counts_when_it_is_done_and_not_before() {
        let dir = temp(line!());
        let mut app = app_in(&dir, "처음");
        app.autosave(0., true);
        // The folder does not answer: the database is locked.
        let stuck = rusqlite::Connection::open(dir.join(DB)).unwrap();
        stuck.execute_batch("BEGIN IMMEDIATE").unwrap();
        app.data.notes[0].title = "둘째".into();
        app.saving.until = Some(Instant::now() + Duration::from_millis(200));
        app.autosave(10., true);
        assert!(app.saving.flight.is_some(), "it goes on");
        assert!(
            app.saving.error.contains("응답하지"),
            "{}",
            app.saving.error
        );
        // Written on meanwhile: nothing is sent before the answer.
        app.data.notes[0].title = "셋째".into();
        app.saving.until = None;
        app.save_soon();
        assert!(app.saving.flight.is_some());
        stuck.execute_batch("COMMIT").unwrap();
        drop(stuck);
        app.autosave(20., true);
        assert!(app.saving.error.is_empty(), "{}", app.saving.error);
        assert!(app.saving.flight.is_none());
        assert_eq!(title_of(&dir), "셋째");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_stuck_folder_leaves_time_for_the_copy_on_this_pc() {
        let dir = temp(line!());
        let mut app = app_in(&dir, "처음");
        app.autosave(0., true);
        let stuck = rusqlite::Connection::open(dir.join(DB)).unwrap();
        stuck.execute_batch("BEGIN IMMEDIATE").unwrap();
        app.data.notes[0].title = "꼭 남아야 할 글".into();
        let begun = Instant::now();
        app.save_for_good(false);
        assert!(
            begun.elapsed() < Duration::from_secs(3),
            "{:?}",
            begun.elapsed()
        );
        assert!(!app.saving.error.is_empty());
        let kept = std::fs::read_dir(rescue_root())
            .unwrap()
            .flatten()
            .find_map(|e| {
                let saved = read_file(&e.path().join(DB)).ok()?;
                (saved.notes[0].title == "꼭 남아야 할 글").then(|| e.path())
            });
        let kept = kept.expect("a copy on this PC");
        stuck.execute_batch("COMMIT").unwrap();
        drop(app);
        assert!(kept.starts_with(rescue_root()));
        let _ = std::fs::remove_dir_all(rescue_root());
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folder_with_memos_is_never_overwritten_without_asking() {
        let (a, b) = (temp(line!()), temp(line!() + 1));
        let mut other = app_in(&b, "다른 PC의 메모");
        other.autosave(0., true);
        drop(other);
        let mut app = app_in(&a, "여기 메모");
        app.autosave(0., true);
        app.change_folder(&b.display().to_string());
        assert!(matches!(app.saving.change, Some(Change::Ask { .. })));
        assert_eq!(app.saving_dir(), Some(a.clone()));
        // Opening them leaves both folders as they are.
        app.open_folder(b.display().to_string(), &b);
        app.saving.change = None;
        assert_eq!(app.data.notes[0].title, "다른 PC의 메모");
        assert_eq!(app.saving_dir(), Some(b.clone()));
        assert_eq!(read(&a).unwrap().unwrap().notes[0].title, "여기 메모");
        // A path that depends on where the program was started is refused.
        app.change_folder("메모");
        assert_eq!(app.saving_dir(), Some(b.clone()));
        assert!(app.desktop.last_action.contains("전체 경로"));
        drop(app);
        for d in [a, b] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
