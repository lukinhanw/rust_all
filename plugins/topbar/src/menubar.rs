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
    blur_behind(h, true, false);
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

/// (app name, window title) of the window in front; the desktop when there is none.
unsafe fn front() -> (String, String) {
    let w = GetForegroundWindow();
    let mut cls = [0u16; 64];
    let n = if w.is_null() { 0 } else { GetClassNameW(w, cls.as_mut_ptr(), 64).max(0) as usize };
    let class = String::from_utf16_lossy(&cls[..n]);
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    let desk = t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de Trabalho", zh: "桌面").to_string();
    if w.is_null() || pid == std::process::id() || matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") || (class == "RustExplorer" && GetWindowTextLengthW(w) == 0) {
        return (desk, String::new());
    }
    let mut b = [0u16; 256];
    let tl = GetWindowTextW(w, b.as_mut_ptr(), 256).max(0) as usize;
    let title = String::from_utf16_lossy(&b[..tl]);
    let exe = exe_of(w);
    if is_host(&exe) {
        return (title, String::new()); // a Store app inside ApplicationFrameHost: its title is its name
    }
    let name = product_name(&exe);
    let title = if title == name { String::new() } else { title };
    (name, title)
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

    // left: the gear (the Style menu), then the app in front in bold and its window title
    let gr = RECT { left: sc(GEAR_X.0), top, right: sc(GEAR_X.0 + GEAR_X.1), bottom: bot };
    glow(dc, GEAR, hot == GEAR, gr, bg, pal().hover, sc(8));
    SelectObject(dc, f_glyph);
    text(dc, "\u{E713}", gr, if hot == GEAR { pal().text } else { mix(pal().dim, pal().text, 0.6) }, DT_CENTER);
    let (name, title) = front();
    let x = gr.right + sc(10);
    let room = l.x0 - sc(24);
    SelectObject(dc, f_bold);
    let mut nr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    DrawTextW(dc, wide(&name).as_ptr(), -1, &mut nr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    let nr = RECT { left: x, top, right: (x + nr.right).min(room), bottom: bot };
    text(dc, &name, nr, pal().text, DT_LEFT);
    if !title.is_empty() && nr.right + sc(18) < room {
        SelectObject(dc, f_txt);
        text(dc, &title, RECT { left: nr.right + sc(18), top, right: room, bottom: bot }, mix(pal().dim, pal().text, 0.3), DT_LEFT);
    }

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
    glass_alpha(std::slice::from_raw_parts_mut(bits as *mut u8, n), &plain, (140 * i18n::style::bar_opacity() as u32 / 100) as u8);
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
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == 4 => {
            InvalidateRect(hwnd, null(), 0);
        }
        WM_TIMER if wp == 2 => {
            KillTimer(hwnd, 2);
            let h = HOT.get();
            if h != NONE && !fly::any_open() {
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
            if h == NONE && msg == WM_RBUTTONDOWN {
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
