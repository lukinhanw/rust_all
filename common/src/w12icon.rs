//! The W12 style's own File Explorer icon, drawn at any size: an amber folder with a front panel in the style's blue
//! accent. The bar, its Start menu and the explorer's windows all use it while W12 is on. Needs GDI+ started.
use std::ptr::null_mut;
use windows_sys::Win32::{Graphics::GdiPlus::*, UI::WindowsAndMessaging::HICON};

fn argb(r: u8, g: u8, b: u8, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

unsafe fn rounded(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    unsafe {
        let mut p = null_mut();
        GdipCreatePath(FillModeAlternate, &mut p);
        let d = (rad * 2.0).min(w).min(h).max(0.5);
        GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(p);
        p
    }
}

/// Fills a path with a vertical gradient from `top` to `bot` (ARGB) between `y0` and `y1`, then frees it.
unsafe fn fill_v(g: *mut GpGraphics, p: *mut GpPath, y0: f32, y1: f32, top: u32, bot: u32) {
    unsafe {
        let (a, b) = (PointF { X: 0.0, Y: y0 }, PointF { X: 0.0, Y: y1.max(y0 + 1.0) });
        let mut br = null_mut();
        if GdipCreateLineBrush(&a, &b, top, bot, WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, p);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        GdipDeletePath(p);
    }
}

/// The icon at `px` x `px` (the caller keeps and frees it); null if GDI+ is not running.
pub unsafe fn explorer(px: i32) -> HICON {
    unsafe {
        let px = px.max(8);
        let mut bmp: *mut GpBitmap = null_mut();
        const ARGB32: i32 = 0x0026_200A; // PixelFormat32bppARGB (gdipluspixelformats.h)
        if GdipCreateBitmapFromScan0(px, px, 0, ARGB32, null_mut(), &mut bmp) != Ok || bmp.is_null() {
            return null_mut();
        }
        let mut g: *mut GpGraphics = null_mut();
        GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
        if !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            let s = px as f32;
            let (x, w) = (s * 0.06, s * 0.88);
            // a soft shadow under the folder
            fill_v(g, rounded(x + s * 0.01, s * 0.36, w - s * 0.02, s * 0.54, s * 0.11), s * 0.36, s * 0.9, argb(10, 30, 80, 0.0), argb(10, 30, 80, 0.28));
            // the back: tab and body, amber
            fill_v(g, rounded(x, s * 0.12, s * 0.4, s * 0.2, s * 0.07), s * 0.12, s * 0.32, argb(255, 214, 112, 1.0), argb(240, 176, 52, 1.0));
            fill_v(g, rounded(x, s * 0.2, w, s * 0.62, s * 0.1), s * 0.2, s * 0.82, argb(250, 196, 82, 1.0), argb(226, 150, 28, 1.0));
            // a sheet of paper peeking out
            fill_v(g, rounded(x + s * 0.08, s * 0.25, w - s * 0.16, s * 0.3, s * 0.05), s * 0.25, s * 0.55, argb(255, 255, 255, 1.0), argb(232, 238, 248, 1.0));
            // the front: the style's blue, lighter at the top, with a glossy edge and a white label
            let (fy, fh) = (s * 0.36, s * 0.5);
            fill_v(g, rounded(x, fy, w, fh, s * 0.1), fy, fy + fh, argb(104, 178, 255, 1.0), argb(36, 108, 228, 1.0));
            fill_v(g, rounded(x + s * 0.02, fy + s * 0.015, w - s * 0.04, s * 0.06, s * 0.03), fy, fy + s * 0.08, argb(255, 255, 255, 0.55), argb(255, 255, 255, 0.0));
            fill_v(g, rounded(x + s * 0.12, fy + fh - s * 0.16, s * 0.26, s * 0.065, s * 0.032), 0.0, s, argb(255, 255, 255, 0.92), argb(255, 255, 255, 0.92));
            GdipDeleteGraphics(g);
        }
        let mut ic = null_mut();
        GdipCreateHICONFromBitmap(bmp, &mut ic);
        GdipDisposeImage(bmp as *mut GpImage);
        ic as HICON
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes the icon at a few sizes to %TEMP%\w12-explorer-<px>.png to look at it: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn draws_the_icon() {
        unsafe {
            let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
            // the PNG encoder
            let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
            for px in [16, 24, 32, 48, 96, 256] {
                let ic = explorer(px);
                assert!(!ic.is_null());
                let mut bmp: *mut GpBitmap = null_mut();
                // HICON -> bitmap keeps the alpha only through ARGB copies: draw it onto a white card for a fair look
                GdipCreateBitmapFromHICON(ic as _, &mut bmp);
                let out: Vec<u16> = std::env::temp_dir().join(format!("w12-explorer-{px}.png")).to_string_lossy().encode_utf16().chain([0]).collect();
                assert_eq!(GdipSaveImageToFile(bmp as *mut GpImage, out.as_ptr(), &png, null_mut()), Ok);
                GdipDisposeImage(bmp as *mut GpImage);
            }
        }
    }
}
