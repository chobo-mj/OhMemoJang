//! The storage worker: validates raw captures, builds previews, owns the
//! SQLite connection and applies retention. Deletes and stores are handled in
//! one serial loop, so a delete can never be overtaken by a late insert.
use super::formats::*;
use super::store::{FormatRow, InsertError, ItemMeta, NewItem, Query, Store};
use super::{Cmd, Copied, Event, Policy, Raw, RestoreOutcome, Settings, Shared, WinCmd};
use eframe::egui;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn spawn(
    dir: PathBuf,
    shared: Arc<Shared>,
    rx: Receiver<Cmd>,
    tx: Sender<Event>,
    ctx: egui::Context,
    settings: Settings,
) {
    let guard = super::ThreadGuard::new(&shared);
    let _ = std::thread::Builder::new()
        .name("clipboard-store".into())
        .spawn(move || {
            // Declared first, so it is dropped last: after the database is closed.
            let _guard = guard;
            let mut w = Worker::open(dir, shared, tx, ctx, settings);
            w.run(rx);
        });
}

/// How long to wait before the history file is tried again.
const REOPEN: Duration = Duration::from_secs(10);

struct Worker {
    store: Option<Store>,
    path: PathBuf,
    /// The last time the file could not be opened, and why.
    failed: Option<(std::time::Instant, String)>,
    shared: Arc<Shared>,
    tx: Sender<Event>,
    ctx: egui::Context,
    policy: Policy,
    last_tidy: Option<chrono::NaiveDate>,
    tidy_path: PathBuf,
    /// Captures numbered up to this were made before the last delete-all.
    watermark: u64,
}

impl Worker {
    fn open(
        dir: PathBuf,
        shared: Arc<Shared>,
        tx: Sender<Event>,
        ctx: egui::Context,
        settings: Settings,
    ) -> Self {
        let mut w = Self {
            store: None,
            path: dir.join("clipboard.db"),
            failed: None,
            shared,
            tx,
            ctx,
            policy: settings.policy(),
            last_tidy: std::fs::read_to_string(dir.join("last-tidy.txt"))
                .ok()
                .and_then(|s| s.trim().parse().ok()),
            tidy_path: dir.join("last-tidy.txt"),
            watermark: 0,
        };
        w.open_file();
        w.tidy_if_due();
        w
    }

    /// Opens the history file. When that fails (a full disk, another program
    /// holding it) it is tried again from time to time.
    fn open_file(&mut self) {
        match Store::open(&self.path) {
            Ok((s, note)) => {
                self.store = Some(s);
                if let Some(n) = note {
                    let _ = self.tx.send(Event::Notice(n));
                } else if self.failed.is_some() {
                    let _ = self.tx.send(Event::Notice(String::new()));
                }
                let again = self.failed.take().is_some();
                if again {
                    self.stats();
                    self.emit(Event::Changed);
                }
            }
            Err(why) => {
                if self.failed.as_ref().is_none_or(|(_, last)| *last != why) {
                    self.emit(Event::Notice(format!(
                        "클립보드 기록 파일을 열 수 없어 지금은 기록하지 못해요. 다시 시도하고 있어요 ({why})"
                    )));
                }
                self.failed = Some((std::time::Instant::now(), why));
            }
        }
    }

    fn open_again_if_due(&mut self) {
        let due = self.store.is_none()
            && self
                .failed
                .as_ref()
                .is_none_or(|(at, _)| at.elapsed() >= REOPEN);
        if due {
            self.open_file();
        }
    }

    /// Runs a change on the history file; a failure is told, never swallowed.
    fn change<T>(&mut self, f: impl FnOnce(&mut Store) -> rusqlite::Result<T>) -> Option<T> {
        match f(self.store.as_mut()?) {
            Ok(v) => Some(v),
            Err(e) => {
                self.tell(&e);
                None
            }
        }
    }

    /// The message names the failure, never the content.
    fn tell(&self, e: &rusqlite::Error) {
        self.shared.counters.store_errors.fetch_add(1, Relaxed);
        let _ = self.tx.send(Event::Notice(format!(
            "클립보드 기록 파일에 쓰지 못했어요: {e}"
        )));
        self.ctx.request_repaint();
    }

    fn emit(&self, e: Event) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }

    fn tidy(&mut self) {
        let now = now_ms();
        let slot = noon_slot(chrono::Local::now().naive_local());
        let policy = self.policy;
        let mut changed = false;
        if let Some(s) = &mut self.store {
            match s.apply_retention(&policy, now) {
                Ok(n) => {
                    changed = n > 0;
                    self.last_tidy = Some(slot);
                    let _ = std::fs::write(&self.tidy_path, slot.to_string());
                }
                Err(_) => {
                    self.shared.counters.store_errors.fetch_add(1, Relaxed);
                }
            }
        }
        self.stats();
        if changed {
            self.emit(Event::Changed);
        }
    }

    fn tidy_if_due(&mut self) {
        let slot = noon_slot(chrono::Local::now().naive_local());
        if self.store.is_some() && self.last_tidy.is_none_or(|last| last < slot) {
            self.tidy();
        }
    }
    fn stats(&self) {
        if let Some(s) = &self.store {
            if let (Ok(count), Ok(bytes)) = (s.count(), s.total_bytes()) {
                self.emit(Event::Stats { count, bytes });
            }
        }
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        loop {
            self.open_again_if_due();
            self.tidy_if_due();
            let now = chrono::Local::now().naive_local();
            let next_noon = (noon_slot(now) + chrono::Duration::days(1))
                .and_hms_opt(12, 0, 0)
                .unwrap();
            let longest = if self.store.is_none() { 10_000 } else { 60_000 };
            let wait_ms = (next_noon - now).num_milliseconds().clamp(1, longest) as u64;
            match rx.recv_timeout(Duration::from_millis(wait_ms)) {
                // One bad item or request must not end the worker: nothing
                // would be collected after it.
                Ok(cmd) => {
                    let caught =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.handle(cmd)));
                    if caught.is_err() {
                        self.shared.counters.store_errors.fetch_add(1, Relaxed);
                        let _ = self.tx.send(Event::Notice(
                            "클립보드 기록 처리 중 오류가 있었어요. 수집은 계속돼요".into(),
                        ));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.tidy_if_due();
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::CaptureReady => self.drain(),
            Cmd::List { req, query } => self.list(req, query),
            Cmd::ListClipboy { req } => {
                let items = match &self.store {
                    Some(s) => s
                        .list(&Query {
                            limit: super::clipboy::MAX_ITEMS,
                            ..Default::default()
                        })
                        .unwrap_or_default(),
                    None => vec![],
                };
                self.emit(Event::ClipboyList { req, items });
            }
            Cmd::Grid(id) => self.grid(id),
            Cmd::Sample(text) => self.sample(&text),
            Cmd::Thumb(id) => self.thumb(id),
            Cmd::Detail(id) => self.detail(id),
            Cmd::Full(id) => self.full(id),
            Cmd::Take(item) => self.take(item),
            Cmd::Restore(id) => self.restore(id),
            Cmd::Comment(id, text) => {
                self.change(|s| s.set_comment(id, &text));
                self.emit(Event::Changed);
            }
            Cmd::Pin(id, on) => {
                self.change(|s| s.set_pinned(id, on));
                self.emit(Event::Changed);
            }
            Cmd::Delete(id) => {
                self.shared.epoch.fetch_add(1, Relaxed);
                self.change(|s| s.delete(id));
                self.after_delete();
            }
            Cmd::DeleteBefore(ms) => {
                self.shared.epoch.fetch_add(1, Relaxed);
                // Captures still waiting that match the range go too.
                self.shared.pending().retain(|r| r.captured_ms >= ms);
                self.change(|s| s.delete_before(ms));
                self.after_delete();
            }
            Cmd::ClearUnprotected { watermark } => {
                self.shared.epoch.fetch_add(1, Relaxed);
                self.watermark = self.watermark.max(watermark);
                self.shared.pending().clear();
                self.change(Store::delete_unprotected);
                self.after_delete();
            }
            Cmd::DeleteAll { watermark } => {
                self.shared.epoch.fetch_add(1, Relaxed);
                self.watermark = self.watermark.max(watermark);
                self.shared.pending().clear();
                self.change(Store::delete_all);
                self.after_delete();
            }
            Cmd::Policy { policy, sure } => {
                let goes = match &self.store {
                    Some(s) if !sure => s.would_delete(&policy, now_ms()).unwrap_or(0),
                    _ => 0,
                };
                if goes > 0 {
                    self.emit(Event::PolicyAsks(goes));
                    return;
                }
                self.policy = policy;
                self.emit(Event::PolicyTaken);
                self.tidy();
                self.emit(Event::Changed);
            }
        }
    }

    fn after_delete(&mut self) {
        if let Some(s) = &mut self.store {
            s.empty_log();
        }
        self.stats();
        self.emit(Event::Changed);
    }

    fn drain(&mut self) {
        let mut stored = false;
        loop {
            let raw = self.shared.pending().pop_front();
            let Some(raw) = raw else { break };
            stored |= self.store_one(raw);
        }
        if stored {
            self.stats();
            self.emit(Event::Changed);
        }
    }

    fn store_one(&mut self, raw: Raw) -> bool {
        // Stale: collection was stopped or restarted, or a delete-all came
        // after this capture was read.
        if raw.generation != self.shared.generation.load(Relaxed)
            || !self.shared.collecting.load(Relaxed)
            || raw.seq <= self.watermark
        {
            return false;
        }
        let Some(item) = build_item(raw) else {
            self.shared.counters.unsupported.fetch_add(1, Relaxed);
            return false;
        };
        let Some(store) = &mut self.store else {
            return false;
        };
        match store.insert_unless_repeat(
            &item,
            &Policy {
                retention_days: 0,
                ..self.policy
            },
            now_ms(),
        ) {
            Ok(_) => true,
            Err(InsertError::TooLarge) => {
                self.shared.counters.oversize.fetch_add(1, Relaxed);
                false
            }
            Err(InsertError::Db(e)) => {
                self.tell(&e);
                false
            }
        }
    }

    fn list(&mut self, req: u64, mut query: Query) {
        let want = query.limit;
        query.limit = want + 1;
        let append = query.after.is_some();
        let found = self.store.as_ref().map(|s| s.list(&query));
        let mut items = match found {
            Some(Ok(items)) => items,
            Some(Err(e)) => {
                self.tell(&e);
                vec![]
            }
            None => vec![],
        };
        let has_more = items.len() > want;
        items.truncate(want);
        self.emit(Event::List {
            req,
            items: items as Vec<ItemMeta>,
            has_more,
            append,
        });
    }

    fn thumb(&mut self, id: i64) {
        let Some(s) = &self.store else { return };
        if let Ok(Some(png)) = s.preview(id, "thumb") {
            if let Some((w, h, rgba)) = png_to_rgba(&png) {
                self.emit(Event::Thumb {
                    id,
                    size: [w as usize, h as usize],
                    rgba,
                });
            }
        }
    }

    fn detail(&mut self, id: i64) {
        let Some(s) = &self.store else { return };
        let text_full = s
            .format(id, K_TEXT)
            .ok()
            .flatten()
            .and_then(|b| utf16le_to_string(&b));
        // A larger table is read from the stored HTML (or cell text) now,
        // not kept in the database.
        let from_html =
            s.format(id, K_HTML)
                .ok()
                .flatten()
                .and_then(|b| validate_html(&b))
                .and_then(|h| {
                    html_table_with(&h.fragment, DETAIL_ROWS, DETAIL_COLS, DETAIL_CELL_CHARS)
                        .or_else(|| {
                            h.document.as_deref().and_then(|d| {
                                html_table_with(d, DETAIL_ROWS, DETAIL_COLS, DETAIL_CELL_CHARS)
                            })
                        })
                });
        let table = from_html
            .or_else(|| {
                text_full.as_deref().filter(|t| looks_like_tsv(t)).map(|t| {
                    trim_grid_with(parse_tsv(t), DETAIL_ROWS, DETAIL_COLS, DETAIL_CELL_CHARS)
                })
            })
            .or_else(|| {
                s.preview(id, "table")
                    .ok()
                    .flatten()
                    .and_then(|b| serde_json::from_slice::<Vec<Vec<String>>>(&b).ok())
                    .map(|g| {
                        let (r, c) = (g.len(), g.iter().map(Vec::len).max().unwrap_or(0));
                        (g, r, c)
                    })
            });
        let text = text_full.map(|t| crate::whole_prefix(&t, 20_000).to_owned());
        self.emit(Event::Detail { id, text, table });
    }

    /// The top left of a copied table, for the small picture in 클립보이.
    fn grid(&mut self, id: i64) {
        let Some(s) = &self.store else { return };
        let cells = s
            .preview(id, "table")
            .ok()
            .flatten()
            .and_then(|b| serde_json::from_slice::<Vec<Vec<String>>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .take(4)
            .map(|row| {
                row.into_iter()
                    .take(4)
                    .map(|c| c.chars().take(6).collect())
                    .collect()
            })
            .collect();
        self.emit(Event::Grid { id, cells });
    }

    /// Stores `text` as if it had been copied (the tutorial's practice item),
    /// whether or not collection is on.
    fn sample(&mut self, text: &str) {
        let raw = Raw {
            seq: 0,
            generation: 0,
            captured_ms: now_ms(),
            reduced: false,
            formats: vec![(K_TEXT, string_to_utf16le(text))],
        };
        let (Some(item), Some(store)) = (build_item(raw), &mut self.store) else {
            return;
        };
        if store
            .insert_unless_repeat(
                &item,
                &Policy {
                    retention_days: 0,
                    ..self.policy
                },
                now_ms(),
            )
            .is_ok()
        {
            self.stats();
            self.emit(Event::Changed);
        }
    }

    fn pixels(&self, id: i64) -> Option<(u32, u32, Vec<u8>)> {
        let format = |key| self.store.as_ref()?.format(id, key).ok().flatten();
        let png = format(K_PNG).and_then(|b| png_to_rgba(&b));
        png.or_else(|| {
            [K_DIBV5, K_DIB].into_iter().find_map(|key| {
                let b = format(key)?;
                let d = validate_dib(&b)?;
                Some((d.width, d.height, dib_to_rgba(&b, &d)))
            })
        })
    }

    /// Everything of an item that a memo can hold.
    fn take(&mut self, item: ItemMeta) {
        let format = |key| self.store.as_ref()?.format(item.id, key).ok().flatten();
        let html = format(K_HTML).and_then(|b| validate_html(&b));
        let picture = (item.kind == "image")
            .then(|| self.pixels(item.id))
            .flatten();
        let copied = Copied {
            text: format(K_TEXT).and_then(|b| utf16le_to_string(&b)),
            html: html.map(|h| h.document.unwrap_or(h.fragment)),
            picture: picture.map(|(w, h, px)| ([w as usize, h as usize], px)),
            kind: item.kind,
            summary: item.summary,
        };
        let any = copied.text.is_some() || copied.html.is_some() || copied.picture.is_some();
        self.emit(Event::Taken(any.then_some(copied)));
    }

    /// Decodes the stored image once, scaled to the preview size.
    fn full(&mut self, id: i64) {
        if let Some((w, h, px)) = self.pixels(id) {
            if let Some((w, h, px)) = fit_rgba(w, h, px, FULL_PREVIEW_SIDE) {
                self.emit(Event::Full {
                    id,
                    size: [w as usize, h as usize],
                    rgba: px,
                });
            }
        }
    }

    fn restore(&mut self, id: i64) {
        // Read now; the clipboard thread checks the epoch again right
        // before it publishes anything.
        let epoch = self.shared.epoch.load(Relaxed);
        match self.store.as_ref().map(|s| s.formats(id)) {
            Some(Ok(mut f)) if !f.is_empty() => {
                add_bitmap(&mut f);
                super::win::post(&self.shared, WinCmd::Restore { formats: f, epoch })
            }
            _ => self.emit(Event::Restored {
                outcome: RestoreOutcome::NotTouched("항목을 읽을 수 없어요".into()),
            }),
        }
    }
}

/// Most programs paste a bitmap and do not know PNG: one is made from it.
fn add_bitmap(formats: &mut Vec<(String, Vec<u8>)>) {
    if formats.iter().any(|(k, _)| k == K_DIBV5 || k == K_DIB) {
        return;
    }
    let made = formats
        .iter()
        .find(|(k, _)| k == K_PNG)
        .and_then(|(_, data)| png_to_rgba(data))
        .map(|(w, h, px)| rgba_to_dibv5(w, h, &px));
    if let Some(dib) = made {
        formats.push((K_DIBV5.into(), dib));
    }
}

/// Validates a raw capture and builds the item to store. `None` when no
/// supported, valid format is left.
pub fn build_item(raw: Raw) -> Option<NewItem> {
    let mut reduced = raw.reduced;
    let mut text: Option<String> = None;
    let mut html: Option<Html> = None;
    let mut url: Option<String> = None;
    let mut png: Option<(Vec<u8>, u32, u32)> = None;
    let mut dib: Option<(&'static str, Vec<u8>, Dib)> = None;
    for (key, data) in raw.formats {
        match key {
            K_TEXT => match utf16le_to_string(&data) {
                Some(s) if s.is_empty() => {}
                Some(s) => text = Some(s),
                None => reduced = true,
            },
            K_HTML => match validate_html(&data) {
                Some(h) => html = Some(h),
                None => reduced = true,
            },
            K_URL => url = utf16le_to_string(&data).filter(|u| is_link(u)),
            K_PNG => match validate_png(&data) {
                Some((w, h)) => png = Some((data, w, h)),
                None => reduced = true,
            },
            K_DIBV5 | K_DIB => match validate_dib(&data) {
                Some(d) => {
                    if dib.is_none() || key == K_DIBV5 {
                        dib = Some((key, data, d));
                    }
                }
                None => reduced = true,
            },
            _ => {}
        }
    }

    // Table: HTML table, else text that looks like a copied cell range.
    let table = html
        .as_ref()
        .and_then(|h| {
            html_table(&h.fragment).or_else(|| h.document.as_deref().and_then(html_table))
        })
        .or_else(|| {
            text.as_deref()
                .filter(|t| looks_like_tsv(t))
                .map(|t| trim_grid(parse_tsv(t)))
        })
        // One cell is just its text.
        .filter(|(_, rows, cols)| rows * cols > 1);
    let is_table = table.is_some();

    // Fallback text for HTML-only and URL-only copies.
    let mut derived_text = false;
    if text.is_none() {
        if let Some(h) = &html {
            let t = html_to_text(&h.fragment);
            if !t.is_empty() {
                text = Some(t);
                derived_text = true;
            }
        }
    }
    if text.is_none() {
        if let Some(u) = &url {
            text = Some(u.clone());
            derived_text = true;
        }
    }

    // Images are not kept for table copies (Excel offers a picture too).
    let image = !is_table && (png.is_some() || dib.is_some());
    let mut formats: Vec<FormatRow> = vec![];
    let mut previews: Vec<(&'static str, Vec<u8>)> = vec![];
    let mut dims = (0u32, 0u32);
    if let Some(h) = &html {
        formats.push(FormatRow {
            key: K_HTML.into(),
            derived: false,
            data: h.bytes.clone(),
        });
    }
    if image {
        // Kept as PNG only. The bitmap other programs ask for is made again
        // when the item is put back on the clipboard.
        let mut pixels = None;
        if let Some((data, w, h)) = png {
            dims = (w, h);
            pixels = png_to_rgba(&data);
            reduced |= pixels.is_none();
            formats.push(FormatRow {
                key: K_PNG.into(),
                derived: false,
                data,
            });
        } else if let Some((key, data, d)) = dib {
            dims = (d.width, d.height);
            let px = dib_to_rgba(&data, &d);
            let packed = rgba_to_png(d.width, d.height, &px);
            formats.push(match packed {
                Some(png) => FormatRow {
                    key: K_PNG.into(),
                    derived: true,
                    data: png,
                },
                None => FormatRow {
                    key: key.into(),
                    derived: false,
                    data,
                },
            });
            pixels = Some((d.width, d.height, px));
        }
        if let Some((w, h, px)) = pixels {
            if let Some(t) = thumbnail_png(w, h, px) {
                previews.push(("thumb", t));
            }
        }
    }
    if let Some(u) = &url {
        formats.push(FormatRow {
            key: K_URL.into(),
            derived: false,
            data: string_to_utf16le(u),
        });
    }
    if let Some(t) = &text {
        formats.push(FormatRow {
            key: K_TEXT.into(),
            derived: derived_text,
            data: string_to_utf16le(t),
        });
    }
    if formats.is_empty() {
        return None;
    }

    let (kind, summary, meta) = if let Some((grid, r, c)) = &table {
        let first = grid.first().map(|row| row.join(" | ")).unwrap_or_default();
        ("table", summarize(&first, 120), format!("{r}×{c}"))
    } else if image {
        (
            "image",
            format!("이미지 {}×{}", dims.0, dims.1),
            format!("{}×{}", dims.0, dims.1),
        )
    } else if text.as_deref().is_some_and(is_link) || url.is_some() {
        let u = url.clone().or(text.clone()).unwrap_or_default();
        ("link", summarize(&u, 160), String::new())
    } else {
        let t = text.as_deref().unwrap_or("");
        (
            "text",
            summarize(t, 120),
            format!("{}자", t.chars().count()),
        )
    };
    if let Some((grid, _, _)) = &table {
        if let Ok(j) = serde_json::to_vec(grid) {
            previews.push(("table", j));
        }
    }
    let search_text = match (&text, kind) {
        (Some(t), _) => crate::whole_prefix(t, 2000).to_owned(),
        _ => summary.clone(),
    };
    Some(NewItem {
        captured_ms: raw.captured_ms,
        kind,
        summary,
        search_text,
        meta,
        reduced,
        formats,
        previews,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(formats: Vec<(&'static str, Vec<u8>)>) -> Raw {
        Raw {
            seq: 1,
            generation: 1,
            captured_ms: 5,
            reduced: false,
            formats,
        }
    }
    fn u16s(s: &str) -> Vec<u8> {
        let mut v = string_to_utf16le(s);
        v.extend([0, 0]);
        v
    }

    #[test]
    fn an_item_is_taken_whole_for_a_memo() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut w = Worker {
            store: Some(Store::memory()),
            path: PathBuf::new(),
            failed: None,
            shared: Arc::new(Shared::new()),
            tx,
            ctx: egui::Context::default(),
            policy: Policy::default(),
            last_tidy: None,
            tidy_path: PathBuf::new(),
            watermark: 0,
        };
        let page = "<html><style>.a{color:red}</style><body><!--StartFragment--><table>\
                    <tr><td class=a>가</td><td>나</td></tr></table><!--EndFragment--></body></html>";
        let head = |a: usize, b: usize, c: usize, d: usize| {
            format!(
                "Version:0.9\r\nStartHTML:{a:08}\r\nEndHTML:{b:08}\r\n\
                 StartFragment:{c:08}\r\nEndFragment:{d:08}\r\n"
            )
        };
        let at = head(0, 0, 0, 0).len();
        let from = at + page.find("<table").unwrap();
        let to = at + page.find("<!--End").unwrap();
        let html = head(at, at + page.len(), from, to) + page;
        let picture = rgba_to_png(2, 1, &[9, 8, 7, 255, 1, 2, 3, 255]).unwrap();
        let copies = [
            vec![(K_TEXT, u16s("가\t나")), (K_HTML, html.into_bytes())],
            vec![(K_PNG, picture)],
        ];
        for (n, formats) in copies.into_iter().enumerate() {
            let item = build_item(raw(formats)).unwrap();
            let store = w.store.as_mut().unwrap();
            store.insert(&item, &Policy::default(), n as i64).unwrap();
        }
        let query = Query {
            limit: 10,
            ..Default::default()
        };
        let list = w.store.as_ref().unwrap().list(&query).unwrap();
        for item in list {
            w.take(item.clone());
            let Ok(Event::Taken(Some(copied))) = rx.try_recv() else {
                panic!("nothing was taken of {}", item.kind);
            };
            assert_eq!(copied.kind, item.kind);
            if item.kind == "table" {
                assert_eq!(copied.text.as_deref(), Some("가\t나"));
                assert!(copied.html.unwrap().contains(".a{color:red}"), "its styles");
                assert!(copied.picture.is_none());
            } else {
                let pixels = vec![9, 8, 7, 255, 1, 2, 3, 255];
                assert_eq!(copied.picture, Some(([2, 1], pixels)));
            }
            // Deleted meanwhile.
            w.take(ItemMeta { id: 99, ..item });
            assert!(matches!(rx.try_recv(), Ok(Event::Taken(None))));
        }
    }

    #[test]
    fn plain_text_and_link() {
        let it = build_item(raw(vec![(K_TEXT, u16s("안녕 😀\n둘째 줄"))])).unwrap();
        assert_eq!(it.kind, "text");
        assert_eq!(it.summary, "안녕 😀");
        let it = build_item(raw(vec![(K_TEXT, u16s("https://example.com/x"))])).unwrap();
        assert_eq!(it.kind, "link");
    }

    #[test]
    fn tsv_text_is_a_table_and_keeps_raw_text() {
        let it = build_item(raw(vec![(K_TEXT, u16s("a\tb\r\n1\t2\r\n"))])).unwrap();
        assert_eq!(it.kind, "table");
        assert_eq!(it.meta, "2×2");
        let stored =
            utf16le_to_string(&it.formats.iter().find(|f| f.key == "text").unwrap().data).unwrap();
        assert_eq!(stored, "a\tb\r\n1\t2\r\n");
    }

    #[test]
    fn a_single_cell_is_listed_as_its_text() {
        let body = "<html><body><!--StartFragment--><table><tr><td>1,250</td></tr></table><!--EndFragment--></body></html>";
        let start = 105 + "<html><body><!--StartFragment-->".len();
        let end = start + "<table><tr><td>1,250</td></tr></table>".len();
        let head = format!(
            "Version:0.9\r\nStartHTML:{:010}\r\nEndHTML:{:010}\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n",
            105,
            105 + body.len()
        );
        let html = format!("{head}{body}").into_bytes();
        let it = build_item(raw(vec![(K_TEXT, u16s("1,250\r\n")), (K_HTML, html)])).unwrap();
        assert_eq!((it.kind, it.summary.as_str()), ("text", "1,250"));
        assert_eq!(it.formats.len(), 2, "the format is still put back with it");
    }

    #[test]
    fn invalid_formats_are_dropped_and_flagged() {
        let it = build_item(raw(vec![(K_TEXT, u16s("ok")), (K_DIB, vec![1, 2, 3])])).unwrap();
        assert!(it.reduced);
        assert_eq!(it.formats.len(), 1);
        assert!(build_item(raw(vec![(K_DIB, vec![1, 2, 3])])).is_none());
    }

    #[test]
    fn a_picture_is_kept_as_png_and_put_back_as_a_bitmap_too() {
        let px = vec![1, 2, 3, 255, 4, 5, 6, 255];
        let png = thumbnail_png(2, 1, px.clone()).unwrap();
        for given in [(K_PNG, png), (K_DIBV5, rgba_to_dibv5(2, 1, &px))] {
            let it = build_item(raw(vec![given])).unwrap();
            assert_eq!(it.kind, "image");
            assert_eq!(it.meta, "2×1");
            assert_eq!(it.previews[0].0, "thumb");
            let keys: Vec<&str> = it.formats.iter().map(|f| f.key.as_str()).collect();
            assert_eq!(keys, ["png"]);
            let mut out: Vec<(String, Vec<u8>)> =
                it.formats.into_iter().map(|f| (f.key, f.data)).collect();
            add_bitmap(&mut out);
            assert_eq!(out.len(), 2);
            let d = validate_dib(&out[1].1).unwrap();
            assert_eq!(dib_to_rgba(&out[1].1, &d), px);
        }
        // An item stored by an older version already has its bitmap.
        let mut old = vec![("dib".to_owned(), vec![1]), ("png".to_owned(), vec![2])];
        add_bitmap(&mut old);
        assert_eq!(old.len(), 2);
    }
}

/// The most recent local noon, including the previous day before noon.
fn noon_slot(now: chrono::NaiveDateTime) -> chrono::NaiveDate {
    use chrono::Timelike;
    now.date() - chrono::Duration::days(i64::from(now.hour() < 12))
}

#[cfg(test)]
mod noon_tests {
    use super::*;
    #[test]
    fn noon_rollover_and_startup_catchup() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        assert_eq!(
            noon_slot(day.and_hms_opt(11, 59, 59).unwrap()),
            day.pred_opt().unwrap()
        );
        assert_eq!(noon_slot(day.and_hms_opt(12, 0, 0).unwrap()), day);
        assert_eq!(noon_slot(day.and_hms_opt(23, 59, 59).unwrap()), day);
    }
}
