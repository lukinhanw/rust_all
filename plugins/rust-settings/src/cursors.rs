//! Mouse pointers that go with the W12 style. Two sets are drawn here at every size Windows may ask for (a .cur holds
//! 32 to 128 px): "W12 light", white with a blue edge, and "W12 blue", blue with a white edge. Choosing one writes the
//! files to %LOCALAPPDATA%\WinRust\cursors, points HKCU\Control Panel\Cursors at them and has Windows load them. The busy
//! pointers (animated), help, pen, pin and person are left as they were. "Windows" puts back what was there before.
//! The W12 pointers come in two sizes: normal (as big as Windows' own) and large.
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::ERROR_SUCCESS,
    Graphics::GdiPlus::*,
    System::Registry::*,
    UI::WindowsAndMessaging::{SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETCURSORS, SystemParametersInfoW},
};

use crate::sys::wide;

const KEY: &str = r"Control Panel\Cursors";
/// The pointers drawn here, by their value name under KEY.
const KINDS: [&str; 11] = ["Arrow", "Hand", "IBeam", "SizeNS", "SizeWE", "SizeNWSE", "SizeNESW", "SizeAll", "No", "Crosshair", "UpArrow"];
/// Every pointer value Windows keeps (the backup holds them all).
const ALL: [&str; 17] = ["", "AppStarting", "Arrow", "Crosshair", "Hand", "Help", "IBeam", "No", "NWPen", "SizeAll", "SizeNESW", "SizeNS", "SizeNWSE", "SizeWE", "UpArrow", "Wait", "Pin"];
const SIZES: [i32; 5] = [32, 48, 64, 96, 128];
/// How much of its box a pointer's shape takes: normal (as tall as Windows' own arrow) or large (the whole box).
const INNER: [f32; 2] = [0.66, 1.0];

pub fn size_names() -> [&'static str; 2] {
    [t!("Обычные", "Normal", ja: "標準", pt: "Normais", zh: "标准"), t!("Крупные", "Large", ja: "大", pt: "Grandes", zh: "大")]
}

fn size_file() -> PathBuf {
    dir().join("size.txt")
}

/// The chosen size: 0 normal, 1 large.
pub fn size() -> usize {
    (std::fs::read_to_string(size_file()).unwrap_or_default().trim() == "large") as usize
}

/// Saves the size and draws the W12 set in use again at it.
pub fn set_size(k: usize) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::write(size_file(), if k == 1 { "large" } else { "normal" }).map_err(|e| e.to_string())?;
    match current() {
        0 => Result::Ok(()),
        set => apply(set),
    }
}
const SETS: [&str; 2] = ["w12-light", "w12-blue"];

pub fn names() -> [&'static str; 3] {
    [
        t!("Windows", "Windows", ja: "Windows", pt: "Windows", zh: "Windows"),
        t!("W12 светлые", "W12 light", ja: "W12 ライト", pt: "W12 claros", zh: "W12 浅色"),
        t!("W12 синие", "W12 blue", ja: "W12 ブルー", pt: "W12 azuis", zh: "W12 蓝色"),
    ]
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"WinRust\cursors")
}

/// A value of KEY as stored (variables such as %SystemRoot% not expanded).
fn get(name: &str) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut n = (buf.len() * 2) as u32;
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, null_mut(), buf.as_mut_ptr() as _, &mut n) };
    (rc == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
}

fn set(name: &str, v: &str) -> bool {
    let w = wide(v);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(name).as_ptr(), REG_EXPAND_SZ, w.as_ptr() as _, (w.len() * 2) as u32) == ERROR_SUCCESS }
}

/// Which entry of `names()` is in use (0 for anything that is not one of the sets here).
pub fn current() -> usize {
    let arrow = get("Arrow").unwrap_or_default().to_ascii_lowercase();
    SETS.iter().position(|s| arrow.contains(&format!(r"\winrust\cursors\{s}\"))).map_or(0, |i| i + 1)
}

/// Uses entry `k` of `names()`; the text of the error otherwise.
pub fn apply(k: usize) -> Result<(), String> {
    let backup = dir().join("backup.txt");
    if k == 0 {
        // the values from before the first set, or Windows' own pointers when there is no backup
        let saved = std::fs::read_to_string(&backup).ok();
        let vals: Vec<(String, String)> = match &saved {
            Some(s) => s.lines().filter_map(|l| l.split_once('=')).map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            None => aero().iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        };
        for (n, v) in &vals {
            set(n, v);
        }
        let _ = std::fs::remove_file(&backup);
    } else {
        let set_name = SETS[k - 1];
        let out = dir().join(set_name);
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        if current() == 0 && !backup.exists() {
            let lines: Vec<String> = ALL.iter().map(|n| format!("{n}={}", get(n).unwrap_or_default())).collect();
            std::fs::write(&backup, lines.join("\n")).map_err(|e| e.to_string())?;
        }
        for kind in KINDS {
            let f = out.join(format!("{kind}.cur"));
            std::fs::write(&f, cur_file(k - 1, kind)).map_err(|e| e.to_string())?;
            set(kind, &f.to_string_lossy());
        }
        set("", names()[k]);
    }
    if unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) } == 0 {
        return Err(t!("Windows не загрузила указатели", "Windows did not load the pointers", ja: "Windows がポインターを読み込みませんでした", pt: "O Windows não carregou os ponteiros", zh: "Windows 未加载指针").into());
    }
    Result::Ok(()) // GdiPlus::Ok (a status) shadows the variant here
}

/// Windows' own pointers ("Windows Default").
fn aero() -> [(&'static str, &'static str); 16] {
    [
        ("", "Windows Default"),
        ("AppStarting", r"%SystemRoot%\cursors\aero_working.ani"),
        ("Arrow", r"%SystemRoot%\cursors\aero_arrow.cur"),
        ("Crosshair", ""),
        ("Hand", r"%SystemRoot%\cursors\aero_link.cur"),
        ("Help", r"%SystemRoot%\cursors\aero_helpsel.cur"),
        ("IBeam", ""),
        ("No", r"%SystemRoot%\cursors\aero_unavail.cur"),
        ("NWPen", r"%SystemRoot%\cursors\aero_pen.cur"),
        ("SizeAll", r"%SystemRoot%\cursors\aero_move.cur"),
        ("SizeNESW", r"%SystemRoot%\cursors\aero_nesw.cur"),
        ("SizeNS", r"%SystemRoot%\cursors\aero_ns.cur"),
        ("SizeNWSE", r"%SystemRoot%\cursors\aero_nwse.cur"),
        ("SizeWE", r"%SystemRoot%\cursors\aero_ew.cur"),
        ("UpArrow", r"%SystemRoot%\cursors\aero_up.cur"),
        ("Wait", r"%SystemRoot%\cursors\aero_busy.ani"),
    ]
}

// ---------- drawing ----------

/// A part of a pointer, in a 32 x 32 box.
enum Part {
    Poly(Vec<(f32, f32)>),
    Rect(f32, f32, f32, f32, f32), // x, y, w, h, corner radius
    Ring(f32, f32, f32, f32),      // centre x, y, outer and inner radius
}

/// The parts of pointer `kind`, the angle they are turned by around the centre, and the hot spot (32 px box).
fn shape(kind: &str) -> (Vec<Part>, f32, (f32, f32)) {
    use Part::*;
    let double = || Poly(vec![(16.0, 2.5), (22.5, 9.0), (18.0, 9.0), (18.0, 23.0), (22.5, 23.0), (16.0, 29.5), (9.5, 23.0), (14.0, 23.0), (14.0, 9.0), (9.5, 9.0)]);
    match kind {
        "Arrow" => (vec![Poly(vec![(3.0, 2.0), (3.0, 24.0), (8.3, 18.9), (11.8, 27.0), (15.2, 25.6), (11.8, 17.6), (18.8, 17.6)])], 0.0, (3.0, 2.0)),
        "Hand" => (
            vec![
                Rect(10.0, 2.0, 4.6, 15.0, 2.3),
                Rect(14.3, 9.0, 4.2, 9.0, 2.1),
                Rect(18.1, 10.2, 4.2, 8.0, 2.1),
                Rect(21.8, 11.8, 3.8, 7.0, 1.9),
                Rect(10.0, 14.0, 15.6, 14.5, 4.5),
                Poly(vec![(5.2, 17.6), (7.2, 15.4), (11.5, 19.0), (11.5, 24.5), (9.5, 24.5)]),
            ],
            0.0,
            (12.3, 2.0),
        ),
        "IBeam" => (vec![Rect(15.0, 5.0, 2.0, 22.0, 0.6), Rect(11.5, 3.5, 9.0, 2.0, 1.0), Rect(11.5, 26.5, 9.0, 2.0, 1.0)], 0.0, (16.0, 16.0)),
        "SizeNS" => (vec![double()], 0.0, (16.0, 16.0)),
        "SizeWE" => (vec![double()], 90.0, (16.0, 16.0)),
        "SizeNWSE" => (vec![double()], -45.0, (16.0, 16.0)),
        "SizeNESW" => (vec![double()], 45.0, (16.0, 16.0)),
        "SizeAll" => {
            let v = vec![(16.0, 2.5), (21.5, 8.0), (17.6, 8.0), (17.6, 24.0), (21.5, 24.0), (16.0, 29.5), (10.5, 24.0), (14.4, 24.0), (14.4, 8.0), (10.5, 8.0)];
            // turned by swapping x and y, which also turns the winding: reversed, so the overlap fills under the winding rule
            let h = v.iter().rev().map(|&(x, y)| (y, x)).collect();
            (vec![Poly(v), Poly(h)], 0.0, (16.0, 16.0))
        }
        "No" => {
            // a ring and a bar across it, top left to bottom right
            let (c, s) = (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
            let bar = [(-9.5f32, -1.7f32), (9.5, -1.7), (9.5, 1.7), (-9.5, 1.7)].iter().map(|&(x, y)| (16.0 + x * c - y * s, 16.0 + x * s + y * c)).collect();
            (vec![Ring(16.0, 16.0, 12.0, 8.6), Poly(bar)], 0.0, (16.0, 16.0))
        }
        "Crosshair" => (vec![Rect(15.0, 2.0, 2.0, 10.0, 0.6), Rect(15.0, 20.0, 2.0, 10.0, 0.6), Rect(2.0, 15.0, 10.0, 2.0, 0.6), Rect(20.0, 15.0, 10.0, 2.0, 0.6), Rect(15.0, 15.0, 2.0, 2.0, 1.0)], 0.0, (16.0, 16.0)),
        _ => (vec![Poly(vec![(16.0, 2.5), (24.0, 11.0), (19.0, 11.0), (19.0, 29.0), (13.0, 29.0), (13.0, 11.0), (8.0, 11.0)])], 0.0, (16.0, 2.5)), // UpArrow
    }
}

fn argb(r: u8, g: u8, b: u8, a: f32) -> u32 {
    ((a * 255.0).round() as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

unsafe fn path_of(parts: &[Part]) -> *mut GpPath {
    unsafe {
        let mut p = null_mut();
        GdipCreatePath(FillModeWinding, &mut p);
        for part in parts {
            GdipStartPathFigure(p);
            match part {
                Part::Poly(v) => {
                    let pts: Vec<PointF> = v.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
                    GdipAddPathPolygon(p, pts.as_ptr(), pts.len() as i32);
                }
                &Part::Rect(x, y, w, h, r) => {
                    let d = (r * 2.0).min(w).min(h).max(0.01);
                    GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
                    GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
                    GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
                    GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
                    GdipClosePathFigure(p);
                }
                &Part::Ring(cx, cy, ro, ri) => {
                    // the outer circle clockwise, the inner one the other way: a hole under the winding rule
                    GdipAddPathArc(p, cx - ro, cy - ro, ro * 2.0, ro * 2.0, 0.0, 360.0);
                    GdipClosePathFigure(p);
                    GdipStartPathFigure(p);
                    GdipAddPathArc(p, cx - ri, cy - ri, ri * 2.0, ri * 2.0, 0.0, -360.0);
                    GdipClosePathFigure(p);
                }
            }
        }
        p
    }
}

/// Pointer `kind` of set `set` at `px` x `px`: ARGB pixels, top row first, and the hot spot.
pub fn render(set: usize, kind: &str, px: i32) -> (Vec<u32>, (u16, u16)) {
    let (parts, angle, hot) = shape(kind);
    let u = px as f32 / 32.0;
    let inner = INNER[size()];
    let mut out = vec![0u32; (px * px) as usize];
    unsafe {
        let mut bmp: *mut GpBitmap = null_mut();
        const ARGB32: i32 = 0x0026_200A; // PixelFormat32bppARGB
        if GdipCreateBitmapFromScan0(px, px, 0, ARGB32, null_mut(), &mut bmp) != Ok || bmp.is_null() {
            return (out, (0, 0));
        }
        let mut g: *mut GpGraphics = null_mut();
        GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        let path = path_of(&parts);
        let red = kind == "No";
        let (edge, fill_top, fill_bot) = match (set, red) {
            (_, true) => (argb(255, 255, 255, 1.0), argb(240, 72, 82, 1.0), argb(214, 20, 36, 1.0)),
            (0, _) => (argb(36, 108, 228, 1.0), argb(255, 255, 255, 1.0), argb(240, 245, 252, 1.0)),
            _ => (argb(255, 255, 255, 1.0), argb(104, 178, 255, 1.0), argb(30, 98, 218, 1.0)),
        };
        // the box, turned around its centre, then each layer: a soft shadow, the edge, the fill
        // the shapes fill their 32 box, Windows' pointers use about 3/4 of it: drawn smaller, around the hot spot (which stays put)
        let place = |dx: f32, dy: f32| {
            GdipResetWorldTransform(g);
            GdipTranslateWorldTransform(g, -hot.0, -hot.1, MatrixOrderAppend);
            GdipScaleWorldTransform(g, inner, inner, MatrixOrderAppend);
            GdipTranslateWorldTransform(g, hot.0, hot.1, MatrixOrderAppend);
            GdipScaleWorldTransform(g, u, u, MatrixOrderAppend);
            GdipTranslateWorldTransform(g, -16.0 * u, -16.0 * u, MatrixOrderAppend);
            GdipRotateWorldTransform(g, angle, MatrixOrderAppend);
            GdipTranslateWorldTransform(g, 16.0 * u + dx * u, 16.0 * u + dy * u, MatrixOrderAppend);
        };
        let stroke = |color: u32, w: f32| {
            let mut pen = null_mut();
            GdipCreatePen1(color, w, UnitWorld, &mut pen);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        };
        let ow = 2.6;
        place(0.5, 1.1);
        stroke(argb(0, 0, 0, 0.2), ow + 0.8);
        place(0.0, 0.0);
        stroke(edge, ow);
        let (p0, p1) = (PointF { X: 0.0, Y: 2.0 }, PointF { X: 0.0, Y: 30.0 });
        let mut lb = null_mut();
        GdipCreateLineBrush(&p0, &p1, fill_top, fill_bot, WrapModeTileFlipXY, &mut lb);
        GdipFillPath(g, lb as *mut GpBrush, path);
        GdipDeleteBrush(lb as *mut GpBrush);
        GdipDeletePath(path);
        GdipDeleteGraphics(g);
        for y in 0..px {
            for x in 0..px {
                let mut c = 0u32;
                GdipBitmapGetPixel(bmp, x, y, &mut c);
                out[(y * px + x) as usize] = c;
            }
        }
        GdipDisposeImage(bmp as *mut GpImage);
    }
    // the hot spot follows the turn (the box turns around its centre)
    let (s, c) = angle.to_radians().sin_cos();
    let (hx, hy) = (hot.0 - 16.0, hot.1 - 16.0);
    let (hx, hy) = (16.0 + hx * c - hy * s, 16.0 + hx * s + hy * c);
    let k = px as f32 / 32.0;
    (out, ((hx * k).round().clamp(0.0, px as f32 - 1.0) as u16, (hy * k).round().clamp(0.0, px as f32 - 1.0) as u16))
}

/// A .cur file holding pointer `kind` of set `set` at every size in SIZES (32-bit images with alpha, empty masks).
fn cur_file(set: usize, kind: &str) -> Vec<u8> {
    let imgs: Vec<(i32, Vec<u32>, (u16, u16))> = SIZES.iter().map(|&px| {
        let (pix, hot) = render(set, kind, px);
        (px, pix, hot)
    }).collect();
    let mut head = vec![0u8, 0, 2, 0];
    head.extend((imgs.len() as u16).to_le_bytes());
    let mut body = vec![];
    let mut offset = 6 + 16 * imgs.len() as u32;
    for (px, pix, hot) in &imgs {
        let px = *px;
        let mask_row = ((px + 31) / 32 * 4) as usize;
        let mut img = vec![];
        for v in [40u32, px as u32, (px * 2) as u32] {
            img.extend(v.to_le_bytes());
        }
        img.extend(1u16.to_le_bytes());
        img.extend(32u16.to_le_bytes());
        img.extend(0u32.to_le_bytes()); // BI_RGB
        img.extend(((px * px * 4) as u32 + (mask_row * px as usize) as u32).to_le_bytes());
        img.extend([0u8; 16]);
        for y in (0..px).rev() {
            for x in 0..px {
                img.extend(pix[(y * px + x) as usize].to_le_bytes()); // B G R A
            }
        }
        img.extend(vec![0u8; mask_row * px as usize]);
        let side = if px >= 256 { 0 } else { px as u8 };
        head.extend([side, side, 0, 0]);
        head.extend(hot.0.to_le_bytes());
        head.extend(hot.1.to_le_bytes());
        head.extend((img.len() as u32).to_le_bytes());
        head.extend(offset.to_le_bytes());
        offset += img.len() as u32;
        body.extend(img);
    }
    head.extend(body);
    head
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_file_lists_every_size() {
        unsafe {
            let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
        }
        let f = cur_file(0, "Arrow");
        assert_eq!(&f[..4], &[0, 0, 2, 0]);
        assert_eq!(u16::from_le_bytes([f[4], f[5]]) as usize, SIZES.len());
        assert_eq!(f[6], 32); // the first entry is 32 px
        assert_eq!(u16::from_le_bytes([f[10], f[11]]), 3); // the arrow's hot spot: its tip
    }

    /// Writes every pointer of both sets to %TEMP%\w12-cursors.png (48 px) to look at them: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn sheet() {
        unsafe {
            let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
            let (px, pad) = (48, 16);
            let (w, h) = ((px + pad) * KINDS.len() as i32 + pad, (px + pad) * 5 + pad);
            let mut sheet: *mut GpBitmap = null_mut();
            GdipCreateBitmapFromScan0(w, h, 0, 0x0026_200A, null_mut(), &mut sheet);
            // the last row: Windows' own pointers at the same size, to compare
            let aero = ["aero_arrow", "aero_link", "", "aero_ns", "aero_ew", "aero_nwse", "aero_nesw", "aero_move", "aero_unavail", "", "aero_up"];
            let windows = |i: usize| -> Vec<u32> {
                use windows_sys::Win32::UI::WindowsAndMessaging::{IMAGE_CURSOR, LR_LOADFROMFILE, LoadImageW};
                let mut out = vec![0u32; (px * px) as usize];
                if aero[i].is_empty() {
                    return out;
                }
                let f = wide(&format!(r"C:\Windows\Cursors\{}.cur", aero[i]));
                let hc = LoadImageW(null_mut(), f.as_ptr(), IMAGE_CURSOR, px, px, LR_LOADFROMFILE);
                let mut bmp: *mut GpBitmap = null_mut();
                if !hc.is_null() && GdipCreateBitmapFromScan0(px, px, 0, 0x0026_200A, null_mut(), &mut bmp) == Ok {
                    // drawn by GDI over a light grey square (GDI+ drops a cursor's alpha)
                    let mut g = null_mut();
                    GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
                    GdipGraphicsClear(g, 0xFFF4F6FA);
                    let mut dc = null_mut();
                    GdipGetDC(g, &mut dc);
                    windows_sys::Win32::UI::WindowsAndMessaging::DrawIconEx(dc as _, 0, 0, hc, px, px, 0, null_mut(), 3);
                    GdipReleaseDC(g, dc);
                    GdipDeleteGraphics(g);
                    for y in 0..px {
                        for x in 0..px {
                            GdipBitmapGetPixel(bmp, x, y, &mut out[(y * px + x) as usize]);
                        }
                    }
                    GdipDisposeImage(bmp as *mut GpImage);
                }
                out
            };
            for row in 0..5 {
                let bg = if row % 2 == 0 { 0xFFF4F6FA } else { 0xFF1E2230 };
                for y in 0..(px + pad) {
                    for x in 0..w {
                        GdipBitmapSetPixel(sheet, x, row * (px + pad) + y + pad / 2, bg);
                    }
                }
                for (i, kind) in KINDS.iter().enumerate() {
                    let pix = if row == 4 { windows(i) } else { render(row as usize / 2, kind, px).0 };
                    for y in 0..px {
                        for x in 0..px {
                            let c = pix[(y * px + x) as usize];
                            let a = (c >> 24) as f32 / 255.0;
                            if a > 0.0 {
                                let mixc = |s: u32| ((((c >> s) & 255) as f32 * a + ((bg >> s) & 255) as f32 * (1.0 - a)) as u32) << s;
                                GdipBitmapSetPixel(sheet, pad + i as i32 * (px + pad) + x, row * (px + pad) + pad + y, 0xFF00_0000 | mixc(16) | mixc(8) | mixc(0));
                            }
                        }
                    }
                }
            }
            let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
            let out = wide(&std::env::temp_dir().join("w12-cursors.png").to_string_lossy());
            assert_eq!(GdipSaveImageToFile(sheet as *mut GpImage, out.as_ptr(), &png, null_mut()), Ok);
        }
    }
}
