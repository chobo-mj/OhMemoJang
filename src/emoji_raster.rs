//! A Windows emoji occupies a single transparent square. The original text
//! remains in the editor; this is only the image used for painting it.
use std::sync::OnceLock;
use windows::{
    core::w,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::*,
    },
};

const FONT_SIZE: f32 = 96.;
const BOX: f32 = 256.;

struct Renderer {
    d2d: ID2D1Factory,
    write: IDWriteFactory,
    format: IDWriteTextFormat,
}

impl Renderer {
    fn new() -> Option<Self> {
        // Direct2D and DirectWrite factories are apartment-independent. Use
        // the multi-threaded factory and never mutate the published format.
        unsafe {
            let d2d = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None).ok()?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let format = write
                .CreateTextFormat(
                    w!("Segoe UI Emoji"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    FONT_SIZE,
                    w!("en-US"),
                )
                .ok()?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            Some(Self { d2d, write, format })
        }
    }
}

/// WIC uses COM. Match every successful initialization, including S_FALSE,
/// without changing a caller's existing multi-threaded apartment.
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(crate) fn rasterize(text: &str, side: u32) -> Option<Vec<u8>> {
    if text.is_empty()
        || text.len() > 256
        || text.contains(['\0', '\r', '\n'])
        || !(1..=512).contains(&side)
    {
        return None;
    }
    static RENDERER: OnceLock<Option<Renderer>> = OnceLock::new();
    let renderer = RENDERER.get_or_init(Renderer::new).as_ref()?;
    let utf16: Vec<_> = text.encode_utf16().collect();
    let mut pixels = vec![0; (side * side * 4) as usize];
    unsafe {
        // Measure the complete sequence in one layout, including any ZWJ ligature.
        let layout = renderer
            .write
            .CreateTextLayout(&utf16, &renderer.format, BOX, BOX)
            .ok()?;
        let ink = layout.GetOverhangMetrics().ok()?;
        let width = BOX + ink.left + ink.right;
        let height = BOX + ink.top + ink.bottom;
        // Older fonts can shape an unsupported sequence as two separate emoji.
        // Don't squash that wide fallback into a single cell.
        if width > FONT_SIZE * 1.75 || width <= 0. || height <= 0. {
            return None;
        }
        // Keep some inset for the color layers beyond the monochrome outlines.
        // Bound the magnification of punctuation and other tiny symbols.
        let scale = (side as f32 * 0.9) / width.max(height).max(FONT_SIZE * 0.875);
        let transform = Matrix3x2 {
            M11: scale,
            M22: scale,
            M31: side as f32 * 0.5 + (ink.left - width * 0.5) * scale,
            M32: side as f32 * 0.5 + (ink.top - height * 0.5) * scale,
            ..Default::default()
        };
        // WIC resources are local and released before any CoUninitialize.
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _apartment = if hr == RPC_E_CHANGED_MODE {
            None
        } else {
            hr.ok().ok()?;
            Some(Apartment)
        };
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bitmap = wic
            .CreateBitmap(
                side,
                side,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )
            .ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.,
            dpiY: 96.,
            ..Default::default()
        };
        {
            let target = renderer
                .d2d
                .CreateWicBitmapRenderTarget(&bitmap, &props)
                .ok()?;
            let black = D2D1_COLOR_F {
                a: 1.,
                ..Default::default()
            };
            let brush = target.CreateSolidColorBrush(&black, None).ok()?;
            target.BeginDraw();
            target.Clear(None);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.SetTransform(&transform);
            target.DrawTextLayout(
                D2D_POINT_2F::default(),
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
            );
            target.EndDraw(None, None).ok()?;
        }
        bitmap
            .CopyPixels(std::ptr::null(), side * 4, &mut pixels)
            .ok()?;
    }
    // A missing/monochrome glyph used only the black fallback brush.
    let mut color = false;
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        color |= (px[0] | px[1] | px[2]) != 0;
    }
    color.then_some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_and_unreasonable_requests_fall_back_to_text() {
        for text in ["", "A", "\u{10ffff}", "🔥\n", "😀😀"] {
            assert!(rasterize(text, 32).is_none(), "{text:?}");
        }
        for side in [0, 513, u32::MAX] {
            assert!(rasterize("😀", side).is_none());
        }
        assert!(rasterize(&"😀".repeat(80), 32).is_none());
    }

    #[test]
    fn windows_draws_transparent_color_clusters_and_distinguishes_skin_tones() {
        // Server Core images may not ship Segoe UI Emoji.
        if !std::env::var_os("WINDIR").is_some_and(|root| {
            std::path::Path::new(&root)
                .join("Fonts/seguiemj.ttf")
                .exists()
        }) {
            return;
        }
        for (text, side) in [("😀", 16), ("❤️", 24), ("👩‍💻", 48), ("👨‍👩‍👧‍👦", 64)]
        {
            let pixels = rasterize(text, side).expect(text);
            assert_eq!(pixels.len(), (side * side * 4) as usize);
            let rgba = pixels.as_chunks::<4>().0;
            assert!(rgba.iter().any(|p| p[3] == 0));
            assert!(rgba.iter().any(|p| p[0] != p[1] || p[1] != p[2]));
            assert!(rgba.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
        }
        let light = rasterize("👍🏻", 32).unwrap();
        let dark = rasterize("👍🏿", 32).unwrap();
        assert!(light != dark);
        let heart = rasterize("❤️", 32).unwrap();
        assert!(heart
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 160 && p[2] < 100));
    }
}
