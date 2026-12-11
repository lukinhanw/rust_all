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

/// Strokes `p` with `col` and `width`, then frees `p`.
unsafe fn stroke(g: *mut GpGraphics, p: *mut GpPath, col: u32, width: f32) {
    unsafe {
        let mut pen = null_mut();
        if GdipCreatePen1(col, width, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            GdipDrawPath(g, pen, p);
            GdipDeletePen(pen);
        }
        GdipDeletePath(p);
    }
}

/// Draws a round-capped line segment from `(x0, y0)` to `(x1, y1)`.
unsafe fn draw_line(g: *mut GpGraphics, x0: f32, y0: f32, x1: f32, y1: f32, col: u32, width: f32) {
    unsafe {
        let mut pen = null_mut();
        if GdipCreatePen1(col, width, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawLine(g, pen, x0, y0, x1, y1);
            GdipDeletePen(pen);
        }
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

/// Windows XP-style File Explorer icon for Super WXP: glossy golden folder with peeking document and blue magnifying glass.
pub unsafe fn explorer_wxp(px: i32) -> HICON {
    unsafe {
        let px = px.max(8);
        let mut bmp: *mut GpBitmap = null_mut();
        const ARGB32: i32 = 0x0026_200A; // PixelFormat32bppARGB
        if GdipCreateBitmapFromScan0(px, px, 0, ARGB32, null_mut(), &mut bmp) != Ok || bmp.is_null() {
            return null_mut();
        }
        let mut g: *mut GpGraphics = null_mut();
        GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
        if !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            let s = px as f32;
            let stroke_w = (s * 0.032).max(1.0);
            let (x, w) = (s * 0.07, s * 0.80);

            // Soft ground shadow
            fill_v(g, rounded(x + s * 0.02, s * 0.42, w - s * 0.02, s * 0.48, s * 0.10), s * 0.42, s * 0.90, argb(20, 38, 76, 0.0), argb(20, 38, 76, 0.30));

            // Back tab + back folder body in warm XP gold
            fill_v(g, rounded(x, s * 0.12, s * 0.38, s * 0.22, s * 0.07), s * 0.12, s * 0.34, argb(252, 208, 86, 1.0), argb(226, 166, 36, 1.0));
            stroke(g, rounded(x, s * 0.12, s * 0.38, s * 0.22, s * 0.07), argb(168, 108, 14, 0.90), stroke_w);
            fill_v(g, rounded(x, s * 0.20, w, s * 0.60, s * 0.09), s * 0.20, s * 0.80, argb(246, 194, 62, 1.0), argb(206, 138, 18, 1.0));
            stroke(g, rounded(x, s * 0.20, w, s * 0.60, s * 0.09), argb(168, 108, 14, 0.90), stroke_w);

            // White document sheet peeking out
            let (dx, dy, dw, dh) = (x + s * 0.10, s * 0.23, w - s * 0.20, s * 0.34);
            fill_v(g, rounded(dx, dy, dw, dh, s * 0.04), dy, dy + dh, argb(255, 255, 255, 1.0), argb(228, 238, 250, 1.0));
            stroke(g, rounded(dx, dy, dw, dh, s * 0.04), argb(148, 178, 214, 0.90), (s * 0.024).max(0.8));
            draw_line(g, dx + s * 0.08, dy + s * 0.08, dx + dw - s * 0.10, dy + s * 0.08, argb(148, 180, 216, 0.85), (s * 0.030).max(0.9));
            draw_line(g, dx + s * 0.08, dy + s * 0.14, dx + dw - s * 0.18, dy + s * 0.14, argb(176, 200, 226, 0.85), (s * 0.026).max(0.9));

            // Glossy sunlit XP yellow-gold front flap
            let (fy, fh) = (s * 0.34, s * 0.48);
            fill_v(g, rounded(x, fy, w, fh, s * 0.09), fy, fy + fh, argb(255, 242, 152, 1.0), argb(238, 176, 30, 1.0));
            fill_v(g, rounded(x + s * 0.02, fy + s * 0.015, w - s * 0.04, s * 0.10, s * 0.04), fy, fy + s * 0.12, argb(255, 255, 255, 0.58), argb(255, 255, 255, 0.0));
            stroke(g, rounded(x, fy, w, fh, s * 0.09), argb(168, 104, 12, 0.92), stroke_w);

            // XP Explorer blue magnifying glass badge in the bottom-right
            let (lx, ly, ld) = (s * 0.52, s * 0.48, s * 0.32);
            let (hx0, hy0, hx1, hy1) = (lx + ld * 0.78, ly + ld * 0.78, s * 0.91, s * 0.91);
            draw_line(g, hx0, hy0, hx1, hy1, argb(28, 66, 128, 1.0), (s * 0.11).max(2.2));
            draw_line(g, hx0, hy0, hx1, hy1, argb(138, 198, 246, 1.0), (s * 0.055).max(1.2));
            fill_v(g, rounded(lx, ly, ld, ld, ld * 0.5), ly, ly + ld, argb(214, 244, 255, 0.96), argb(56, 156, 242, 0.96));
            fill_v(g, rounded(lx + ld * 0.16, ly + ld * 0.12, ld * 0.44, ld * 0.24, ld * 0.12), ly, ly + ld * 0.40, argb(255, 255, 255, 0.75), argb(255, 255, 255, 0.0));
            stroke(g, rounded(lx, ly, ld, ld, ld * 0.5), argb(24, 84, 174, 1.0), (s * 0.055).max(1.3));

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

    #[test]
    fn wxp_icon_renders_at_common_sizes() {
        unsafe {
            let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
            for px in [16, 24, 32, 48] {
                let ic = explorer_wxp(px);
                assert!(!ic.is_null());
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(ic);
            }
        }
    }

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
