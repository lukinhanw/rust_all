//! The menu bar at the top of the screen in the dock style, like macOS's: the app in front (its name and window title) on
//! the left, and everything that is not an app on the right (search, Task View, tray icons, language, network, volume,
//! battery, restart / shut down, the clock). The dock at the bottom keeps only Start and the apps. Same frosted glass as
//! the dock; its buttons are the bar's own keys (click(), tip_text(), the flyouts), which open below it.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

thread_local! {
    static MB: Cell<HWND> = const { Cell::new(null_mut()) };
    static SIG: Cell<u64> = const { Cell::new(0) };
    // the last bar the pointer or a click was on: popups (flyouts, tips, menus) open next to it
    static TOP_SRC: Cell<bool> = const { Cell::new(false) };
    static NAMES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new()); // exe -> its product name
    // the menu titles as last drawn: (left, right, what it opens), and the window and app name they belong to
    static TITLES: RefCell<(Vec<(i32, i32, appmenu::Title)>, HWND, String)> = const { RefCell::new((Vec::new(), null_mut(), String::new())) };
}

/// Hover / click keys of the menu titles: MENU0 - index.
const MENU0: i32 = -2000;
fn is_title(h: i32) -> bool {
    (MENU0 - 99..=MENU0).contains(&h)
}

/// Height of the menu bar.
pub fn height() -> i32 {
    sc(32)
}

/// The menu bar is shown (dock style) and the popup being opened belongs to it.
pub fn from_top() -> bool {
    dock() && TOP_SRC.get()
}

pub fn set_from_top(on: bool) {
    TOP_SRC.set(on);
}

/// The keys that live on the menu bar in the dock style.
pub fn owns(h: i32) -> bool {
    matches!(h, GEAR | SEARCH | TASKVIEW | CLOCK | SHOWDESK | POW_R | POW_S | LANG | WIFI_I | VOL_I | BAT_I) || (TAPP..TAPP + 100).contains(&h)
}

/// The bar's layout for the menu bar's width: the tray and system group at the right end, search and Task View before them.
pub fn layout_top(w: i32) -> Layout {
    let l = full_layout(w, 150);
    let (bw, gap) = (sc(30), sc(2));
    Layout { x0: l.apps.0 - sc(12) - 2 * bw - gap, bw, gap, ..l }
}

unsafe fn width() -> i32 {
    GetSystemMetrics(SM_CXSCREEN)
}

/// Screen x of the middle of one of its buttons (for tips and menus).
pub unsafe fn cx(h: i32) -> i32 {
    tip_x(&layout_top(width()), h)
}

pub unsafe fn create(hi: HINSTANCE) {
    let class = wide("topbar_menubar");
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, 0, 0, width(), height(), null_mut(), null_mut(), hi, null());
    MB.set(h);
}

/// Shown in the dock style only, along the top edge.
pub unsafe fn place() {
    let h = MB.get();
    if h.is_null() {
        return;
    }
    if dock() {
        SetWindowPos(h, HWND_TOPMOST, 0, follow_y(), width(), height(), SWP_NOACTIVATE | if FULLSCREEN.load(Relaxed) { 0 } else { SWP_SHOWWINDOW });
        InvalidateRect(h, null(), 0);
    } else {
        ShowWindow(h, SW_HIDE);
    }
}

fn follow_y() -> i32 {
    -((1.0 - ease(BAR_P.get())) * height() as f32) as i32
}

/// Moves with the dock's show / hide animation (a fullscreen game hides both).
pub unsafe fn follow(p: f32) {
    let h = MB.get();
    if h.is_null() || !dock() {
        return;
    }
    if p > 0.0 && IsWindowVisible(h) == 0 {
        ShowWindow(h, SW_SHOWNOACTIVATE);
    }
    SetWindowPos(h, HWND_TOPMOST, 0, follow_y(), 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    if p == 0.0 {
        ShowWindow(h, SW_HIDE);
    }
}

/// Repaint (the app in front changed, or its title).
pub unsafe fn dirty() {
    let h = MB.get();
    if !h.is_null() && dock() {
        InvalidateRect(h, null(), 0);
    }
}

/// Repaint when something it shows (clock, volume, network, tray icons...) changed; `sig` is the bar's view_sig().
pub unsafe fn dirty_if(sig: u64) {
    if SIG.replace(sig) != sig {
        dirty();
    }
}

/// The app's name from its file's version resource ("Google Chrome", "Visual Studio Code"), else the file name.
unsafe fn product_name(exe: &str) -> String {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    if let Some(n) = NAMES.with_borrow(|m| m.get(exe).cloned()) {
        return n;
    }
    let stem = std::path::Path::new(exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut name = String::new();
    let we = wide(exe);
    let size = GetFileVersionInfoSizeW(we.as_ptr(), null_mut());
    if size > 0 {
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(we.as_ptr(), 0, size, buf.as_mut_ptr() as _) != 0 {
            let (mut p, mut n) = (null_mut(), 0u32);
            let mut langs = vec![(0x0409u16, 0x04B0u16)];
            if VerQueryValueW(buf.as_ptr() as _, wide("\\VarFileInfo\\Translation").as_ptr(), &mut p, &mut n) != 0 && n >= 4 {
                langs.insert(0, (*(p as *const u16), *(p as *const u16).add(1)));
            }
            'find: for (l, cp) in langs {
                for key in ["FileDescription", "ProductName"] {
                    let q = wide(&format!("\\StringFileInfo\\{l:04x}{cp:04x}\\{key}"));
                    if VerQueryValueW(buf.as_ptr() as _, q.as_ptr(), &mut p, &mut n) != 0 && n > 1 {
                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize - 1)).trim().to_string();
                        if !s.is_empty() {
                            name = s;
                            break 'find;
                        }
                    }
                }
            }
        }
    }
    if name.is_empty() {
        let mut c = stem.chars();
        name = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    }
    NAMES.with_borrow_mut(|m| m.insert(exe.to_string(), name.clone()));
    name
}

/// (app name, window title, the window) of the window in front; the desktop (and a null window) when there is none.
unsafe fn front() -> (String, String, HWND) {
    // our own popup (an open menu) holds the foreground: the app stays the last one in front, not the desktop
    let w = app_window();
    let mut cls = [0u16; 64];
    let n = if w.is_null() { 0 } else { GetClassNameW(w, cls.as_mut_ptr(), 64).max(0) as usize };
    let class = String::from_utf16_lossy(&cls[..n]);
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    let desk = t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de Trabalho", zh: "桌面").to_string();
    if w.is_null() || pid == std::process::id() || matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") || (class == "RustExplorer" && GetWindowTextLengthW(w) == 0) {
        return (desk, String::new(), null_mut());
    }
    let mut b = [0u16; 256];
    let tl = GetWindowTextW(w, b.as_mut_ptr(), 256).max(0) as usize;
    let title = String::from_utf16_lossy(&b[..tl]);
    let exe = exe_of(w);
    if is_host(&exe) {
        return (title, String::new(), w); // a Store app inside ApplicationFrameHost: its title is its name
    }
    let name = product_name(&exe);
    let title = if title == name { String::new() } else { title };
    (name, title, w)
}

/// One-line clock for the menu bar: "seg 30 nov  13:38".
unsafe fn clock_line() -> String {
    let mut t: SYSTEMTIME = zeroed();
    GetLocalTime(&mut t);
    let mut b = [0u16; 40];
    let n = GetDateFormatW(0x0400, 0, &t, wide("ddd d MMM").as_ptr(), b.as_mut_ptr(), 40).max(1) as usize - 1;
    format!("{}   {}", String::from_utf16_lossy(&b[..n]).replace('.', ""), clock_texts().0)
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    let (w, h) = (cr.right, cr.bottom);
    if w <= 0 || h <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }
    BUSY.set(false);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() };
    let mut bits = null_mut();
    let bmp = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let dc = CreateCompatibleDC(wdc);
    let old = SelectObject(dc, bmp);
    // over a light wallpaper: light, thin glass and dark text (a dark glass had to get nearly solid to keep white text
    // readable there); over a dark one the style's own colours
    let wall = wall_strip(false, height());
    let light = wall.is_some_and(|s| prefers_dark_text(s.avg));
    PAL_OVER.set(if light { Some(light_pal(winrust_common::style::pal().accent)) } else { None });
    let bg = pal().bg;
    fill(dc, cr, bg, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let fonts = bar_fonts();
    let [f_txt, _, f_glyph, f_bold] = fonts;
    let of = SelectObject(dc, f_txt);
    let l = layout_top(w);
    let hot = HOT.get();
    let (top, bot) = (sc(3), h - sc(3));
    let mid = (top + bot) / 2;

    // left: the gear (the Style menu), the window sizes icon, then the app in front in bold and its menus
    let gr = RECT { left: sc(GEAR_X.0), top, right: sc(GEAR_X.0 + GEAR_X.1), bottom: bot };
    glow(dc, GEAR, hot == GEAR, gr, bg, pal().hover, sc(8));
    SelectObject(dc, f_glyph);
    text(dc, "\u{E713}", gr, if hot == GEAR { pal().text } else { mix(pal().dim, pal().text, 0.6) }, DT_CENTER);
    // then the app's menus, like macOS: its name in bold (its own menu), its real menus, Window
    let (name, title, fw) = front();
    let mut x = gr.right + sc(4);
    let room = l.x0 - sc(24);
    let mut list = appmenu::titles(fw, hwnd);
    if list.is_empty() {
        list.push((String::new(), appmenu::Title::App)); // the desktop: its name only
    }
    let mut drawn = vec![];
    // the window sizes menu: an icon right after the gear, not a title among the app's menus
    if let Some((_, t)) = list.iter().position(|(_, t)| matches!(t, appmenu::Title::Size)).map(|i| list.remove(i)) {
        let sr = RECT { left: gr.right, top, right: gr.right + sc(GEAR_X.1), bottom: bot };
        glow(dc, MENU0, hot == MENU0, sr, bg, pal().hover, sc(8));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E740}", sr, if hot == MENU0 { pal().text } else { mix(pal().dim, pal().text, 0.6) }, DT_CENTER);
        drawn.push((sr.left, sr.right, t));
        x = sr.right + sc(4);
    }
    for (i, (label, t)) in list.into_iter().enumerate() {
        let label = if i == 0 { name.clone() } else { label };
        SelectObject(dc, if i == 0 { f_bold } else { f_txt });
        let mut m = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        DrawTextW(dc, wide(&label).as_ptr(), -1, &mut m, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        let r = RECT { left: x, top, right: (x + m.right + sc(20)).min(room), bottom: bot };
        if r.right - r.left < sc(30) {
            break; // no room left (a long app name or many menus)
        }
        let key = MENU0 - drawn.len() as i32;
        if !fw.is_null() {
            glow(dc, key, hot == key, r, bg, pal().hover, sc(8));
        }
        text(dc, &label, RECT { left: r.left + sc(10), right: r.right - sc(6), ..r }, pal().text, DT_LEFT);
        drawn.push((r.left, r.right, t));
        x = r.right;
    }
    TITLES.set((if fw.is_null() { vec![] } else { drawn }, fw, name));
    let _ = title; // the window title (the open file's name) is not shown: the app's name and its menus are enough

    // right: search and Task View, then the tray and system group, the power buttons and the clock (the bar's own drawing)
    SelectObject(dc, f_glyph);
    for (k, g, i) in [(SEARCH, "\u{E721}", 0), (TASKVIEW, "\u{E7C4}", 1)] {
        let r = RECT { left: l.x0 + i * (l.bw + l.gap), top, right: l.x0 + i * (l.bw + l.gap) + l.bw, bottom: bot };
        glow(dc, k, hot == k, r, bg, pal().hover, sc(8));
        text(dc, g, r, if hot == k { pal().text } else { mix(pal().dim, pal().text, 0.6) }, DT_CENTER);
    }
    paint_right(dc, &l, top, bot, mid, fonts, hot, Some(clock_line()));

    GdiFlush();
    let n = (w * h * 4) as usize;
    let plain: Vec<u8> = [(bg >> 16 & 255) as u8, (bg >> 8 & 255) as u8, (bg & 255) as u8, 0].repeat((w * h) as usize);
    let base = if light { GLASS_MENU_LIGHT } else { GLASS_MENU };
    let glass = (base * i18n::style::bar_opacity() as u32 / 100) as u8;
    // the text must read over the part of the wallpaper least like the glass: its darkest column under dark text
    let behind = wall.map(|s| if light { s.dark } else { s.light });
    glass_alpha(std::slice::from_raw_parts_mut(bits as *mut u8, n), &plain, glass_for(bg, pal().text, glass, behind));
    PAL_OVER.set(None);
    let (size, src) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, null_mut(), null(), &size, dc, &src, 0, &blend, ULW_ALPHA);
    SelectObject(dc, of);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    if BUSY.get() {
        SetTimer(hwnd, 4, 16, None);
    } else {
        KillTimer(hwnd, 4);
    }
    EndPaint(hwnd, &ps);
}

unsafe fn hit(x: i32) -> i32 {
    let l = layout_top(width());
    if x < sc(GEAR_X.0 + GEAR_X.1) {
        return GEAR;
    }
    if let Some(i) = TITLES.with_borrow(|t| t.0.iter().position(|&(a, b, _)| x >= a && x < b)) {
        return MENU0 - i as i32;
    }
    if x >= l.apps.0 {
        return hit_right(&l, x);
    }
    let i = (x - l.x0) / (l.bw + l.gap);
    if x < l.x0 || (x - l.x0) % (l.bw + l.gap) >= l.bw || i > 1 { NONE } else if i == 0 { SEARCH } else { TASKVIEW }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    let bar = BAR.load(Relaxed) as HWND;
    match msg {
        WM_PAINT => paint(hwnd),
        appmenu::WM_UIA_MENUS => {
            appmenu::got_uia(wp, lp);
            InvalidateRect(hwnd, null(), 0);
        }
        appmenu::WM_UIA_ITEMS => appmenu::got_items(lp),
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == 4 => {
            InvalidateRect(hwnd, null(), 0);
        }
        WM_TIMER if wp == 2 => {
            KillTimer(hwnd, 2);
            let h = HOT.get();
            if h != NONE && !is_title(h) && !fly::any_open() {
                TOP_SRC.set(true);
                show_tip(tip_text(h), cx(h));
            }
        }
        WM_MOUSEMOVE => {
            TOP_SRC.set(true);
            let h = hit(x);
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            if HOT.replace(h) != h {
                hide_tip(bar);
                KillTimer(hwnd, 2);
                if h != NONE {
                    SetTimer(hwnd, 2, 450, None);
                }
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            KillTimer(hwnd, 2);
            hide_tip(bar);
            HOT.set(NONE);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSEWHEEL => {
            TOP_SRC.set(true);
            add_volume(if (wp >> 16) as i16 > 0 { 2 } else { -2 });
            press(VOL_I);
            if !fly::any_open() {
                show_tip(vol_tip(), cx(VOL_I));
                SetTimer(bar, 6, 1200, None);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            TOP_SRC.set(true);
            let h = hit(x);
            KillTimer(hwnd, 2);
            hide_tip(bar);
            if h != NONE {
                press(h);
            }
            if is_title(h) && msg == WM_LBUTTONDOWN {
                let (t, w, name) = TITLES.with_borrow(|t| (t.0.get((MENU0 - h) as usize).map(|e| (e.0, e.2.clone())), t.1, t.2.clone()));
                if let Some((left, t)) = t {
                    appmenu::open(t, w, &name, left);
                }
            } else if h == NONE && msg == WM_RBUTTONDOWN {
                fly::context_menu(x);
            } else {
                click(h, msg == WM_LBUTTONDOWN, msg == WM_MBUTTONDOWN);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

// ---------- glass that stays readable ----------

/// sRGB channel (0..1) to linear light, for relative luminance.
fn lin(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Relative luminance of an sRGB colour (channels 0..1).
pub(crate) fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// COLORREF to sRGB channels 0..1.
fn rgbf(c: u32) -> [f32; 3] {
    [(c & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c >> 16 & 255) as f32 / 255.0]
}

/// WCAG contrast ratio of two luminances (1 to 21).
fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The glass alpha (0..255) for the menu bar: the style's own (`base`) where the wallpaper behind is dark enough, more
/// opaque where it is not, until the text reaches a 5.5:1 contrast (WCAG's 4.5 with some room, the picture is not flat)
/// with the lightest part that shows through (macOS darkens / lightens its menu bar the same way). The faint glass over a
/// light wallpaper left white text barely readable.
fn glass_for(bg: u32, text: u32, base: u8, wall: Option<[f32; 3]>) -> u8 {
    let Some(wall) = wall else { return base };
    let (bg, lt) = (rgbf(bg), luminance(rgbf(text)));
    let mut a = base as f32 / 255.0;
    while a < 0.9 {
        let mixed = [0, 1, 2].map(|i| a * bg[i] + (1.0 - a) * wall[i]);
        if contrast(luminance(mixed), lt) >= 5.5 {
            break;
        }
        a += 0.02;
    }
    (a.min(0.9) * 255.0).round().max(base as f32) as u8
}

/// Does dark text read better than light text over `wall` (sRGB 0..1)? It does from a mid grey up: macOS turns its menu
/// bar text dark over a light wallpaper at about that point.
fn prefers_dark_text(wall: [f32; 3]) -> bool {
    let (w, dark, white) = (luminance(wall), luminance(rgbf(LIGHT_TEXT)), luminance([0.96, 0.96, 0.97]));
    contrast(w, dark) > contrast(w, white)
}

const LIGHT_TEXT: u32 = rgb(28, 28, 32);

/// The menu bar's colours on its light glass, with the style's accent: one leaked copy per accent (a theme change).
fn light_pal(accent: u32) -> &'static Pal {
    thread_local! {
        static CACHE: Cell<Option<&'static Pal>> = const { Cell::new(None) };
    }
    if let Some(p) = CACHE.get().filter(|p| p.accent == accent) {
        return p;
    }
    let p: &'static Pal = Box::leak(Box::new(Pal {
        bg: rgb(246, 246, 249),
        line: rgb(205, 205, 214),
        hover: rgb(222, 222, 230),
        active: rgb(212, 212, 222),
        accent,
        text: LIGHT_TEXT,
        dim: rgb(92, 92, 102),
    }));
    CACHE.set(Some(p));
    p
}

thread_local! {
    // per strip (0 the top, under the menu bar; 1 the bottom, behind the dock): (last check, wallpaper file time, colours)
    static WALL: RefCell<[(Option<std::time::Instant>, Option<std::time::SystemTime>, Option<Strip>); 2]> = const { RefCell::new([(None, None, None); 2]) };
}

/// The colours (sRGB 0..1) of a strip of the wallpaper: its average, its lightest and its darkest column.
#[derive(Clone, Copy)]
pub(crate) struct Strip {
    pub avg: [f32; 3],
    pub light: [f32; 3],
    pub dark: [f32; 3],
}

/// A strip `px` high of what the desktop shows on the primary monitor ("fill" of %LOCALAPPDATA%\rs-shell\wallpaper.bmp):
/// the top one (under the menu bar) or the `bottom` one (behind the dock). Measured again when the file changes (looked
/// at every few seconds at most); None without a wallpaper file.
pub(crate) unsafe fn wall_strip(bottom: bool, px: i32) -> Option<Strip> {
    let k = bottom as usize;
    let (at, seen, col) = WALL.with_borrow(|w| w[k]);
    if at.is_some_and(|t| t.elapsed().as_secs() < 3) {
        return col;
    }
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"rs-shell\wallpaper.bmp");
    let time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let col = if time.is_some() && time == seen && at.is_some() { col } else { time.and_then(|_| measure(&path, bottom, px)) };
    WALL.with_borrow_mut(|w| w[k] = (Some(std::time::Instant::now()), time, col));
    col
}

unsafe fn measure(path: &std::path::Path, bottom: bool, px_high: i32) -> Option<Strip> {
    let src = LoadImageW(null_mut(), wide(&path.to_string_lossy()).as_ptr(), IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE | LR_CREATEDIBSECTION) as HBITMAP;
    if src.is_null() {
        return None;
    }
    let mut bm: BITMAP = zeroed();
    GetObjectW(src, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
    let (bw, bh, mw, mh) = (bm.bmWidth, bm.bmHeight, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let mut out = None;
    if bw > 0 && bh > 0 && mw > 0 && mh > 0 {
        // the part "fill" shows on the monitor (centred, cropped to its aspect), and its strip at the top or bottom
        let (sw, sh) = if bw as i64 * mh as i64 > bh as i64 * mw as i64 { (bh * mw / mh, bh) } else { (bw, bw * mh / mw) };
        let (sx, sy) = ((bw - sw) / 2, (bh - sh) / 2);
        let strip = (sh * px_high / mh).max(1);
        let sy = if bottom { sy + sh - strip } else { sy };
        let (dw, dh) = (64, 4);
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: dw, biHeight: -dh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() };
        let mut bits = null_mut();
        let dst = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !dst.is_null() && !bits.is_null() {
            let (sdc, ddc) = (CreateCompatibleDC(null_mut()), CreateCompatibleDC(null_mut()));
            let (o1, o2) = (SelectObject(sdc, src), SelectObject(ddc, dst));
            SetStretchBltMode(ddc, HALFTONE);
            StretchBlt(ddc, 0, 0, dw, dh, sdc, sx, sy, sw, strip, SRCCOPY);
            GdiFlush();
            // per column (the strip's height averaged); the brightest one: text over the lightest part must read too
            let px = std::slice::from_raw_parts(bits as *const u8, (dw * dh * 4) as usize);
            let col = |x: usize| {
                let mut s = [0f32; 3];
                for y in 0..dh as usize {
                    let p = &px[(y * dw as usize + x) * 4..][..4];
                    s[0] += p[2] as f32;
                    s[1] += p[1] as f32;
                    s[2] += p[0] as f32;
                }
                s.map(|v| v / (dh as f32 * 255.0))
            };
            let cols: Vec<[f32; 3]> = (0..dw as usize).map(col).collect();
            let avg = [0, 1, 2].map(|i| cols.iter().map(|c| c[i]).sum::<f32>() / cols.len() as f32);
            let light = cols.iter().copied().max_by(|a, b| luminance(*a).total_cmp(&luminance(*b))).unwrap_or(avg);
            let dark = cols.iter().copied().min_by(|a, b| luminance(*a).total_cmp(&luminance(*b))).unwrap_or(avg);
            out = Some(Strip { avg, light, dark });
            SelectObject(sdc, o1);
            SelectObject(ddc, o2);
            DeleteDC(sdc);
            DeleteDC(ddc);
        }
        if !dst.is_null() {
            DeleteObject(dst);
        }
    }
    DeleteObject(src);
    out
}

#[cfg(test)]
mod glass_tests {
    use super::glass_for;
    use winrust_common::style::rgb;

    #[test]
    fn dark_glass_thickens_over_a_light_wallpaper_only() {
        let (bg, text) = (rgb(17, 18, 25), rgb(240, 241, 246)); // the dock style
        assert_eq!(glass_for(bg, text, 80, None), 80);
        assert_eq!(glass_for(bg, text, 80, Some([0.05, 0.05, 0.08])), 80); // dark wallpaper: as designed
        let light = glass_for(bg, text, 80, Some([0.70, 0.82, 0.92])); // the light blue sky behind it on this PC
        assert!(light > 120, "{light}");
        assert!(light <= 230);
    }

    #[test]
    fn dark_text_over_a_light_wallpaper_and_its_glass_stays_thin() {
        use super::{LIGHT_TEXT, prefers_dark_text};
        assert!(prefers_dark_text([0.70, 0.80, 0.91])); // the light blue under the menu bar on this PC
        assert!(!prefers_dark_text([0.10, 0.12, 0.18])); // a dark wallpaper keeps the light text
        // the darkest part of that light wallpaper: a thin light glass is enough for the dark text
        let a = glass_for(rgb(246, 246, 249), LIGHT_TEXT, 64, Some([0.42, 0.48, 0.58]));
        assert!(a < 140, "{a}");
    }
}
