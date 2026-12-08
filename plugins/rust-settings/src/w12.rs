//! W12 (Windows 11, only better) look for rust-settings: a light window with its own title bar, a profile card over the
//! page list, coloured icon tiles, and the pages on a soft panel with white grouped cards.
use std::ptr::null_mut;
use winrust_common::style::{Style, rgb, style};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus::*},
    UI::WindowsAndMessaging::*,
};

use crate::sys::wide;

pub const TITLE_H: i32 = 44;
const PROFILE_H: i32 = 72;
/// Top of the page list and of the rows (logical px from the top of the client area).
pub const NAV_TOP: i32 = TITLE_H + PROFILE_H + 14;
pub const ROWS_TOP: i32 = TITLE_H + 88;
const CAP_W: i32 = 46;

pub const BG: u32 = rgb(236, 240, 248);
const PANE: u32 = rgb(246, 248, 253);
pub const CARD: u32 = rgb(255, 255, 255);
pub const RIM: u32 = rgb(221, 227, 239);
const SEP: u32 = rgb(235, 239, 246);
pub const INK: u32 = rgb(26, 31, 42);
pub const DIM: u32 = rgb(98, 106, 122);
pub const OFF: u32 = rgb(196, 202, 214);
pub const HOVER: u32 = rgb(241, 244, 251);
pub const SEL: u32 = rgb(214, 229, 252);
pub const ACCENT: u32 = rgb(36, 108, 228);
const NAV_HOT: u32 = rgb(226, 232, 243);
const RED: u32 = rgb(232, 17, 35);

pub fn on() -> bool {
    style() == Style::W12
}

fn p(v: i32, dpi: i32) -> i32 {
    (v as f64 * (dpi as f64 / 96.0)).round() as i32
}

fn pf(v: i32, dpi: i32) -> f32 {
    v as f32 * (dpi as f32 / 96.0)
}

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | ((c >> 16) & 255)
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| (((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t).round() as u32;
    ch(0) | (ch(8) << 8) | (ch(16) << 16)
}

unsafe fn text(dc: HDC, font: isize, s: &str, mut r: RECT, color: u32, flags: u32) {
    unsafe {
        SelectObject(dc, font as _);
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, color);
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
    }
}

/// A GDI+ graphics on `dc` with smooth edges; None when GDI+ refuses.
unsafe fn gfx(dc: HDC) -> Option<*mut GpGraphics> {
    unsafe {
        let mut g = null_mut();
        if GdipCreateFromHDC(dc, &mut g) != Ok || g.is_null() {
            return None;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        Some(g)
    }
}

/// `r` with corners of radius `top` at the top and `bot` at the bottom (0 = square).
unsafe fn rpath(r: RECT, top: f32, bot: f32) -> *mut GpPath {
    unsafe {
        let (x, y, w, h) = (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let t = (top * 2.0).min(w).min(h);
        let b = (bot * 2.0).min(w).min(h);
        if t > 0.5 {
            GdipAddPathArc(path, x, y, t, t, 180.0, 90.0);
            GdipAddPathArc(path, x + w - t, y, t, t, 270.0, 90.0);
        } else {
            GdipAddPathLine(path, x, y, x + w, y);
        }
        if b > 0.5 {
            GdipAddPathArc(path, x + w - b, y + h - b, b, b, 0.0, 90.0);
            GdipAddPathArc(path, x, y + h - b, b, b, 90.0, 90.0);
        } else {
            GdipAddPathLine(path, x + w, y + h, x, y + h);
        }
        GdipClosePathFigure(path);
        path
    }
}

unsafe fn fill(g: *mut GpGraphics, r: RECT, top: f32, bot: f32, color: u32) {
    unsafe {
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let path = rpath(r, top, bot);
        let mut br = null_mut();
        if GdipCreateSolidFill(color, &mut br) == Ok && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        GdipDeletePath(path);
    }
}

unsafe fn fill_grad(g: *mut GpGraphics, r: RECT, rad: f32, top: u32, bot: u32) {
    unsafe {
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let path = rpath(r, rad, rad);
        let (p0, p1) = (PointF { X: 0.0, Y: r.top as f32 }, PointF { X: 0.0, Y: r.bottom as f32 });
        let mut br = null_mut();
        if GdipCreateLineBrush(&p0, &p1, top, bot, WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        GdipDeletePath(path);
    }
}

unsafe fn circle(g: *mut GpGraphics, cx: f32, cy: f32, rad: f32, color: u32) {
    unsafe {
        let mut br = null_mut();
        if GdipCreateSolidFill(color, &mut br) == Ok && !br.is_null() {
            GdipFillEllipse(g, br as *mut GpBrush, cx - rad, cy - rad, rad * 2.0, rad * 2.0);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

/// A rounded square in `color`, a little lighter at the top, with `glyph` in white.
unsafe fn tile(dc: HDC, r: RECT, rad: f32, color: u32, glyph: &str, font: isize) {
    unsafe {
        if let Some(g) = gfx(dc) {
            fill_grad(g, r, rad, argb(mix(color, rgb(255, 255, 255), 0.22), 1.0), argb(color, 1.0));
            GdipDeleteGraphics(g);
        }
        text(dc, font, glyph, r, rgb(255, 255, 255), DT_CENTER);
    }
}

// ---- title bar ----

pub fn cap_rects(cw: i32, dpi: i32) -> [RECT; 3] {
    let (w, h) = (p(CAP_W, dpi), p(TITLE_H - 8, dpi));
    std::array::from_fn(|i| {
        let right = cw - (2 - i as i32) * w;
        rc(right - w, 0, right, h)
    })
}

pub fn cap_hit(cw: i32, dpi: i32, x: i32, y: i32) -> Option<usize> {
    cap_rects(cw, dpi).iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}

unsafe fn frame_metrics() -> (i32, i32) {
    unsafe {
        let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
        (GetSystemMetrics(SM_CXSIZEFRAME) + pad, GetSystemMetrics(SM_CYSIZEFRAME) + pad)
    }
}

/// The title bar is drawn by the window: the top resize edge, the drag area and the caption buttons.
pub unsafe fn nc_hit(hwnd: HWND, lp: LPARAM, dpi: i32, def: LRESULT) -> LRESULT {
    unsafe {
        if def != HTCLIENT as LRESULT {
            return def;
        }
        let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
        ScreenToClient(hwnd, &mut pt);
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut cr);
        let (fx, fy) = frame_metrics();
        if IsZoomed(hwnd) == 0 && pt.y < fy && cap_hit(cr.right, dpi, pt.x, pt.y).is_none() {
            return (if pt.x < fx * 2 { HTTOPLEFT } else if pt.x >= cr.right - fx * 2 { HTTOPRIGHT } else { HTTOP }) as LRESULT;
        }
        if pt.y < p(TITLE_H, dpi) && cap_hit(cr.right, dpi, pt.x, pt.y).is_none() {
            return HTCAPTION as LRESULT;
        }
        HTCLIENT as LRESULT
    }
}

/// The window's background, the panel the pages sit on, and the title bar.
#[allow(clippy::too_many_arguments)]
pub unsafe fn paint_frame(dc: HDC, cw: i32, ch: i32, dpi: i32, side: i32, title: &str, zoomed: bool, cap_hover: Option<usize>, f_small: isize, f_icon_s: isize) {
    unsafe {
        let b = CreateSolidBrush(BG);
        FillRect(dc, &rc(0, 0, cw, ch), b);
        DeleteObject(b as _);
        let caps = cap_rects(cw, dpi);
        if let Some(g) = gfx(dc) {
            // the panel runs off the right and bottom edges: only its top-left corner shows round
            let panel = rc(side, p(TITLE_H, dpi), cw + p(24, dpi), ch + p(24, dpi));
            fill(g, panel, pf(12, dpi), pf(12, dpi), argb(RIM, 1.0));
            fill(g, rc(panel.left + 1, panel.top + 1, panel.right, panel.bottom), pf(11, dpi), pf(11, dpi), argb(PANE, 1.0));
            for (i, c) in caps.iter().enumerate() {
                if cap_hover == Some(i) {
                    fill(g, *c, 0.0, 0.0, argb(if i == 2 { RED } else { NAV_HOT }, 1.0));
                }
            }
            GdipDeleteGraphics(g);
        }
        let s = p(20, dpi);
        let cy = p(TITLE_H - 8, dpi) / 2;
        let gear = rc(p(16, dpi), cy - s / 2, p(16, dpi) + s, cy - s / 2 + s);
        tile(dc, gear, pf(6, dpi), ACCENT, "\u{E713}", f_icon_s);
        text(dc, f_small, title, rc(gear.right + p(12, dpi), 0, caps[0].left - p(8, dpi), cy * 2), INK, DT_LEFT);
        // the caption glyphs are small and thin, as on Windows 11
        let face = wide(winrust_common::style::icon_face());
        let f_cap = CreateFontW(-p(10, dpi), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) as isize;
        for (i, c) in caps.iter().enumerate() {
            let g = match i {
                0 => "\u{E921}",
                1 if zoomed => "\u{E923}",
                1 => "\u{E922}",
                _ => "\u{E8BB}",
            };
            text(dc, f_cap, g, *c, if i == 2 && cap_hover == Some(2) { rgb(255, 255, 255) } else { INK }, DT_CENTER);
        }
        SelectObject(dc, f_small as _); // a font still selected in a DC cannot be deleted
        DeleteObject(f_cap as _);
    }
}

/// The account card over the page list: initial in a round badge, user name, and the computer's name under it.
pub unsafe fn paint_profile(dc: HDC, dpi: i32, side: i32, user: &str, sub: &str, f_bold: isize, f_small: isize, f_title: isize) {
    unsafe {
        let r = rc(p(10, dpi), p(TITLE_H + 4, dpi), side - p(10, dpi), p(TITLE_H + PROFILE_H, dpi));
        let d = p(44, dpi);
        let cy = (r.top + r.bottom) / 2;
        let badge = rc(r.left + p(12, dpi), cy - d / 2, r.left + p(12, dpi) + d, cy - d / 2 + d);
        if let Some(g) = gfx(dc) {
            fill(g, r, pf(10, dpi), pf(10, dpi), argb(RIM, 1.0));
            fill(g, rc(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1), pf(9, dpi), pf(9, dpi), argb(CARD, 1.0));
            let (p0, p1) = (PointF { X: badge.left as f32, Y: badge.top as f32 }, PointF { X: badge.right as f32, Y: badge.bottom as f32 });
            let mut br = null_mut();
            if GdipCreateLineBrush(&p0, &p1, argb(rgb(96, 170, 255), 1.0), argb(rgb(120, 76, 232), 1.0), WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
                GdipFillEllipse(g, br as *mut GpBrush, badge.left as f32, badge.top as f32, d as f32, d as f32);
                GdipDeleteBrush(br as *mut GpBrush);
            }
            // a small green dot: signed in on this computer
            circle(g, badge.right as f32 - pf(5, dpi), badge.bottom as f32 - pf(5, dpi), pf(6, dpi), argb(CARD, 1.0));
            circle(g, badge.right as f32 - pf(5, dpi), badge.bottom as f32 - pf(5, dpi), pf(4, dpi), argb(rgb(46, 184, 92), 1.0));
            GdipDeleteGraphics(g);
        }
        let initial: String = user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        text(dc, f_title, &initial, rc(badge.left, badge.top - p(2, dpi), badge.right, badge.bottom), rgb(255, 255, 255), DT_CENTER);
        let tl = badge.right + p(12, dpi);
        text(dc, f_bold, user, rc(tl, cy - p(20, dpi), r.right - p(10, dpi), cy + p(1, dpi)), INK, DT_LEFT);
        text(dc, f_small, sub, rc(tl, cy + p(1, dpi), r.right - p(10, dpi), cy + p(20, dpi)), DIM, DT_LEFT);
    }
}

/// One entry of the page list: the open page is a white card with an accent bar, the hovered one a soft fill.
#[allow(clippy::too_many_arguments)]
pub unsafe fn paint_nav_item(dc: HDC, r: RECT, dpi: i32, title: &str, glyph: &str, color: u32, sel: bool, hovered: bool, f_body: isize, f_bold: isize, f_icon_s: isize) {
    unsafe {
        let s = p(26, dpi);
        let tr = rc(r.left + p(10, dpi), (r.top + r.bottom - s) / 2, r.left + p(10, dpi) + s, (r.top + r.bottom - s) / 2 + s);
        if let Some(g) = gfx(dc) {
            if sel {
                fill(g, r, pf(8, dpi), pf(8, dpi), argb(RIM, 1.0));
                fill(g, rc(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1), pf(7, dpi), pf(7, dpi), argb(CARD, 1.0));
                let bh = p(16, dpi);
                let cy = (r.top + r.bottom) / 2;
                fill(g, rc(r.left + 1, cy - bh / 2, r.left + 1 + p(3, dpi), cy - bh / 2 + bh), pf(2, dpi), pf(2, dpi), argb(ACCENT, 1.0));
            } else if hovered {
                fill(g, r, pf(8, dpi), pf(8, dpi), argb(NAV_HOT, 1.0));
            }
            GdipDeleteGraphics(g);
        }
        tile(dc, tr, pf(7, dpi), color, glyph, f_icon_s);
        let ink = if sel { INK } else { rgb(52, 58, 72) };
        text(dc, if sel { f_bold } else { f_body }, title, rc(tr.right + p(12, dpi), r.top, r.right - p(8, dpi), r.bottom), ink, DT_LEFT);
    }
}

/// The page's title, beside a large tile of its icon.
#[allow(clippy::too_many_arguments)]
pub unsafe fn paint_page_head(dc: HDC, dpi: i32, cl: i32, cr: i32, title: &str, glyph: &str, color: u32, f_title: isize, f_icon: isize) {
    unsafe {
        let s = p(40, dpi);
        let cy = p(TITLE_H + 44, dpi);
        let tr = rc(cl + p(4, dpi), cy - s / 2, cl + p(4, dpi) + s, cy - s / 2 + s);
        tile(dc, tr, pf(10, dpi), color, glyph, f_icon);
        text(dc, f_title, title, rc(tr.right + p(16, dpi), cy - p(26, dpi), cr, cy + p(24, dpi)), INK, DT_LEFT);
    }
}

/// A row of a grouped card: a hairline rim around the group, round where it starts and ends, a separator above
/// the rows inside it when `sep`, and a soft fill under the mouse.
pub unsafe fn paint_row_bg(dc: HDC, r: RECT, dpi: i32, first: bool, last: bool, sep: bool, hovered: bool) {
    unsafe {
        let Some(g) = gfx(dc) else { return };
        let rad = pf(8, dpi);
        let (t, b) = (if first { rad } else { 0.0 }, if last { rad } else { 0.0 });
        fill(g, r, t, b, argb(RIM, 1.0));
        let inner = rc(r.left + 1, r.top + first as i32, r.right - 1, r.bottom - last as i32);
        fill(g, inner, (t - 1.0).max(0.0), (b - 1.0).max(0.0), argb(CARD, 1.0));
        if sep && !first {
            fill(g, rc(r.left + p(16, dpi), r.top, r.right - p(16, dpi), r.top + 1), 0.0, 0.0, argb(SEP, 1.0));
        }
        if hovered {
            let h = rc(r.left + p(4, dpi), r.top + p(3, dpi), r.right - p(4, dpi), r.bottom - p(3, dpi));
            fill(g, h, pf(6, dpi), pf(6, dpi), argb(HOVER, 1.0));
        }
        GdipDeleteGraphics(g);
    }
}

/// A switch at the right end of `inner`: accent with a white knob when on, an outline when off, faint when disabled.
pub unsafe fn paint_switch(dc: HDC, r: RECT, inner: RECT, dpi: i32, on: Option<bool>) {
    unsafe {
        let (w, h) = (p(40, dpi), p(20, dpi));
        let (l, tp) = (inner.right - w, r.top + (r.bottom - r.top - h) / 2);
        let track = rc(l, tp, l + w, tp + h);
        let Some(g) = gfx(dc) else { return };
        let hr = h as f32 / 2.0;
        let cy = tp as f32 + hr;
        match on {
            Some(true) => {
                fill(g, track, hr, hr, argb(ACCENT, 1.0));
                circle(g, (l + w) as f32 - hr, cy, pf(6, dpi), argb(rgb(255, 255, 255), 1.0));
            }
            v => {
                let edge = if v.is_some() { DIM } else { OFF };
                fill(g, track, hr, hr, argb(edge, 1.0));
                fill(g, rc(l + 1, tp + 1, l + w - 1, tp + h - 1), hr - 1.0, hr - 1.0, argb(CARD, 1.0));
                circle(g, l as f32 + hr, cy, pf(5, dpi), argb(edge, 1.0));
            }
        }
        GdipDeleteGraphics(g);
    }
}

/// The volume slider: an accent fill up to a white knob with an accent centre.
pub unsafe fn paint_slider(dc: HDC, l: i32, rt: i32, cy: i32, dpi: i32, v: Option<f32>) {
    unsafe {
        let Some(g) = gfx(dc) else { return };
        let h = p(4, dpi);
        let x = l + ((rt - l) as f32 * v.unwrap_or(0.0)) as i32;
        fill(g, rc(l, cy - h / 2, rt, cy - h / 2 + h), h as f32 / 2.0, h as f32 / 2.0, argb(OFF, 1.0));
        if x > l {
            fill(g, rc(l, cy - h / 2, x, cy - h / 2 + h), h as f32 / 2.0, h as f32 / 2.0, argb(ACCENT, 1.0));
        }
        if v.is_some() {
            circle(g, x as f32, cy as f32, pf(11, dpi), argb(RIM, 1.0));
            circle(g, x as f32, cy as f32, pf(10, dpi), argb(CARD, 1.0));
            circle(g, x as f32, cy as f32, pf(6, dpi), argb(ACCENT, 1.0));
        }
        GdipDeleteGraphics(g);
    }
}
