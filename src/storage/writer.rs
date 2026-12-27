//! Writes to the data folder on a thread of its own: a slow disk or an
//! unreachable server never holds up a window. One write is under way at a
//! time; the frame loop sends the next one when it knows how the last ended.
use super::{
    open, place,
    place::{Owner, Refused},
    write, write_picture, NoteRec, Saved,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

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
    /// The database is not the one that was written to before (another disk
    /// under the same letter, a restored folder): nothing was written.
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
            Self::Replaced => f.write_str("저장 폴더에 다른 메모가 들어 있습니다"),
            Self::Empty => f.write_str("저장 폴더가 비어 있습니다"),
            Self::Refused(Refused::InUse(who) | Refused::Elsewhere(who)) => {
                write!(f, "{who}에서 이 폴더를 쓰고 있습니다")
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
}

impl Writer {
    pub fn start(dir: &Path) -> Self {
        let (orders, todo) = mpsc::channel();
        let (tell, done) = mpsc::channel();
        let place = dir.to_path_buf();
        let thread = std::thread::Builder::new()
            .name("save".into())
            .spawn(move || work(&place, &todo, &tell))
            .ok();
        Self {
            dir: dir.to_path_buf(),
            orders: Some(orders),
            done,
            thread,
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
        match self.done.recv_timeout(longest) {
            Ok(done) => Some(done),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Done::Saved(Err(Failure::Other(
                "저장 작업이 멈췄습니다".into(),
            )))),
        }
    }
    fn wait_saved(&self, longest: Duration) -> Result<(), Failure> {
        loop {
            match self.wait(longest) {
                Some(Done::Saved(result)) => return result,
                Some(Done::BackedUp(_)) => {}
                None => return Err(Failure::Other("저장 폴더가 응답하지 않습니다".into())),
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
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Open {
    db: rusqlite::Connection,
    _owner: Owner,
}

fn work(dir: &Path, todo: &mpsc::Receiver<Order>, tell: &mpsc::Sender<Done>) {
    let mut opened: Option<Open> = None;
    // Which database this is, once known.
    let mut known: Option<String> = None;
    for order in todo {
        let done = match order {
            Order::Open(anyway) => {
                opened = None;
                let result = open_again(dir, &mut known, anyway);
                Done::Saved(result.map(|o| opened = Some(o)))
            }
            Order::Save(job) => {
                let result = save(dir, &mut opened, &mut known, &job);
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

fn open_again(dir: &Path, known: &mut Option<String>, anyway: bool) -> Result<Open, Failure> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let owner = Owner::take(dir, anyway).map_err(Failure::Refused)?;
    let db = open(dir)?;
    let err = |e: rusqlite::Error| Failure::Other(e.to_string());
    let id = |db: &rusqlite::Connection| {
        db.query_row("SELECT value FROM meta WHERE key = 'id'", [], |r| {
            r.get::<_, String>(0)
        })
        .ok()
    };
    let empty = db
        .query_row(
            "SELECT count(*) FROM meta WHERE key = 'workspace'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(err)?
        == 0;
    match (&*known, id(&db)) {
        (Some(before), Some(now)) if *before != now => return Err(Failure::Replaced),
        (Some(_), None) if empty => {
            *known = None;
            return Err(Failure::Empty);
        }
        (Some(before), None) => {
            // Put back from a copy made before it had an id.
            let _ = before;
            return Err(Failure::Replaced);
        }
        (_, Some(now)) => *known = Some(now),
        (None, None) => {
            let new = super::new_id();
            db.execute("INSERT INTO meta(key, value) VALUES ('id', ?1)", [&new])
                .map_err(err)?;
            *known = Some(new);
        }
    }
    Ok(Open { db, _owner: owner })
}

fn save(
    dir: &Path,
    opened: &mut Option<Open>,
    known: &mut Option<String>,
    job: &Job,
) -> Result<(), Failure> {
    if opened.is_none() {
        match open_again(dir, known, false) {
            Ok(o) => *opened = Some(o),
            // The whole of it can go anywhere that is empty.
            Err(Failure::Empty) if job.whole => {
                *opened = Some(open_again(dir, known, false)?);
            }
            Err(e) => return Err(e),
        }
    }
    let Some(open) = opened else {
        return Err(Failure::Empty);
    };
    for p in &job.pictures {
        write_picture(dir, p).map_err(|e| format!("그림을 저장하지 못했습니다: {e}"))?;
    }
    let notes: Vec<(usize, &NoteRec)> = job.notes.iter().map(|(i, r)| (*i, r)).collect();
    write(&mut open.db, &notes, job.count, job.meta.as_ref())?;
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
