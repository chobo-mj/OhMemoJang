//! OhMemoJang: showing a picture drawn in memory in a native window.
//!
//! Two ways, chosen by `ViewportBuilder::with_transparent`:
//!
//! * An ordinary window gets the changed parts copied into it (`BitBlt`), as
//!   any classic program draws.
//! * A translucent window is handed to Windows whole, with the transparency
//!   of every pixel and of the window as such (`UpdateLayeredWindow`).
//!   Content, size and transparency change in one step: nothing half done is
//!   ever on the screen. Its place changes with them while its border is held
//!   (`coming_place`). Fully transparent pixels let the mouse through.
//!
//! No graphics driver takes part in either.

#![allow(unsafe_code)]

use crate::soft::{Canvas, Place, PxRect};
use raw_window_handle::HasWindowHandle as _;
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, POINT, RECT, SIZE},
    Graphics::{
        Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK},
        Gdi::{
            BitBlt, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
            MonitorFromRect, ReleaseDC, SelectObject, ValidateRect, AC_SRC_ALPHA, AC_SRC_OVER,
            BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
            HGDIOBJ, MONITOR_DEFAULTTONEAREST, SRCCOPY,
        },
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos,
            UpdateLayeredWindowIndirect, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, ULW_ALPHA,
            UPDATELAYEREDWINDOWINFO, WS_EX_LAYERED,
        },
    },
};
use winit::window::Window;

fn handle(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(h) => Some(h.hwnd.get() as _),
        _ => None,
    }
}

/// The scale of the monitor nearest to `rect`.
fn scale_near(rect: RECT) -> f32 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: reads `rect`, writes two numbers.
    let ok = unsafe {
        let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) >= 0
    };
    if ok && x > 0 {
        x as f32 / 96.
    } else {
        1.
    }
}

/// Moves a window to a place given in pixels and gives it the size it should
/// have at the scale there.
pub fn put(window: &Window, place: Place, zoom: f32) {
    let Some(hwnd) = handle(window) else {
        return;
    };
    if window.is_maximized() {
        // It would stay maximized in name, and later take back the size it
        // had before.
        window.set_maximized(false);
    }
    let (x, y) = (place.at.x.round() as i32, place.at.y.round() as i32);
    let at = |w: i32, h: i32| RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    // Crossing to a monitor of another scale changes the size once more
    // (`WM_DPICHANGED`): then it is put there again.
    for _ in 0..3 {
        let now = window.outer_size();
        let (w, h) = match place.size {
            None => (now.width as i32, now.height as i32),
            Some(size) => {
                let size = |scale: f32| {
                    let s = size * scale * zoom;
                    (s.x.round().max(1.) as i32, s.y.round().max(1.) as i32)
                };
                // The size depends on the monitor and the other way round.
                let (w, h) = size(scale_near(at(1, 1)));
                size(scale_near(at(w, h)))
            }
        };
        let mut is: RECT = at(0, 0);
        // SAFETY: plain calls on this thread's window.
        unsafe {
            GetWindowRect(hwnd, &mut is);
            if (is.left, is.top, is.right, is.bottom) == (x, y, x + w, y + h) {
                break;
            }
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            SetWindowPos(hwnd, std::ptr::null_mut(), x, y, w, h, flags);
        }
    }
}

/// Keeps a window off the screen (it stays "shown" for Windows) until its
/// first picture is in it, so that it never appears white or black.
pub fn cloak(window: &Window, on: bool) {
    if let Some(hwnd) = handle(window) {
        let on = i32::from(on);
        // SAFETY: reads four bytes from `on`.
        unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_CLOAK as u32, (&raw const on).cast(), 4);
        }
    }
}

/// A bitmap in memory that both the program and GDI can use.
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl Bitmap {
    fn new(width: i32, height: i32) -> Option<Self> {
        // SAFETY: plain GDI calls; what was made is undone on failure.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: the first row is the top one.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() || bits.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                DeleteDC(dc);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                before: SelectObject(dc, bitmap),
                bits: bits.cast(),
                width,
                height,
            })
        }
    }
}

impl Bitmap {
    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the bitmap holds `width * height` pixels and lives as long
        // as the borrow; GDI is done with it (`GdiFlush` after every use).
        unsafe {
            std::slice::from_raw_parts_mut(self.bits, self.width as usize * self.height as usize)
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: made in `new`, not used after this.
        unsafe {
            SelectObject(self.dc, self.before);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// What Windows has of a translucent window.
#[derive(Clone, Copy, PartialEq)]
struct Handed {
    size: [i32; 2],
    rim: Rim,
    alpha: u8,
}

/// How far a window reaches beyond what it shows, at the left, top, right and
/// bottom. Only a maximized one does, by the frame that it does not have.
type Rim = [i32; 4];

/// The rim of a window that shows `size` pixels.
fn rim(hwnd: HWND, size: [i32; 2]) -> Rim {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: plain calls on this thread's window.
    let is = unsafe {
        let mut is: RECT = std::mem::zeroed();
        if ClientToScreen(hwnd, &mut at) == 0 || GetWindowRect(hwnd, &mut is) == 0 {
            return [0; 4];
        }
        is
    };
    let rim = [
        at.x - is.left,
        at.y - is.top,
        is.right - at.x - size[0],
        is.bottom - at.y - size[1],
    ];
    // Anything else is a window on its way from one size to another.
    if rim.iter().all(|v| (0..=100).contains(v)) {
        rim
    } else {
        [0; 4]
    }
}

/// A window's picture and the way it gets into the window.
pub struct Surface {
    hwnd: HWND,
    layered: bool,
    bitmap: Option<Bitmap>,
    size: [i32; 2],
    /// Where the window gets this size, if it is still to get it.
    place: Option<(i32, i32)>,
    /// Windows takes the picture of a translucent window for all of it, and
    /// makes the window as large as the picture: it has to have the rim, left
    /// clear, or a maximized window would lose that much with every picture.
    rim: Rim,
    /// How opaque a translucent window is as a whole.
    alpha: u8,
    handed: Option<Handed>,
    /// Trouble is logged once, not at every frame.
    complained: bool,
}

fn to_alpha(opacity: f32) -> u8 {
    (opacity.clamp(0., 1.) * 255.).round() as u8
}

impl Surface {
    pub fn new(window: &Window, layered: bool) -> Option<Self> {
        Some(Self {
            hwnd: handle(window)?,
            layered,
            bitmap: None,
            size: [0; 2],
            place: None,
            rim: [0; 4],
            alpha: 255,
            handed: None,
            complained: false,
        })
    }
    pub fn layered(&self) -> bool {
        self.layered
    }
    /// Whether the picture here is one for a window of this size.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        self.bitmap.is_some() && self.size == [width as i32, height as i32]
    }
    /// Whether a window that has this size, or is about to get it, still needs
    /// its picture.
    pub fn lacks(&self, width: u32, height: u32) -> bool {
        if self.layered {
            let size = [width as i32, height as i32];
            self.handed.is_none_or(|h| h.size != size)
        } else {
            // It is drawn into the window, which has to have the size.
            self.coming().is_none()
        }
    }
    fn coming(&self) -> Option<(i32, i32)> {
        winit::platform::windows::coming_place(self.hwnd as isize)
    }
    fn complain(&mut self, what: &str) {
        if !std::mem::replace(&mut self.complained, true) {
            // SAFETY: reads the thread's last error.
            let error = unsafe { GetLastError() };
            log::error!("{what} (window of {:?} pixels, error {error})", self.size);
        }
    }

    /// Makes room for a picture of this size. Returns whether what was drawn
    /// before is gone.
    pub fn resize(&mut self, width: u32, height: u32) -> bool {
        let size = [width.max(1) as i32, height.max(1) as i32];
        self.place = self.coming();
        let rim = if self.layered && self.place.is_none() {
            rim(self.hwnd, size)
        } else {
            [0; 4]
        };
        let changed = self.size != size || self.rim != rim;
        self.size = size;
        self.rim = rim;
        let size = self.whole();
        let area = |[w, h]: [i32; 2]| i64::from(w) * i64::from(h);
        let keep = self.bitmap.as_ref().is_some_and(|b| {
            let room = [b.width, b.height];
            room[0] >= size[0]
                && room[1] >= size[1]
                && area(room) <= 4 * area(size) + 256 * 256
        });
        if keep {
            if changed && rim != [0; 4] {
                if let Some(b) = &mut self.bitmap {
                    b.pixels().fill(0);
                }
            }
            return changed;
        }
        // A little more than needed: a window being resized does not need a
        // new bitmap at every step.
        let room = |v: i32| (v + 63) / 64 * 64;
        self.bitmap = None;
        self.bitmap = Bitmap::new(room(size[0]), room(size[1]));
        if self.bitmap.is_none() {
            self.complain("No memory for the picture");
        }
        true
    }

    /// The size of the picture with its rim.
    fn whole(&self) -> [i32; 2] {
        let [left, top, right, bottom] = self.rim;
        [
            self.size[0] + left + right,
            self.size[1] + top + bottom,
        ]
    }

    /// The pixels to draw into (`None`: Windows gave no memory).
    pub fn canvas(&mut self) -> Option<Canvas<'_>> {
        let [left, top, ..] = self.rim;
        let b = self.bitmap.as_mut()?;
        let stride = b.width as usize;
        let start = top as usize * stride + left as usize;
        Some(Canvas {
            pixels: b.pixels().get_mut(start..)?,
            stride,
            width: self.size[0],
            height: self.size[1],
        })
    }

    /// How opaque the window is as a whole (translucent windows only).
    pub fn set_opacity(&mut self, opacity: f32) {
        self.alpha = to_alpha(opacity);
    }
    /// Whether showing the window with this opacity would change anything
    /// although nothing was drawn.
    pub fn fades(&self, opacity: f32) -> bool {
        self.layered
            && self.handed
                != Some(Handed {
                    size: self.size,
                    rim: self.rim,
                    alpha: to_alpha(opacity),
                })
    }

    /// Shows the whole picture in the window.
    pub fn show_all(&mut self) -> bool {
        self.handed = None;
        self.show(&[PxRect::new(0, 0, self.size[0], self.size[1])])
    }
    /// Shows the given parts of the picture in the window.
    pub fn show(&mut self, parts: &[PxRect]) -> bool {
        let done = if self.layered {
            self.hand_over(parts)
        } else {
            self.copy(parts)
        };
        if !done && self.bitmap.is_some() {
            self.complain("The picture could not be shown");
        }
        done
    }

    fn copy(&self, parts: &[PxRect]) -> bool {
        let Some(b) = &self.bitmap else {
            return false;
        };
        // SAFETY: plain GDI calls on this thread's window.
        unsafe {
            let dc = GetDC(self.hwnd);
            if dc.is_null() {
                return false;
            }
            let mut done = true;
            for r in parts {
                let (w, h) = (r.width(), r.height());
                done &= BitBlt(dc, r.x0, r.y0, w, h, b.dc, r.x0, r.y0, SRCCOPY) != 0;
                if done && [w, h] == self.size {
                    // All of it is right again: Windows need not ask.
                    ValidateRect(self.hwnd, std::ptr::null());
                }
            }
            // GDI collects calls: done with the bitmap before the next frame
            // draws into it.
            GdiFlush();
            ReleaseDC(self.hwnd, dc);
            done
        }
    }

    fn hand_over(&mut self, parts: &[PxRect]) -> bool {
        let Some(b) = &self.bitmap else {
            return false;
        };
        let new = Handed {
            size: self.size,
            rim: self.rim,
            alpha: self.alpha,
        };
        let all = parts
            .iter()
            .fold(PxRect::default(), |all, r| all.union(*r));
        let dirty = RECT {
            left: all.x0 + self.rim[0],
            top: all.y0 + self.rim[1],
            right: all.x1 + self.rim[0],
            bottom: all.y1 + self.rim[1],
        };
        let [cx, cy] = self.whole();
        let size = SIZE { cx, cy };
        // A later WM_PAINT may replay this bitmap after the window moved.
        // Only the original size announcement owns the proposed position.
        let place = self.place.take().map(|(x, y)| POINT { x, y });
        let origin = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: self.alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // Only a part, if Windows has the rest already.
        let partly = self.handed == Some(new) && !all.is_empty();
        let mut info = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: std::ptr::null_mut(),
            pptDst: place.as_ref().map_or(std::ptr::null(), |p| p),
            psize: &size,
            hdcSrc: b.dc,
            pptSrc: &origin,
            crKey: 0,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: if partly { &dirty } else { std::ptr::null() },
        };
        // SAFETY: every pointer in `info` lives until the call returns.
        let done = unsafe {
            GdiFlush();
            let mut done = UpdateLayeredWindowIndirect(self.hwnd, &info) != 0;
            if !done {
                // The style was lost, or the window was made translucent the
                // other way: it starts anew.
                let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
                let layered = WS_EX_LAYERED as isize;
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style & !layered);
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style | layered);
                info.prcDirty = std::ptr::null();
                done = UpdateLayeredWindowIndirect(self.hwnd, &info) != 0;
            }
            if done && place.is_some() {
                // The window has its new place and size, but shows no more of
                // the picture than fitted into it before.
                let only = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER;
                let flags = SWP_FRAMECHANGED | SWP_NOACTIVATE | only;
                SetWindowPos(self.hwnd, std::ptr::null_mut(), 0, 0, 0, 0, flags);
            }
            done
        };
        self.handed = done.then_some(new);
        done
    }
}
