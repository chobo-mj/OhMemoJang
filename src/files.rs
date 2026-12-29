//! The file windows of Windows and other slow work, each on a thread of its
//! own: while they last the stickers, the calendar and the alarms go on.
//! What comes of them is used at the start of a later frame.
use crate::App;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Something for the program to do once another thread is done.
pub type Job = Box<dyn FnOnce(&mut App) + Send>;

pub struct Jobs {
    done: Sender<Job>,
    waiting: Receiver<Job>,
    /// A file window is open.
    asking: bool,
}

impl Default for Jobs {
    fn default() -> Self {
        let (done, waiting) = channel();
        Self {
            done,
            waiting,
            asking: false,
        }
    }
}

impl Jobs {
    pub fn asking(&self) -> bool {
        self.asking
    }
}

/// What a file window is for.
#[derive(Clone, Copy)]
pub enum Pick {
    Folder,
    Open,
    Save,
}

impl App {
    /// Opens a file window over the window in use. `then` gets the path the
    /// user picked, and is not called when there is none.
    pub fn ask_file(
        &mut self,
        ctx: &egui::Context,
        pick: Pick,
        dialog: rfd::FileDialog,
        then: impl FnOnce(&mut App, PathBuf) + Send + 'static,
    ) {
        if cfg!(test) {
            // No window opens on the screen of whoever runs the tests.
            return;
        }
        if self.jobs.asking {
            self.toast = "열려 있는 파일 창을 먼저 닫아 주세요".into();
            return;
        }
        // The window it belongs to waits behind it; all others stay usable.
        // One asked for in a dialog belongs to that, which lies over all.
        let owner = crate::ui::dialog_window(ctx);
        let owner = owner.or_else(|| crate::chrome::host(ctx).map(|h| h.hwnd));
        let dialog = match owner {
            Some(owner) => dialog.set_parent(&Owner(owner)),
            None => dialog,
        };
        let started = self.work("file-window", move || {
            let picked = match pick {
                Pick::Folder => dialog.pick_folder(),
                Pick::Open => dialog.pick_file(),
                Pick::Save => dialog.save_file(),
            };
            Box::new(move |app| {
                app.jobs.asking = false;
                if let Some(path) = picked {
                    then(app, path);
                }
            })
        });
        self.jobs.asking = started;
    }

    /// Runs `work` on a thread of its own, then what it returns here. False
    /// when Windows gives no thread.
    pub fn work(&self, name: &str, work: impl FnOnce() -> Job + Send + 'static) -> bool {
        let done = self.jobs.done.clone();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _ = done.send(work());
                crate::wake::now();
            })
            .is_ok()
    }

    /// Takes over what other threads finished since the last frame.
    pub fn finish_jobs(&mut self) {
        while let Ok(job) = self.jobs.waiting.try_recv() {
            job(self);
        }
    }
}

/// A window of this program, as the file windows want to have it.
struct Owner(isize);

impl raw_window_handle::HasWindowHandle for Owner {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle};
        let hwnd = std::num::NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(hwnd));
        // SAFETY: only handed on to Windows, which checks it.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl raw_window_handle::HasDisplayHandle for Owner {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_on_another_thread_comes_back_in_a_later_frame() {
        let mut app = App::sample(chrono::Local::now().date_naive());
        let here = std::thread::current().id();
        assert!(app.work("test", move || {
            let there = std::thread::current().id();
            Box::new(move |app| {
                assert!(there != here && std::thread::current().id() == here);
                app.toast = "끝".into();
            })
        }));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.toast != "끝" && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.finish_jobs();
        }
        assert_eq!(app.toast, "끝");
    }
}
