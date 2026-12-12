//! W12 theme for rust-explorer: Windows 11, only better. A soft window with floating white panels: the tabs on top, a
//! toolbar card (back / forward / up / refresh, a blue "New" button, the file commands, blue Sort and View buttons), the
//! left pane as a rounded card with coloured folder icons, the path bar and the search box as two cards, and the list in
//! a content card. The home folder opens on a Quick access page (tiles of the known and pinned folders) over its files.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}};
use windows_sys::Win32::Graphics::{Gdi::*, GdiPlus::*};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use winrust_common::{t, tf};

pub fn on() -> bool {
    winrust_common::style::style() == winrust_common::style::Style::W12
}

pub const TITLE_H: i32 = 44; // the tab row (moves the window)
pub const BAR_H: i32 = 56; // the toolbar card under it
pub const CHROME_H: i32 = TITLE_H + BAR_H;
pub const NAV_W: i32 = 244;
const CRUMB_H: i32 = 54; // the path bar and search box row
const SEARCH_W: i32 = 300;
const STATUS_H: i32 = 30;
const TILE_W: i32 = 256;
const TILE_H: i32 = 78;

// toolbar hits beyond ui.rs's own
pub const SORT: i32 = 17;

// main window hits
const MAIN_CRUMB: i32 = 1000;
const MAIN_TILE: i32 = 3000;
const CRUMB_BOX: i32 = 4000;
const SEARCH_BOX: i32 = 4001;

const fn rgb(r: u8, g: u8, b: u8) -> u32 { winrust_common::style::rgb(r, g, b) }
const WHITE: u32 = rgb(255, 255, 255);
pub const BG: u32 = rgb(236, 240, 248); // the window behind the cards
pub const CARD: u32 = rgb(251, 252, 255); // the content card (= the list's background)
const BAR: u32 = rgb(249, 250, 254);
const PANE: u32 = rgb(246, 248, 253);
const RIM: u32 = rgb(221, 227, 239);
const INK: u32 = rgb(26, 31, 42);
const DIM: u32 = rgb(98, 106, 122);
const OFF: u32 = rgb(176, 182, 194);
const HOVER: u32 = rgb(230, 236, 246);
pub const ACCENT: u32 = rgb(36, 108, 228);
pub const SEL: u32 = rgb(214, 229, 252); // a selected row
const RED: u32 = rgb(232, 17, 35);

thread_local! {
    static MAIN_HOT: Cell<i32> = const { Cell::new(-1) };
    static TILES: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static LAST: Cell<Option<Frames>> = const { Cell::new(None) };
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t.clamp(0.0, 1.0)) as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

fn sc(v: i32) -> i32 { ui::sc(v) }
fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
fn inside(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }
fn grow(r: &RECT, d: i32) -> RECT { rc(r.left - d, r.top - d, r.right + d, r.bottom + d) }
fn some(r: &RECT) -> bool { r.right > r.left }

/// Rounded fill (`d` = corner diameter), anti-aliased.
unsafe fn fill(dc: HDC, r: RECT, c: u32, d: i32) { ui::fill_raw(dc, r, c, d) }

/// A card: a 1 px rim around a rounded fill.
unsafe fn card(dc: HDC, r: RECT, c: u32, d: i32) {
    fill(dc, r, RIM, d);
    fill(dc, grow(&r, -1), c, (d - 2).max(0));
}

/// A font `px` device pixels tall (the icons are sized in device pixels already).
unsafe fn font_px(px: i32, weight: i32, face: &str) -> HFONT {
    CreateFontW(-px.max(1), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w(face).as_ptr())
}

unsafe fn with_font(dc: HDC, f: HFONT, s: &str, r: RECT, c: u32, flags: u32) {
    let of = SelectObject(dc, f);
    ui::text(dc, s, r, c, flags);
    SelectObject(dc, of);
}

// ---------- icons ----------

/// The colour of a known folder's icon, by its glyph in the left pane (None: not a folder, drawn as a plain glyph).
fn folder_color(glyph: &str) -> Option<u32> {
    Some(match glyph {
        "\u{E7F4}" => rgb(84, 156, 240),  // desktop
        "\u{E896}" => rgb(34, 170, 98),   // downloads
        "\u{E8A5}" => rgb(20, 164, 156),  // documents
        "\u{E91B}" => rgb(28, 150, 206),  // pictures
        "\u{E8D6}" => rgb(214, 92, 188),  // music
        "\u{E714}" => rgb(98, 92, 228),   // videos
        "\u{E8B7}" => rgb(238, 174, 46),  // any other folder
        _ => return None,
    })
}

unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, d: f32) -> *mut GpPath {
    let mut p: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut p);
    let d = d.min(w).min(h).max(1.0);
    GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(p);
    p
}

fn argb(c: u32) -> u32 { 0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255) }

/// A folder icon `s` px wide centred on (cx, cy): a darker back with its tab, a lighter front, the folder's glyph in
/// white on it. Home, drives and network get their glyph alone.
unsafe fn icon(dc: HDC, cx: i32, cy: i32, s: i32, glyph: &str) {
    let Some(c) = folder_color(glyph) else {
        let col = if glyph == "\u{E80F}" { ACCENT } else { rgb(72, 90, 118) };
        let f = font_px(s * 4 / 5, 400, winrust_common::style::icon_face());
        with_font(dc, f, glyph, rc(cx - s, cy - s, cx + s, cy + s), col, DT_CENTER);
        DeleteObject(f);
        return;
    };
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { return; }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let sf = s as f32;
    let (x, y) = (cx as f32 - sf / 2.0, cy as f32 - sf * 0.42);
    let back = mix(c, 0, 0.22);
    for p in [round_path(x, y, sf * 0.46, sf * 0.3, sf * 0.16), round_path(x, y + sf * 0.1, sf, sf * 0.72, sf * 0.18)] {
        let mut b: *mut GpSolidFill = ptr::null_mut();
        GdipCreateSolidFill(argb(back), &mut b);
        GdipFillPath(g, b as *mut GpBrush, p);
        GdipDeleteBrush(b as *mut GpBrush);
        GdipDeletePath(p);
    }
    let (fy, fh) = (y + sf * 0.22, sf * 0.62);
    let front = round_path(x, fy, sf, fh, sf * 0.18);
    let mut lb: *mut GpLineGradient = ptr::null_mut();
    GdipCreateLineBrushI(&Point { X: 0, Y: fy as i32 }, &Point { X: 0, Y: (fy + fh) as i32 + 1 }, argb(mix(c, WHITE, 0.38)), argb(c), WrapModeTileFlipXY, &mut lb);
    GdipFillPath(g, lb as *mut GpBrush, front);
    GdipDeleteBrush(lb as *mut GpBrush);
    GdipDeletePath(front);
    GdipDeleteGraphics(g);
    if glyph != "\u{E8B7}" {
        let f = font_px((sf * 0.34) as i32, 400, winrust_common::style::icon_face());
        let m = (fy + fh / 2.0) as i32;
        with_font(dc, f, glyph, rc(cx - s / 2, m - s / 2, cx + s / 2, m + s / 2), WHITE, DT_CENTER);
        DeleteObject(f);
    }
}

/// The glyph of a folder as the left pane shows it (its known-folder glyph, home's house, a plain folder otherwise).
fn glyph_of(p: &Path) -> &'static str {
    ui::nav_items().iter().find(|it| it.1 == p).map_or("\u{E8B7}", |it| it.2)
}

// ---------- chrome: the tab row and the toolbar card ----------

pub struct ChromeLayout {
    pub tabs: Vec<RECT>,
    pub close: Vec<RECT>,
    pub plus: RECT,
    pub caps: Vec<RECT>,
    bar: RECT,
    back: RECT,
    fwd: RECT,
    up: RECT,
    reload: RECT,
    new_btn: RECT,
    cmds: Vec<RECT>,
    undo: RECT,
    sort: RECT,
    view: RECT,
}

pub fn chrome_layout(cw: i32, n: usize) -> ChromeLayout {
    let caps: Vec<RECT> = (0..3).map(|i| rc(cw - (3 - i) * sc(46), 0, cw - (2 - i) * sc(46), sc(38))).collect();
    let (tabs, close, plus) = if crate::pick::on() {
        (vec![], vec![], rc(0, 0, 0, 0))
    } else {
        let n = n.max(1) as i32;
        let room = (caps[0].left - sc(20) - sc(44)).max(sc(100));
        let tw = (room / n - sc(4)).clamp(sc(80), sc(240));
        let (ty0, ty1) = (sc(6), sc(TITLE_H - 4));
        let tabs: Vec<RECT> = (0..n).map(|i| { let x = sc(10) + i * (tw + sc(4)); rc(x, ty0, x + tw, ty1) }).collect();
        let close = tabs.iter().map(|t| { let m = (t.top + t.bottom) / 2; rc(t.right - sc(30), m - sc(12), t.right - sc(6), m + sc(12)) }).collect();
        let px = tabs.last().map_or(sc(10), |t| t.right + sc(6));
        let plus = rc(px, ty0 + sc(2), px + sc(34), ty1 - sc(2));
        (tabs, close, plus)
    };

    let bar = rc(sc(10), sc(TITLE_H), cw - sc(10), sc(CHROME_H - 8));
    let (by0, by1) = (bar.top + sc(6), bar.bottom - sc(6));
    let bs = sc(42);
    let view = rc(bar.right - sc(8) - sc(116), by0, bar.right - sc(8), by1);
    let sort = rc(view.left - sc(8) - sc(130), by0, view.left - sc(8), by1);
    let x = Cell::new(bar.left + sc(8));
    let step = |wd: i32, gap: i32| { let r = rc(x.get(), by0, x.get() + wd, by1); x.set(r.right + gap); r };
    let back = step(bs, sc(2));
    let fwd = step(bs, sc(2));
    let up = step(bs, sc(2));
    let reload = step(bs, sc(14));
    let new_btn = step(sc(112), sc(14));
    let room_right = sort.left - sc(12);
    let (cmds, undo) = if x.get() + 6 * (bs + sc(2)) <= room_right {
        let c: Vec<RECT> = (0..5).map(|_| step(bs, sc(2))).collect();
        (c, step(bs, 0))
    } else if x.get() + 5 * (bs + sc(2)) <= room_right {
        ((0..5).map(|_| step(bs, sc(2))).collect(), rc(0, 0, 0, 0))
    } else {
        (vec![], rc(0, 0, 0, 0))
    };
    let (sort, view) = if sort.left < new_btn.right + sc(12) { (rc(0, 0, 0, 0), rc(0, 0, 0, 0)) } else { (sort, view) };
    ChromeLayout { tabs, close, plus, caps, bar, back, fwd, up, reload, new_btn, cmds, undo, sort, view }
}

pub fn chrome_hit(l: &ChromeLayout, x: i32, y: i32) -> i32 {
    for (i, c) in l.caps.iter().enumerate() { if inside(c, x, y) { return ui::CAP + i as i32; } }
    for (i, c) in l.close.iter().enumerate() { if inside(c, x, y) { return ui::CLOSE + i as i32; } }
    for (i, t) in l.tabs.iter().enumerate() { if inside(t, x, y) { return ui::TAB + i as i32; } }
    if inside(&l.plus, x, y) { return ui::PLUS; }
    for (k, r) in [(ui::BACK, &l.back), (ui::FWD, &l.fwd), (wxp::UP, &l.up), (wxp::RELOAD, &l.reload), (wxp::NEW_FOLDER, &l.new_btn), (wxp::UNDO_CMD, &l.undo), (SORT, &l.sort), (ui::VIEW, &l.view)] {
        if some(r) && inside(r, x, y) { return k; }
    }
    for (i, r) in l.cmds.iter().enumerate() { if inside(r, x, y) { return ui::CMD + i as i32; } }
    ui::NONE
}

/// A blue split button: glyph, label, a hairline and a chevron.
unsafe fn blue(dc: HDC, r: RECT, key: i32, hot: i32, glyph: &str, label: &str, f_glyph: HFONT, f_txt: HFONT, f_small: HFONT) {
    if !some(&r) { return; }
    let t = ui::hv(key, hot == key);
    fill(dc, r, mix(ACCENT, rgb(74, 142, 242), t), sc(12));
    fill(dc, rc(r.right - sc(30), r.top + sc(9), r.right - sc(30) + 1, r.bottom - sc(9)), mix(ACCENT, WHITE, 0.4), 0);
    with_font(dc, f_glyph, glyph, rc(r.left + sc(10), r.top, r.left + sc(34), r.bottom), WHITE, DT_CENTER);
    with_font(dc, f_txt, label, rc(r.left + sc(38), r.top, r.right - sc(32), r.bottom), WHITE, DT_LEFT);
    with_font(dc, f_small, "\u{E70D}", rc(r.right - sc(30), r.top, r.right, r.bottom), WHITE, DT_CENTER);
}

pub unsafe fn paint_chrome(dc: HDC, cr: RECT, labels: &[String], active: usize, can_back: bool, can_fwd: bool, thumbs: bool, zoomed: bool, hot: i32) {
    fill(dc, cr, BG, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let l = chrome_layout(cr.right, labels.len());
    let (f_txt, f_bold, f_glyph, f_small) = (ui::font(13, 400, ui::ui_face()) as HFONT, ui::font(13, 600, ui::ui_face()) as HFONT, ui::font(16, 400, winrust_common::style::icon_face()) as HFONT, ui::font(10, 400, winrust_common::style::icon_face()) as HFONT);
    let tabs = ST.with(|c| c.try_borrow().map(|s| s.tabs.clone()).unwrap_or_default());

    let f_plus = ui::font(12, 400, winrust_common::style::icon_face()) as HFONT;
    if crate::pick::on() {
        icon(dc, sc(24), sc(TITLE_H) / 2, sc(20), "\u{E8B7}");
        with_font(dc, f_bold, &crate::pick::title(), rc(sc(42), 0, l.caps[0].left - sc(10), sc(TITLE_H)), INK, DT_LEFT);
    } else {
        // tabs: the open one a white card, the others show on hover
        for (i, t) in l.tabs.iter().enumerate() {
            let on = i == active;
            let th = ui::hv(ui::TAB + i as i32, hot == ui::TAB + i as i32 || hot == ui::CLOSE + i as i32);
            if on { card(dc, *t, WHITE, sc(16)); } else if th > 0.01 { fill(dc, *t, mix(BG, WHITE, 0.7 * th), sc(16)); }
            let g = tabs.get(i).map_or("\u{E8B7}", |p| glyph_of(p));
            icon(dc, t.left + sc(22), (t.top + t.bottom) / 2, sc(20), g);
            let c = l.close[i];
            with_font(dc, if on { f_bold } else { f_txt }, labels.get(i).map_or("", |s| s.as_str()), rc(t.left + sc(40), t.top, c.left - sc(2), t.bottom), if on { INK } else { DIM }, DT_LEFT);
            if on || th > 0.05 {
                if hot == ui::CLOSE + i as i32 { fill(dc, c, HOVER, sc(10)); }
                with_font(dc, f_small, "\u{E711}", c, DIM, DT_CENTER);
            }
        }
        let pt = ui::hv(ui::PLUS, hot == ui::PLUS);
        if pt > 0.01 { fill(dc, l.plus, mix(BG, WHITE, 0.8 * pt), sc(10)); }
        with_font(dc, f_plus, "\u{E710}", l.plus, INK, DT_CENTER);
    }

    // minimize, maximize / restore, close
    for (i, c) in l.caps.iter().enumerate() {
        let k = ui::CAP + i as i32;
        let t = ui::hv(k, hot == k);
        if t > 0.01 { fill(dc, *c, mix(BG, if i == 2 { RED } else { rgb(218, 224, 236) }, t), 0); }
        let g = match i { 0 => "\u{E921}", 1 if zoomed => "\u{E923}", 1 => "\u{E922}", _ => "\u{E8BB}" };
        with_font(dc, f_small, g, *c, if i == 2 && t > 0.5 { WHITE } else { INK }, DT_CENTER);
    }

    // the toolbar card
    card(dc, l.bar, BAR, sc(16));
    let plain = |k: i32, r: RECT, g: &str, en: bool| {
        if !some(&r) { return; }
        let t = ui::hv(k, en && hot == k);
        if t > 0.01 { fill(dc, grow(&r, -sc(2)), mix(BAR, HOVER, t), sc(12)); }
        with_font(dc, f_glyph, g, r, if en { INK } else { OFF }, DT_CENTER);
    };
    plain(ui::BACK, l.back, "\u{E72B}", can_back);
    plain(ui::FWD, l.fwd, "\u{E72A}", can_fwd);
    plain(wxp::UP, l.up, "\u{E74A}", true);
    plain(wxp::RELOAD, l.reload, "\u{E72C}", true);
    blue(dc, l.new_btn, wxp::NEW_FOLDER, hot, "\u{E710}", t!("Создать", "New", ja: "新規", pt: "Novo", zh: "新建"), f_glyph, f_txt, f_small);
    for (i, (r, g)) in l.cmds.iter().zip(["\u{E8C6}", "\u{E8C8}", "\u{E77F}", "\u{E8AC}", "\u{E74D}"]).enumerate() {
        plain(ui::CMD + i as i32, *r, g, true);
    }
    plain(wxp::UNDO_CMD, l.undo, "\u{E7A7}", true);
    blue(dc, l.sort, SORT, hot, "\u{E8CB}", t!("Сортировка", "Sort", ja: "並べ替え", pt: "Ordenar", zh: "排序"), f_glyph, f_txt, f_small);
    blue(dc, l.view, ui::VIEW, hot, if thumbs { "\u{E8FD}" } else { "\u{F0E2}" }, t!("Вид", "View", ja: "表示", pt: "Exibir", zh: "查看"), f_glyph, f_txt, f_small);

    for f in [f_txt, f_bold, f_glyph, f_small, f_plus] { DeleteObject(f); }
}

// ---------- the left pane ----------

const NAV_TOP: i32 = 10;
const NAV_SEP: i32 = 17;
const NAV_ITEM: i32 = 42;
const NAV_DRIVE: i32 = 58;

fn nav_h(i: usize, head: bool, drive: bool) -> i32 {
    if head { if i == 0 { 0 } else { NAV_SEP } } else if drive { NAV_DRIVE } else { NAV_ITEM }
}

pub fn nav_hit(y: i32, items: &[(bool, bool)]) -> Option<usize> {
    let mut top = sc(NAV_TOP);
    for (i, &(head, drive)) in items.iter().enumerate() {
        let h = sc(nav_h(i, head, drive));
        if y >= top && y < top + h { return (!head).then_some(i); }
        top += h;
    }
    None
}

pub unsafe fn paint_nav(dc: HDC, cr: RECT, cur: &str, hot: i32, items: &[(String, String, &'static str, Option<(u64, u64)>)]) {
    fill(dc, cr, BG, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let panel = rc(sc(10), 0, cr.right - sc(4), cr.bottom - sc(10));
    card(dc, panel, PANE, sc(16));
    let (f_txt, f_bold, f_small) = (ui::font(14, 400, ui::ui_face()) as HFONT, ui::font(14, 600, ui::ui_face()) as HFONT, ui::font(11, 400, ui::ui_face()) as HFONT);
    let here = items.iter().enumerate().filter(|(_, it)| !it.1.is_empty() && cur.starts_with(&it.1.to_lowercase())).max_by_key(|(_, it)| it.1.len()).map(|(i, _)| i);
    let clip = CreateRectRgn(panel.left + 1, panel.top + 1, panel.right - 1, panel.bottom - sc(8));
    SelectClipRgn(dc, clip);
    let mut y = sc(NAV_TOP);
    for (i, (title, path, glyph, cap)) in items.iter().enumerate() {
        let h = sc(nav_h(i, path.is_empty(), cap.is_some()));
        if path.is_empty() {
            if h > 0 { fill(dc, rc(panel.left + sc(16), y + h / 2, panel.right - sc(16), y + h / 2 + 1), RIM, 0); }
            y += h;
            continue;
        }
        let r = rc(panel.left + sc(8), y + sc(2), panel.right - sc(8), y + h - sc(2));
        let on = here == Some(i);
        let th = ui::hv(9500 + i as i32, hot == i as i32);
        if on {
            card(dc, r, WHITE, sc(12));
        } else if th > 0.01 {
            fill(dc, r, mix(PANE, HOVER, th), sc(12));
        }
        let line = if cap.is_some() { rc(r.left, r.top + sc(2), r.right, r.top + sc(32)) } else { r };
        let mid = (line.top + line.bottom) / 2;
        if on { fill(dc, rc(r.left + sc(3), mid - sc(9), r.left + sc(6), mid + sc(9)), ACCENT, sc(3)); }
        icon(dc, r.left + sc(26), mid, sc(24), glyph);
        with_font(dc, if on { f_bold } else { f_txt }, title, rc(r.left + sc(48), line.top, r.right - sc(6), line.bottom), INK, DT_LEFT);
        if let Some((free, total)) = cap {
            let used = 1.0 - *free as f32 / (*total).max(1) as f32;
            let bar = rc(r.left + sc(48), r.top + sc(33), r.right - sc(14), r.top + sc(37));
            fill(dc, bar, rgb(222, 228, 238), sc(4));
            let fw = ((bar.right - bar.left) as f32 * used) as i32;
            fill(dc, rc(bar.left, bar.top, bar.left + fw.max(sc(4)), bar.bottom), if used > 0.9 { winrust_common::style::BAD } else { ACCENT }, sc(4));
            let gb = |b: u64| b as f64 / 1_073_741_824.0;
            with_font(dc, f_small, &tf!("Свободно {:.0} ГБ из {:.0} ГБ", "{:.0} GB free of {:.0} GB", pt: "{:.0} GB livres de {:.0} GB", gb(*free), gb(*total)), rc(bar.left, bar.bottom + sc(1), r.right - sc(6), r.bottom - sc(1)), DIM, DT_LEFT);
        }
        y += h;
    }
    SelectClipRgn(dc, ptr::null_mut());
    DeleteObject(clip);
    for f in [f_txt, f_bold, f_small] { DeleteObject(f); }
}

// ---------- the main window: path bar, search box, content card, Quick access ----------

#[derive(Clone, Copy)]
pub struct Frames {
    pub crumb: RECT,
    pub search: RECT,
    pub content: RECT,
    pub list: RECT,
}

fn cols(w: i32) -> i32 { ((w - sc(32)) / sc(TILE_W)).max(1) }

fn home_height(w: i32, n: usize) -> i32 {
    let rows = (n as i32 + cols(w) - 1) / cols(w);
    sc(50) + rows * sc(TILE_H) + sc(46)
}

/// Where everything right of the pane sits; `x0` = the pane's width, `tiles` = Quick access tiles (0: no home page).
pub fn frames(cw: i32, ch: i32, x0: i32, tiles: usize) -> Frames {
    let ch = (ch - crate::pick::bar_h()).max(0);
    let top = sc(CHROME_H);
    let lx = if x0 > 0 { x0 + sc(4) } else { sc(10) };
    let sw = sc(SEARCH_W).min(((cw - lx) / 3).max(sc(140)));
    let search = rc(cw - sc(10) - sw, top + sc(2), cw - sc(10), top + sc(44));
    let crumb = rc(lx, search.top, search.left - sc(8), search.bottom);
    let content = rc(lx, top + sc(CRUMB_H), cw - sc(10), (ch - sc(10)).max(top + sc(CRUMB_H)));
    let hh = if tiles > 0 { home_height(content.right - content.left, tiles) } else { 0 };
    let stat_h = if crate::pick::on() { 0 } else { sc(STATUS_H) };
    let list = rc(content.left + sc(6), content.top + sc(6) + hh, content.right - sc(6), (content.bottom - stat_h).max(content.top + sc(6) + hh));
    Frames { crumb, search, content, list }
}

fn tile_rects(content: RECT, n: usize) -> Vec<RECT> {
    let c = cols(content.right - content.left);
    (0..n as i32).map(|i| {
        let (x, y) = (content.left + sc(16) + (i % c) * sc(TILE_W), content.top + sc(50) + (i / c) * sc(TILE_H));
        rc(x, y, x + sc(TILE_W - 8), y + sc(TILE_H - 8))
    }).collect()
}

fn home() -> PathBuf { PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()) }

/// The Quick access tiles of the home page: the known folders and the pinned ones (none outside the home folder, or
/// while the list shows search hits).
pub fn home_tiles(dir: &Path) -> Vec<(String, PathBuf, &'static str)> {
    if !on() || ui::searching() || dir != home() { return vec![]; }
    ui::nav_items().into_iter().filter(|it| !it.1.as_os_str().is_empty() && it.3.is_none() && it.1 != home() && folder_color(it.2).is_some()).map(|it| (it.0, it.1, it.2)).collect()
}

pub fn tile_path(i: usize) -> Option<PathBuf> { TILES.with_borrow(|t| t.get(i).cloned()) }

/// The path bar's parts: the house (home), then the folder's path, from home when it lies under it.
fn crumbs(dir: &Path, parts: Vec<(String, PathBuf)>) -> Vec<(String, PathBuf)> {
    let h = home();
    let home_title = t!("Главная", "Home", ja: "ホーム", pt: "Início", zh: "主页").to_string();
    let mut v = vec![(String::new(), h.clone())];
    match parts.iter().position(|p| p.1 == h) {
        Some(k) => { v.push((home_title, h)); v.extend(parts.into_iter().skip(k + 1)); }
        None => v.extend(parts),
    }
    let _ = dir;
    v
}

pub unsafe fn paint_main(dc: HDC, cr: RECT, x0: i32, dir: &Path, crumbs_out: &mut Vec<(RECT, PathBuf)>, parts: Vec<(String, PathBuf)>, status_line: &str, editing: bool) {
    let tiles = home_tiles(dir);
    let f = frames(cr.right, cr.bottom, x0, tiles.len());
    LAST.set(Some(f));
    let hot = MAIN_HOT.get();
    fill(dc, rc(x0, sc(CHROME_H), cr.right, cr.bottom), BG, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let (f_txt, f_bold, f_head, f_small, f_glyph, f_mini) = (
        ui::font(14, 400, ui::ui_face()) as HFONT,
        ui::font(14, 600, ui::ui_face()) as HFONT,
        ui::font(18, 600, ui::ui_face()) as HFONT,
        ui::font(12, 400, ui::ui_face()) as HFONT,
        ui::font(15, 400, winrust_common::style::icon_face()) as HFONT,
        ui::font(10, 400, winrust_common::style::icon_face()) as HFONT,
    );

    // path bar
    card(dc, f.crumb, WHITE, sc(16));
    if !editing {
        let v = crumbs(dir, parts);
        let width = |s: &str| { let of = SelectObject(dc, f_txt); let mut r = rc(0, 0, 0, 0); DrawTextW(dc, w(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX); SelectObject(dc, of); r.right };
        let ws: Vec<i32> = v.iter().map(|p| if p.0.is_empty() { sc(36) } else { width(&p.0) + sc(18) }).collect();
        let chev = sc(20);
        let (px0, px1) = (f.crumb.left + sc(8), f.crumb.right - sc(8));
        // too long: the parts after the house go from the left until the rest fits
        let mut first = 1;
        let total = |from: usize| ws[0] + chev + ws[from..].iter().sum::<i32>() + chev * (v.len() - from) as i32;
        while first + 1 < v.len() && total(first) > px1 - px0 { first += 1; }
        let mut x = px0;
        let last = v.len() - 1;
        for (i, ((label, path), wd)) in v.iter().zip(&ws).enumerate() {
            if i > 0 && i < first { continue; }
            let r = rc(x, f.crumb.top + sc(6), (x + wd).min(px1), f.crumb.bottom - sc(6));
            let t = ui::hv(8000 + i as i32, hot == MAIN_CRUMB + i as i32);
            if t > 0.01 { fill(dc, r, mix(WHITE, HOVER, t), sc(10)); }
            if label.is_empty() {
                with_font(dc, f_glyph, "\u{E80F}", r, DIM, DT_CENTER);
            } else {
                with_font(dc, if i == last { f_bold } else { f_txt }, label, rc(r.left + sc(9), r.top, r.right, r.bottom), INK, DT_LEFT);
            }
            crumbs_out.push((r, path.clone()));
            x = r.right;
            if i < last {
                with_font(dc, f_mini, "\u{E76C}", rc(x, r.top, x + chev, r.bottom), DIM, DT_CENTER);
                x += chev;
            }
        }
    }

    // search box (the edit sits in it)
    let sf = ui::hv(8900, GetFocus() == ui::nav_search());
    card(dc, f.search, WHITE, sc(16));
    if sf > 0.01 { fill(dc, rc(f.search.left + sc(12), f.search.bottom - sc(3), f.search.right - sc(12), f.search.bottom - sc(1)), mix(WHITE, ACCENT, sf), sc(2)); }
    with_font(dc, f_glyph, "\u{E721}", rc(f.search.left + sc(10), f.search.top, f.search.left + sc(40), f.search.bottom), DIM, DT_CENTER);

    // content card
    card(dc, f.content, CARD, sc(18));
    let rects = tile_rects(f.content, tiles.len());
    if !tiles.is_empty() {
        let head = rc(f.content.left + sc(22), f.content.top + sc(10), f.content.right - sc(16), f.content.top + sc(46));
        with_font(dc, f_head, t!("Быстрый доступ", "Quick access", ja: "クイック アクセス", pt: "Acesso rápido", zh: "快速访问"), head, INK, DT_LEFT);
        for (i, (r, (title, _, glyph))) in rects.iter().zip(&tiles).enumerate() {
            let t = ui::hv(8500 + i as i32, hot == MAIN_TILE + i as i32);
            if t > 0.01 { fill(dc, *r, mix(CARD, HOVER, t), sc(14)); }
            icon(dc, r.left + sc(34), (r.top + r.bottom) / 2, sc(50), glyph);
            let tx = r.left + sc(70);
            with_font(dc, f_bold, title, rc(tx, r.top + sc(8), r.right - sc(6), r.top + sc(30)), INK, DT_LEFT);
            let pinned = ui::pins().contains(&tiles[i].1);
            with_font(dc, f_small, if pinned { t!("Закреплено", "Pinned", ja: "ピン留め", pt: "Fixado", zh: "已固定") } else { t!("Хранится локально", "Stored locally", ja: "ローカルに保存", pt: "Armazenado localmente", zh: "本地存储") }, rc(tx, r.top + sc(30), r.right - sc(6), r.top + sc(48)), DIM, DT_LEFT);
            with_font(dc, f_mini, "\u{E718}", rc(tx, r.top + sc(48), tx + sc(14), r.top + sc(64)), DIM, DT_LEFT);
        }
        let fh = rc(f.content.left + sc(22), f.list.top - sc(42), f.content.right - sc(16), f.list.top - sc(6));
        with_font(dc, f_head, t!("Файлы", "Files", ja: "ファイル", pt: "Arquivos", zh: "文件"), fh, INK, DT_LEFT);
    }
    TILES.set(tiles.into_iter().map(|t| t.1).collect());

    // status line along the card's bottom
    with_font(dc, f_small, status_line, rc(f.content.left + sc(18), f.content.bottom - sc(STATUS_H), f.content.right - sc(18), f.content.bottom - sc(3)), DIM, DT_LEFT);

    for f in [f_txt, f_bold, f_head, f_small, f_glyph, f_mini] { DeleteObject(f); }
}

fn main_hit(x: i32, y: i32, crumbs: &[(RECT, PathBuf)]) -> i32 {
    for (i, (r, _)) in crumbs.iter().enumerate() { if inside(r, x, y) { return MAIN_CRUMB + i as i32; } }
    let Some(f) = LAST.get() else { return -1 };
    let n = TILES.with_borrow(|t| t.len());
    for (i, r) in tile_rects(f.content, n).iter().enumerate() { if inside(r, x, y) { return MAIN_TILE + i as i32; } }
    if inside(&f.crumb, x, y) { return CRUMB_BOX; }
    if inside(&f.search, x, y) { return SEARCH_BOX; }
    -1
}

pub unsafe fn main_hover(h: HWND, x: i32, y: i32, crumbs: &[(RECT, PathBuf)]) {
    let k = main_hit(x, y, crumbs);
    if MAIN_HOT.replace(k) != k { ui::status_dirty(h); }
}

pub unsafe fn main_leave(h: HWND) {
    if MAIN_HOT.replace(-1) != -1 { ui::status_dirty(h); }
}

/// A click in the window: a part of the path bar, a tile, the path bar's empty part (type a path) or the search box.
pub unsafe fn main_click(h: HWND, x: i32, y: i32, crumbs: &[(RECT, PathBuf)]) -> bool {
    match main_hit(x, y, crumbs) {
        k if k >= CRUMB_BOX => {
            let e = if k == CRUMB_BOX { ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit)) } else { ui::nav_search() };
            if !e.is_null() {
                SetFocus(e);
                SendMessageW(e, EM_SETSEL, 0, -1);
            }
            ui::status_dirty(h);
            true
        }
        k if k >= MAIN_TILE => { PostMessageW(h, ui::WM_UI, 25, (k - MAIN_TILE) as isize); true }
        k if k >= MAIN_CRUMB => { PostMessageW(h, ui::WM_UI, 21, (k - MAIN_CRUMB) as isize); true }
        _ => false,
    }
}

/// The edits' places: the address box over the path bar, the search box's edit inside it.
pub unsafe fn place_edits(main: HWND, f: &Frames) {
    let (edit, s) = (ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit)), ui::nav_search());
    let eh = sc(20);
    for (e, l, r, rect) in [(edit, sc(14), sc(14), f.crumb), (s, sc(42), sc(14), f.search)] {
        if e.is_null() { continue; }
        if GetParent(e) != main { SetParent(e, main); }
        MoveWindow(e, rect.left + l, (rect.top + rect.bottom - eh) / 2, (rect.right - rect.left - l - r).max(0), eh, 1);
    }
    if !edit.is_null() { ShowWindow(edit, if GetFocus() == edit { SW_SHOW } else { SW_HIDE }); }
    if !s.is_null() { ShowWindow(s, SW_SHOW); }
}
