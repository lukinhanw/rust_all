//! The look of the file manager window, like macOS's Finder in the palette of topbar: the floating left pane with the window
//! buttons and search box, the toolbar (back / forward, the folder's name, view, file commands, address, new tab), the tabs, the path and status
//! bars are painted by hand (double buffered, eased hover, click flash); the file list is the native list themed with
//! taller, striped rows. Everything is scaled by the system DPI.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::{cell::Cell, collections::HashMap, path::Path};
use windows_sys::Win32::{Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*}, System::{LibraryLoader::{GetProcAddress, LoadLibraryW}, SystemInformation::GetTickCount64}, UI::Input::KeyboardAndMouse::{GetFocus, TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent}};

// The colours come from the WinRust style the topbar gear picks (normal, terminal, dock, tiling): the same palette as the bar.
pub use winrust_common::style::{pal, ui_face};
use winrust_common::{lang, Lang, t, tf};
fn light_ui() -> bool { winrust_common::style::style().light() || wxp::on() }
// sunk surfaces: darker than the window on the dark styles, white on the light one (and ice-white in Super WXP)
// a background the user picked is used as is: darkened, a white one turned grey (#355)
fn own_bg() -> bool { winrust_common::style::custom_colors().is_some_and(|c| c[0] != u32::MAX) }
pub fn listbg() -> u32 { if w12::on() { w12::CARD } else if wxp::on() { winrust_common::style::rgb(248, 251, 255) } else if own_bg() { pal().bg } else if winrust_common::style::style().light() { winrust_common::style::card() } else { mix(pal().bg, 0, 0.22) } }
pub fn pill() -> u32 { if wxp::on() { winrust_common::style::rgb(255, 255, 255) } else if own_bg() || winrust_common::style::style().light() { mix(pal().bg, pal().text, 0.06) } else { mix(pal().bg, 0, 0.35) } }
fn list_text() -> u32 { if wxp::on() { winrust_common::style::rgb(24, 34, 52) } else { pal().text } }
fn list_dim() -> u32 { if wxp::on() { winrust_common::style::rgb(92, 112, 140) } else { pal().dim } }
fn list_sel() -> u32 { if w12::on() { w12::ACCENT } else if wxp::on() { winrust_common::style::rgb(32, 122, 232) } else { pal().accent } }
pub fn off() -> u32 { mix(pal().dim, pal().bg, 0.45) }

pub const TOOL_H: i32 = 52; // the toolbar row (and the window buttons' row in the pane): moves the window like a title bar
pub const TABS_H: i32 = 34; // the tab row under it, only with two or more tabs
pub const PATH_H: i32 = 28; // the path bar at the bottom
pub const STATUS_H: i32 = PATH_H + 24; // path bar + the item count
pub const WM_UI: u32 = WM_APP + 4; // chrome -> window: wp = action (see Hit), lp = tab index
const WM_MOUSELEAVE: u32 = 0x02A3; // not exported under the enabled features

// what the pointer is over / what a click does
pub(crate) const NONE: i32 = -1;
pub(crate) const BACK: i32 = 1;
pub(crate) const FWD: i32 = 2;
const NEWTAB: i32 = 5; // the toolbar's new tab button
pub(crate) const VIEW: i32 = 6;
pub(crate) const PLUS: i32 = 7;
pub(crate) const ADDR: i32 = 8; // the toolbar's address button: type a path
const COPY: i32 = 9; // in the pill while a path is typed: copy the folder's path
pub(crate) const CMD: i32 = 10; // + 0..5: cut, copy, paste, rename, delete (Windows 11 command buttons)
const CMD_GLYPHS: [&str; 5] = ["\u{E8C6}", "\u{E8C8}", "\u{E77F}", "\u{E8AC}", "\u{E74D}"];
pub(crate) const TAB: i32 = 100; // + index
pub(crate) const CLOSE: i32 = 200; // + index
pub(crate) const CAP: i32 = 300; // + 0..2: minimize, maximize / restore, close (Windows' own buttons, at the right of the toolbar)

thread_local! {
    static CRUMBS: RefCell<Vec<(RECT, PathBuf)>> = const { RefCell::new(Vec::new()) }; // where each part of the path bar was painted (window coordinates)
    static SEARCHING: RefCell<Option<String>> = const { RefCell::new(None) }; // the list shows hits for this query
}

/// The list shows search hits for `q` (None: a folder again); the toolbar says so instead of the folder's name.
pub fn set_search(q: Option<String>) {
    if q.is_none() {
        // a folder again: the pane's search box empties (unless it is being typed in)
        let s = NAVSEARCH.get() as HWND;
        if !s.is_null() && unsafe { GetFocus() } != s { unsafe { SetWindowTextW(s, w("").as_ptr()) }; }
    }
    SEARCHING.set(q);
    if w12::on() { relayout(); } // the home page's tiles come or go
}

/// The list shows search hits.
pub fn searching() -> bool { SEARCHING.with_borrow(|s| s.is_some()) }

/// Folder of the part `i` of the path bar.
pub fn crumb_path(i: usize) -> Option<PathBuf> { CRUMBS.with_borrow(|c| c.get(i).map(|x| x.1.clone())) }

fn crumb_at(x: i32, y: i32) -> Option<usize> { CRUMBS.with_borrow(|c| c.iter().position(|(r, _)| inside(r, x, y))) }

/// Path parts with the folder each one opens: C:\Users\me -> [("C:", C:\), ("Users", C:\Users), ("me", C:\Users\me)].
fn crumbs_of(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut acc = PathBuf::new();
    dir.components().filter_map(|c| {
        acc.push(c.as_os_str());
        match c {
            std::path::Component::RootDir => None, // folded into the drive part
            std::path::Component::Prefix(p) => { acc.push("\\"); Some((p.as_os_str().to_string_lossy().into_owned(), acc.clone())) }
            _ => Some((c.as_os_str().to_string_lossy().into_owned(), acc.clone())),
        }
    }).collect()
}

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static HV: RefCell<HashMap<i32, (f32, u64)>> = RefCell::new(HashMap::new()); // eased hover per element: (0..1, last update)
    static BUSY: Cell<bool> = const { Cell::new(false) }; // something is still easing: paint another frame
    static HOT: Cell<i32> = const { Cell::new(NONE) };
    static PRESS: Cell<(i32, u64)> = const { Cell::new((i32::MIN, 0)) };
    static BRUSH: Cell<isize> = const { Cell::new(0) }; // address box background
    static COPIED: Cell<u64> = const { Cell::new(0) }; // when the folder's path was last copied (the copy button ticks)
    static NAVSEARCH: Cell<isize> = const { Cell::new(0) }; // the pane's search box (an edit)
    static SBRUSH: Cell<(u32, isize)> = const { Cell::new((u32::MAX, 0)) }; // its background: (colour, brush)
}

/// Puts `s` on the clipboard as text.
unsafe fn copy_text(owner: HWND, s: &str) -> bool {
    use windows::Win32::{Foundation::{HANDLE, HWND as WHWND}, System::{DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData}, Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock}}};
    let v = w(s);
    if OpenClipboard(Some(WHWND(owner as _))).is_err() { return false; }
    let ok = (|| {
        EmptyClipboard().ok()?;
        let hg = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2).ok()?;
        let p = GlobalLock(hg) as *mut u16;
        if p.is_null() { return None; }
        ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
        let _ = GlobalUnlock(hg);
        SetClipboardData(13 /* CF_UNICODETEXT */, Some(HANDLE(hg.0))).ok()
    })()
    .is_some();
    let _ = CloseClipboard();
    ok
}

/// The primary monitor's real scale, not the system DPI: that one is fixed at sign-in and stayed 125% after a 100%
/// monitor became primary (menu and icons a quarter too big, icons blurry).
pub fn init_scale() {
    // `--scale 1.0` after the folder (or RX_SCALE=1.0): a fixed scale, to check the look at another one without changing
    // the monitor. An argument, since an elevated start comes back under the desktop's token without this environment.
    let arg = env::args().skip_while(|a| a != "--scale").nth(1);
    let forced = arg.or_else(|| env::var("RX_SCALE").ok()).and_then(|v| v.parse::<f32>().ok()).filter(|v| (0.5..=4.0).contains(v));
    SCALE.set(forced.unwrap_or(winrust_common::dpi::primary() as f32 / 96.0));
}

/// The primary monitor's scale is no longer the one every size here was made with.
pub fn scale_stale() -> bool {
    (SCALE.get() * 96.0).round() as u32 != winrust_common::dpi::primary()
}

pub fn sc(v: i32) -> i32 { (v as f32 * SCALE.get()).round() as i32 }

fn now() -> u64 { unsafe { GetTickCount64() } }

fn ease(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t) as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

/// Eased 0..1 hover value of one element; keeps the painter running while it moves.
pub(crate) fn hv(key: i32, on: bool) -> f32 {
    let t = now();
    let target = if on { 1.0 } else { 0.0 };
    let v = HV.with_borrow_mut(|m| {
        let e = m.entry(key).or_insert((0.0, t));
        let dt = t.saturating_sub(e.1).min(50) as f32;
        e.1 = t;
        e.0 = if e.0 < target { (e.0 + dt / 120.0).min(target) } else { (e.0 - dt / 200.0).max(target) };
        e.0
    });
    if v != target { BUSY.set(true); }
    ease(v)
}

/// 1.0 right after a click, easing to 0 over 320 ms.
fn press_t(key: i32) -> f32 {
    let (k, t0) = PRESS.get();
    let t = now().saturating_sub(t0) as f32 / 320.0;
    if k != key || t >= 1.0 { return 0.0; }
    BUSY.set(true);
    (1.0 - t) * (1.0 - t)
}

pub fn font(px: i32, weight: i32, face: &str) -> isize {
    unsafe { CreateFontW(-sc(px), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w(face).as_ptr()) as isize }
}

// ---------- window frame ----------

/// Dark title bar in the bar's colours, rounded corners.
pub fn dark_title(h: HWND) {
    unsafe {
        let set = |attr: u32, v: i32| { DwmSetWindowAttribute(h, attr, &v as *const _ as _, 4); };
        set(20, !light_ui() as i32); // immersive dark mode, except on the light styles
        set(33, if winrust_common::style::style().square() { 1 } else { 2 }); // round corners, square in the terminal and tiling styles
        set(35, pal().bg as i32); // caption
        set(36, pal().text as i32); // caption text
        set(34, pal().line as i32); // border
    }
}

/// Context menus are drawn dark (the file manager, always; the desktop, when Windows' app mode is dark).
static MENU_DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Windows' "app mode" (Settings > Personalization > Colors): HKCU ...\Themes\Personalize\AppsUseLightTheme, light if unset.
fn apps_light() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let (mut v, mut n) = (1u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, w(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(), w("AppsUseLightTheme").as_ptr(), RRF_RT_REG_DWORD, ptr::null_mut(), &mut v as *mut u32 as _, &mut n) };
    r != 0 || v != 0
}

/// Context menus / scrollbars for the whole process (uxtheme's unnamed exports 135 and 136). Missing = stays light.
/// The file manager follows the WinRust style (a light style such as Estrada branca gets light scrollbars and menus, not
/// black ones); the desktop follows Windows' light / dark app mode, so its right-click menu looks like the Windows 11
/// desktop's own.
pub fn dark_mode(desktop: bool) {
    let dark = if wxp::on() { false } else if desktop { !apps_light() } else { !light_ui() };
    MENU_DARK.store(dark, Relaxed);
    unsafe {
        let m = LoadLibraryW(w("uxtheme.dll").as_ptr());
        if m.is_null() { return; }
        // SetPreferredAppMode: 2 ForceDark, 3 ForceLight
        if let Some(f) = GetProcAddress(m, 135usize as *const u8) { std::mem::transmute::<_, extern "system" fn(i32) -> i32>(f)(if dark { 2 } else { 3 }); }
        if let Some(f) = GetProcAddress(m, 136usize as *const u8) { std::mem::transmute::<_, extern "system" fn()>(f)(); } // FlushMenuThemes
    }
}

/// The right-click menus are dark (see dark_mode).
pub fn menu_dark() -> bool {
    MENU_DARK.load(Relaxed)
}

/// The WinRust style changed (the topbar's broadcast): the lists take the new colours and font, everything repaints.
pub unsafe fn restyle(h: HWND) {
    unsafe extern "system" fn each(c: HWND, _: LPARAM) -> i32 {
        let mut cls = [0u16; 32];
        let n = GetClassNameW(c, cls.as_mut_ptr(), 32).max(0) as usize;
        if String::from_utf16_lossy(&cls[..n]) == "SysListView32" {
            style_list(c);
        }
        1
    }
    dark_mode(crate::desk()); // scrollbars and menus: light or dark with the new style
    EnumChildWindows(h, Some(each), 0);
    // the list rows' cached fonts and the title bar follow too
    let (a, b) = FONTS.replace((0, 0));
    for f in [a, b].into_iter().filter(|&f| f != 0) {
        DeleteObject(f as HGDIOBJ);
    }
    dark_title(h);
    // the window class was registered with the old background brush (shows while a pane resizes)
    let old = SetClassLongPtrW(h, GCLP_HBRBACKGROUND, CreateSolidBrush(listbg()) as isize);
    DeleteObject(old as HGDIOBJ);
    let b = BRUSH.replace(0);
    if b != 0 { DeleteObject(b as HGDIOBJ); }
    let (_, sb) = SBRUSH.replace((u32::MAX, 0));
    if sb != 0 { DeleteObject(sb as HGDIOBJ); }
    relayout();
    RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
}

/// The list in the style's colours: themed scrollbars and header (dark, or light for a light style), own font, taller rows.
pub fn style_list(list: HWND) {
    unsafe {
        let light = light_ui();
        SetWindowTheme(list, w(if light { "Explorer" } else { "DarkMode_Explorer" }).as_ptr(), ptr::null());
        let hdr = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
        SetWindowTheme(hdr, w(if light { "ItemsView" } else { "DarkMode_ItemsView" }).as_ptr(), ptr::null());
        for (m, c) in [(LVM_SETBKCOLOR, listbg()), (LVM_SETTEXTBKCOLOR, listbg()), (LVM_SETTEXTCOLOR, list_text())] { SendMessageW(list, m, 0, c as isize); }
        SendMessageW(list, WM_SETFONT, font(14, 400, ui_face()) as usize, 1);
        row_height(list, true);
        SetWindowSubclass(list, Some(list_sub), 1, 0); // paints the column header (the theme alone leaves it dim)
    }
}

pub const ROW_H: i32 = 36;

/// Details rows get ROW_H tall through an empty 1 px wide state image list (a row is as tall as its tallest image).
/// Off for the thumbnail view, where a state image would take room next to every thumbnail.
pub fn row_height(list: HWND, on: bool) {
    unsafe {
        let il = if on { ImageList_Create(1, sc(ROW_H), ILC_COLOR32, 1, 1) as isize } else { 0 };
        let old = SendMessageW(list, LVM_SETIMAGELIST, LVSIL_STATE as usize, il);
        if old != 0 { ImageList_Destroy(old as _); }
    }
}

thread_local! {
    static ROWHOT: Cell<isize> = const { Cell::new(-1) }; // list row under the pointer
    static FONTS: Cell<(isize, isize)> = const { Cell::new((0, 0)) }; // (name, details) fonts of the list rows
}

/// "Today, 09:48" / "Yesterday, 21:50" for recent files, the plain date otherwise.
pub(crate) fn friendly_date(ft: u64) -> String {
    let s = date_text(ft);
    let mut now: windows_sys::Win32::Foundation::FILETIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut now) };
    let now = (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64;
    let (today, yest) = (date_text(now), date_text(now.saturating_sub(864_000_000_000))); // 24 h in 100 ns ticks
    match s.get(..10) {
        Some(d) if s.len() >= 16 && today.get(..10) == Some(d) => tf!("Сегодня, {}", "Today, {}", ja: "今日 {}", pt: "Hoje, {}", zh: "今天 {}", &s[11..]),
        Some(d) if s.len() >= 16 && yest.get(..10) == Some(d) => tf!("Вчера, {}", "Yesterday, {}", ja: "昨日 {}", pt: "Ontem, {}", zh: "昨天 {}", &s[11..]),
        _ => s,
    }
}

/// "3 items" with the right plural: the status line counts rows and the selection.
fn items_text(k: usize) -> String {
    match lang!() {
        Lang::Ru => match (k % 10, k % 100) {
            (1, x) if x != 11 => format!("{k} объект"),
            (2..=4, x) if !(12..=14).contains(&x) => format!("{k} объекта"),
            _ => format!("{k} объектов"),
        },
        Lang::Ja => format!("{k} 個の項目"),
        Lang::Pt => format!("{k} ite{}", if k == 1 { "m" } else { "ns" }),
        Lang::Zh => format!("{k} 个项目"),
        Lang::En | Lang::Cs => format!("{k} item{}", if k == 1 { "" } else { "s" }),
    }
}

/// Draws a small Windows-style shortcut arrow badge in the bottom-left corner of an icon.
pub unsafe fn draw_link_badge(dc: HDC, x: i32, y: i32, _w: i32, h: i32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let bs = (h as f32 * 0.48).clamp(8.0, 22.0);
    let bx = x as f32;
    let by = y as f32 + h as f32 - bs;
    let rad = (bs * 0.22).max(1.5);
    let d = (rad * 2.0).min(bs).max(0.5);
    let mut path: *mut GpPath = ptr::null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) == 0 && !path.is_null() {
        GdipAddPathArc(path, bx, by, d, d, 180.0, 90.0);
        GdipAddPathArc(path, bx + bs - d, by, d, d, 270.0, 90.0);
        GdipAddPathArc(path, bx + bs - d, by + bs - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, bx, by + bs - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut br: *mut GpSolidFill = ptr::null_mut();
        if GdipCreateSolidFill(0xFF_FFFFFF, &mut br) == 0 && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        let mut bpen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(0xFF_6C7A8C, (bs * 0.10).max(1.0), UnitPixel, &mut bpen) == 0 && !bpen.is_null() {
            GdipDrawPath(g, bpen, path);
            GdipDeletePen(bpen);
        }
        GdipDeletePath(path);
    }
    let mut apen: *mut GpPen = ptr::null_mut();
    if GdipCreatePen1(0xFF_1868D8, (bs * 0.16).max(1.3), UnitPixel, &mut apen) == 0 && !apen.is_null() {
        GdipSetPenStartCap(apen, LineCapRound);
        GdipSetPenEndCap(apen, LineCapRound);
        let (x0, y0) = (bx + bs * 0.26, by + bs * 0.74);
        let (x1, y1) = (bx + bs * 0.72, by + bs * 0.28);
        GdipDrawLine(g, apen, x0, y0, x1, y1);
        GdipDrawLine(g, apen, bx + bs * 0.36, y1, x1, y1);
        GdipDrawLine(g, apen, x1, bx * 0.0 + by + bs * 0.64, x1, y1);
        GdipDeletePen(apen);
    }
    GdipDeleteGraphics(g);
}

/// The details rows, painted by hand (NM_CUSTOMDRAW of the list): a rounded accent pill with a marker for the selection,
/// a soft one under the pointer, the name bright and the rest dimmed. The thumbnail view keeps the list's own drawing.
pub unsafe fn list_draw(lp: LPARAM) -> LRESULT {
    let cd = &*(lp as *const NMLVCUSTOMDRAW);
    let list = cd.nmcd.hdr.hwndFrom;
    if ST.with(|c| c.try_borrow().map_or(true, |s| s.thumbs)) { return CDRF_DODEFAULT as isize; }
    let dc = cd.nmcd.hdc;
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(list, &mut cr);
    match cd.nmcd.dwDrawStage {
        CDDS_PREPAINT => (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize,
        CDDS_POSTPAINT => {
            // the stripes go on under the last row to the bottom, like Finder (the theme drew column lines there)
            let n = SendMessageW(list, LVM_GETITEMCOUNT, 0, 0) as usize;
            let (mut y, mut k, mut rh) = if n > 0 {
                let mut r = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
                SendMessageW(list, LVM_GETITEMRECT, n - 1, &mut r as *mut _ as isize);
                (r.bottom, n, (r.bottom - r.top).max(1))
            } else {
                let mut hr: RECT = std::mem::zeroed();
                GetWindowRect(SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND, &mut hr);
                (hr.bottom - hr.top, 0, sc(ROW_H))
            };
            rh = rh.max(1);
            while y < cr.bottom {
                let c = if k % 2 == 1 { mix(listbg(), list_text(), if wxp::on() { 0.025 } else { 0.03 }) } else { listbg() };
                let b = CreateSolidBrush(c);
                FillRect(dc, &rc(0, y, cr.right, (y + rh).min(cr.bottom)), b);
                DeleteObject(b);
                (y, k) = (y + rh, k + 1);
            }
            if n == 0 {
                // an empty folder says so instead of showing a blank list
                let (f_big, f_txt) = (font(40, 400, winrust_common::style::icon_face()) as HFONT, font(14, 400, ui_face()) as HFONT);
                SetBkMode(dc, TRANSPARENT as i32);
                let mid = cr.bottom / 3;
                let of = SelectObject(dc, f_big);
                text(dc, "\u{E8B7}", rc(0, mid - sc(40), cr.right, mid + sc(10)), mix(listbg(), list_dim(), 0.5), DT_CENTER);
                SelectObject(dc, f_txt);
                let msg = if SEARCHING.with_borrow(|s| s.is_some()) { t!("Ничего не найдено", "Nothing found", ja: "何も見つかりません", pt: "Nada encontrado", zh: "未找到任何内容") } else { t!("Эта папка пуста", "This folder is empty", ja: "このフォルダーは空です", pt: "Esta pasta está vazia", zh: "此文件夹为空") };
                text(dc, msg, rc(0, mid + sc(14), cr.right, mid + sc(40)), list_dim(), DT_CENTER);
                SelectObject(dc, of);
                DeleteObject(f_big);
                DeleteObject(f_txt);
            }
            CDRF_DODEFAULT as isize
        }
        CDDS_ITEMPREPAINT => {
            let i = cd.nmcd.dwItemSpec;
            let row = ST.with(|c| {
                let mut st = c.try_borrow_mut().ok()?;
                let State { dir, rows, .. } = &mut *st;
                let r = rows.get_mut(i)?;
                if r.icon < 0 && !r.hdr { r.icon = icon_of(&dir.join(&r.name), r.dir); }
                let cut = !r.hdr && crate::sh::is_cut(&dir.join(&r.name));
                Some((r.name.clone(), r.dir, r.link, r.time, r.size, r.icon, r.hdr, cut))
            });
            let Some((name, is_dir, is_link, time, size, icon, hdr, cut)) = row else { return CDRF_DODEFAULT as isize };
            let mut r = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
            SendMessageW(list, LVM_GETITEMRECT, i, &mut r as *mut _ as isize);
            let row_r = rc(0, r.top, cr.right, r.bottom);
            let stripe = if i % 2 == 1 { mix(listbg(), list_text(), if wxp::on() { 0.025 } else { 0.03 }) } else { listbg() }; // every other row a shade lighter
            let b = CreateSolidBrush(stripe);
            FillRect(dc, &row_r, b);
            DeleteObject(b);
            if hdr {
                // a date heading: only its name, in the accent colour, never highlighted
                let x0 = r.left;
                if FONTS.get().0 == 0 { FONTS.set((font(14, 400, ui_face()), font(13, 400, ui_face()))); }
                SetBkMode(dc, TRANSPARENT as i32);
                let of = SelectObject(dc, FONTS.get().0 as HFONT);
                text(dc, &name[1..], rc(x0 + sc(16), r.top + sc(8), cr.right, r.bottom), list_sel(), DT_LEFT);
                fill(dc, rc(sc(16), r.bottom - 1, cr.right - sc(16), r.bottom), mix(listbg(), list_text(), 0.12), 0);
                SelectObject(dc, of);
                return CDRF_SKIPDEFAULT as isize;
            }
            let sel = SendMessageW(list, LVM_GETITEMSTATE, i, (LVIS_SELECTED | LVIS_DROPHILITED) as isize) as u32 & (LVIS_SELECTED | LVIS_DROPHILITED) != 0; // or a drag is over it
            let soft = w12::on(); // W12: a soft blue selection with dark text, like Windows 11's
            let hot = ROWHOT.get() == i as isize || crate::DROP_ROW.load(std::sync::atomic::Ordering::Relaxed) == i as isize; // also a folder a drag would drop into
            let focus = GetFocus() == list;
            let pill = rc(sc(8), r.top + sc(1), cr.right - sc(8), r.bottom - sc(1));
            let lit = sel && focus && !soft; // the selection: solid accent with white text while the list has the focus, like Finder
            let bg = match (sel, focus) {
                (true, true) if soft => if hot { mix(w12::SEL, list_sel(), 0.12) } else { w12::SEL },
                (true, true) => if hot { mix(list_sel(), 0xFFFFFF, 0.08) } else { list_sel() },
                (true, false) => mix(listbg(), list_text(), 0.12),
                _ if hot => mix(stripe, list_sel(), if wxp::on() { 0.10 } else { 0.05 }),
                _ => stripe,
            };
            if bg != stripe { fill(dc, pill, bg, sc(8)); }
            // columns from the header widths (left of the row = minus the horizontal scroll)
            let cw: Vec<i32> = (0..4).map(|k| SendMessageW(list, LVM_GETCOLUMNWIDTH, k, 0) as i32).collect();
            let x: Vec<i32> = (0..4).map(|k| r.left + cw[..k].iter().sum::<i32>()).collect();
            let himl = SendMessageW(list, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0);
            let (mut iw, mut ih) = (0, 0);
            ImageList_GetIconSize(himl as _, &mut iw, &mut ih);
            if icon >= 0 {
                let (ix, iy) = (x[0] + sc(16), (r.top + r.bottom - ih) / 2);
                if cut {
                    // cut to the clipboard: the icon at half opacity, like Explorer
                    let mut p: IMAGELISTDRAWPARAMS = std::mem::zeroed();
                    p.cbSize = size_of::<IMAGELISTDRAWPARAMS>() as u32;
                    (p.himl, p.i, p.hdcDst, p.x, p.y) = (himl as _, icon, dc, ix, iy);
                    (p.rgbBk, p.rgbFg, p.fStyle, p.fState, p.Frame) = (CLR_NONE as u32, CLR_NONE as u32, ILD_TRANSPARENT, ILS_ALPHA, 110);
                    ImageList_DrawIndirect(&p);
                } else {
                    ImageList_Draw(himl as _, icon, dc, ix, iy, ILD_TRANSPARENT);
                }
                if is_link { draw_link_badge(dc, ix, iy, iw, ih); }
            }
            if FONTS.get().0 == 0 { FONTS.set((font(14, 400, ui_face()), font(13, 400, ui_face()))); }
            let (f_name, f_det) = FONTS.get();
            SetBkMode(dc, TRANSPARENT as i32);
            let of = SelectObject(dc, f_name as HFONT);
            let p = Path::new(&name);
            let hit_of_search = p.is_absolute(); // search hits are absolute paths: show the name, and where it lies in the type column
            let shown = if hit_of_search { p.file_name().map_or(name.clone(), |n| n.to_string_lossy().into_owned()) } else { name.clone() };
            text(dc, &shown, rc(x[0] + sc(16) + iw + sc(12), r.top, x[1] - sc(8), r.bottom), if lit { 0xFFFFFF } else if cut { mix(list_text(), listbg(), 0.45) } else { list_text() }, DT_LEFT);
            SelectObject(dc, f_det as HFONT);
            let dim = if lit { mix(0xFFFFFF, list_sel(), 0.25) } else if sel { mix(list_dim(), list_text(), 0.45) } else { list_dim() };
            text(dc, &friendly_date(time), rc(x[1] + sc(10), r.top, x[2] - sc(8), r.bottom), dim, DT_LEFT);
            let kind = if hit_of_search { p.parent().map_or(String::new(), |d| d.to_string_lossy().into_owned()) } else { type_text_row(&name, is_dir, is_link) };
            text(dc, &kind, rc(x[2] + sc(10), r.top, x[3] - sc(8), r.bottom), dim, DT_LEFT | DT_PATH_ELLIPSIS);
            text(dc, &if is_dir { "--".to_string() } else { size_text(size) }, rc(x[3], r.top, x[3] + cw[3] - sc(14), r.bottom), dim, DT_RIGHT);
            SelectObject(dc, of);
            CDRF_SKIPDEFAULT as isize
        }
        _ => CDRF_DODEFAULT as isize,
    }
}

/// Name column takes what the other three leave, so the list never needs a horizontal scrollbar.
pub unsafe fn fit_columns(list: HWND) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(list, &mut cr);
    let rest: i32 = (1..4).map(|k| SendMessageW(list, LVM_GETCOLUMNWIDTH, k, 0) as i32).sum();
    SendMessageW(list, LVM_SETCOLUMNWIDTH, 0, (cr.right - rest).max(sc(200)) as isize);
}

/// The list row under the pointer (-1: none), kept by the list's subclass.
pub fn row_hot() -> isize { ROWHOT.get() }

/// Repaints one row (hover moved on or off it).
unsafe fn redraw_row(list: HWND, i: isize) {
    if i < 0 { return; }
    let mut r = RECT { left: LVIR_BOUNDS as i32, ..std::mem::zeroed() };
    if SendMessageW(list, LVM_GETITEMRECT, i as usize, &mut r as *mut _ as isize) != 0 {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(list, &mut cr);
        InvalidateRect(list, &rc(0, r.top, cr.right, r.bottom), 0);
    }
}

/// Column header, drawn by hand: bar colour, white / dim title, a sort arrow on the sorted column. The header reports its
/// custom draw to its parent, the list, so the hook sits on the list.
unsafe extern "system" fn list_sub(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if m == WM_MOUSEMOVE {
        // hover row for list_draw
        let mut ht: LVHITTESTINFO = std::mem::zeroed();
        ht.pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
        let i = SendMessageW(h, LVM_HITTEST, 0, &mut ht as *mut _ as isize);
        let old = ROWHOT.replace(i);
        if old != i {
            redraw_row(h, old);
            redraw_row(h, i);
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
        }
    } else if m == WM_MOUSELEAVE {
        redraw_row(h, ROWHOT.replace(-1));
    } else if m == WM_SETFOCUS || m == WM_KILLFOCUS {
        InvalidateRect(h, ptr::null(), 0); // the selection is accent-coloured only while the list has the focus
    }
    if m == WM_NOTIFY {
        let nm = &*(lp as *const NMCUSTOMDRAW);
        let hdr = SendMessageW(h, LVM_GETHEADER, 0, 0) as HWND;
        if nm.hdr.hwndFrom == hdr && nm.hdr.code == NM_CUSTOMDRAW {
            return match nm.dwDrawStage {
                CDDS_PREPAINT => {
                    let b = CreateSolidBrush(listbg()); // the strip behind the columns too: one surface with the list
                    FillRect(nm.hdc, &nm.rc, b);
                    DeleteObject(b);
                    CDRF_NOTIFYITEMDRAW as isize
                }
                CDDS_ITEMPREPAINT => {
                    let (dc, r, i) = (nm.hdc, nm.rc, nm.dwItemSpec);
                    let b = CreateSolidBrush(listbg());
                    FillRect(dc, &r, b);
                    DeleteObject(b);
                    fill(dc, rc(r.right - 1, r.top + sc(8), r.right, r.bottom - sc(8)), mix(listbg(), list_text(), 0.12), 0);
                    let mut buf = [0u16; 128];
                    let mut it: HDITEMW = std::mem::zeroed();
                    it.mask = HDI_TEXT;
                    it.pszText = buf.as_mut_ptr();
                    it.cchTextMax = 128;
                    SendMessageW(hdr, HDM_GETITEMW, i, &mut it as *mut _ as isize);
                    let sorted = SORT_COL.load(Relaxed) == i;
                    let arrow = if !sorted { "" } else if SORT_ASC.load(Relaxed) { "  \u{2191}" } else { "  \u{2193}" };
                    let f = font(13, if sorted { 600 } else { 400 }, ui_face()) as HFONT;
                    let of = SelectObject(dc, f);
                    SetBkMode(dc, TRANSPARENT as i32);
                    let align = if i == 3 { DT_RIGHT } else { DT_LEFT }; // the size column is right-aligned like its numbers
                    text(dc, &format!("{}{arrow}", wstr(buf.as_ptr())), rc(r.left + sc(10), r.top, r.right - sc(12), r.bottom), if sorted { list_text() } else { list_dim() }, align);
                    SelectObject(dc, of);
                    DeleteObject(f);
                    CDRF_SKIPDEFAULT as isize
                }
                _ => 0,
            };
        }
    }
    DefSubclassProc(h, m, wp, lp)
}

// ---------- layout and hit testing ----------
//
// Like macOS's Finder: the left pane is a floating rounded panel the whole height of the window, its search box on top;
// on the right one toolbar row (back / forward, the folder's name, view, the file commands, address, new tab, and
// Windows' minimize / maximize / close at its right end), the tabs under it only while there are two or more, the list,
// and at the bottom the path bar and the item count. The window has no title bar: the toolbar row and the top of the pane
// move it.

struct Layout { tabs: Vec<RECT>, close: Vec<RECT>, plus: RECT, back: RECT, fwd: RECT, pill: RECT, newtab: RECT, addr: RECT, copy: RECT, view: RECT, cmds: Vec<RECT>, caps: Vec<RECT> }

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }

thread_local! {
    static NAV_ON: Cell<bool> = const { Cell::new(true) }; // the left pane is shown (the window is wide enough)
    static TITLE_R: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) }; // the folder name as painted: a click there edits the path
}

/// Height of the toolbar on top (tabs: n), the tab row under it only with two or more tabs.
pub fn chrome_h(n: usize) -> i32 { if w12::on() { sc(w12::CHROME_H) } else if wxp::on() { sc(wxp::CHROME_H) } else { sc(TOOL_H) + if n > 1 { sc(TABS_H) } else { 0 } } }

fn layout(cw: i32, n: usize) -> Layout {
    let bs = sc(34);
    let (by0, by1) = ((sc(TOOL_H) - bs) / 2, (sc(TOOL_H) - bs) / 2 + bs);
    // minimize, maximize / restore, close: square like Windows 11's caption buttons, the toolbar's height, at its right end
    let caps: Vec<RECT> = (0..3).map(|i| rc(cw - (3 - i) * sc(46), 0, cw - (2 - i) * sc(46), sc(TOOL_H) - sc(12))).collect();
    let x0 = sc(14);
    let back = rc(x0, by0, x0 + bs, by1);
    let fwd = rc(back.right, by0, back.right + bs, by1);
    let newtab = rc(caps[0].left - sc(12) - bs, by0, caps[0].left - sc(12), by1);
    let addr = rc(newtab.left - sc(8) - bs, by0, newtab.left - sc(8), by1);
    // the file commands in one pill (only while the folder name keeps a usable width), the view button before them
    let cmds: Vec<RECT> = if cw >= sc(740) { (0..5).map(|i| { let r = addr.left - sc(10) - (5 - i) * sc(32); rc(r, by0, r + sc(32), by1) }).collect() } else { vec![] };
    let vr = cmds.first().map_or(addr.left - sc(10), |c| c.left - sc(10));
    let view = rc(vr - bs, by0, vr, by1);
    let pill = rc(fwd.right + sc(14), by0, view.left - sc(12), by1);
    let copy = rc(pill.right - sc(34), pill.top + sc(3), pill.right - sc(4), pill.bottom - sc(3)); // only while typing a path
    // tabs: an even row under the toolbar, like Finder's tab bar, "+" at its right end
    let (ty0, ty1) = (sc(TOOL_H) + sc(3), sc(TOOL_H) + sc(TABS_H) - sc(5));
    let (tabs, close, plus) = if n > 1 {
        let room = cw - sc(12) * 2 - sc(32);
        let tw = room / n as i32;
        let tabs: Vec<RECT> = (0..n as i32).map(|i| rc(sc(12) + i * tw, ty0, sc(12) + (i + 1) * tw - sc(4), ty1)).collect();
        let close = tabs.iter().map(|t| rc(t.left + sc(6), (t.top + t.bottom) / 2 - sc(10), t.left + sc(26), (t.top + t.bottom) / 2 + sc(10))).collect();
        let px = sc(12) + n as i32 * tw;
        (tabs, close, rc(px, ty0, px + sc(28), ty1))
    } else {
        (vec![], vec![], rc(0, 0, 0, 0))
    };
    Layout { tabs, close, plus, back, fwd, pill, newtab, addr, copy, view, cmds, caps }
}

/// A path is being typed in the toolbar's pill.
fn editing() -> bool {
    let e = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
    !e.is_null() && unsafe { GetFocus() } == e
}

fn inside(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

/// The invisible resize border around the window (the same as a normal window's).
fn frame() -> (i32, i32) {
    unsafe {
        let p = GetSystemMetrics(SM_CXPADDEDBORDER);
        (GetSystemMetrics(SM_CXFRAME) + p, GetSystemMetrics(SM_CYFRAME) + p)
    }
}

/// WM_NCCALCSIZE: no title bar. The client area reaches the top edge; the sides and bottom keep the invisible resize
/// border, and a maximized window (which hangs past the screen by that border) gives it up at the top too.
pub unsafe fn nc_calc(h: HWND, lp: LPARAM) -> LRESULT {
    let r = &mut (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0];
    let (fx, fy) = frame();
    r.left += fx;
    r.right -= fx;
    r.bottom -= fy;
    if IsZoomed(h) != 0 { r.top += fy; }
    0
}

/// WM_NCHITTEST of the window: the top edge resizes, the empty parts of the toolbar row (and the top of the pane) move it
/// (double click maximizes, right click opens the window menu), like a title bar. `def` is DefWindowProc's answer.
pub unsafe fn nc_hit(h: HWND, lp: LPARAM, def: LRESULT) -> LRESULT {
    if def != HTCLIENT as LRESULT { return def; }
    let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
    ScreenToClient(h, &mut pt);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    let (fx, fy) = frame();
    let cap_h = if w12::on() { sc(w12::TITLE_H) } else if wxp::on() { sc(wxp::TITLE_H) } else { sc(TOOL_H) };
    (if IsZoomed(h) == 0 && pt.y < fy {
        if pt.x < fx * 2 { HTTOPLEFT } else if pt.x >= cr.right - fx * 2 { HTTOPRIGHT } else { HTTOP }
    } else if pt.y < cap_h { HTCAPTION } else { HTCLIENT }) as LRESULT
}

fn hit(l: &Layout, x: i32, y: i32) -> i32 {
    for (i, c) in l.caps.iter().enumerate() { if inside(c, x, y) { return CAP + i as i32; } }
    for (i, c) in l.close.iter().enumerate() { if inside(c, x, y) { return CLOSE + i as i32; } }
    for (i, t) in l.tabs.iter().enumerate() { if inside(t, x, y) { return TAB + i as i32; } }
    if editing() && inside(&l.copy, x, y) { return COPY; }
    for (k, r) in [(BACK, &l.back), (FWD, &l.fwd), (NEWTAB, &l.newtab), (ADDR, &l.addr), (VIEW, &l.view), (PLUS, &l.plus)] {
        if inside(r, x, y) { return k; }
    }
    for (i, r) in l.cmds.iter().enumerate() { if inside(r, x, y) { return CMD + i as i32; } }
    NONE
}

fn grow(r: &RECT, d: i32) -> RECT { rc(r.left - d, r.top - d, r.right + d, r.bottom + d) }

/// Puts the address box in the folder name's place (shown only while a path is typed).
pub fn place_edit(chrome: HWND) {
    unsafe {
        let edit = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
        if edit.is_null() || w12::on() { return; } // W12: over the path bar, see layout_children
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(chrome, &mut r);
        let eh = sc(20);
        if wxp::on() {
            let p = wxp::chrome_layout(r.right, 1).edit;
            MoveWindow(edit, p.left + sc(10), (p.top + p.bottom - eh) / 2, (p.right - p.left - sc(20)).max(0), eh, 1);
        } else {
            let p = layout(r.right, 1).pill;
            MoveWindow(edit, p.left + sc(36), (p.top + p.bottom - eh) / 2, (p.right - p.left - sc(36) - sc(42)).max(0), eh, 1); // the copy button at the right end
        }
        if GetFocus() != edit { ShowWindow(edit, SW_HIDE); }
    }
}

/// Lays the children out again (the tab row came or went).
pub fn relayout() {
    unsafe {
        let tab = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.tab));
        if tab.is_null() { return; }
        let main = GetParent(tab);
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(main, &mut r);
        layout_children(r.right, r.bottom);
    }
}

// ---------- painting ----------

/// GDI+ for anti-aliased rounded shapes (started once in main); fill() falls back to plain GDI without it.
pub fn gdiplus_start() {
    use windows_sys::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};
    unsafe {
        let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        inp.GdiplusVersion = 1;
        GdiplusStartup(&mut tok, &inp, ptr::null_mut());
    }
}

/// Fills `r` (right / bottom exclusive) in `c`; `rad` > 0 rounds the corners (rad = corner diameter), anti-aliased.
pub unsafe fn fill(dc: HDC, r: RECT, c: u32, rad: i32) {
    fill_raw(dc, r, c, if winrust_common::style::style().square() { 0 } else { rad });
}

/// `fill` that keeps the rounding in the square styles too (the right-click menus look like Windows 11's in every style).
pub(crate) unsafe fn fill_raw(dc: HDC, r: RECT, c: u32, rad: i32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let (wd, ht) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if wd <= 0.0 || ht <= 0.0 { return; }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if rad <= 0 || GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        let b = CreateSolidBrush(c);
        if rad <= 0 {
            FillRect(dc, &r, b);
        } else {
            let (ob, op) = (SelectObject(dc, b), SelectObject(dc, GetStockObject(NULL_PEN)));
            RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, rad, rad);
            SelectObject(dc, ob);
            SelectObject(dc, op);
        }
        DeleteObject(b);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); // pixel i spans [i, i+1): straight edges stay crisp
    let (x, y, d) = (r.left as f32, r.top as f32, (rad as f32).min(wd).min(ht));
    let mut path: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + wd - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + wd - d, y + ht - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + ht - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br: *mut GpSolidFill = ptr::null_mut();
    GdipCreateSolidFill(0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255), &mut br); // COLORREF -> ARGB
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

pub(crate) unsafe fn text(dc: HDC, s: &str, mut r: RECT, c: u32, flags: u32) {
    SetTextColor(dc, c);
    DrawTextW(dc, w(s).as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

/// A rounded highlight that eases in on hover and flashes in the accent colour on click; `base` is what it sits on.
unsafe fn glow(dc: HDC, key: i32, r: RECT, base: u32, to: u32, rad: i32, on: bool) {
    let (t, p) = (hv(key, on), press_t(key));
    if t > 0.01 || p > 0.0 { fill(dc, r, mix(mix(base, to, t), pal().accent, 0.45 * p), rad); }
}

/// The surface of the toolbar's buttons: a pill a shade off the window.
fn btn_bg() -> u32 { mix(listbg(), pal().text, if winrust_common::style::style().light() { 0.06 } else { 0.07 }) }

/// Minimize, maximize / restore, close, like Windows 11's caption buttons: square, a soft hover, close turns red.
unsafe fn paint_caps(dc: HDC, caps: &[RECT], hot: i32, base: u32, zoomed: bool) {
    let f = font(10, 400, winrust_common::style::icon_face()) as HFONT;
    let of = SelectObject(dc, f);
    for (i, r) in caps.iter().enumerate() {
        let k = CAP + i as i32;
        let red = 0x2311E8; // #E81123
        let t = hv(k, hot == k);
        if t > 0.01 { fill(dc, *r, mix(base, if i == 2 { red } else { pal().hover }, t), 0); }
        let g = match i { 0 => "\u{E921}", 1 if zoomed => "\u{E923}", 1 => "\u{E922}", _ => "\u{E8BB}" };
        text(dc, g, *r, if i == 2 && t > 0.5 { 0xFFFFFF } else { pal().text }, DT_CENTER);
    }
    SelectObject(dc, of);
    DeleteObject(f);
}

/// A click on window button `k` (CAP + 0..2): minimize, maximize / restore, close the window `main`.
unsafe fn cap_click(main: HWND, k: i32) {
    let cmd = match k - CAP { 0 => SC_MINIMIZE, 1 if IsZoomed(main) != 0 => SC_RESTORE, 1 => SC_MAXIMIZE, _ => SC_CLOSE };
    HOT.set(NONE);
    PostMessageW(main, WM_SYSCOMMAND, cmd as usize, 0);
}

unsafe fn paint_chrome(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    // everything painting needs from the window state, copied out so nothing is borrowed while drawing
    let snap = ST.with(|c| c.try_borrow().ok().map(|s| (s.tabs.iter().map(label).collect::<Vec<_>>(), s.active, s.hist.pos > 0, s.hist.pos + 1 < s.hist.v.len(), s.thumbs, s.edit, s.dir.clone())));
    let Some((labels, active, can_back, can_fwd, thumbs, edit, dir)) = snap else { EndPaint(hwnd, &ps); return };
    BUSY.set(false);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cr.right, cr.bottom));
    let old = SelectObject(dc, bmp);
    let hot = HOT.get();
    if w12::on() {
        w12::paint_chrome(dc, cr, &labels, active, can_back, can_fwd, thumbs, IsZoomed(GetParent(hwnd)) != 0, hot);
        BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        if BUSY.get() { SetTimer(hwnd, 4, 16, None); } else { KillTimer(hwnd, 4); }
        EndPaint(hwnd, &ps);
        return;
    }
    if wxp::on() {
        let zoomed = IsZoomed(GetParent(hwnd)) != 0;
        let focused = !edit.is_null() && GetFocus() == edit;
        wxp::paint_chrome(dc, cr, &labels, active, can_back, can_fwd, thumbs, focused, zoomed, hot);
        BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        if BUSY.get() { SetTimer(hwnd, 4, 16, None); } else { KillTimer(hwnd, 4); }
        EndPaint(hwnd, &ps);
        return;
    }
    let base = listbg();
    let bg = CreateSolidBrush(base);
    FillRect(dc, &cr, bg);
    DeleteObject(bg);
    SetBkMode(dc, TRANSPARENT as i32);
    let l = layout(cr.right, labels.len());
    let (f_txt, f_title, f_glyph, f_small) = (font(13, 400, ui_face()) as HFONT, font(15, 700, ui_face()) as HFONT, font(15, 400, winrust_common::style::icon_face()) as HFONT, font(11, 400, winrust_common::style::icon_face()) as HFONT);
    let of = SelectObject(dc, f_txt);

    paint_caps(dc, &l.caps, hot, base, IsZoomed(GetParent(hwnd)) != 0);

    // back / forward: one pill split in two
    let nav_pill = rc(l.back.left, l.back.top, l.fwd.right, l.fwd.bottom);
    fill(dc, nav_pill, btn_bg(), l.back.bottom - l.back.top);
    SelectObject(dc, f_glyph);
    for (k, r, g, enabled) in [(BACK, l.back, "\u{E76B}", can_back), (FWD, l.fwd, "\u{E76C}", can_fwd)] {
        if enabled { glow(dc, k, grow(&r, -sc(3)), btn_bg(), pal().hover, r.bottom - r.top, hot == k); }
        text(dc, g, r, if enabled { pal().text } else { off() }, DT_CENTER);
    }
    fill(dc, rc(l.back.right, l.back.top + sc(9), l.back.right + 1, l.back.bottom - sc(9)), mix(btn_bg(), pal().text, 0.12), 0);

    // the folder's name in bold (search: what is searched for); a click on it, or Ctrl+L, types a path instead
    let focused = !edit.is_null() && GetFocus() == edit;
    let searching = SEARCHING.with_borrow(|s| s.clone());
    let mut title_r = rc(0, 0, 0, 0);
    if focused {
        let f = hv(2000, true);
        fill(dc, l.pill, mix(pal().line, pal().accent, f), l.pill.bottom - l.pill.top);
        fill(dc, grow(&l.pill, -1), pill(), l.pill.bottom - l.pill.top - 2);
        SelectObject(dc, f_glyph);
        text(dc, if searching.is_some() { "\u{E721}" } else { "\u{E838}" }, rc(l.pill.left + sc(8), l.pill.top, l.pill.left + sc(34), l.pill.bottom), pal().accent, DT_CENTER);
        // copy the folder's path (a tick for a moment once copied)
        let copied = now().saturating_sub(COPIED.get()) < 1200;
        glow(dc, COPY, l.copy, pill(), pal().hover, l.copy.bottom - l.copy.top, hot == COPY);
        text(dc, if copied { "\u{E73E}" } else { "\u{E8C8}" }, l.copy, if copied { pal().accent } else { mix(pal().dim, pal().text, 0.75) }, DT_CENTER);
    } else {
        hv(2000, false);
        let name = match &searching {
            Some(q) => tf!("Результаты для \u{201C}{}\u{201D}", "Results for \u{201C}{}\u{201D}", pt: "Resultados para \u{201C}{}\u{201D}", q),
            None => labels.get(active).cloned().unwrap_or_else(|| dir.to_string_lossy().into_owned()),
        };
        SelectObject(dc, f_title);
        let mut m = rc(0, 0, 0, 0);
        DrawTextW(dc, w(&name).as_ptr(), -1, &mut m, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        title_r = rc(l.pill.left, l.pill.top, (l.pill.left + m.right + sc(8)).min(l.pill.right), l.pill.bottom);
        text(dc, &name, title_r, if searching.is_some() { pal().accent } else { pal().text }, DT_LEFT);
    }
    TITLE_R.set(title_r);

    // view, the file commands (cut, copy, paste, rename, delete) in one pill, address, new tab
    SelectObject(dc, f_glyph);
    fill(dc, l.view, btn_bg(), l.view.bottom - l.view.top);
    glow(dc, VIEW, grow(&l.view, -sc(3)), btn_bg(), pal().hover, l.view.bottom - l.view.top, hot == VIEW);
    text(dc, if thumbs { "\u{E8FD}" } else { "\u{F0E2}" }, l.view, pal().text, DT_CENTER);
    if let (Some(a), Some(b)) = (l.cmds.first(), l.cmds.last()) {
        fill(dc, rc(a.left, a.top, b.right, b.bottom), btn_bg(), a.bottom - a.top);
    }
    for (i, r) in l.cmds.iter().enumerate() {
        glow(dc, CMD + i as i32, grow(r, -sc(3)), btn_bg(), pal().hover, r.bottom - r.top, hot == CMD + i as i32);
        text(dc, CMD_GLYPHS[i], *r, mix(pal().dim, pal().text, 0.75), DT_CENTER);
    }
    for (k, r, g) in [(ADDR, l.addr, "\u{E71B}"), (NEWTAB, l.newtab, "\u{E710}")] {
        fill(dc, r, btn_bg(), r.bottom - r.top);
        glow(dc, k, grow(&r, -sc(3)), btn_bg(), pal().hover, r.bottom - r.top, hot == k);
        text(dc, g, r, pal().text, DT_CENTER);
    }

    // tabs (two or more): an even row like Finder's tab bar; the active one lighter, its close button on the left
    if !l.tabs.is_empty() {
        let row = rc(sc(10), l.tabs[0].top - sc(2), cr.right - sc(10), l.tabs[0].bottom + sc(2));
        fill(dc, row, mix(base, 0, 0.18), sc(10));
    }
    for (i, t) in l.tabs.iter().enumerate() {
        let on = i == active;
        let (th, ta) = (hv(TAB + i as i32, hot == TAB + i as i32 || hot == CLOSE + i as i32), hv(1000 + i as i32, on));
        let p = press_t(TAB + i as i32);
        let tb = mix(mix(mix(mix(base, 0, 0.18), pal().hover, th * 0.6), btn_bg(), ta), pal().accent, 0.3 * p);
        if th.max(ta) > 0.01 || p > 0.0 { fill(dc, *t, tb, sc(8)); }
        SelectObject(dc, f_txt);
        text(dc, &labels[i], rc(t.left + sc(28), t.top, t.right - sc(28), t.bottom), mix(pal().dim, pal().text, ta.max(th)), DT_CENTER);
        if on || th > 0.05 {
            let c = l.close[i];
            glow(dc, CLOSE + i as i32, c, tb, pal().hover, sc(6), hot == CLOSE + i as i32);
            SelectObject(dc, f_small);
            text(dc, "\u{E711}", c, mix(pal().dim, pal().text, if hot == CLOSE + i as i32 { 1.0 } else { 0.4 }), DT_CENTER);
        }
    }
    if !l.tabs.is_empty() {
        glow(dc, PLUS, l.plus, mix(base, 0, 0.18), pal().hover, sc(6), hot == PLUS);
        SelectObject(dc, f_small);
        text(dc, "\u{E710}", l.plus, pal().dim, DT_CENTER);
    }

    fill(dc, rc(0, cr.bottom - 1, cr.right, cr.bottom), mix(base, pal().text, 0.08), 0); // hairline over the list
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_txt, f_title, f_glyph, f_small] { DeleteObject(f); }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    if BUSY.get() { SetTimer(hwnd, 4, 16, None); } else { KillTimer(hwnd, 4); }
    EndPaint(hwnd, &ps);
}

/// Free bytes of the drive `dir` is on (0 when unknown).
fn free_space(dir: &Path) -> u64 {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut free = 0u64;
    let root = dir.ancestors().last().map_or_else(|| dir.to_path_buf(), Path::to_path_buf);
    unsafe { GetDiskFreeSpaceExW(w(&root.to_string_lossy()).as_ptr(), &mut free, ptr::null_mut(), ptr::null_mut()) };
    free
}

/// Along the bottom, right of the pane: the path bar (the folder's path, every part clickable) and the item count with
/// the free space, like Finder's path and status bars.
pub unsafe fn paint_status(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    let x0 = if NAV_ON.get() { sc(if w12::on() { w12::NAV_W } else if wxp::on() { wxp::NAV_W } else { NAV_W }) } else { 0 };
    let eff_bottom = (cr.bottom - crate::pick::bar_h()).max(0);
    let strip = rc(x0, eff_bottom - sc(STATUS_H), cr.right, eff_bottom);
    if !wxp::on() && !w12::on() && (crate::pick::on() || strip.right <= strip.left || strip.bottom <= strip.top) { EndPaint(h, &ps); return; }
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cr.right.max(1), cr.bottom.max(1)));
    let old = SelectObject(dc, bmp);
    if !wxp::on() && !w12::on() {
        let base = listbg();
        let b = CreateSolidBrush(base);
        FillRect(dc, &strip, b);
        DeleteObject(b);
        let line = mix(base, pal().text, 0.08);
        fill(dc, rc(strip.left, strip.top, strip.right, strip.top + 1), line, 0);
        let path_row = rc(strip.left, strip.top, strip.right, strip.top + sc(PATH_H));
        fill(dc, rc(strip.left, path_row.bottom, strip.right, path_row.bottom + 1), line, 0);
    }
    let snap = ST.with(|c| {
        c.try_borrow().ok().map(|s| {
            // selected count and the total size of the selected files
            let (mut n, mut bytes, mut i) = (0usize, 0u64, -1isize);
            loop {
                i = SendMessageW(s.list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize);
                let Some(r) = usize::try_from(i).ok().and_then(|i| s.rows.get(i)) else { break };
                if r.hdr { continue; }
                n += 1;
                if !r.dir { bytes += r.size; }
            }
            (s.rows.iter().filter(|r| !r.hdr).count(), n, bytes, s.dir.clone())
        })
    });
    let mut crumbs = vec![];
    if let Some((n, sel, bytes, dir)) = snap {
        SetBkMode(dc, TRANSPARENT as i32);
        let selected = |s: usize| tf!("выбрано: {}", "{} selected", ja: "{} 個選択", pt: "{} selecionado(s)", zh: "已选择 {} 项", s);
        let mut line = match (sel, bytes) {
            (0, _) => items_text(n),
            (s, 0) => format!("{}  \u{00B7}  {}", items_text(n), selected(s)),
            (s, b) => format!("{}  \u{00B7}  {}  \u{00B7}  {}", items_text(n), selected(s), size_text(b)),
        };
        let free = free_space(&dir);
        if free > 0 {
            line = format!("{line}, {}", tf!("свободно {}", "{} available", ja: "空き {}", pt: "{} disponíveis", zh: "可用 {}", size_text(free)));
        }
        let line = crate::jobs::status_text().unwrap_or(line);

        if w12::on() {
            BUSY.set(false);
            w12::paint_main(dc, cr, x0, &dir, &mut crumbs, crumbs_of(&dir), &line, editing());
            CRUMBS.set(crumbs);
            let top = sc(w12::CHROME_H);
            BitBlt(wdc, x0, top, cr.right - x0, cr.bottom - top, dc, x0, top, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            if BUSY.get() { SetTimer(h, 0x12, 16, None); } else { KillTimer(h, 0x12); }
            EndPaint(h, &ps);
            return;
        }

        if wxp::on() {
            wxp::paint_main(dc, cr, x0, &dir, &mut crumbs, crumbs_of(&dir), &line);
            CRUMBS.set(crumbs);
            BitBlt(wdc, x0, sc(wxp::CHROME_H), cr.right - x0, cr.bottom - sc(wxp::CHROME_H), dc, x0, sc(wxp::CHROME_H), SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(h, &ps);
            return;
        }

        let base = listbg();
        let path_row = rc(strip.left, strip.top, strip.right, strip.top + sc(PATH_H));
        let (f_txt, f_glyph) = (font(12, 400, ui_face()) as HFONT, font(12, 400, winrust_common::style::icon_face()) as HFONT);
        let of = SelectObject(dc, f_txt);
        // path bar: each part with a folder sign (a drive sign for the first), "›" between them
        let parts = crumbs_of(&dir);
        let width = |s: &str| { let mut r = rc(0, 0, 0, 0); DrawTextW(dc, w(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX); r.right };
        let (gw, chev) = (sc(20), sc(16));
        let ws: Vec<i32> = parts.iter().map(|p| width(&p.0) + gw + sc(6)).collect();
        let (px0, px1) = (path_row.left + sc(12), path_row.right - sc(12));
        let mut first = 0;
        while first + 1 < parts.len() && ws[first..].iter().sum::<i32>() + chev * (parts.len() - first) as i32 > px1 - px0 { first += 1; }
        let mut x = px0;
        let last = parts.len().saturating_sub(1);
        for (i, ((label, path), wd)) in parts.iter().zip(&ws).enumerate().skip(first) {
            let r = rc(x, path_row.top + sc(3), (x + wd).min(px1), path_row.bottom - sc(3));
            SelectObject(dc, f_glyph);
            text(dc, if i == 0 { "\u{EDA2}" } else { "\u{E8B7}" }, rc(r.left + sc(2), r.top, r.left + gw, r.bottom), if i == 0 { pal().dim } else { pal().accent }, DT_CENTER);
            SelectObject(dc, f_txt);
            text(dc, label, rc(r.left + gw + sc(2), r.top, r.right, r.bottom), if i == last { pal().text } else { pal().dim }, DT_LEFT);
            crumbs.push((r, path.clone()));
            x = r.right;
            if i < last {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E76C}", rc(x, r.top, x + chev, r.bottom), mix(pal().dim, base, 0.35), DT_CENTER);
                x += chev;
            }
        }
        SelectObject(dc, f_txt);
        text(dc, &line, rc(strip.left + sc(12), path_row.bottom, strip.right - sc(12), strip.bottom), pal().dim, DT_CENTER);
        SelectObject(dc, of);
        DeleteObject(f_txt);
        DeleteObject(f_glyph);
    }
    CRUMBS.set(crumbs);
    BitBlt(wdc, strip.left, strip.top, strip.right - strip.left, strip.bottom - strip.top, dc, strip.left, strip.top, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

pub unsafe fn status_dirty(h: HWND) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    let strip = if w12::on() {
        rc(0, sc(w12::CHROME_H), cr.right, cr.bottom)
    } else if wxp::on() {
        rc(0, sc(wxp::CHROME_H), cr.right, cr.bottom)
    } else {
        rc(0, cr.bottom - sc(STATUS_H), cr.right, cr.bottom)
    };
    InvalidateRect(h, &strip, 0);
}

pub unsafe fn main_hover(h: HWND, cw: i32, x: i32, y: i32) {
    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    TrackMouseEvent(&mut tme);
    if w12::on() { CRUMBS.with_borrow(|c| w12::main_hover(h, x, y, c)); return; }
    CRUMBS.with_borrow(|c| wxp::main_hover(h, cw, x, y, c));
}

pub unsafe fn main_leave(h: HWND) {
    if w12::on() { w12::main_leave(h); return; }
    wxp::main_leave(h);
}

/// The address box or the search box got / lost the focus (W12: both sit in the main window).
pub unsafe fn edit_focus(h: HWND, e: HWND, got: bool) {
    let edit = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
    if e == edit { ShowWindow(e, if got { SW_SHOW } else { SW_HIDE }); }
    status_dirty(h);
}

/// A click in the window itself (the path bar, or right XP tasks panel in Super WXP). True when it was on one.
pub unsafe fn status_click(h: HWND, x: i32, y: i32) -> bool {
    if w12::on() { return CRUMBS.with_borrow(|c| w12::main_click(h, x, y, c)); }
    if wxp::on() {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(h, &mut cr);
        if CRUMBS.with_borrow(|c| wxp::main_click(h, cr.right, x, y, c)) {
            return true;
        }
    }
    match crumb_at(x, y) {
        Some(i) => { PostMessageW(h, WM_UI, 21, i as isize); true }
        None => false,
    }
}

// ---------- chrome window ----------

pub unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    let hit_at = |x: i32, y: i32| -> i32 {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(h, &mut r);
        let n = ST.with(|c| c.try_borrow().map_or(1, |s| s.tabs.len()));
        if w12::on() {
            w12::chrome_hit(&w12::chrome_layout(r.right, n), x, y)
        } else if wxp::on() {
            wxp::chrome_hit(&wxp::chrome_layout(r.right, n), x, y)
        } else {
            hit(&layout(r.right, n), x, y)
        }
    };
    match m {
        WM_PAINT => paint_chrome(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => { place_edit(h); InvalidateRect(h, ptr::null(), 0); } // the toolbar and the tabs re-flow: repaint it all
        WM_TIMER if wp == 4 => { InvalidateRect(h, ptr::null(), 0); }
        WM_TIMER if wp == 5 => { KillTimer(h, 5); InvalidateRect(h, ptr::null(), 0); } // the copied tick goes
        WM_NCHITTEST => {
            // the top edge and the empty parts of the toolbar row belong to the window (resize / move: see nc_hit)
            let mut pt = POINT { x, y };
            ScreenToClient(h, &mut pt);
            let (_, fy) = frame();
            let cap_h = if w12::on() { sc(w12::TITLE_H) } else if wxp::on() { sc(wxp::TITLE_H) } else { sc(TOOL_H) };
            let on_title = inside(&TITLE_R.get(), pt.x, pt.y) || (!ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit)).is_null() && GetFocus() == ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit)));
            if (IsZoomed(GetParent(h)) == 0 && pt.y < fy) || (pt.y < cap_h && hit_at(pt.x, pt.y) == NONE && !on_title) {
                return HTTRANSPARENT as LRESULT;
            }
            return HTCLIENT as LRESULT;
        }
        WM_LBUTTONUP => {
            // a window button acts on release over it, like Windows'
            let k = hit_at(x, y);
            if (CAP..CAP + 3).contains(&k) && PRESS.get().0 == k { cap_click(GetParent(h), k); }
        }
        WM_MOUSEMOVE => {
            let k = hit_at(x, y);
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            if HOT.replace(k) != k { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_MOUSELEAVE => {
            HOT.set(NONE);
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            let k = hit_at(x, y);
            if k == NONE {
                if !wxp::on() && inside(&TITLE_R.get(), x, y) {
                    // the folder name: type a path
                    let edit = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
                    SetFocus(edit);
                    SendMessageW(edit, EM_SETSEL, 0, -1);
                }
                InvalidateRect(h, ptr::null(), 0);
                return 0;
            }
            PRESS.set((k, now()));
            InvalidateRect(h, ptr::null(), 0);
            if (CAP..CAP + 3).contains(&k) { return 0; } // acts on release (WM_LBUTTONUP)
            match k {
                ADDR => {
                    // type a path: the box with the whole path selected (Ctrl+C copies it too)
                    let edit = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
                    SetFocus(edit);
                    SendMessageW(edit, EM_SETSEL, 0, -1);
                    return 0;
                }
                COPY => {
                    let dir = ST.with(|c| c.try_borrow().map(|s| s.dir.to_string_lossy().into_owned()).unwrap_or_default());
                    if !dir.is_empty() && copy_text(h, &dir) {
                        COPIED.set(now());
                        SetTimer(h, 5, 1300, None);
                    }
                    return 0;
                }
                _ => {}
            }
            let (act, idx) = match k {
                k if (CMD..CMD + 5).contains(&k) => (k as usize - CMD as usize + 10, 0),
                wxp::NEW_FOLDER => (15, 0),
                w12::SORT => (24, 0),
                wxp::UNDO_CMD => (16, 0),
                wxp::UP => (6, 0),
                wxp::RELOAD => (7, 0),
                BACK => (4, 0),
                FWD => (5, 0),
                VIEW => (8, 0),
                PLUS | NEWTAB => (3, 0),
                k if k >= CLOSE => (2, (k - CLOSE) as isize),
                k => (if m == WM_MBUTTONDOWN { 2 } else { 1 }, (k - TAB) as isize), // middle click on a tab closes it
            };
            PostMessageW(GetParent(h), WM_UI, act, idx);
        }
        WM_COMMAND if (wp >> 16) == 0x0100 || (wp >> 16) == 0x0200 => {
            // edit got / lost focus: shown only while typing (the folder name otherwise)
            if lp as HWND == ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit)) {
                ShowWindow(lp as HWND, if (wp >> 16) == 0x0100 { SW_SHOW } else { SW_HIDE });
            }
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            if wxp::on() && lp as HWND == NAVSEARCH.get() as HWND {
                let c = winrust_common::style::rgb(44, 131, 233);
                SetTextColor(dc, 0xFFFFFF);
                SetBkColor(dc, c);
                let (old_c, old_b) = SBRUSH.get();
                if old_c != c || old_b == 0 {
                    if old_b != 0 { DeleteObject(old_b as _); }
                    SBRUSH.set((c, CreateSolidBrush(c) as isize));
                }
                return SBRUSH.get().1;
            }
            // the address box: the text colour on the pill's colour
            SetTextColor(dc, list_text());
            SetBkColor(dc, pill());
            if BRUSH.get() == 0 { BRUSH.set(CreateSolidBrush(pill()) as isize); }
            return BRUSH.get();
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}


// ---------- navigation pane (left): quick access folders and the drives, like Finder's sidebar ----------

pub const NAV_W: i32 = 232;
const NAV_ROW: i32 = 30;
const NAV_HEAD: i32 = 30;
const NAV_M: i32 = 8; // the floating panel's margin inside the pane

struct NavItem { title: String, path: PathBuf, glyph: &'static str, cap: Option<(u64, u64)> } // empty path = section heading; cap = (free, total) bytes of a drive

const NAV_DRIVE: i32 = 46; // a drive row also shows how full it is

fn nav_h(it: &NavItem) -> i32 {
    sc(if it.path.as_os_str().is_empty() { NAV_HEAD } else if it.cap.is_some() { NAV_DRIVE } else { NAV_ROW })
}

thread_local! {
    static NAV: RefCell<Vec<NavItem>> = const { RefCell::new(Vec::new()) };
    static NAVWND: Cell<isize> = const { Cell::new(0) };
    static NAVHOT: Cell<i32> = const { Cell::new(-1) };
    static NAVSCROLL: Cell<i32> = const { Cell::new(0) }; // px the pane is scrolled down (many drives, #326)
}

/// Folders the user pinned to Quick access: %APPDATA%\WinRust\rust-explorer-pins.txt, one path per line.
fn pins_file() -> Option<PathBuf> { env::var_os("APPDATA").map(|a| PathBuf::from(a).join("WinRust").join("rust-explorer-pins.txt")) }

pub fn pins() -> Vec<PathBuf> {
    pins_file().and_then(|f| fs::read_to_string(f).ok()).map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).collect()).unwrap_or_default()
}

/// Pins `p` (or unpins it when already pinned) and rebuilds the left pane.
pub fn toggle_pin(p: &Path) {
    let mut v = pins();
    if let Some(i) = v.iter().position(|x| x == p) { v.remove(i); } else { v.push(p.to_path_buf()); }
    if let Some(f) = pins_file() {
        if let Some(d) = f.parent() { let _ = fs::create_dir_all(d); }
        let _ = fs::write(f, v.iter().map(|x| x.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n"));
    }
    let h = NAVWND.get() as HWND;
    if !h.is_null() { nav_init(h); nav_dirty(); }
}

/// Reads the drives again: one was plugged in or removed (#186).
pub fn nav_refresh() {
    let h = NAVWND.get() as HWND;
    if !h.is_null() { nav_init(h); nav_dirty(); }
}

pub fn nav_window() -> isize { NAVWND.get() }

/// The pane's item at height `y` and the folder it opens (for a drop onto it).
pub fn nav_at(y: i32) -> Option<(usize, PathBuf)> { nav_hit(y).and_then(|i| nav_path(i).map(|p| (i, p))) }

/// Lights the item a drag is over (-1: none).
pub fn nav_hot(i: i32) {
    if NAVHOT.replace(i) != i { nav_dirty(); }
}

/// The installed Linux distributions, from the registry: asking the \\wsl.localhost share would start them.
fn wsl_distros() -> Vec<String> {
    use windows_sys::Win32::System::Registry::*;
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let (mut out, mut k) = (vec![], ptr::null_mut());
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, w(LXSS).as_ptr(), 0, KEY_READ, &mut k) != 0 { return out; }
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 64], 64u32);
            if RegEnumKeyExW(k, i, name.as_mut_ptr(), &mut n, ptr::null(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) != 0 { break; }
            let key = format!(r"HKCU\{LXSS}\{}", String::from_utf16_lossy(&name[..n as usize]));
            out.extend(winrust_common::reg::get_text(&key, "DistributionName").filter(|d| !d.starts_with("docker-desktop")));
        }
        RegCloseKey(k);
    }
    out
}

pub fn nav_init(h: HWND) {
    NAVWND.set(h as isize);
    let home = PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default());
    let head = |lbl: &str| NavItem { title: lbl.into(), path: PathBuf::new(), glyph: "", cap: None };
    let mut v = vec![head(t!("Избранное", "Favorites", ja: "よく使う項目", pt: "Favoritos", zh: "个人收藏")), NavItem { title: t!("Главная", "Home", ja: "ホーム", pt: "Início", zh: "主页").into(), path: home.clone(), glyph: "\u{E80F}", cap: None }];
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos};
    let known = [
        (t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de Trabalho", zh: "桌面"), &FOLDERID_Desktop, "\u{E7F4}"),
        (t!("Загрузки", "Downloads", ja: "ダウンロード", pt: "Downloads", zh: "下载"), &FOLDERID_Downloads, "\u{E896}"),
        (t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档"), &FOLDERID_Documents, "\u{E8A5}"),
        (t!("Изображения", "Pictures", ja: "ピクチャ", pt: "Imagens", zh: "图片"), &FOLDERID_Pictures, "\u{E91B}"),
        (t!("Музыка", "Music", ja: "ミュージック", pt: "Música", zh: "音乐"), &FOLDERID_Music, "\u{E8D6}"),
        (t!("Видео", "Videos", ja: "ビデオ", pt: "Vídeos", zh: "视频"), &FOLDERID_Videos, "\u{E714}"),
    ];
    for (lbl, id, g) in known {
        let Some(p) = crate::sh::known_dir(id).filter(|p| p.is_dir()) else { continue };
        v.push(NavItem { title: lbl.into(), path: p, glyph: g, cap: None });
    }
    if let Some(p) = env::var_os("OneDrive").map(PathBuf::from).filter(|p| p.is_dir()) {
        v.push(NavItem { title: "OneDrive".into(), path: p, glyph: "\u{E753}", cap: None });
    }
    if !crate::pick::on() {
        v.push(NavItem { title: t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站").into(), path: PathBuf::from(crate::BIN), glyph: "\u{E74D}", cap: None });
    }
    for p in pins() {
        if p.is_dir() { v.push(NavItem { title: p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()), path: p, glyph: "\u{E8B7}", cap: None }); }
    }
    v.push(head(t!("Места", "Locations", ja: "場所", pt: "Locais", zh: "位置")));
    unsafe {
        use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 { continue; }
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            // fixed and removable disks only: asking a dead network share for its label would stall the window
            let ty = GetDriveTypeW(w(&root).as_ptr());
            if ty == 4 {
                // a mapped network drive: listed without label and size, they would stall the window while a share is down
                v.push(NavItem { title: tf!("Сетевой диск ({}:)", "Network Drive ({}:)", ja: "ネットワーク ドライブ ({}:)", pt: "Unidade de rede ({}:)", zh: "网络驱动器（{}:）", letter), path: PathBuf::from(root), glyph: "\u{E8CE}", cap: None });
                continue;
            }
            if !matches!(ty, 2 | 3) { continue; }
            let mut label = [0u16; 64];
            let ok = GetVolumeInformationW(w(&root).as_ptr(), label.as_mut_ptr(), 64, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0);
            let name = if ok != 0 { wstr(label.as_ptr()) } else { String::new() };
            let (mut free, mut total) = (0u64, 0u64);
            let cap = (GetDiskFreeSpaceExW(w(&root).as_ptr(), &mut free, &mut total, ptr::null_mut()) != 0 && total > 0).then_some((free, total));
            let base = if name.is_empty() { t!("Локальный диск", "Local Disk", ja: "ローカル ディスク", pt: "Disco local", zh: "本地磁盘") } else { &name };
            v.push(NavItem { title: format!("{base} ({letter}:)"), path: PathBuf::from(root), glyph: "\u{EDA2}", cap });
        }
    }
    for d in wsl_distros() {
        v.push(NavItem { path: PathBuf::from(format!(r"\\wsl.localhost\{d}\")), title: d, glyph: "\u{E756}", cap: None });
    }
    if !crate::sh::portable_devices().is_empty() {
        v.push(NavItem { title: crate::sh::PORTABLE.into(), path: PathBuf::from(crate::sh::PORTABLE), glyph: "\u{E8EA}", cap: None }); // cell phone glyph
    }
    NAV.with_borrow_mut(|n| *n = v);
}

/// The pane's search box: an always open field over Favorites, in the panel's empty top. Enter searches the open folder
/// (the same search as Ctrl+F), Esc empties it and goes back to the folder.
pub fn nav_search_init(nav: HWND) {
    unsafe {
        let e = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, 0, 0, 0, 0, nav, ptr::null_mut(), GetModuleHandleW(ptr::null()), ptr::null());
        SendMessageW(e, WM_SETFONT, font(13, 400, ui_face()) as usize, 1);
        if !wxp::on() && !w12::on() {
            SendMessageW(e, 0x1501 /* EM_SETCUEBANNER */, 1, w(t!("Поиск", "Search", ja: "検索", pt: "Buscar", zh: "搜索")).as_ptr() as isize);
        }
        SetWindowSubclass(e, Some(search_sub), 1, 0);
        NAVSEARCH.set(e as isize);
    }
}

pub fn nav_search() -> HWND { NAVSEARCH.get() as HWND }

/// The search box's frame in the pane (client coordinates of a pane `nw` wide).
fn search_box(nw: i32) -> RECT {
    let (l, r) = (sc(NAV_M) + sc(8), nw - sc(NAV_M) / 2 - sc(8));
    rc(l, sc(15), r, sc(15) + sc(30))
}

/// The search box's surface, a shade off the panel.
fn sbox_bg() -> u32 { mix(panel_bg(), pal().text, if winrust_common::style::style().light() { 0.06 } else { 0.08 }) }

/// Search box subclass: Enter / Esc go to the main window (WM_GO with lp 1), Ctrl+Backspace deletes a word.
unsafe extern "system" fn search_sub(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if matches!(wp, 13 | 27) && matches!(m, WM_KEYDOWN | WM_CHAR) {
        if m == WM_KEYDOWN { PostMessageW(GetAncestor(h, GA_ROOT), WM_GO, wp, 1); }
        return 0; // WM_CHAR swallowed so there is no beep
    }
    if m == WM_CHAR && wp == 0x7F { delete_word(h); return 0; }
    let r = DefSubclassProc(h, m, wp, lp);
    if m == WM_PAINT && w12::on() && GetWindowTextLengthW(h) == 0 && GetFocus() != h {
        let dc = GetDC(h);
        if !dc.is_null() {
            let mut rc_c: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc_c);
            let f = font(14, 400, ui_face()) as HFONT;
            let of = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            text(dc, t!("Поиск", "Search", ja: "検索", pt: "Pesquisar", zh: "搜索"), rc_c, winrust_common::style::rgb(122, 130, 146), DT_LEFT);
            SelectObject(dc, of);
            DeleteObject(f);
            ReleaseDC(h, dc);
        }
    }
    if m == WM_PAINT && wxp::on() && GetWindowTextLengthW(h) == 0 {
        let dc = GetDC(h);
        if !dc.is_null() {
            let mut rc_c = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(h, &mut rc_c);
            rc_c.left += sc(2);
            let f = font(12, 400, ui_face()) as HFONT;
            let of = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            text(dc, t!("Поиск...", "Search anything", ja: "検索...", pt: "Buscar...", zh: "搜索..."), rc_c, winrust_common::style::rgb(220, 238, 255), DT_LEFT);
            SelectObject(dc, of);
            DeleteObject(f);
            ReleaseDC(h, dc);
        }
    }
    r
}

/// The left pane's items: (title, folder, glyph, drive space); an empty folder is a section heading.
pub fn nav_items() -> Vec<(String, PathBuf, &'static str, Option<(u64, u64)>)> {
    NAV.with_borrow(|n| n.iter().map(|it| (it.title.clone(), it.path.clone(), it.glyph, it.cap)).collect())
}

pub fn nav_wnd() -> HWND { NAVWND.get() as HWND }

pub fn nav_path(i: usize) -> Option<PathBuf> {
    NAV.with_borrow(|n| n.get(i).map(|x| x.path.clone()).filter(|p| !p.as_os_str().is_empty()))
}

pub fn nav_dirty() {
    let h = NAVWND.get() as HWND;
    if !h.is_null() { unsafe { InvalidateRect(h, ptr::null(), 0) }; }
}

/// The pane on the left the whole height (hidden when the window is narrow), the toolbar over the rest, the list under
/// it, the path and status bars at the bottom.
pub unsafe fn layout_children(cw: i32, ch: i32) {
    crate::pick::place_bar(cw, ch);
    let ch = (ch - crate::pick::bar_h()).max(0);
    let (chrome, list, n) = ST.with(|c| c.try_borrow().map_or((ptr::null_mut(), ptr::null_mut(), 1), |s| (s.tab, s.list, s.tabs.len())));
    let nav = NAVWND.get() as HWND;
    let on = cw > sc(760);
    NAV_ON.set(on);
    let s = NAVSEARCH.get() as HWND;
    let edit = ST.with(|c| c.try_borrow().map_or(ptr::null_mut(), |s| s.edit));
    if w12::on() {
        let main = GetParent(chrome);
        let nw = if on { sc(w12::NAV_W) } else { 0 };
        let top = sc(w12::CHROME_H);
        let dir = ST.with(|c| c.try_borrow().ok().map(|s| s.dir.clone())).unwrap_or_default();
        let f = w12::frames(cw, ch, nw, w12::home_tiles(&dir).len());
        MoveWindow(chrome, 0, 0, cw, top, 1);
        MoveWindow(nav, 0, top, nw, (ch - top).max(0), 1);
        w12::place_edits(main, &f);
        MoveWindow(list, f.list.left, f.list.top, f.list.right - f.list.left, f.list.bottom - f.list.top, 1);
        fit_columns(list);
        InvalidateRect(chrome, ptr::null(), 0);
        if !main.is_null() { status_dirty(main); }
        return;
    }
    // back from W12: the address box lives in the toolbar again
    if !edit.is_null() && GetParent(edit) != chrome { SetParent(edit, chrome); place_edit(chrome); }
    if wxp::on() {
        let nw = if on { sc(wxp::NAV_W) } else { 0 };
        let rw = if wxp::right_panel_on(cw) { sc(wxp::RIGHT_W) } else { 0 };
        let top = sc(wxp::CHROME_H);
        let crumb = sc(wxp::CRUMB_H);
        let status = if crate::pick::on() { 0 } else { sc(wxp::STATUS_H) };
        MoveWindow(chrome, 0, 0, cw, top, 1);
        MoveWindow(nav, 0, top, nw, (ch - top).max(0), 1);
        if !s.is_null() {
            if GetParent(s) != chrome { SetParent(s, chrome); }
            let sb = wxp::search_rect(cw);
            let eh = sc(18);
            MoveWindow(s, sb.left + sc(28), (sb.top + sb.bottom - eh) / 2, (sb.right - sb.left - sc(36)).max(0), eh, 1);
            ShowWindow(s, SW_SHOW);
        }
        MoveWindow(list, nw, top + crumb, (cw - nw - rw).max(0), (ch - top - crumb - status).max(0), 1);
        fit_columns(list);
        InvalidateRect(chrome, ptr::null(), 0);
        let main = GetParent(chrome);
        if !main.is_null() { status_dirty(main); }
        return;
    }
    let nw = if on { sc(NAV_W) } else { 0 };
    let (top, status) = (chrome_h(n), sc(STATUS_H));
    let h = (ch - top - status).max(0);
    MoveWindow(nav, 0, 0, nw, ch, 1);
    if !s.is_null() {
        if GetParent(s) != nav { SetParent(s, nav); }
        let b = search_box(nw);
        let eh = sc(18);
        MoveWindow(s, b.left + sc(30), (b.top + b.bottom - eh) / 2, (b.right - sc(10) - b.left - sc(30)).max(0), eh, 1);
        ShowWindow(s, if on { SW_SHOW } else { SW_HIDE });
    }
    MoveWindow(chrome, nw, 0, cw - nw, top, 1);
    MoveWindow(list, nw, top, cw - nw, h, 1);
    fit_columns(list);
    InvalidateRect(chrome, ptr::null(), 0);
    let main = GetParent(chrome);
    if !main.is_null() { status_dirty(main); }
}

/// The pane's scroll offset after moving by `by` px: never past the first or the last item.
fn nav_clamp(cur: i32, by: i32, content: i32, view: i32) -> i32 {
    (cur + by).min(content - view).max(0)
}

unsafe fn nav_scroll(hwnd: HWND, by: i32) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    let content = NAV.with_borrow(|n| n.iter().map(nav_h).sum::<i32>()) + sc(16);
    let s = nav_clamp(NAVSCROLL.get(), by, content, cr.bottom);
    if NAVSCROLL.replace(s) != s { InvalidateRect(hwnd, ptr::null(), 0); }
}

/// Item under y (None over headings or empty space).
fn nav_hit(y: i32) -> Option<usize> {
    if w12::on() {
        return NAV.with_borrow(|n| {
            let flags: Vec<(bool, bool)> = n.iter().map(|it| (it.path.as_os_str().is_empty(), it.cap.is_some())).collect();
            w12::nav_hit(y, &flags)
        });
    }
    if wxp::on() {
        return NAV.with_borrow(|n| {
            let flags: Vec<(bool, bool)> = n.iter().map(|it| (it.path.as_os_str().is_empty(), it.cap.is_some())).collect();
            wxp::nav_hit(y, &flags)
        });
    }
    let mut top = sc(TOOL_H) - NAVSCROLL.get();
    NAV.with_borrow(|n| {
        for (i, it) in n.iter().enumerate() {
            let hgt = nav_h(it);
            if y >= top && y < top + hgt { return (!it.path.as_os_str().is_empty()).then_some(i); }
            top += hgt;
        }
        None
    })
}

/// The pane's floating panel: a shade lighter than the window, rounded, with a faint edge.
fn panel_bg() -> u32 { mix(listbg(), pal().text, if winrust_common::style::style().light() { 0.04 } else { 0.09 }) }

unsafe fn paint_nav(hwnd: HWND) {
    nav_scroll(hwnd, 0); // the window grew or a drive left: back inside the list
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    BUSY.set(false);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cr.right.max(1), cr.bottom.max(1)));
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    if wxp::on() || w12::on() {
        let cur = ST.with(|c| c.try_borrow().ok().map(|s| s.dir.to_string_lossy().to_lowercase())).unwrap_or_default();
        NAV.with_borrow(|n| {
            let items: Vec<(String, String, &'static str, Option<(u64, u64)>)> = n
                .iter()
                .map(|it| (it.title.clone(), it.path.to_string_lossy().into_owned(), it.glyph, it.cap))
                .collect();
            if w12::on() { w12::paint_nav(dc, cr, &cur, NAVHOT.get(), &items); } else { wxp::paint_nav(dc, cr, &cur, NAVHOT.get(), &items); }
        });
        BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        if BUSY.get() { SetTimer(hwnd, 4, 16, None); } else { KillTimer(hwnd, 4); }
        EndPaint(hwnd, &ps);
        return;
    }
    let bg = CreateSolidBrush(listbg());
    FillRect(dc, &cr, bg);
    DeleteObject(bg);
    let panel = rc(sc(NAV_M), sc(NAV_M), cr.right - sc(NAV_M) / 2, cr.bottom - sc(NAV_M));
    let pb = panel_bg();
    fill(dc, panel, mix(pb, pal().text, 0.08), sc(22));
    fill(dc, grow(&panel, -1), pb, sc(21));
    let hot = NAVHOT.get();
    let (f_txt, f_head, f_glyph, f_small) = (font(13, 400, ui_face()) as HFONT, font(11, 600, ui_face()) as HFONT, font(15, 400, winrust_common::style::icon_face()) as HFONT, font(10, 400, ui_face()) as HFONT);
    let of = SelectObject(dc, f_txt);
    // the search box on top: a rounded field, its edge turns to the accent while typed in
    let sb = search_box(cr.right);
    let sf = hv(7000, !NAVSEARCH.get().eq(&0) && GetFocus() == NAVSEARCH.get() as HWND);
    fill(dc, sb, mix(mix(pb, pal().text, 0.14), pal().accent, sf), sb.bottom - sb.top);
    fill(dc, grow(&sb, -1), sbox_bg(), sb.bottom - sb.top - 2);
    SelectObject(dc, f_glyph);
    text(dc, "\u{E721}", rc(sb.left + sc(6), sb.top, sb.left + sc(30), sb.bottom), mix(pal().dim, pal().accent, sf), DT_CENTER);
    SelectObject(dc, f_txt);
    // where we are = the deepest item that contains the current folder
    let cur = ST.with(|c| c.try_borrow().ok().map(|s| s.dir.to_string_lossy().to_lowercase())).unwrap_or_default();
    // the panel clips its rows (a long list must not draw over its rounded bottom)
    let clip = CreateRectRgn(panel.left, panel.top, panel.right, panel.bottom - sc(10));
    SelectClipRgn(dc, clip);
    NAV.with_borrow(|n| {
        let here = n.iter().enumerate().filter(|(_, it)| !it.path.as_os_str().is_empty() && cur.starts_with(&it.path.to_string_lossy().to_lowercase())).max_by_key(|(_, it)| it.path.as_os_str().len()).map(|(i, _)| i);
        let mut y = sc(TOOL_H) - NAVSCROLL.get();
        for (i, it) in n.iter().enumerate() {
            if it.path.as_os_str().is_empty() {
                SelectObject(dc, f_head);
                text(dc, &it.title, rc(panel.left + sc(12), y + sc(8), panel.right - sc(8), y + sc(NAV_HEAD)), mix(pal().dim, pb, 0.2), DT_LEFT);
                y += sc(NAV_HEAD);
                continue;
            }
            let hgt = nav_h(it);
            let r = rc(panel.left + sc(6), y, panel.right - sc(6), y + hgt);
            let (th, ta) = (hv(5000 + i as i32, hot == i as i32), hv(6000 + i as i32, here == Some(i)));
            let p = press_t(5000 + i as i32);
            if th.max(ta) > 0.01 || p > 0.0 { fill(dc, r, mix(mix(mix(pb, pal().text, 0.06 * th), mix(pb, pal().text, 0.13), ta), pal().accent, 0.3 * p), sc(10)); }
            let line = rc(r.left, y, r.right, y + sc(NAV_ROW)); // the title line (a drive has its usage bar below it)
            SelectObject(dc, f_glyph);
            text(dc, it.glyph, rc(r.left + sc(4), line.top, r.left + sc(30), line.bottom), pal().accent, DT_CENTER);
            SelectObject(dc, f_txt);
            text(dc, &it.title, rc(r.left + sc(36), line.top, r.right - sc(6), line.bottom), pal().text, DT_LEFT);
            if let Some((free, total)) = it.cap {
                // a thin usage bar: accent, red once the drive is more than 90 % full
                let used = 1.0 - free as f32 / total as f32;
                let bar = rc(r.left + sc(36), y + sc(28), r.right - sc(12), y + sc(31));
                fill(dc, bar, mix(pb, pal().text, 0.12), sc(3));
                let fw = ((bar.right - bar.left) as f32 * used) as i32;
                fill(dc, rc(bar.left, bar.top, bar.left + fw.max(sc(3)), bar.bottom), if used > 0.9 { winrust_common::style::BAD } else { pal().accent }, sc(3));
                SelectObject(dc, f_small);
                let gb = |b: u64| b as f64 / 1_073_741_824.0;
                text(dc, &tf!("Свободно {:.0} ГБ из {:.0} ГБ", "{:.0} GB free of {:.0} GB", pt: "{:.0} GB livres de {:.0} GB", gb(free), gb(total)), rc(bar.left, bar.bottom, r.right - sc(6), y + hgt - sc(1)), pal().dim, DT_LEFT);
            }
            y += hgt;
        }
    });
    SelectClipRgn(dc, ptr::null_mut());
    DeleteObject(clip);
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_txt, f_head, f_glyph, f_small] { DeleteObject(f); }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    if BUSY.get() { SetTimer(hwnd, 4, 16, None); } else { KillTimer(hwnd, 4); }
    EndPaint(hwnd, &ps);
}

pub unsafe extern "system" fn nav_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match m {
        WM_PAINT => paint_nav(h),
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == 4 => { InvalidateRect(h, ptr::null(), 0); }
        WM_NCHITTEST => {
            if wxp::on() || w12::on() { return HTCLIENT as LRESULT; }
            // the top of the pane, beside the toolbar, moves the window like it
            let mut pt = POINT { x, y };
            ScreenToClient(h, &mut pt);
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(h, &mut cr);
            if pt.y < sc(TOOL_H) && !inside(&search_box(cr.right), pt.x, pt.y) { return HTTRANSPARENT as LRESULT; }
            return HTCLIENT as LRESULT;
        }
        WM_COMMAND if (wp >> 16) == 0x0100 || (wp >> 16) == 0x0200 => { InvalidateRect(h, ptr::null(), 0); } // the search box got / lost focus
        WM_CTLCOLOREDIT => {
            let (dc, c) = (wp as HDC, sbox_bg());
            SetTextColor(dc, pal().text);
            SetBkColor(dc, c);
            let (old_c, old_b) = SBRUSH.get();
            if old_c != c || old_b == 0 {
                if old_b != 0 { DeleteObject(old_b as _); }
                SBRUSH.set((c, CreateSolidBrush(c) as isize));
            }
            return SBRUSH.get().1;
        }
        WM_MOUSEMOVE => {
            let k = nav_hit(y).map_or(-1, |i| i as i32);
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            if NAVHOT.replace(k) != k { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_MOUSELEAVE => { NAVHOT.set(-1); InvalidateRect(h, ptr::null(), 0); }
        // one wheel notch (120) = two rows
        WM_MOUSEWHEEL => nav_scroll(h, -i32::from((wp >> 16) as u16 as i16) * sc(NAV_ROW * 2) / 120),
        WM_LBUTTONDOWN => {
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(h, &mut cr);
            if !wxp::on() && !w12::on() && inside(&search_box(cr.right), x, y) { SetFocus(NAVSEARCH.get() as HWND); return 0; } // its frame and glyph too
            if let Some(i) = nav_hit(y) {
                PRESS.set((5000 + i as i32, now()));
                InvalidateRect(h, ptr::null(), 0);
                PostMessageW(GetParent(h), WM_UI, 20, i as isize);
            }
        }
        WM_RBUTTONUP => {
            // right click on a pinned folder: unpin it; otherwise shell context menu (Eject etc.)
            if let Some(p) = nav_hit(y).and_then(nav_path).filter(|p| pins().contains(p)) {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, w(t!("Открепить от быстрого доступа", "Unpin from Quick access", ja: "クイック アクセスからピン留めを解除", pt: "Desafixar do Acesso rápido", zh: "从快速访问取消固定")).as_ptr());
                let mut pt: POINT = std::mem::zeroed();
                GetCursorPos(&mut pt);
                let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, ptr::null());
                DestroyMenu(menu);
                if id == 1 { toggle_pin(&p); }
            } else if let Some(i) = nav_hit(y) {
                PostMessageW(GetParent(h), WM_UI, 22, i as isize);
            }
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

#[cfg(test)]
mod nav_tests {
    #[test]
    fn pane_scroll_stays_inside_the_list() {
        use super::nav_clamp;
        assert_eq!(nav_clamp(0, -50, 900, 400), 0);
        assert_eq!(nav_clamp(0, 50, 900, 400), 50);
        assert_eq!(nav_clamp(480, 50, 900, 400), 500);
        assert_eq!(nav_clamp(500, 0, 300, 400), 0); // everything fits
    }
}
