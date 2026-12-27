//! Writes to the data folder on a thread of its own: a slow disk or an
//! unreachable server never holds up a window. One write is under way at a
//! time; the frame loop sends the next one when it knows how the last ended.
use super::{
    open, place,
    place::{Owner, Refused},
    write, write_picture, NoteRec, Saved,
};
use rusqlite::OptionalExtension;
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

/// What tells one state of a database from another.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Base {
    /// The database's own, given once.
    id: Option<String>,
    /// Of its last write: another one means that somebody else wrote.
    rev: Option<String>,
}
impl Base {
    pub fn of(db: &rusqlite::Connection) -> Result<Self, String> {
        let one = |key: &str| {
            db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())
        };
        Ok(Self {
            id: one("id")?,
            rev: one("rev")?,
        })
    }
}
/// The state that this program read or wrote last.
struct Known {
    base: Base,
    /// Of a write that failed: it may have got there all the same, with only
    /// the answer lost.
    tried: Option<String>,
}
impl Known {
    fn fits(&self, now: &Base) -> bool {
        now.id == self.base.id
            && (now.rev == self.base.rev || (now.rev.is_some() && now.rev == self.tried))
    }
}

/// What changed since the last write.
#[derive(Default)]
pub(super) struct Job {
    pub notes: Vec<(usize, NoteRec)>,
    /// How many memos there are: rows after them go.
    pub count: usize,
    pub meta: Option<Saved>,
    /// Pictures not yet in the images folder.
    pub pictures: Vec<NewPicture>,
    /// Everything there is, so it can also go into an empty database.
    pub whole: bool,
}
pub(super) struct NewPicture {
    pub name: String,
    pub size: [usize; 2],
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Failure {
    /// The database is not as this program left it (another PC wrote to it
    /// while this one slept, another disk under the same letter, a restored
    /// folder): nothing was written.
    Replaced,
    /// It is gone, an empty one is in its place: everything has to be
    /// written.
    Empty,
    Refused(Refused),
    Other(String),
}
impl From<String> for Failure {
    fn from(e: String) -> Self {
        Self::Other(e)
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Replaced => {
                f.write_str("저장 폴더의 메모가 다른 곳에서 바뀌었어요. 종료했다가 다시 켜 주세요")
            }
            Self::Empty => f.write_str("저장 폴더가 비어 있어요"),
            Self::Refused(Refused::InUse(who) | Refused::Elsewhere(who)) => {
                write!(f, "{who}에서 이 폴더를 쓰고 있어요")
            }
            Self::Other(e) => f.write_str(e),
        }
    }
}

enum Order {
    /// Look at the folder and keep others from it.
    Open(bool),
    Save(Box<Job>),
    Backup(chrono::NaiveDateTime),
}
pub(super) enum Done {
    Saved(Result<(), Failure>),
    BackedUp(Result<bool, String>),
}

pub(super) struct Writer {
    dir: PathBuf,
    orders: Option<mpsc::Sender<Order>>,
    done: mpsc::Receiver<Done>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// It did not answer in time: it may be stuck in a call to a server.
    late: Cell<bool>,
}

impl Writer {
    /// `owner`: the folder if it was taken already; it stays taken for as
    /// long as there is a writer. `base`: what was read from its database.
    pub fn start(dir: &Path, owner: Option<Owner>, base: Option<Base>) -> Self {
        let (orders, todo) = mpsc::channel();
        let (tell, done) = mpsc::channel();
        let place = dir.to_path_buf();
        let known = base.map(|base| Known { base, tried: None });
        let thread = std::thread::Builder::new()
            .name("save".into())
            .spawn(move || work(&place, owner, known, &todo, &tell))
            .ok();
        Self {
            dir: dir.to_path_buf(),
            orders: Some(orders),
            done,
            thread,
            late: Cell::new(false),
        }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    fn send(&self, order: Order) {
        if let Some(orders) = &self.orders {
            // A thread that is gone answers nothing: seen by `wait`.
            let _ = orders.send(order);
        }
    }
    /// Takes the folder and opens its database.
    pub fn open(&self, anyway: bool) -> Result<(), Failure> {
        self.send(Order::Open(anyway));
        self.wait_saved(Duration::from_secs(60))
    }
    pub fn save(&self, job: Job) {
        self.send(Order::Save(Box::new(job)));
    }
    pub fn backup(&self, now: chrono::NaiveDateTime) {
        self.send(Order::Backup(now));
    }
    pub fn try_done(&self) -> Option<Done> {
        self.done.try_recv().ok()
    }
    /// How the write under way ended; `None` when it takes longer.
    pub fn wait(&self, longest: Duration) -> Option<Done> {
        let answer = self.done.recv_timeout(longest);
        self.late
            .set(matches!(answer, Err(mpsc::RecvTimeoutError::Timeout)));
        match answer {
            Ok(done) => Some(done),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Done::Saved(Err(Failure::Other(
                "저장 작업이 멈췄어요".into(),
            )))),
        }
    }
    fn wait_saved(&self, longest: Duration) -> Result<(), Failure> {
        loop {
            match self.wait(longest) {
                Some(Done::Saved(result)) => return result,
                Some(Done::BackedUp(_)) => {}
                None => return Err(Failure::Other("저장 폴더가 응답하지 않아요".into())),
            }
        }
    }
    /// Closes the database, which also takes its log into it. `wait`: until
    /// that is done; not for a folder that does not answer.
    pub fn close(mut self, wait: bool) {
        if !wait {
            self.thread = None;
        }
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.orders = None;
        // One that is stuck ends when Windows gives up its call.
        let thread = self.thread.take().filter(|_| !self.late.get());
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}

fn work(
    dir: &Path,
    mut owner: Option<Owner>,
    mut known: Option<Known>,
    todo: &mpsc::Receiver<Order>,
    tell: &mpsc::Sender<Done>,
) {
    let mut opened: Option<rusqlite::Connection> = None;
    for order in todo {
        let done = match order {
            Order::Open(anyway) => {
                opened = None;
                let result = open_again(dir, &mut owner, &mut known, anyway);
                Done::Saved(result.map(|db| opened = Some(db)))
            }
            Order::Save(job) => {
                // A fault in one write must not end all of them.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    save(dir, &mut owner, &mut opened, &mut known, &job)
                }))
                .unwrap_or_else(|_| Err(Failure::Other("저장하다가 문제가 생겼어요".into())));
                if result.is_err() {
                    // Opened anew next time: the folder may have been away.
                    opened = None;
                }
                Done::Saved(result)
            }
            Order::Backup(now) => Done::BackedUp(super::auto_backup(dir, now)),
        };
        if tell.send(done).is_err() {
            break;
        }
        crate::wake::now();
    }
}

fn open_again(
    dir: &Path,
    owner: &mut Option<Owner>,
    known: &mut Option<Known>,
    anyway: bool,
) -> Result<rusqlite::Connection, Failure> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    match owner {
        Some(owner) => owner.keep(dir, anyway).map_err(Failure::Refused)?,
        None => *owner = Some(Owner::take(dir, anyway).map_err(Failure::Refused)?),
    }
    let db = open(dir)?;
    let mut now = Base::of(&db)?;
    let written: i64 = db
        .query_row(
            "SELECT count(*) FROM meta WHERE key = 'workspace'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if let Some(before) = known {
        if now.id.is_none() && before.base.id.is_some() && written == 0 {
            *known = None;
            return Err(Failure::Empty);
        }
        if !before.fits(&now) {
            return Err(Failure::Replaced);
        }
    }
    if now.id.is_none() {
        let new = super::new_id();
        db.execute("INSERT INTO meta(key, value) VALUES ('id', ?1)", [&new])
            .map_err(|e| e.to_string())?;
        now.id = Some(new);
    }
    *known = Some(Known {
        base: now,
        tried: None,
    });
    Ok(db)
}

fn save(
    dir: &Path,
    owner: &mut Option<Owner>,
    opened: &mut Option<rusqlite::Connection>,
    known: &mut Option<Known>,
    job: &Job,
) -> Result<(), Failure> {
    if opened.is_none() {
        match open_again(dir, owner, known, false) {
            Ok(db) => *opened = Some(db),
            // The whole of it can go anywhere that is empty.
            Err(Failure::Empty) if job.whole => {
                *opened = Some(open_again(dir, owner, known, false)?);
            }
            Err(e) => return Err(e),
        }
    }
    let (Some(db), Some(known)) = (opened, known) else {
        return Err(Failure::Empty);
    };
    for p in &job.pictures {
        write_picture(dir, p).map_err(|e| format!("그림을 저장하지 못했어요: {e}"))?;
    }
    let notes: Vec<(usize, &NoteRec)> = job.notes.iter().map(|(i, r)| (*i, r)).collect();
    // Looked at and written in one go: nobody comes in between.
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if !known.fits(&Base::of(&tx)?) {
        return Err(Failure::Replaced);
    }
    let rev = write(&tx, &notes, job.count, job.meta.as_ref())?;
    known.tried = Some(rev.clone());
    tx.commit().map_err(|e| e.to_string())?;
    known.base.rev = Some(rev);
    Ok(())
}

/// Whether the folder's database can keep SQLite's faster log beside it.
pub(super) fn journal(dir: &Path) -> &'static str {
    if place::local(dir) {
        "WAL"
    } else {
        "TRUNCATE"
    }
}
