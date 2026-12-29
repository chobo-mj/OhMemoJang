//! Records our writes even when the clipboard backend uses a null owner window.
use eframe::egui;
use std::borrow::Cow;
use std::sync::Mutex;

pub(crate) static LAST_WRITE: Mutex<u32> = Mutex::new(0);

/// How long a copy waits for another program to let go of the clipboard.
const PATIENCE: std::time::Duration = std::time::Duration::from_millis(500);

pub struct Clipboard(arboard::Clipboard);

#[cfg(test)]
thread_local! {
    /// A test uses the whole program: the clipboard of whoever runs it is
    /// neither read nor written.
    pub static SHUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Clipboard {
    pub fn new() -> Result<Self, arboard::Error> {
        #[cfg(test)]
        if SHUT.get() {
            return Err(arboard::Error::ClipboardNotSupported);
        }
        arboard::Clipboard::new().map(Self)
    }

    /// Writes to the clipboard. Another program may be holding it at this
    /// moment: a copy that silently did not happen is worse than a short wait.
    fn write(
        &mut self,
        mut f: impl FnMut(&mut arboard::Clipboard) -> Result<(), arboard::Error>,
    ) -> Result<(), arboard::Error> {
        let mut sequence = LAST_WRITE.lock().unwrap_or_else(|e| e.into_inner());
        let until = std::time::Instant::now() + PATIENCE;
        let result = loop {
            match f(&mut self.0) {
                Err(arboard::Error::ClipboardOccupied) if std::time::Instant::now() < until => {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                r => break r,
            }
        };
        #[cfg(windows)]
        if result.is_ok() {
            // SAFETY: reading the clipboard sequence requires no handles.
            *sequence =
                unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        }
        #[cfg(not(windows))]
        let _ = &mut sequence;
        result
    }

    pub fn set_text<'a>(&mut self, text: impl Into<Cow<'a, str>>) -> Result<(), arboard::Error> {
        let text = text.into();
        self.write(|c| c.set_text(&*text))
    }
    pub fn set_html<'a>(
        &mut self,
        html: impl Into<Cow<'a, str>>,
        alt: Option<impl Into<Cow<'a, str>>>,
    ) -> Result<(), arboard::Error> {
        let (html, alt) = (html.into(), alt.map(Into::into));
        self.write(|c| c.set_html(&*html, alt.as_deref()))
    }
    pub fn set_image(&mut self, image: arboard::ImageData<'_>) -> Result<(), arboard::Error> {
        self.write(|c| {
            c.set_image(arboard::ImageData {
                width: image.width,
                height: image.height,
                bytes: Cow::Borrowed(&image.bytes),
            })
        })
    }
}

impl std::ops::Deref for Clipboard {
    type Target = arboard::Clipboard;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Clipboard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

pub fn install(ctx: &egui::Context) {
    ctx.on_end_pass(
        "record_own_clipboard",
        std::sync::Arc::new(|ctx| {
            // Taken out first: writing may wait for another program, and
            // nothing of egui may be locked meanwhile.
            let is_copy = |c: &egui::OutputCommand| {
                matches!(
                    c,
                    egui::OutputCommand::CopyText(_) | egui::OutputCommand::CopyImage(_)
                )
            };
            let copies: Vec<egui::OutputCommand> = ctx.output_mut(|out| {
                if !out.commands.iter().any(is_copy) {
                    return vec![];
                }
                let (copies, rest) = std::mem::take(&mut out.commands)
                    .into_iter()
                    .partition(is_copy);
                out.commands = rest;
                copies
            });
            for command in copies {
                let result = match &command {
                    egui::OutputCommand::CopyText(text) => {
                        Clipboard::new().and_then(|mut c| c.set_text(text.as_str()))
                    }
                    egui::OutputCommand::CopyImage(image) => {
                        let bytes: Vec<u8> =
                            image.pixels.iter().flat_map(|p| p.to_array()).collect();
                        Clipboard::new().and_then(|mut c| {
                            c.set_image(arboard::ImageData {
                                width: image.width(),
                                height: image.height(),
                                bytes: Cow::Owned(bytes),
                            })
                        })
                    }
                    egui::OutputCommand::OpenUrl(_) => continue,
                };
                if result.is_err() {
                    // The platform integration tries once more.
                    ctx.output_mut(|out| out.commands.push(command));
                }
            }
        }),
    );
}
