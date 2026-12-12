//! Super WXP theme for rust-explorer: modern Windows XP File Explorer
//! (glossy Luna blue title/tab bar, light sky-blue toolbar, white breadcrumb strip,
//! royal-blue left sidebar, and right-hand System Tasks / Other places panel).
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::{cell::Cell, path::Path};
use windows_sys::Win32::Graphics::{Gdi::*, GdiPlus::*};
use winrust_common::{t, tf};

pub fn on() -> bool {
    winrust_common::style::style() == winrust_common::style::Style::SuperWxp
}

pub const TITLE_H: i32 = 36;
pub const BAR_H: i32 = 42;
pub const CRUMB_H: i32 = 32;
pub const CHROME_H: i32 = TITLE_H + BAR_H; // 78
pub const NAV_W: i32 = 206;
pub const RIGHT_W: i32 = 256;
pub const STATUS_H: i32 = 26;

// Hit IDs extending ui.rs constants
pub const UP: i32 = 3;
pub const RELOAD: i32 = 4;
pub const NEW_FOLDER: i32 = 15;
pub const UNDO_CMD: i32 = 16;

// Main window interactive elements (breadcrumbs & right-panel task links)
const MAIN_CRUMB: i32 = 1000;
const MAIN_TASK: i32 = 2000;

thread_local! {
    static MAIN_HOT: Cell<i32> = const { Cell::new(-1) };
}

fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    winrust_common::style::rgb(r, g, b)
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t.clamp(0.0, 1.0)) as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

fn sc(v: i32) -> i32 {
    ui::sc(v)
}

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    let mut path: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    let d = (rad * 2.0).min(w).min(h).max(1.0);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn top_round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    let mut path: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    let d = (rad * 2.0).min(w).min(h).max(1.0);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathLine(path, x + w, y + h, x, y + h);
    GdipClosePathFigure(path);
    path
}

unsafe fn fill_vgrad_rect(g: *mut GpGraphics, x: i32, y: i32, w: i32, h: i32, top: u32, bot: u32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let mut br: *mut GpLineGradient = ptr::null_mut();
    GdipCreateLineBrushI(
        &Point { X: x, Y: y },
        &Point { X: x, Y: y + h.max(1) },
        top,
        bot,
        WrapModeTileFlipXY,
        &mut br,
    );
    GdipFillRectangleI(g, br as *mut GpBrush, x, y, w, h);
    GdipDeleteBrush(br as *mut GpBrush);
}

unsafe fn fill_hgrad_rect(g: *mut GpGraphics, x: i32, y: i32, w: i32, h: i32, left: u32, right: u32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let mut br: *mut GpLineGradient = ptr::null_mut();
    GdipCreateLineBrushI(
        &Point { X: x, Y: y },
        &Point { X: x + w.max(1), Y: y },
        left,
        right,
        WrapModeTileFlipXY,
        &mut br,
    );
    GdipFillRectangleI(g, br as *mut GpBrush, x, y, w, h);
    GdipDeleteBrush(br as *mut GpBrush);
}

unsafe fn fill_vgrad_path(g: *mut GpGraphics, path: *mut GpPath, y0: i32, y1: i32, top: u32, bot: u32) {
    let mut br: *mut GpLineGradient = ptr::null_mut();
    GdipCreateLineBrushI(
        &Point { X: 0, Y: y0 },
        &Point { X: 0, Y: y1.max(y0 + 1) },
        top,
        bot,
        WrapModeTileFlipXY,
        &mut br,
    );
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
}

unsafe fn stroke_path(g: *mut GpGraphics, path: *mut GpPath, color: u32, width: f32) {
    let mut pen: *mut GpPen = ptr::null_mut();
    GdipCreatePen1(color, width, UnitPixel, &mut pen);
    GdipDrawPath(g, pen, path);
    GdipDeletePen(pen);
}

unsafe fn fill_round_grad(g: *mut GpGraphics, r: RECT, rad: f32, top: u32, bot: u32, border: Option<u32>) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let path = round_path(r.left as f32, r.top as f32, w, h, rad);
    fill_vgrad_path(g, path, r.top, r.bottom, top, bot);
    if let Some(bc) = border {
        stroke_path(g, path, bc, 1.0);
    }
    GdipDeletePath(path);
}

unsafe fn fill_solid_path(g: *mut GpGraphics, path: *mut GpPath, color: u32) {
    let mut br: *mut GpSolidFill = ptr::null_mut();
    GdipCreateSolidFill(color, &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
}

unsafe fn fill_a(dc: HDC, r: RECT, c: u32, rad: i32, a: u8) {
    let (wd, ht) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if wd <= 0.0 || ht <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let path = round_path(r.left as f32, r.top as f32, wd, ht, rad as f32);
    let mut br: *mut GpSolidFill = ptr::null_mut();
    GdipCreateSolidFill(argb(c, a as f32 / 255.0), &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

unsafe fn paint_xp_folder_sm(g: *mut GpGraphics, cx: f32, cy: f32, sz: f32) {
    let fw = sz;
    let fh = sz * 0.74;
    let x = cx - fw * 0.5;
    let y = cy - fh * 0.5 + 1.0;
    let tab = round_path(x, y - sz * 0.14, fw * 0.44, sz * 0.30, 2.0);
    fill_vgrad_path(g, tab, (y - 4.0) as i32, (y + 4.0) as i32, argb(rgb(246, 206, 94), 1.0), argb(rgb(218, 166, 48), 1.0));
    GdipDeletePath(tab);
    let body = round_path(x, y, fw, fh, 2.5);
    fill_vgrad_path(g, body, y as i32, (y + fh) as i32, argb(rgb(255, 228, 126), 1.0), argb(rgb(232, 174, 46), 1.0));
    stroke_path(g, body, argb(rgb(198, 142, 28), 0.75), 0.8);
    GdipDeletePath(body);
}

unsafe fn paint_search_lens(g: *mut GpGraphics, cx: f32, cy: f32, rad: f32) {
    let mut hpen: *mut GpPen = ptr::null_mut();
    GdipCreatePen1(argb(rgb(228, 178, 96), 1.0), sc(2).max(2) as f32, UnitPixel, &mut hpen);
    GdipSetPenStartCap(hpen, LineCapRound);
    GdipSetPenEndCap(hpen, LineCapRound);
    GdipDrawLine(g, hpen, cx + rad * 0.65, cy + rad * 0.65, cx + rad * 1.45, cy + rad * 1.45);
    GdipDeletePen(hpen);

    let lx = (cx - rad) as i32;
    let ly = (cy - rad) as i32;
    let ld = (rad * 2.0) as i32;
    let mut lbr: *mut GpLineGradient = ptr::null_mut();
    GdipCreateLineBrushI(
        &Point { X: lx, Y: ly },
        &Point { X: lx, Y: ly + ld.max(1) },
        argb(rgb(186, 242, 255), 0.96),
        argb(rgb(56, 168, 232), 0.96),
        WrapModeTileFlipXY,
        &mut lbr,
    );
    GdipFillEllipse(g, lbr as *mut GpBrush, cx - rad, cy - rad, rad * 2.0, rad * 2.0);
    GdipDeleteBrush(lbr as *mut GpBrush);

    let mut rpen: *mut GpPen = ptr::null_mut();
    GdipCreatePen1(argb(rgb(235, 250, 255), 0.92), 1.2, UnitPixel, &mut rpen);
    GdipDrawArc(g, rpen, cx - rad, cy - rad, rad * 2.0, rad * 2.0, 0.0, 360.0);
    GdipDeletePen(rpen);
}

unsafe fn paint_chevron_badge(g: *mut GpGraphics, cx: f32, cy: f32, up: bool) {
    let d = sc(16) as f32;
    let p = round_path(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5);
    fill_vgrad_path(
        g,
        p,
        (cy - d * 0.5) as i32,
        (cy + d * 0.5) as i32,
        argb(rgb(138, 206, 255), 0.95),
        argb(rgb(36, 122, 232), 0.95),
    );
    stroke_path(g, p, argb(rgb(220, 244, 255), 0.85), 0.9);
    GdipDeletePath(p);

    let mut pen: *mut GpPen = ptr::null_mut();
    GdipCreatePen1(argb(rgb(255, 255, 255), 0.96), 1.5, UnitPixel, &mut pen);
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    let dy = if up { -sc(2) as f32 } else { sc(2) as f32 };
    GdipDrawLine(g, pen, cx - sc(3) as f32, cy - dy * 0.5, cx, cy + dy * 0.7);
    GdipDrawLine(g, pen, cx + sc(3) as f32, cy - dy * 0.5, cx, cy + dy * 0.7);
    GdipDeletePen(pen);
}

// ---------- Chrome (Title/Tab Row + Action Toolbar) ----------

pub struct WxpChromeLayout {
    pub tabs: Vec<RECT>,
    pub close: Vec<RECT>,
    pub plus: RECT,
    pub caps: Vec<RECT>,
    pub back: RECT,
    pub fwd: RECT,
    pub up: RECT,
    pub reload: RECT,
    pub new_btn: RECT,
    pub cmds: Vec<RECT>,
    pub view: RECT,
    pub addr: RECT,
    pub undo: RECT,
    pub search: RECT,
    pub edit: RECT,
}

pub fn search_rect(cw: i32) -> RECT {
    let sw = sc(216).min((cw / 4).max(sc(130)));
    rc(cw - sc(12) - sw, sc(TITLE_H + 6), cw - sc(12), sc(CHROME_H - 6))
}

pub fn chrome_layout(cw: i32, n: usize) -> WxpChromeLayout {
    // Row 1: Tabs (always shown) + '+' + XP Min/Max/Close buttons
    let cap_w = sc(26);
    let cap_h = sc(22);
    let cap_y = (sc(TITLE_H) - cap_h) / 2;
    let caps: Vec<RECT> = (0..3)
        .map(|i| {
            let r = cw - sc(8) - (2 - i) * (cap_w + sc(4));
            rc(r - cap_w, cap_y, r, cap_y + cap_h)
        })
        .collect();

    let (tabs, close, plus) = if crate::pick::on() {
        (vec![], vec![], rc(0, 0, 0, 0))
    } else {
        let tab_room = (caps[0].left - sc(16) - sc(32)).max(sc(80));
        let n = n.max(1);
        let tw = (tab_room / n as i32).min(sc(192)).max(sc(64));
        let ty0 = sc(4);
        let ty1 = sc(TITLE_H - 4);
        let tabs: Vec<RECT> = (0..n as i32)
            .map(|i| rc(sc(10) + i * (tw + sc(4)), ty0, sc(10) + i * (tw + sc(4)) + tw, ty1))
            .collect();
        let close: Vec<RECT> = tabs
            .iter()
            .map(|t| rc(t.right - sc(22), (t.top + t.bottom) / 2 - sc(9), t.right - sc(4), (t.top + t.bottom) / 2 + sc(9)))
            .collect();
        let px = tabs.last().map_or(sc(10), |t| t.right + sc(4));
        let plus = rc(px, ty0 + sc(2), px + sc(26), ty1 - sc(2));
        (tabs, close, plus)
    };

    // Row 2: Light sky-blue action bar
    let by0 = sc(TITLE_H + 5);
    let by1 = sc(CHROME_H - 5);
    let bs = sc(30);
    let mut x = sc(10);
    let back = rc(x, by0, x + bs, by1);
    x = back.right + sc(2);
    let fwd = rc(x, by0, x + bs, by1);
    x = fwd.right + sc(2);
    let up = rc(x, by0, x + bs, by1);
    x = up.right + sc(2);
    let reload = rc(x, by0, x + bs, by1);
    x = reload.right + sc(8);

    let new_btn = rc(x, by0 + sc(1), x + sc(98), by1 - sc(1));
    x = new_btn.right + sc(12);

    let search = search_rect(cw);
    let right_limit = search.left - sc(10);

    let mut cmds = Vec::new();
    if x + sc(5 * 30 + 160) < right_limit {
        for _ in 0..5 {
            cmds.push(rc(x, by0, x + sc(30), by1));
            x += sc(30);
        }
        x += sc(10);
    }

    let view = if x + sc(86) <= right_limit {
        let r = rc(x, by0, x + sc(86), by1);
        x = r.right + sc(4);
        r
    } else {
        rc(0, 0, 0, 0)
    };
    let addr = if x + sc(34) <= right_limit {
        let r = rc(x, by0, x + sc(34), by1);
        x = r.right + sc(4);
        r
    } else {
        rc(0, 0, 0, 0)
    };
    let undo = if x + sc(94) <= right_limit {
        rc(x, by0, x + sc(94), by1)
    } else {
        rc(0, 0, 0, 0)
    };

    let edit = rc(sc(10), by0 + sc(2), (search.left - sc(12)).max(sc(120)), by1 - sc(2));

    WxpChromeLayout {
        tabs,
        close,
        plus,
        caps,
        back,
        fwd,
        up,
        reload,
        new_btn,
        cmds,
        view,
        addr,
        undo,
        search,
        edit,
    }
}

pub fn chrome_hit(l: &WxpChromeLayout, x: i32, y: i32) -> i32 {
    for (i, c) in l.caps.iter().enumerate() {
        if inside(c, x, y) {
            return ui::CAP + i as i32;
        }
    }
    for (i, c) in l.close.iter().enumerate() {
        if inside(c, x, y) {
            return ui::CLOSE + i as i32;
        }
    }
    for (i, t) in l.tabs.iter().enumerate() {
        if inside(t, x, y) {
            return ui::TAB + i as i32;
        }
    }
    if inside(&l.plus, x, y) {
        return ui::PLUS;
    }
    for (k, r) in [
        (ui::BACK, &l.back),
        (ui::FWD, &l.fwd),
        (UP, &l.up),
        (RELOAD, &l.reload),
        (NEW_FOLDER, &l.new_btn),
        (ui::VIEW, &l.view),
        (ui::ADDR, &l.addr),
        (UNDO_CMD, &l.undo),
    ] {
        if r.right > r.left && inside(r, x, y) {
            return k;
        }
    }
    for (i, r) in l.cmds.iter().enumerate() {
        if inside(r, x, y) {
            return ui::CMD + i as i32;
        }
    }
    ui::NONE
}

pub unsafe fn paint_chrome(
    dc: HDC,
    cr: RECT,
    labels: &[String],
    active: usize,
    can_back: bool,
    can_fwd: bool,
    thumbs: bool,
    editing: bool,
    zoomed: bool,
    hot: i32,
) {
    let (w, _) = (cr.right, cr.bottom);
    let l = chrome_layout(w, labels.len());
    let (title_h, bar_h) = (sc(TITLE_H), sc(BAR_H));

    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

        // Row 1: Glossy Luna blue title / tab bar
        fill_vgrad_rect(g, 0, 0, w, title_h, argb(rgb(72, 162, 255), 1.0), argb(rgb(18, 98, 214), 1.0));
        fill_vgrad_rect(g, 0, 0, w, sc(10), argb(rgb(255, 255, 255), 0.20), argb(rgb(255, 255, 255), 0.0));

        // Row 2: Light sky-blue action toolbar
        fill_vgrad_rect(g, 0, title_h, w, bar_h, argb(rgb(238, 246, 255), 1.0), argb(rgb(220, 236, 252), 1.0));

        let mut pen: *mut GpPen = ptr::null_mut();
        GdipCreatePen1(argb(rgb(180, 212, 246), 1.0), 1.0, UnitPixel, &mut pen);
        GdipDrawLine(g, pen, 0.0, (title_h + bar_h - 1) as f32, w as f32, (title_h + bar_h - 1) as f32);
        GdipDeletePen(pen);

        // Tabs (or dialog title in picker mode)
        if crate::pick::on() {
            paint_xp_folder_sm(g, sc(20) as f32, title_h as f32 * 0.5, sc(16) as f32);
        } else {
            for (i, t) in l.tabs.iter().enumerate() {
            let on = i == active;
            let th = ui::hv(ui::TAB + i as i32, hot == ui::TAB + i as i32 || hot == ui::CLOSE + i as i32);
            if on {
                fill_round_grad(
                    g,
                    *t,
                    sc(7) as f32,
                    argb(rgb(88, 174, 255), 0.96),
                    argb(rgb(36, 124, 232), 0.96),
                    Some(argb(rgb(190, 228, 255), 0.78)),
                );
            } else if th > 0.02 {
                fill_round_grad(
                    g,
                    *t,
                    sc(7) as f32,
                    argb(rgb(120, 192, 255), 0.45 * th),
                    argb(rgb(48, 134, 238), 0.45 * th),
                    Some(argb(rgb(200, 234, 255), 0.35 * th)),
                );
            }
            paint_xp_folder_sm(g, t.left as f32 + sc(16) as f32, (t.top + t.bottom) as f32 * 0.5, sc(14) as f32);
            }
        }

        // XP Caption buttons (Min, Max, Red Close)
        for (i, c) in l.caps.iter().enumerate() {
            let k = ui::CAP + i as i32;
            let th = ui::hv(k, hot == k);
            let (top, bot, rim) = if i == 2 {
                (
                    argb(mix(rgb(246, 102, 86), rgb(255, 132, 118), th), 1.0),
                    argb(mix(rgb(208, 36, 24), rgb(232, 52, 38), th), 1.0),
                    argb(rgb(255, 212, 206), 0.88),
                )
            } else {
                (
                    argb(mix(rgb(114, 190, 255), rgb(148, 212, 255), th), 1.0),
                    argb(mix(rgb(42, 130, 234), rgb(64, 152, 248), th), 1.0),
                    argb(rgb(220, 242, 255), 0.85),
                )
            };
            fill_round_grad(g, *c, sc(5) as f32, top, bot, Some(rim));
        }

        if !editing {
            // Glossy "+ New" pill button
            let nth = ui::hv(NEW_FOLDER, hot == NEW_FOLDER);
            fill_round_grad(
                g,
                l.new_btn,
                sc(6) as f32,
                argb(mix(rgb(68, 156, 250), rgb(100, 178, 255), nth), 1.0),
                argb(mix(rgb(26, 114, 224), rgb(44, 132, 238), nth), 1.0),
                Some(argb(rgb(176, 220, 255), 0.85)),
            );
            let mut sep_pen: *mut GpPen = ptr::null_mut();
            if GdipCreatePen1(argb(rgb(255, 255, 255), 0.36), 1.0, UnitPixel, &mut sep_pen) == 0 && !sep_pen.is_null() {
                let sx = (l.new_btn.right - sc(22)) as f32;
                GdipDrawLine(g, sep_pen, sx, (l.new_btn.top + sc(6)) as f32, sx, (l.new_btn.bottom - sc(6)) as f32);
                GdipDeletePen(sep_pen);
            }
        }

        // Glossy Blue Search Pill
        fill_round_grad(
            g,
            l.search,
            sc(6) as f32,
            argb(rgb(56, 144, 240), 1.0),
            argb(rgb(32, 118, 226), 1.0),
            Some(argb(rgb(172, 216, 255), 0.85)),
        );
        paint_search_lens(g, l.search.left as f32 + sc(14) as f32, (l.search.top + l.search.bottom) as f32 * 0.5 - 1.0, sc(6) as f32);

        GdipDeleteGraphics(g);
    }

    SetBkMode(dc, TRANSPARENT as i32);

    let (f_txt, f_glyph, f_small) = (
        ui::font(13, 400, ui::ui_face()) as HFONT,
        ui::font(14, 400, winrust_common::style::icon_face()) as HFONT,
        ui::font(10, 400, winrust_common::style::icon_face()) as HFONT,
    );
    let of = SelectObject(dc, f_txt);
    let white = rgb(255, 255, 255);
    let slate = rgb(34, 52, 78);
    let dim_slate = rgb(138, 158, 184);

    // Tab labels + close X + '+' (or dialog title in picker mode)
    if crate::pick::on() {
        let f_title = ui::font(14, 600, ui::ui_face()) as HFONT;
        SelectObject(dc, f_title);
        ui::text(dc, &crate::pick::title(), rc(sc(34), 0, l.caps[0].left - sc(12), title_h), white, DT_LEFT);
        SelectObject(dc, f_small);
        DeleteObject(f_title);
    } else {
        for (i, t) in l.tabs.iter().enumerate() {
            let on = i == active;
            let th = ui::hv(ui::TAB + i as i32, hot == ui::TAB + i as i32 || hot == ui::CLOSE + i as i32);
            SelectObject(dc, f_txt);
            ui::text(
                dc,
                &labels[i],
                rc(t.left + sc(28), t.top, t.right - sc(24), t.bottom),
                if on || th > 0.3 { white } else { rgb(216, 236, 255) },
                DT_LEFT,
            );
            let c = l.close[i];
            if hot == ui::CLOSE + i as i32 {
                fill_a(dc, c, white, sc(5), 60);
            }
            SelectObject(dc, f_small);
            ui::text(dc, "\u{E711}", c, if on { white } else { rgb(206, 230, 255) }, DT_CENTER);
        }
        if hot == ui::PLUS {
            fill_a(dc, l.plus, white, sc(6), 55);
        }
        SelectObject(dc, f_small);
        ui::text(dc, "\u{E710}", l.plus, white, DT_CENTER);
    }

    // Caption glyphs
    SelectObject(dc, f_small);
    for (i, c) in l.caps.iter().enumerate() {
        let gch = match i {
            0 => "\u{E921}",
            1 if zoomed => "\u{E923}",
            1 => "\u{E922}",
            _ => "\u{E8BB}",
        };
        ui::text(dc, gch, *c, white, DT_CENTER);
    }

    if editing {
        fill_a(dc, l.edit, white, sc(6), 240);
    } else {
        // Toolbar buttons on Row 2
        let hov_toolbar = |key: i32, r: RECT| {
            let t = ui::hv(key, hot == key);
            if t > 0.01 {
                fill_a(dc, r, rgb(42, 132, 236), sc(6), (36.0 * t) as u8);
            }
        };
        SelectObject(dc, f_glyph);
        for (k, r, gch, en) in [
            (ui::BACK, l.back, "\u{E72B}", can_back),
            (ui::FWD, l.fwd, "\u{E72A}", can_fwd),
            (UP, l.up, "\u{E74A}", true),
            (RELOAD, l.reload, "\u{E72C}", true),
        ] {
            if en {
                hov_toolbar(k, r);
            }
            ui::text(dc, gch, r, if en { slate } else { dim_slate }, DT_CENTER);
        }

        // "+ New | v" text
        SelectObject(dc, f_small);
        ui::text(dc, "\u{E710}", rc(l.new_btn.left + sc(6), l.new_btn.top, l.new_btn.left + sc(24), l.new_btn.bottom), white, DT_CENTER);
        ui::text(dc, "\u{E70D}", rc(l.new_btn.right - sc(22), l.new_btn.top, l.new_btn.right - sc(4), l.new_btn.bottom), white, DT_CENTER);
        SelectObject(dc, f_txt);
        ui::text(dc, t!("Создать", "New", ja: "新規", pt: "Novo", zh: "新建"), rc(l.new_btn.left + sc(24), l.new_btn.top, l.new_btn.right - sc(24), l.new_btn.bottom), white, DT_LEFT);

        // File commands
        SelectObject(dc, f_glyph);
        let glyphs = ["\u{E8C6}", "\u{E8C8}", "\u{E77F}", "\u{E8AC}", "\u{E74D}"];
        for (i, r) in l.cmds.iter().enumerate() {
            hov_toolbar(ui::CMD + i as i32, *r);
            ui::text(dc, glyphs[i], *r, slate, DT_CENTER);
        }

        if l.view.right > l.view.left {
            hov_toolbar(ui::VIEW, l.view);
            SelectObject(dc, f_glyph);
            ui::text(dc, if thumbs { "\u{E8FD}" } else { "\u{F0E2}" }, rc(l.view.left + sc(6), l.view.top, l.view.left + sc(28), l.view.bottom), slate, DT_CENTER);
            SelectObject(dc, f_txt);
            ui::text(dc, t!("Вид", "View", ja: "表示", pt: "Exibir", zh: "查看"), rc(l.view.left + sc(28), l.view.top, l.view.right - sc(4), l.view.bottom), slate, DT_LEFT);
        }
        if l.addr.right > l.addr.left {
            hov_toolbar(ui::ADDR, l.addr);
            SelectObject(dc, f_glyph);
            ui::text(dc, "\u{E71B}", l.addr, slate, DT_CENTER);
        }
        if l.undo.right > l.undo.left {
            hov_toolbar(UNDO_CMD, l.undo);
            SelectObject(dc, f_glyph);
            ui::text(dc, "\u{E7A7}", rc(l.undo.left + sc(4), l.undo.top, l.undo.left + sc(26), l.undo.bottom), slate, DT_CENTER);
            SelectObject(dc, f_txt);
            ui::text(dc, t!("Отмена", "Undo", ja: "元に戻す", pt: "Desfazer", zh: "撤销"), rc(l.undo.left + sc(26), l.undo.top, l.undo.right - sc(4), l.undo.bottom), slate, DT_LEFT);
        }
    }

    SelectObject(dc, of);
    for f in [f_txt, f_glyph, f_small] {
        DeleteObject(f);
    }
}

// ---------- Left Royal-Blue XP Sidebar ----------

const NAV_TOP_M: i32 = 16;
const NAV_SEC_GAP: i32 = 12;
const NAV_HEAD_H: i32 = 34;
const NAV_ITEM_H: i32 = 36;
const NAV_DRIVE_H: i32 = 54;

pub unsafe fn paint_nav(dc: HDC, cr: RECT, cur: &str, hot: i32, items: &[(String, String, &'static str, Option<(u64, u64)>)]) {
    let (w, h) = (cr.right, cr.bottom);
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

        let mid = h / 2;
        fill_vgrad_rect(g, 0, 0, w, mid.max(1), argb(rgb(88, 166, 250), 1.0), argb(rgb(36, 120, 226), 1.0));
        fill_vgrad_rect(g, 0, mid, w, (h - mid).max(1), argb(rgb(36, 120, 226), 1.0), argb(rgb(12, 74, 166), 1.0));

        let mut pen: *mut GpPen = ptr::null_mut();
        GdipCreatePen1(argb(rgb(138, 194, 250), 0.9), 1.0, UnitPixel, &mut pen);
        GdipDrawLine(g, pen, (w - 1) as f32, 0.0, (w - 1) as f32, h as f32);
        GdipDeletePen(pen);
        GdipDeleteGraphics(g);
    }

    SetBkMode(dc, TRANSPARENT as i32);

    let (f_txt, f_head, f_glyph, f_small) = (
        ui::font(13, 400, ui::ui_face()) as HFONT,
        ui::font(12, 600, ui::ui_face()) as HFONT,
        ui::font(14, 400, winrust_common::style::icon_face()) as HFONT,
        ui::font(10, 400, ui::ui_face()) as HFONT,
    );
    let of = SelectObject(dc, f_txt);

    let here = items
        .iter()
        .enumerate()
        .filter(|(_, (_, p, _, _))| !p.is_empty() && cur.starts_with(&p.to_lowercase()))
        .max_by_key(|(_, (_, p, _, _))| p.len())
        .map(|(i, _)| i);

    let mut y = sc(NAV_TOP_M);
    for (i, (title, path, glyph, cap)) in items.iter().enumerate() {
        if path.is_empty() {
            if i > 0 {
                y += sc(NAV_SEC_GAP);
            }
            let hh = sc(NAV_HEAD_H);
            let mut g: *mut GpGraphics = ptr::null_mut();
            if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                paint_chevron_badge(g, sc(18) as f32, (y + hh / 2) as f32, false);
                GdipDeleteGraphics(g);
            }
            SelectObject(dc, f_head);
            ui::text(dc, title, rc(sc(32), y, w - sc(8), y + hh), rgb(232, 244, 255), DT_LEFT);
            y += hh;
            continue;
        }
        let hgt = sc(if cap.is_some() { NAV_DRIVE_H } else { NAV_ITEM_H });
        let r = rc(0, y, w - 1, y + hgt);
        let is_here = here == Some(i);
        let is_hot = hot == i as i32;

        if is_here {
            let mut g: *mut GpGraphics = ptr::null_mut();
            if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
                fill_hgrad_rect(g, 0, y, w - 1, hgt, argb(rgb(104, 178, 252), 0.72), argb(rgb(230, 244, 255), 0.96));
                let mut pen: *mut GpPen = ptr::null_mut();
                GdipCreatePen1(argb(rgb(255, 255, 255), 0.65), 1.0, UnitPixel, &mut pen);
                GdipDrawLine(g, pen, 0.0, y as f32, (w - 1) as f32, y as f32);
                GdipDrawLine(g, pen, 0.0, (y + hgt - 1) as f32, (w - 1) as f32, (y + hgt - 1) as f32);
                GdipDeletePen(pen);
                GdipDeleteGraphics(g);
            }
        } else if is_hot {
            fill_a(dc, rc(sc(6), y + sc(1), w - sc(6), y + hgt - sc(1)), rgb(255, 255, 255), sc(6), 44);
        }

        let line = if cap.is_some() {
            rc(r.left, y + sc(2), r.right, y + sc(30))
        } else {
            rc(r.left, y, r.right, y + hgt)
        };
        let is_folder_glyph = matches!(*glyph, "\u{E7F4}" | "\u{E896}" | "\u{E8A5}" | "\u{E91B}" | "\u{E8D6}" | "\u{E714}" | "\u{E8B7}");
        if is_folder_glyph {
            let mut g: *mut GpGraphics = ptr::null_mut();
            if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                paint_xp_folder_sm(g, sc(20) as f32, (line.top + line.bottom) as f32 * 0.5, sc(16) as f32);
                GdipDeleteGraphics(g);
            }
        } else {
            SelectObject(dc, f_glyph);
            ui::text(dc, glyph, rc(sc(8), line.top, sc(32), line.bottom), if is_here { rgb(18, 68, 148) } else { rgb(220, 240, 255) }, DT_CENTER);
        }

        SelectObject(dc, f_txt);
        ui::text(dc, title, rc(sc(36), line.top, w - sc(8), line.bottom), if is_here { rgb(16, 46, 98) } else { rgb(255, 255, 255) }, DT_LEFT);

        if let Some((free, total)) = cap {
            let used = 1.0 - *free as f32 / (*total).max(1) as f32;
            let bar = rc(sc(36), y + sc(31), w - sc(14), y + sc(35));
            fill_a(dc, bar, rgb(255, 255, 255), sc(3), 75);
            let fw = ((bar.right - bar.left) as f32 * used).max(sc(3) as f32) as i32;
            fill_a(dc, rc(bar.left, bar.top, bar.left + fw, bar.bottom), if used > 0.9 { winrust_common::style::BAD } else { rgb(170, 232, 255) }, sc(3), 235);
            SelectObject(dc, f_small);
            let gb = |b: u64| b as f64 / 1_073_741_824.0;
            ui::text(
                dc,
                &tf!("Свободно {:.0} ГБ из {:.0} ГБ", "{:.0} GB free of {:.0} GB", pt: "{:.0} GB livres de {:.0} GB", gb(*free), gb(*total)),
                rc(bar.left, y + sc(36), w - sc(8), y + hgt - sc(2)),
                rgb(206, 230, 255),
                DT_LEFT,
            );
        }
        y += hgt;
    }

    SelectObject(dc, of);
    for f in [f_txt, f_head, f_glyph, f_small] {
        DeleteObject(f);
    }
}

pub fn nav_hit(y: i32, items: &[(bool, bool)]) -> Option<usize> {
    let mut top = sc(NAV_TOP_M);
    for (i, &(is_head, is_drive)) in items.iter().enumerate() {
        if is_head && i > 0 {
            top += sc(NAV_SEC_GAP);
        }
        let hgt = sc(if is_head { NAV_HEAD_H } else if is_drive { NAV_DRIVE_H } else { NAV_ITEM_H });
        if y >= top && y < top + hgt {
            return (!is_head).then_some(i);
        }
        top += hgt;
    }
    None
}

// ---------- Main Window Surface: Breadcrumb Bar + Right XP Tasks Panel + Status Bar ----------

const CARD_TOP_M: i32 = 18;
const CARD_HDR_H: i32 = 34;
const CARD_PAD_Y: i32 = 14;
const TASK_H: i32 = 30;
const TASK_STEP: i32 = 38;
const CARD_H: i32 = CARD_HDR_H + CARD_PAD_Y + TASK_STEP * 2 + TASK_H + CARD_PAD_Y; // 168
const CARD_GAP: i32 = 18;

pub fn right_panel_on(cw: i32) -> bool {
    cw >= sc(920) && !crate::pick::on()
}

fn task_rects(cw: i32) -> Vec<(RECT, usize)> {
    if !right_panel_on(cw) {
        return vec![];
    }
    let rx = cw - sc(RIGHT_W);
    let cy1 = sc(CHROME_H + CRUMB_H + CARD_TOP_M);
    let mut v = Vec::new();
    for i in 0..3 {
        let y = cy1 + sc(CARD_HDR_H + CARD_PAD_Y + i as i32 * TASK_STEP);
        v.push((rc(rx + sc(18), y, cw - sc(18), y + sc(TASK_H)), i));
    }
    let cy2 = cy1 + sc(CARD_H + CARD_GAP);
    for i in 0..3 {
        let y = cy2 + sc(CARD_HDR_H + CARD_PAD_Y + i as i32 * TASK_STEP);
        v.push((rc(rx + sc(18), y, cw - sc(18), y + sc(TASK_H)), 3 + i));
    }
    v
}

pub fn main_hit(cw: i32, x: i32, y: i32, crumbs: &[(RECT, PathBuf)]) -> Option<i32> {
    for (i, (r, _)) in crumbs.iter().enumerate() {
        if inside(r, x, y) {
            return Some(MAIN_CRUMB + i as i32);
        }
    }
    for (r, idx) in task_rects(cw) {
        if inside(&r, x, y) {
            return Some(MAIN_TASK + idx as i32);
        }
    }
    None
}

pub unsafe fn main_hover(h: HWND, cw: i32, x: i32, y: i32, crumbs: &[(RECT, PathBuf)]) {
    let k = main_hit(cw, x, y, crumbs).unwrap_or(-1);
    if MAIN_HOT.replace(k) != k {
        InvalidateRect(h, ptr::null(), 0);
    }
}

pub unsafe fn main_leave(h: HWND) {
    if MAIN_HOT.replace(-1) != -1 {
        InvalidateRect(h, ptr::null(), 0);
    }
}

pub unsafe fn main_click(h: HWND, cw: i32, x: i32, y: i32, crumbs: &[(RECT, PathBuf)]) -> bool {
    match main_hit(cw, x, y, crumbs) {
        Some(k) if k >= MAIN_TASK => {
            PostMessageW(h, ui::WM_UI, 22, (k - MAIN_TASK) as isize);
            true
        }
        Some(k) if k >= MAIN_CRUMB => {
            PostMessageW(h, ui::WM_UI, 21, (k - MAIN_CRUMB) as isize);
            true
        }
        _ => false,
    }
}

pub fn task_target(idx: usize) -> Option<(bool, String)> {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\".into());
    match idx {
        0 => Some((false, "ms-settings:about".into())),
        1 => Some((false, "ms-settings:appsfeatures".into())),
        2 => Some((false, "ms-settings:".into())),
        3 => Some((true, format!(r"{home}\Desktop"))),
        4 => Some((true, format!(r"{home}\Documents"))),
        5 => Some((true, format!(r"{home}\Downloads"))),
        _ => None,
    }
}

pub unsafe fn paint_main(
    dc: HDC,
    cr: RECT,
    nw: i32,
    dir: &Path,
    crumbs_out: &mut Vec<(RECT, PathBuf)>,
    crumbs_parts: Vec<(String, PathBuf)>,
    status_line: &str,
) {
    let (cw, ch) = (cr.right, (cr.bottom - crate::pick::bar_h()).max(0));
    let rw = if right_panel_on(cw) { sc(RIGHT_W) } else { 0 };
    let top_y = sc(CHROME_H);
    let crumb_b = top_y + sc(CRUMB_H);
    let stat_t = if crate::pick::on() { ch } else { ch - sc(STATUS_H) };
    let hot = MAIN_HOT.get();

    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

        // Breadcrumb bar (white)
        fill_vgrad_rect(g, nw, top_y, cw - nw, sc(CRUMB_H), argb(rgb(255, 255, 255), 1.0), argb(rgb(246, 250, 255), 1.0));
        let mut pen: *mut GpPen = ptr::null_mut();
        GdipCreatePen1(argb(rgb(214, 230, 250), 1.0), 1.0, UnitPixel, &mut pen);
        GdipDrawLine(g, pen, nw as f32, (crumb_b - 1) as f32, cw as f32, (crumb_b - 1) as f32);

        // Bottom status bar (light ice-blue)
        if !crate::pick::on() {
            fill_vgrad_rect(g, nw, stat_t, cw - nw, sc(STATUS_H), argb(rgb(236, 244, 254), 1.0), argb(rgb(224, 238, 252), 1.0));
            GdipDrawLine(g, pen, nw as f32, stat_t as f32, cw as f32, stat_t as f32);
        }

        // Right XP Tasks Panel
        if rw > 0 {
            let rx = cw - rw;
            fill_vgrad_rect(g, rx, crumb_b, rw, (stat_t - crumb_b).max(1), argb(rgb(238, 245, 254), 1.0), argb(rgb(214, 230, 250), 1.0));
            GdipSetPenColor(pen, argb(rgb(198, 220, 246), 1.0));
            GdipDrawLine(g, pen, rx as f32, crumb_b as f32, rx as f32, stat_t as f32);

            let cy1 = crumb_b + sc(CARD_TOP_M);
            let cy2 = cy1 + sc(CARD_H + CARD_GAP);
            for (card_y, card_h) in [(cy1, sc(CARD_H)), (cy2, sc(CARD_H))] {
                let cx = rx + sc(10);
                let cw_card = rw - sc(20);
                let body = round_path(cx as f32, card_y as f32, cw_card as f32, card_h as f32, sc(8) as f32);
                fill_vgrad_path(g, body, card_y, card_y + card_h, argb(rgb(255, 255, 255), 0.96), argb(rgb(240, 247, 255), 0.96));
                stroke_path(g, body, argb(rgb(198, 220, 246), 1.0), 1.0);
                GdipDeletePath(body);

                let hdr_h = sc(CARD_HDR_H);
                let hdr = top_round_path(cx as f32, card_y as f32, cw_card as f32, hdr_h as f32, sc(8) as f32);
                fill_vgrad_path(g, hdr, card_y, card_y + hdr_h, argb(rgb(70, 157, 251), 1.0), argb(rgb(20, 108, 224), 1.0));
                GdipDeletePath(hdr);
                paint_chevron_badge(g, (cx + cw_card - sc(16)) as f32, (card_y + hdr_h / 2) as f32, true);
            }

            // Hover pills for right-panel links
            for (r, idx) in task_rects(cw) {
                if hot == MAIN_TASK + idx as i32 {
                    let hp = round_path(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, sc(6) as f32);
                    fill_solid_path(g, hp, argb(rgb(42, 132, 236), 0.14));
                    GdipDeletePath(hp);
                }
            }
        }

        GdipDeletePen(pen);
        GdipDeleteGraphics(g);
    }

    SetBkMode(dc, TRANSPARENT as i32);

    let (f_txt, f_bold, f_glyph) = (
        ui::font(12, 400, ui::ui_face()) as HFONT,
        ui::font(12, 600, ui::ui_face()) as HFONT,
        ui::font(13, 400, winrust_common::style::icon_face()) as HFONT,
    );
    let of = SelectObject(dc, f_txt);
    let ink = rgb(24, 36, 56);
    let dim_ink = rgb(92, 112, 140);

    // Paint breadcrumbs
    let width_of = |s: &str| {
        let mut r = rc(0, 0, 0, 0);
        DrawTextW(dc, w(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        r.right
    };
    let (gw, chev) = (sc(20), sc(14));
    let ws: Vec<i32> = crumbs_parts.iter().map(|p| width_of(&p.0) + gw + sc(18)).collect();
    let (px0, px1) = (nw + sc(12), cw - sc(12));
    let mut first = 0;
    while first + 1 < crumbs_parts.len() && ws[first..].iter().sum::<i32>() + chev * (crumbs_parts.len() - first) as i32 > px1 - px0 {
        first += 1;
    }
    let mut x = px0;
    let last = crumbs_parts.len().saturating_sub(1);
    for (i, ((label, path), wd)) in crumbs_parts.iter().zip(&ws).enumerate().skip(first) {
        let r = rc(x, top_y + sc(4), (x + wd).min(px1), crumb_b - sc(4));
        if hot == MAIN_CRUMB + i as i32 {
            fill_a(dc, r, rgb(42, 132, 236), sc(5), 34);
        }
        if i == 0 {
            SelectObject(dc, f_glyph);
            ui::text(dc, "\u{EDA2}", rc(r.left + sc(2), r.top, r.left + gw, r.bottom), rgb(42, 124, 224), DT_CENTER);
        } else {
            let mut g: *mut GpGraphics = ptr::null_mut();
            if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                paint_xp_folder_sm(g, (r.left + gw / 2) as f32, (r.top + r.bottom) as f32 * 0.5, sc(13) as f32);
                GdipDeleteGraphics(g);
            }
        }
        SelectObject(dc, if i == last { f_bold } else { f_txt });
        ui::text(dc, label, rc(r.left + gw + sc(2), r.top, r.right, r.bottom), if i == last { ink } else { dim_ink }, DT_LEFT);
        crumbs_out.push((r, path.clone()));
        x = r.right;
        if i < last {
            SelectObject(dc, f_glyph);
            ui::text(dc, "\u{E76C}", rc(x, r.top, x + chev, r.bottom), dim_ink, DT_CENTER);
            x += chev;
        }
    }

    // Right panel card titles & links
    if rw > 0 {
        let rx = cw - rw;
        let cy1 = crumb_b + sc(CARD_TOP_M);
        let cy2 = cy1 + sc(CARD_H + CARD_GAP);
        SelectObject(dc, f_bold);
        ui::text(dc, t!("Системные задачи", "System Tasks", ja: "システムのタスク", pt: "Tarefas do sistema", zh: "系统任务"), rc(rx + sc(20), cy1, cw - sc(38), cy1 + sc(CARD_HDR_H)), rgb(255, 255, 255), DT_LEFT);
        ui::text(dc, t!("Другие места", "Other places", ja: "その他の場所", pt: "Outros locais", zh: "其他位置"), rc(rx + sc(20), cy2, cw - sc(38), cy2 + sc(CARD_HDR_H)), rgb(255, 255, 255), DT_LEFT);

        let links: [(&str, &str); 6] = [
            ("\u{E946}", t!("Сведения о системе", "View system information", ja: "システム情報を表示", pt: "Ver informações do sistema", zh: "查看系统信息")),
            ("\u{E74C}", t!("Установка и удаление программ", "Add or remove programs", ja: "プログラムの追加と削除", pt: "Adicionar ou remover programas", zh: "添加或删除程序")),
            ("\u{E713}", t!("Изменить параметр", "Change a setting", ja: "設定を変更する", pt: "Alterar uma configuração", zh: "更改设置")),
            ("\u{E7F4}", t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de Trabalho", zh: "桌面")),
            ("\u{E8A5}", t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档")),
            ("\u{E896}", t!("Загрузки", "Downloads", ja: "ダウンロード", pt: "Downloads", zh: "下载")),
        ];
        for (r, idx) in task_rects(cw) {
            let (glyph, lbl) = links[idx];
            SelectObject(dc, f_glyph);
            ui::text(dc, glyph, rc(r.left, r.top, r.left + sc(22), r.bottom), rgb(32, 114, 218), DT_CENTER);
            SelectObject(dc, f_txt);
            ui::text(dc, lbl, rc(r.left + sc(26), r.top, r.right - sc(4), r.bottom), if hot == MAIN_TASK + idx as i32 { rgb(18, 92, 198) } else { ink }, DT_LEFT);
        }
    }

    // Status line
    if !crate::pick::on() {
        SelectObject(dc, f_txt);
        ui::text(dc, status_line, rc(nw + sc(14), stat_t, cw - sc(14), ch), dim_ink, DT_LEFT);
    }

    let _ = dir;
    SelectObject(dc, of);
    for f in [f_txt, f_bold, f_glyph] {
        DeleteObject(f);
    }
}


// ---------- Right-Click Context Menu (Super WXP) ----------

#[derive(Clone, Copy)]
struct MenuBox {
    x0: f32,
    y0: f32,
    s: f32,
}

impl MenuBox {
    fn from_rect(r: RECT) -> Self {
        let w = (r.right - r.left) as f32;
        let h = (r.bottom - r.top) as f32;
        let s = w.min(h).max(1.0);
        Self { x0: r.left as f32 + (w - s) * 0.5, y0: r.top as f32 + (h - s) * 0.5, s }
    }
    fn x(self, nx: f32) -> f32 { self.x0 + nx * self.s }
    fn y(self, ny: f32) -> f32 { self.y0 + ny * self.s }
    fn w(self, nw: f32) -> f32 { nw * self.s }
    fn pt(self, nx: f32, ny: f32) -> PointF { PointF { X: self.x(nx), Y: self.y(ny) } }
}

unsafe fn menu_ellipse_grad(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, top: u32, bot: u32) {
    let mut br: *mut GpLineGradient = ptr::null_mut();
    let p0 = PointF { X: x, Y: y };
    let p1 = PointF { X: x, Y: (y + h).max(y + 1.0) };
    if GdipCreateLineBrush(&p0, &p1, top, bot, WrapModeTileFlipXY, &mut br) == 0 && !br.is_null() {
        GdipFillEllipse(g, br as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(br as *mut GpBrush);
    }
}

unsafe fn menu_ellipse_solid(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, color: u32) {
    let mut br: *mut GpSolidFill = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut br) == 0 && !br.is_null() {
        GdipFillEllipse(g, br as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(br as *mut GpBrush);
    }
}

unsafe fn menu_stroke_ellipse(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, color: u32, width: f32) {
    let mut pen: *mut GpPen = ptr::null_mut();
    if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
        GdipDrawEllipse(g, pen, x, y, w, h);
        GdipDeletePen(pen);
    }
}

unsafe fn menu_poly_grad(g: *mut GpGraphics, pts: &[PointF], y0: f32, y1: f32, top: u32, bot: u32) {
    let mut br: *mut GpLineGradient = ptr::null_mut();
    let p0 = PointF { X: 0.0, Y: y0 };
    let p1 = PointF { X: 0.0, Y: y1.max(y0 + 1.0) };
    if GdipCreateLineBrush(&p0, &p1, top, bot, WrapModeTileFlipXY, &mut br) == 0 && !br.is_null() {
        GdipFillPolygon(g, br as *mut GpBrush, pts.as_ptr(), pts.len() as i32, FillModeAlternate);
        GdipDeleteBrush(br as *mut GpBrush);
    }
}

unsafe fn menu_poly_solid(g: *mut GpGraphics, pts: &[PointF], color: u32) {
    let mut br: *mut GpSolidFill = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut br) == 0 && !br.is_null() {
        GdipFillPolygon(g, br as *mut GpBrush, pts.as_ptr(), pts.len() as i32, FillModeAlternate);
        GdipDeleteBrush(br as *mut GpBrush);
    }
}

unsafe fn menu_stroke_poly(g: *mut GpGraphics, pts: &[PointF], color: u32, width: f32) {
    let mut pen: *mut GpPen = ptr::null_mut();
    if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
        GdipDrawPolygon(g, pen, pts.as_ptr(), pts.len() as i32);
        GdipDeletePen(pen);
    }
}

unsafe fn menu_line(g: *mut GpGraphics, x0: f32, y0: f32, x1: f32, y1: f32, color: u32, width: f32) {
    let mut pen: *mut GpPen = ptr::null_mut();
    if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        GdipDrawLine(g, pen, x0, y0, x1, y1);
        GdipDeletePen(pen);
    }
}

unsafe fn menu_arc(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32, color: u32, width: f32) {
    let mut pen: *mut GpPen = ptr::null_mut();
    if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        GdipDrawArc(g, pen, x, y, w, h, start, sweep);
        GdipDeletePen(pen);
    }
}

unsafe fn paint_menu_icon(g: *mut GpGraphics, glyph: &str, r: RECT) -> bool {
    let m = MenuBox::from_rect(r);
    match glyph {
        "\u{E8A9}" => {
            // Exibir / View: 4 glossy sky-blue 2x2 tiles
            for (gx, gy, c0, c1) in [
                (0.10, 0.10, rgb(116, 206, 255), rgb(26, 118, 230)),
                (0.54, 0.10, rgb(140, 224, 255), rgb(44, 140, 242)),
                (0.10, 0.54, rgb(140, 224, 255), rgb(44, 140, 242)),
                (0.54, 0.54, rgb(116, 206, 255), rgb(26, 118, 230)),
            ] {
                let tr = rc(m.x(gx) as i32, m.y(gy) as i32, m.x(gx + 0.36) as i32, m.y(gy + 0.36) as i32);
                fill_round_grad(g, tr, m.w(0.08), argb(c0, 1.0), argb(c1, 1.0), Some(argb(rgb(18, 86, 184), 0.9)));
            }
            true
        }
        "\u{E8CB}" => {
            // Classificar por / Sort by: blue up arrow + green down arrow
            let up = [m.pt(0.28, 0.12), m.pt(0.46, 0.34), m.pt(0.35, 0.34), m.pt(0.35, 0.84), m.pt(0.21, 0.84), m.pt(0.21, 0.34), m.pt(0.10, 0.34)];
            menu_poly_grad(g, &up, m.y(0.12), m.y(0.84), argb(rgb(112, 202, 255), 1.0), argb(rgb(20, 102, 220), 1.0));
            menu_stroke_poly(g, &up, argb(rgb(16, 74, 168), 0.9), 1.0);

            let dn = [m.pt(0.72, 0.88), m.pt(0.90, 0.66), m.pt(0.79, 0.66), m.pt(0.79, 0.16), m.pt(0.65, 0.16), m.pt(0.65, 0.66), m.pt(0.54, 0.66)];
            menu_poly_grad(g, &dn, m.y(0.16), m.y(0.88), argb(rgb(138, 236, 98), 1.0), argb(rgb(36, 152, 46), 1.0));
            menu_stroke_poly(g, &dn, argb(rgb(22, 112, 32), 0.9), 1.0);
            true
        }
        "\u{E8FD}" => {
            // Agrupar por / Group by: stacked XP header + white cards
            let hdr = rc(m.x(0.10) as i32, m.y(0.14) as i32, m.x(0.90) as i32, m.y(0.36) as i32);
            fill_round_grad(g, hdr, m.w(0.06), argb(rgb(88, 174, 255), 1.0), argb(rgb(24, 110, 224), 1.0), Some(argb(rgb(18, 86, 184), 0.9)));
            let b1 = rc(m.x(0.14) as i32, m.y(0.42) as i32, m.x(0.86) as i32, m.y(0.62) as i32);
            fill_round_grad(g, b1, m.w(0.05), argb(rgb(255, 255, 255), 1.0), argb(rgb(228, 240, 254), 1.0), Some(argb(rgb(132, 174, 224), 0.9)));
            let b2 = rc(m.x(0.14) as i32, m.y(0.66) as i32, m.x(0.86) as i32, m.y(0.86) as i32);
            fill_round_grad(g, b2, m.w(0.05), argb(rgb(255, 255, 255), 1.0), argb(rgb(228, 240, 254), 1.0), Some(argb(rgb(132, 174, 224), 0.9)));
            true
        }
        "\u{E72C}" => {
            // Atualizar / Refresh: glossy emerald-green circular arrow
            let sw = (m.s * 0.14).max(1.8);
            menu_arc(g, m.x(0.14), m.y(0.14), m.w(0.72), m.w(0.72), 35.0, 265.0, argb(rgb(46, 176, 58), 1.0), sw);
            let tip = [m.pt(0.76, 0.14), m.pt(0.92, 0.34), m.pt(0.64, 0.38)];
            menu_poly_solid(g, &tip, argb(rgb(46, 176, 58), 1.0));
            true
        }
        "\u{ECC8}" => {
            // Novo / New: glossy emerald-green sphere with crisp white '+'
            menu_ellipse_grad(g, m.x(0.08), m.y(0.08), m.w(0.84), m.w(0.84), argb(rgb(142, 238, 92), 1.0), argb(rgb(28, 148, 40), 1.0));
            menu_ellipse_solid(g, m.x(0.22), m.y(0.13), m.w(0.42), m.w(0.22), argb(rgb(255, 255, 255), 0.36));
            menu_stroke_ellipse(g, m.x(0.08), m.y(0.08), m.w(0.84), m.w(0.84), argb(rgb(22, 114, 32), 0.92), 1.0);
            let pw = (m.s * 0.13).max(1.6);
            let white = argb(rgb(255, 255, 255), 0.98);
            menu_line(g, m.x(0.50), m.y(0.28), m.x(0.50), m.y(0.72), white, pw);
            menu_line(g, m.x(0.28), m.y(0.50), m.x(0.72), m.y(0.50), white, pw);
            true
        }
        "\u{E8B7}" => {
            // Pasta / Folder
            paint_xp_folder_sm(g, m.x(0.50), m.y(0.50), m.w(0.86));
            true
        }
        "\u{E8A5}" => {
            // Documento de texto / Text document: white page with folded corner + blue lines
            let page = [m.pt(0.18, 0.08), m.pt(0.64, 0.08), m.pt(0.84, 0.28), m.pt(0.84, 0.92), m.pt(0.18, 0.92)];
            menu_poly_grad(g, &page, m.y(0.08), m.y(0.92), argb(rgb(255, 255, 255), 1.0), argb(rgb(224, 238, 254), 1.0));
            menu_stroke_poly(g, &page, argb(rgb(112, 152, 206), 0.95), 1.0);
            let fold = [m.pt(0.64, 0.08), m.pt(0.84, 0.28), m.pt(0.64, 0.28)];
            menu_poly_solid(g, &fold, argb(rgb(184, 214, 248), 1.0));
            let lw = (m.s * 0.075).max(1.0);
            for ly in [0.44, 0.58, 0.72] {
                menu_line(g, m.x(0.30), m.y(ly), m.x(0.72), m.y(ly), argb(rgb(54, 134, 224), 0.9), lw);
            }
            true
        }
        "\u{E77F}" => {
            // Colar / Paste: warm wooden XP clipboard + silver clip + white sheet
            let board = rc(m.x(0.14) as i32, m.y(0.16) as i32, m.x(0.86) as i32, m.y(0.92) as i32);
            fill_round_grad(g, board, m.w(0.10), argb(rgb(222, 168, 92), 1.0), argb(rgb(168, 108, 42), 1.0), Some(argb(rgb(118, 72, 22), 0.92)));
            let paper = rc(m.x(0.24) as i32, m.y(0.28) as i32, m.x(0.76) as i32, m.y(0.84) as i32);
            fill_round_grad(g, paper, m.w(0.05), argb(rgb(255, 255, 255), 1.0), argb(rgb(230, 240, 252), 1.0), Some(argb(rgb(142, 168, 204), 0.85)));
            let clip = rc(m.x(0.34) as i32, m.y(0.08) as i32, m.x(0.66) as i32, m.y(0.24) as i32);
            fill_round_grad(g, clip, m.w(0.06), argb(rgb(246, 250, 255), 1.0), argb(rgb(148, 166, 190), 1.0), Some(argb(rgb(88, 108, 138), 0.9)));
            true
        }
        "\u{EDA2}" => {
            // Uso do disco / Disk usage: metallic silver 3D hard drive + green LED
            let drv = rc(m.x(0.08) as i32, m.y(0.26) as i32, m.x(0.92) as i32, m.y(0.78) as i32);
            fill_round_grad(g, drv, m.w(0.10), argb(rgb(248, 250, 255), 1.0), argb(rgb(154, 174, 202), 1.0), Some(argb(rgb(88, 112, 146), 0.95)));
            let bar = rc(m.x(0.14) as i32, m.y(0.56) as i32, m.x(0.86) as i32, m.y(0.72) as i32);
            fill_round_grad(g, bar, m.w(0.05), argb(rgb(112, 140, 176), 1.0), argb(rgb(72, 98, 132), 1.0), None);
            menu_ellipse_solid(g, m.x(0.20), m.y(0.60), m.w(0.11), m.w(0.11), argb(rgb(106, 238, 92), 1.0));
            menu_line(g, m.x(0.38), m.y(0.64), m.x(0.78), m.y(0.64), argb(rgb(138, 212, 255), 0.9), (m.s * 0.08).max(1.0));
            true
        }
        "\u{E90F}" => {
            // Propriedades / Properties: metallic silver/blue XP gear
            let (cx, cy) = (m.x(0.50), m.y(0.50));
            let mut pts = Vec::with_capacity(16);
            for i in 0..16 {
                let a = (i as f32) * std::f32::consts::PI / 8.0 - 0.19;
                let rad = if i % 2 == 0 { m.w(0.42) } else { m.w(0.30) };
                pts.push(PointF { X: cx + rad * a.cos(), Y: cy + rad * a.sin() });
            }
            menu_poly_grad(g, &pts, m.y(0.08), m.y(0.92), argb(rgb(248, 252, 255), 1.0), argb(rgb(142, 160, 186), 1.0));
            menu_stroke_poly(g, &pts, argb(rgb(82, 104, 134), 0.95), 1.0);
            menu_ellipse_grad(g, m.x(0.30), m.y(0.30), m.w(0.40), m.w(0.40), argb(rgb(138, 218, 255), 1.0), argb(rgb(22, 108, 222), 1.0));
            menu_stroke_ellipse(g, m.x(0.30), m.y(0.30), m.w(0.40), m.w(0.40), argb(rgb(245, 250, 255), 0.92), 1.0);
            true
        }
        _ => false,
    }
}

pub unsafe fn paint_menu_row(
    dc: HDC,
    r: RECT,
    text: &str,
    glyph: Option<&'static str>,
    sub: bool,
    sep: bool,
    mark: crate::menu::Mark,
    selected: bool,
    disabled: bool,
) {
    let gw = sc(38);
    let gx1 = (r.left + gw).min(r.right);

    let mut g: *mut GpGraphics = ptr::null_mut();
    let mut drew_icon = false;
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

        // Continuous ice-blue left gutter (horizontal gradient so rows join seamlessly) + crisp snow-white body
        fill_hgrad_rect(g, r.left, r.top, (gx1 - r.left).max(1), (r.bottom - r.top).max(1), argb(rgb(236, 246, 255), 1.0), argb(rgb(214, 232, 253), 1.0));
        let mut br: *mut GpSolidFill = ptr::null_mut();
        if GdipCreateSolidFill(argb(rgb(252, 254, 255), 1.0), &mut br) == 0 && !br.is_null() {
            GdipFillRectangle(g, br as *mut GpBrush, gx1 as f32, r.top as f32, (r.right - gx1).max(0) as f32, (r.bottom - r.top).max(0) as f32);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        let mut pen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(argb(rgb(194, 218, 246), 1.0), 1.0, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipDrawLine(g, pen, (gx1 - 1) as f32, r.top as f32, (gx1 - 1) as f32, r.bottom as f32);
            GdipDeletePen(pen);
        }

        if sep {
            let y = (r.top + r.bottom) / 2;
            let mut spen: *mut GpPen = ptr::null_mut();
            if GdipCreatePen1(argb(rgb(206, 224, 246), 1.0), 1.0, UnitPixel, &mut spen) == 0 && !spen.is_null() {
                GdipDrawLine(g, spen, (gx1 + sc(6)) as f32, y as f32, (r.right - sc(8)) as f32, y as f32);
                GdipDeletePen(spen);
            }
            GdipDeleteGraphics(g);
            return;
        }

        if selected && !disabled {
            let hl = rc(r.left + sc(3), r.top + sc(1), r.right - sc(3), r.bottom - sc(1));
            fill_round_grad(
                g,
                hl,
                sc(5) as f32,
                argb(rgb(72, 160, 252), 1.0),
                argb(rgb(24, 108, 224), 1.0),
                Some(argb(rgb(28, 108, 214), 0.95)),
            );
            let gp = round_path((hl.left + 1) as f32, (hl.top + 1) as f32, (hl.right - hl.left - 2).max(1) as f32, sc(11) as f32, sc(4) as f32);
            fill_vgrad_path(g, gp, hl.top + 1, hl.top + sc(12), argb(rgb(255, 255, 255), 0.24), argb(rgb(255, 255, 255), 0.0));
            GdipDeletePath(gp);
        }

        let icon_sz = sc(18);
        let ix = r.left + (gw - icon_sz) / 2;
        let iy = (r.top + r.bottom - icon_sz) / 2;
        let ir = rc(ix, iy, ix + icon_sz, iy + icon_sz);

        if let Some(gl) = glyph {
            drew_icon = paint_menu_icon(g, gl, ir);
        } else if mark != crate::menu::Mark::None {
            let (t0, t1, rim) = if selected && !disabled {
                (argb(rgb(255, 255, 255), 0.25), argb(rgb(255, 255, 255), 0.12), argb(rgb(255, 255, 255), 0.55))
            } else {
                (argb(rgb(218, 236, 255), 1.0), argb(rgb(186, 218, 252), 1.0), argb(rgb(84, 156, 238), 0.9))
            };
            fill_round_grad(g, ir, sc(4) as f32, t0, t1, Some(rim));
        }

        GdipDeleteGraphics(g);
    }

    if sep {
        return;
    }

    SetBkMode(dc, TRANSPARENT as i32);
    let fg = if disabled {
        rgb(142, 162, 188)
    } else if selected {
        rgb(255, 255, 255)
    } else {
        rgb(22, 40, 72)
    };
    let chevron_c = if disabled {
        rgb(142, 162, 188)
    } else if selected {
        rgb(255, 255, 255)
    } else {
        rgb(42, 114, 208)
    };

    let (fi, ft, fs) = (
        ui::font(15, 400, winrust_common::style::icon_face()) as HFONT,
        ui::font(14, 400, winrust_common::style::ui_face()) as HFONT,
        ui::font(10, 400, winrust_common::style::icon_face()) as HFONT,
    );
    let of = SelectObject(dc, fi as HGDIOBJ);
    let icon_r = rc(r.left, r.top, gx1, r.bottom);
    if !drew_icon {
        match (glyph, mark) {
            (Some(gl), _) => ui::text(dc, gl, icon_r, chevron_c, DT_CENTER),
            (None, crate::menu::Mark::Tick) => ui::text(dc, "\u{E73E}", icon_r, chevron_c, DT_CENTER),
            (None, crate::menu::Mark::Dot) => {
                let (cx, cy, dd) = ((icon_r.left + icon_r.right) / 2, (r.top + r.bottom) / 2, sc(6));
                ui::fill_raw(dc, rc(cx - dd / 2, cy - dd / 2, cx - dd / 2 + dd, cy - dd / 2 + dd), chevron_c, dd);
            }
            (None, crate::menu::Mark::None) => {}
        }
    }

    SelectObject(dc, ft as HGDIOBJ);
    ui::text(dc, text, rc(gx1 + sc(10), r.top, r.right - sc(32), r.bottom), fg, DT_LEFT);
    if sub {
        SelectObject(dc, fs as HGDIOBJ);
        ui::text(dc, "\u{E76C}", rc(r.right - sc(32), r.top, r.right - sc(12), r.bottom), chevron_c, DT_RIGHT);
    }
    SelectObject(dc, of);
    for f in [fi, ft, fs] {
        DeleteObject(f as HGDIOBJ);
    }
}
