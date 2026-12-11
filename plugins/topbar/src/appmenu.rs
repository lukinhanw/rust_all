//! The menus of the app in front, on the menu bar: like macOS, always the app's own menu (hide, quit) and a Window menu
//! (minimize, zoom, halves, its windows), and between them the app's real menus when it has any we can reach:
//! a classic Win32 menu bar (GetMenu: shown here, its commands sent back as WM_COMMAND) or one exposed through UI
//! Automation (the new Notepad: read on a worker thread, shown here too, see uia_menu). Most Chromium / Electron
//! apps (VS Code, browsers, Discord) draw their menus themselves and expose none: they get the two fixed menus only.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

/// What a title on the menu bar opens.
#[derive(Clone)]
pub enum Title {
    App,              // the app's own menu (its name, in bold)
    Win32(HMENU, i32), // a classic menu bar's top-level item (the bar, its index)
    Uia(usize),       // the n-th item of the app's UI Automation menu bar
    Window,           // the Window menu
    Size,             // the window sizes menu
}

/// The sizes the Size menu offers (logical px, scaled like the rest of the screen), centred in the work area.
const SIZES: [(i32, i32); 8] = [(800, 600), (1024, 768), (1280, 720), (1280, 800), (1440, 900), (1600, 900), (1600, 1000), (1920, 1080)];

thread_local! {
    static UIA: RefCell<HashMap<isize, (u64, Vec<String>)>> = RefCell::new(HashMap::new()); // window -> (when read, menu names)
    static ASKED: Cell<(isize, u64)> = const { Cell::new((0, 0)) }; // the last window a read was started for, and when
    static HINTS: RefCell<HashMap<String, &'static str>> = RefCell::new(HashMap::new()); // accelerator texts for MItem::hint
}

pub const WM_UIA_MENUS: u32 = WM_APP + 60; // worker -> menu bar: wp = window, lp = Box<Vec<String>>
pub const WM_UIA_ITEMS: u32 = WM_APP + 61; // worker -> menu bar: lp = Box<UiaMenu>, the items of one of the app's menus

static MB: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0); // the menu bar window

/// The items of one of an app's UI Automation menus, read on a worker thread, to show under the menu bar.
pub struct UiaMenu {
    w: isize,
    path: Vec<usize>, // which menu: the menu bar item, then the submenu items leading to it
    cx: i32,
    items: Vec<uia::Item>,
}

/// The titles to show for window `w` (null: the desktop, nothing to show): the app's menu, its real menus, Window.
pub unsafe fn titles(w: HWND, mb: HWND) -> Vec<(String, Title)> {
    MB.store(mb as isize, Relaxed);
    if w.is_null() {
        return vec![];
    }
    let mut v = vec![(String::new(), Title::App)]; // the app's name is filled in by the caller
    let m = GetMenu(w);
    let n = if m.is_null() || IsMenu(m) == 0 { 0 } else { GetMenuItemCount(m) };
    if n > 0 {
        for i in 0..n {
            let s = menu_text(m, i as u32);
            if !s.0.is_empty() {
                v.push((s.0, Title::Win32(m, i)));
            }
        }
    } else {
        ask_uia(w, mb);
        let names = UIA.with_borrow(|c| c.get(&(w as isize)).map(|e| e.1.clone()).unwrap_or_default());
        v.extend(names.into_iter().enumerate().map(|(i, s)| (s, Title::Uia(i))));
    }
    v.push((t!("Окно", "Window", ja: "ウィンドウ", pt: "Janela", zh: "窗口").to_string(), Title::Window));
    if GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME != 0 {
        v.push((t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小").to_string(), Title::Size)); // resizable windows only
    }
    v
}

/// The Size menu: a few ready sizes, the window centred in its monitor's work area at the one picked (the current one
/// ticked).
unsafe fn size_menu(w: HWND, cx: i32) {
    open_size_menu(w, cx, false);
}

/// Opens the window size presets menu for `w`, centered at screen x `cx`.
pub(crate) unsafe fn open_size_menu(w: HWND, cx: i32, with_head: bool) {
    let f = crate::frame(w);
    let (fw, fh) = (f.right - f.left, f.bottom - f.top);
    let zoomed = IsZoomed(w) != 0 || roundmax::zoomed(w);
    let roomy = |&(sw, sh): &(i32, i32)| (sc(sw), sc(sh));
    let mut items: Vec<fly::MItem> = SIZES
        .iter()
        .map(|s| {
            let (pw, ph) = roomy(s);
            fly::MItem::new(format!("{} × {}", s.0, s.1)).on(!zoomed && (pw - fw).abs() <= 2 && (ph - fh).abs() <= 2)
        })
        .collect();
    let n_sizes = SIZES.len();
    items.push(fly::MItem::new(t!("По центру (80%)", "Center (80%)", ja: "中央 (80%)", pt: "Centralizar (80%)", zh: "居中 (80%)")).sep());
    items.push(fly::MItem::new(t!("Слева на половине экрана", "Left half of the screen", ja: "画面の左半分", pt: "Metade esquerda da tela", zh: "屏幕左半部分")));
    items.push(fly::MItem::new(t!("Справа на половине экрана", "Right half of the screen", ja: "画面の右半分", pt: "Metade direita da tela", zh: "屏幕右半部分")));
    items.push(fly::MItem::new(if zoomed { t!("Восстановить", "Restore", ja: "元に戻す", pt: "Restaurar", zh: "还原") } else { t!("Развернуть", "Maximize", ja: "最大化", pt: "Maximizar", zh: "最大化") }));

    let head = with_head.then(|| {
        let mut b = [0u16; 128];
        let n = GetWindowTextW(w, b.as_mut_ptr(), 128).max(0) as usize;
        let title = String::from_utf16_lossy(&b[..n]);
        (icon_of(w), "", t!("Размер окна", "Window size", ja: "ウィンドウ サイズ", pt: "Tamanho da janela", zh: "窗口大小").to_string(), title)
    });
    fly::menu(cx, head, items, move |i| unsafe {
        if let Some(s) = SIZES.get(i) {
            let (pw, ph) = roomy(s);
            resize_centred(w, pw, ph);
        } else {
            match i - n_sizes {
                0 => {
                    let mut mi: MONITORINFO = zeroed();
                    mi.cbSize = size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                        let a = mi.rcWork;
                        resize_centred(w, (a.right - a.left) * 80 / 100, (a.bottom - a.top) * 85 / 100);
                    }
                }
                1 => half(w, true),
                2 => half(w, false),
                3 => {
                    if roundmax::zoomed(w) {
                        roundmax::unzoom(w);
                    } else {
                        PostMessageW(w, WM_SYSCOMMAND, if IsZoomed(w) != 0 { SC_RESTORE } else { SC_MAXIMIZE } as usize, 0);
                    }
                }
                _ => {}
            }
        }
    });
}

/// Puts `w` (restored first if maximized) at a visible size of `pw` x `ph` px, centred in its monitor's work area and
/// never larger than it.
unsafe fn resize_centred(w: HWND, pw: i32, ph: i32) {
    roundmax::forget(w);
    if IsZoomed(w) != 0 || IsIconic(w) != 0 {
        ShowWindow(w, SW_RESTORE);
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let a = mi.rcWork;
    let (vw, vh) = (pw.min(a.right - a.left), ph.min(a.bottom - a.top));
    let (x, y) = (a.left + (a.right - a.left - vw) / 2, a.top + (a.bottom - a.top - vh) / 2);
    // the window is larger than what shows by its invisible resize borders
    let (mut r, f) = (zeroed::<RECT>(), crate::frame(w));
    GetWindowRect(w, &mut r);
    let (l, t, rr, b) = (f.left - r.left, f.top - r.top, r.right - f.right, r.bottom - f.bottom);
    SetWindowPos(w, null_mut(), x - l, y - t, vw + l + rr, vh + t + b, SWP_NOZORDER | SWP_NOACTIVATE);
    force_fg(w);
}

/// (label, accelerator) of a menu item: "&Abrir...\tCtrl+O" -> ("Abrir...", "Ctrl+O").
fn split_label(s: &str) -> (String, String) {
    let (label, acc) = s.split_once('\t').unwrap_or((s, ""));
    let mut out = String::new();
    let mut it = label.chars().peekable();
    while let Some(c) = it.next() {
        if c == '&' {
            if it.peek() == Some(&'&') {
                out.push('&');
                it.next();
            }
            continue;
        }
        out.push(c);
    }
    (out.trim().to_string(), acc.trim().to_string())
}

/// Text of item `i` of menu `m` (by position), split into label and accelerator.
unsafe fn menu_text(m: HMENU, i: u32) -> (String, String) {
    let mut b = [0u16; 256];
    let n = GetMenuStringW(m, i, b.as_mut_ptr(), 256, MF_BYPOSITION).max(0) as usize;
    split_label(&String::from_utf16_lossy(&b[..n]))
}

/// A `&'static str` for an accelerator text (MItem::hint takes one): one copy per distinct text.
fn hint(s: &str) -> &'static str {
    if s.is_empty() {
        return "";
    }
    HINTS.with_borrow_mut(|h| *h.entry(s.to_string()).or_insert_with(|| Box::leak(s.to_string().into_boxed_str())))
}

/// Starts reading `w`'s UI Automation menu bar on a worker thread (it can take 100 ms and more), unless it was read or
/// asked for in the last 30 s (the menu bar repaints up to 60 times a second while something animates).
unsafe fn ask_uia(w: HWND, mb: HWND) {
    let now = now_ms();
    let fresh = UIA.with_borrow(|c| c.get(&(w as isize)).is_some_and(|e| now.saturating_sub(e.0) < 30_000));
    let (aw, at) = ASKED.get();
    if fresh || (aw == w as isize && now.saturating_sub(at) < 30_000) {
        return;
    }
    ASKED.set((w as isize, now));
    let (w, mb) = (w as isize, mb as isize);
    thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let names = uia::names(w).unwrap_or_default();
        PostMessageW(mb as HWND, WM_UIA_MENUS, w as usize, Box::into_raw(Box::new(names)) as isize);
    });
}

/// The worker's answer (WM_UIA_MENUS).
pub unsafe fn got_uia(wp: WPARAM, lp: LPARAM) {
    let names = *Box::from_raw(lp as *mut Vec<String>);
    UIA.with_borrow_mut(|c| {
        c.retain(|&k, _| IsWindow(k as HWND) != 0); // forget closed windows
        c.insert(wp as isize, (now_ms(), names));
    });
}

/// Opens the menu of title `t` (of window `w`, app `name`) under the menu bar, its left edge at screen x `left`.
pub unsafe fn open(t: Title, w: HWND, name: &str, left: i32) {
    let cx = left + sc(fly::MW) / 2;
    match t {
        Title::App => app_menu(w, name, cx),
        Title::Window => window_menu(w, cx),
        Title::Size => size_menu(w, cx),
        Title::Win32(m, i) => win32_menu(w, GetSubMenu(m, i), i as usize, cx),
        Title::Uia(i) => uia_menu(w as isize, vec![i], cx),
    }
}

/// One of the app's UI Automation menus under the menu bar, like a classic one. Its items exist only while the app's
/// menu is open (WinUI builds them then): a worker opens it, reads them and closes it again (the app's menu shows for an
/// instant), then the menu bar shows them (got_items). Clicking a title used to open the app's own menu down in its
/// window instead.
unsafe fn uia_menu(w: isize, path: Vec<usize>, cx: i32) {
    thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let items = uia::read(w, &path).unwrap_or_default();
        let m = Box::new(UiaMenu { w, path, cx, items });
        PostMessageW(MB.load(Relaxed) as HWND, WM_UIA_ITEMS, 0, Box::into_raw(m) as isize);
    });
}

/// The worker's answer (WM_UIA_ITEMS): the menu under the menu bar; a submenu opens as the next menu at the same place,
/// a command goes to the app's own item. Nothing read (an app that builds its menus some other way): its own menu opens.
pub unsafe fn got_items(lp: LPARAM) {
    let UiaMenu { w, path, cx, items } = *Box::from_raw(lp as *mut UiaMenu);
    if IsWindow(w as HWND) == 0 {
        return;
    }
    if items.is_empty() {
        if path.len() == 1 {
            thread::spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                uia::expand(w, path[0]);
            });
        }
        return;
    }
    let subs: Vec<bool> = items.iter().map(|it| it.sub).collect();
    let list = items
        .into_iter()
        .map(|it| {
            let m = fly::MItem::new(it.name).hint(if it.sub { "›" } else { "" }).on(it.on).off(it.off);
            if it.sep { m.sep() } else { m }
        })
        .collect();
    fly::menu(cx, None, list, move |k| unsafe {
        let mut p = path.clone();
        p.push(k);
        if subs.get(k) == Some(&true) {
            uia_menu(w, p, cx);
        } else {
            force_fg(w as HWND);
            thread::spawn(move || {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                uia::invoke(w, &p);
            });
        }
    });
}

/// Windows of the app `w` belongs to (its dock button's), `w` itself when it has no button.
unsafe fn app_windows(w: HWND) -> Vec<HWND> {
    BTNS.with_borrow(|b| b.iter().find(|b| b.wins.contains(&w)).map(|b| b.wins.clone())).unwrap_or_else(|| vec![w])
}

unsafe fn app_menu(w: HWND, name: &str, cx: i32) {
    let items = vec![
        fly::MItem::new(format!("{} {name}", t!("Скрыть", "Hide", ja: "隠す:", pt: "Ocultar", zh: "隐藏"))),
        fly::MItem::new(t!("Скрыть остальные", "Hide others", ja: "ほかを隠す", pt: "Ocultar os outros", zh: "隐藏其他")),
        fly::MItem::new(t!("Показать все", "Show all", ja: "すべてを表示", pt: "Mostrar todos", zh: "全部显示")),
        fly::MItem::new(t!("Закрыть окно", "Close window", ja: "ウィンドウを閉じる", pt: "Fechar janela", zh: "关闭窗口")).sep(),
        fly::MItem::new(format!("{} {name}", t!("Выйти из", "Quit", ja: "終了:", pt: "Sair do", zh: "退出"))).danger(),
    ];
    fly::menu(cx, None, items, move |i| unsafe {
        let mine = app_windows(w);
        let all: Vec<HWND> = BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.clone()).collect());
        match i {
            0 => mine.iter().for_each(|&x| { ShowWindow(x, SW_MINIMIZE); }),
            1 => all.iter().filter(|x| !mine.contains(x)).for_each(|&x| { ShowWindow(x, SW_MINIMIZE); }),
            2 => all.iter().filter(|&&x| IsIconic(x) != 0).for_each(|&x| { ShowWindow(x, SW_RESTORE); }),
            3 => close_window(w),
            4 => mine.iter().for_each(|&x| close_window(x)),
            _ => {}
        }
    });
}

unsafe fn window_menu(w: HWND, cx: i32) {
    let zoomed = IsZoomed(w) != 0 || roundmax::zoomed(w);
    let mine = app_windows(w);
    let mut items = vec![
        fly::MItem::new(t!("Свернуть", "Minimize", ja: "最小化", pt: "Minimizar", zh: "最小化")),
        fly::MItem::new(if zoomed { t!("Восстановить", "Restore", ja: "元に戻す", pt: "Restaurar", zh: "还原") } else { t!("Развернуть", "Maximize", ja: "最大化", pt: "Maximizar", zh: "最大化") }),
        fly::MItem::new(t!("Слева на половине экрана", "Left half of the screen", ja: "画面の左半分", pt: "Metade esquerda da tela", zh: "屏幕左半部分")).sep(),
        fly::MItem::new(t!("Справа на половине экрана", "Right half of the screen", ja: "画面の右半分", pt: "Metade direita da tela", zh: "屏幕右半部分")),
        fly::MItem::new(t!("Все окна на передний план", "Bring all to front", ja: "すべてを手前に移動", pt: "Trazer todas para a frente", zh: "全部前置")).sep(),
    ];
    // the app's windows, like macOS's list at the end of the Window menu
    for (k, &x) in mine.iter().enumerate() {
        let mut b = [0u16; 128];
        let n = GetWindowTextW(x, b.as_mut_ptr(), 128).max(0) as usize;
        let it = fly::MItem::new(String::from_utf16_lossy(&b[..n])).on(x == w);
        items.push(if k == 0 { it.sep() } else { it });
    }
    fly::menu(cx, None, items, move |i| unsafe {
        match i {
            0 => { PostMessageW(w, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0); }
            1 => { PostMessageW(w, WM_SYSCOMMAND, if zoomed { SC_RESTORE } else { SC_MAXIMIZE } as usize, 0); }
            2 | 3 => half(w, i == 2),
            4 => {
                for &x in mine.iter().rev() {
                    if IsIconic(x) != 0 {
                        ShowWindow(x, SW_RESTORE);
                    }
                    SetWindowPos(x, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                }
                force_fg(w);
            }
            k => {
                if let Some(&x) = mine.get(k - 5) {
                    if IsIconic(x) != 0 {
                        ShowWindow(x, SW_RESTORE);
                    }
                    force_fg(x);
                }
            }
        }
    });
}

/// Puts `w` on the left or right half of its monitor's work area.
pub(crate) unsafe fn half(w: HWND, left: bool) {
    roundmax::forget(w);
    if IsZoomed(w) != 0 {
        ShowWindow(w, SW_RESTORE);
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi);
    let a = mi.rcWork;
    let hw = (a.right - a.left) / 2;
    SetWindowPos(w, null_mut(), if left { a.left } else { a.left + hw }, a.top, hw, a.bottom - a.top, SWP_NOZORDER);
    force_fg(w);
}

/// A classic menu's dropdown `sub` (item `pos` of its menu bar) as our menu; a picked command goes back to the app as
/// WM_COMMAND, a submenu opens as the next menu at the same place.
unsafe fn win32_menu(w: HWND, sub: HMENU, pos: usize, cx: i32) {
    if sub.is_null() {
        return;
    }
    // the app updates the items' states (greyed, checked) when its menu is about to open
    let mut r = 0usize;
    SendMessageTimeoutW(w, WM_INITMENUPOPUP, sub as usize, pos as isize, SMTO_ABORTIFHUNG, 300, &mut r);
    let mut items = vec![];
    let mut acts: Vec<(u32, HMENU)> = vec![]; // per item: (command id, submenu)
    let mut sep = false;
    for i in 0..GetMenuItemCount(sub).max(0) {
        let mut mii: MENUITEMINFOW = zeroed();
        mii.cbSize = size_of::<MENUITEMINFOW>() as u32;
        mii.fMask = MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU;
        if GetMenuItemInfoW(sub, i as u32, 1, &mut mii) == 0 {
            continue;
        }
        if mii.fType & MFT_SEPARATOR != 0 {
            sep = !items.is_empty();
            continue;
        }
        let (label, acc) = menu_text(sub, i as u32);
        if label.is_empty() {
            continue; // an owner-drawn item: its picture is the app's to draw
        }
        let off = mii.fState & (MFS_DISABLED | MFS_GRAYED) != 0;
        let mut it = fly::MItem::new(label).hint(if mii.hSubMenu.is_null() { hint(&acc) } else { "›" }).on(mii.fState & MFS_CHECKED != 0).off(off);
        if sep {
            it = it.sep();
            sep = false;
        }
        items.push(it);
        acts.push((mii.wID, mii.hSubMenu));
    }
    if items.is_empty() {
        return;
    }
    fly::menu(cx, None, items, move |i| unsafe {
        let Some(&(id, subm)) = acts.get(i) else { return };
        if !subm.is_null() {
            win32_menu(w, subm, i, cx);
        } else {
            force_fg(w);
            PostMessageW(w, WM_COMMAND, id as usize & 0xFFFF, 0);
        }
    });
}

/// UI Automation, on worker threads (COM initialized there).
mod uia {
    use windows::Win32::{
        Foundation::HWND as WHWND,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4},
        },
        UI::Accessibility::*,
    };

    fn int(v: i32) -> VARIANT {
        VARIANT { Anonymous: VARIANT_0 { Anonymous: core::mem::ManuallyDrop::new(VARIANT_0_0 { vt: VT_I4, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: VARIANT_0_0_0 { lVal: v } }) } }
    }

    /// The top-level items of window `w`'s menu bar.
    unsafe fn items(w: isize) -> windows::core::Result<(IUIAutomationElementArray, i32)> {
        let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = a.ElementFromHandle(WHWND(w as *mut _))?;
        let bar = root.FindFirst(TreeScope_Descendants, &a.CreatePropertyCondition(UIA_ControlTypePropertyId, &int(UIA_MenuBarControlTypeId.0))?)?;
        let all = bar.FindAll(TreeScope_Children, &a.CreatePropertyCondition(UIA_ControlTypePropertyId, &int(UIA_MenuItemControlTypeId.0))?)?;
        let n = all.Length()?;
        Ok((all, n))
    }

    /// One item of an app's open menu, as the menu bar shows it.
    pub struct Item {
        pub name: String,
        pub on: bool,  // a checked toggle (Status bar ✓)
        pub off: bool, // greyed
        pub sub: bool, // opens a submenu
        pub sep: bool, // a separator above it
    }

    fn arr(a: &IUIAutomationElementArray) -> Vec<IUIAutomationElement> {
        let n = unsafe { a.Length() }.unwrap_or(0);
        (0..n).filter_map(|i| unsafe { a.GetElement(i) }.ok()).collect()
    }

    /// The menus open in window `root` now (WinUI's MenuFlyout and its submenus: Menu controls inside the window).
    unsafe fn open_menus(a: &IUIAutomation, root: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        let Ok(c) = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &int(UIA_MenuControlTypeId.0)) else { return vec![] };
        root.FindAll(TreeScope_Descendants, &c).map(|x| arr(&x)).unwrap_or_default()
    }

    /// Expands `e` and waits (up to ~0.6 s) for the menu it opens: one that was not open before.
    unsafe fn expand_to_menu(a: &IUIAutomation, root: &IUIAutomationElement, e: &IUIAutomationElement) -> Option<IUIAutomationElement> {
        let before = open_menus(a, root);
        e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId).ok()?.Expand().ok()?;
        for _ in 0..24 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let new = open_menus(a, root).into_iter().find(|m| !before.iter().any(|b| a.CompareElements(m, b).is_ok_and(|s| s.as_bool())));
            if new.is_some() {
                return new;
            }
        }
        None
    }

    /// The entries of an open menu: its items, and whether a separator comes before each.
    unsafe fn entries(a: &IUIAutomation, menu: &IUIAutomationElement) -> Vec<(IUIAutomationElement, bool)> {
        let (Ok(ci), Ok(cs)) = (a.CreatePropertyCondition(UIA_ControlTypePropertyId, &int(UIA_MenuItemControlTypeId.0)), a.CreatePropertyCondition(UIA_ControlTypePropertyId, &int(UIA_SeparatorControlTypeId.0))) else { return vec![] };
        let Ok(c) = a.CreateOrCondition(&ci, &cs) else { return vec![] };
        let mut out = vec![];
        let mut sep = false;
        for e in menu.FindAll(TreeScope_Children, &c).map(|x| arr(&x)).unwrap_or_default() {
            if e.CurrentControlType().is_ok_and(|t| t == UIA_SeparatorControlTypeId) {
                sep = !out.is_empty();
            } else if e.CurrentName().is_ok_and(|s| !s.is_empty()) {
                // the menu bar lists these: the same positions are used to find an item again
                out.push((e, sep));
                sep = false;
            }
        }
        out
    }

    /// Opens the app's menus along `path` (a menu bar item, then submenu items) and returns the menu bar item (to close
    /// it all again) and the last menu opened.
    unsafe fn open_path(w: isize, path: &[usize]) -> Option<(IUIAutomation, IUIAutomationElement, IUIAutomationElement)> {
        let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = a.ElementFromHandle(WHWND(w as *mut _)).ok()?;
        let (all, _) = items(w).ok()?;
        let top = all.GetElement(*path.first()? as i32).ok()?;
        let mut menu = expand_to_menu(&a, &root, &top);
        for &k in &path[1..] {
            let next = menu.as_ref().and_then(|m| entries(&a, m).into_iter().nth(k)).and_then(|(e, _)| expand_to_menu(&a, &root, &e));
            menu = next;
            if menu.is_none() {
                break;
            }
        }
        match menu {
            Some(m) => Some((a, top, m)),
            None => {
                close(&top);
                None
            }
        }
    }

    unsafe fn close(top: &IUIAutomationElement) {
        if let Ok(p) = top.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
            let _ = p.Collapse();
        }
    }

    /// The items of the app's menu at `path`, read while it is open for an instant.
    pub unsafe fn read(w: isize, path: &[usize]) -> Option<Vec<Item>> {
        let (a, top, menu) = open_path(w, path)?;
        let items = entries(&a, &menu)
            .into_iter()
            .map(|(e, sep)| Item {
                name: e.CurrentName().map(|s| s.to_string()).unwrap_or_default(),
                on: e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).and_then(|p| p.CurrentToggleState()).is_ok_and(|s| s == ToggleState_On),
                off: !e.CurrentIsEnabled().is_ok_and(|b| b.as_bool()),
                sub: e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId).is_ok(),
                sep,
            })
            .collect();
        close(&top);
        Some(items)
    }

    /// Runs the app's own item at `path` (the last index is the item in the menu the rest leads to).
    pub unsafe fn invoke(w: isize, path: &[usize]) {
        let Some((&k, menu_path)) = path.split_last() else { return };
        let Some((a, top, menu)) = open_path(w, menu_path) else { return };
        if let Some((e, _)) = entries(&a, &menu).into_iter().nth(k) {
            if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                let _ = p.Toggle();
                close(&top); // a toggled item leaves its menu open
            } else if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                let _ = p.Invoke(); // the app closes its menu itself
            } else {
                close(&top);
            }
        } else {
            close(&top);
        }
    }

    pub unsafe fn names(w: isize) -> Option<Vec<String>> {
        let (all, n) = items(w).ok()?;
        Some((0..n).filter_map(|i| all.GetElement(i).ok()?.CurrentName().ok().map(|s| s.to_string())).filter(|s| !s.is_empty()).collect())
    }

    /// Opens the app's own menu `i` (it drops down in the app's window).
    pub unsafe fn expand(w: isize, i: usize) {
        let Ok((all, _)) = items(w) else { return };
        let Ok(e) = all.GetElement(i as i32) else { return };
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
            let _ = p.Expand();
        } else if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            let _ = p.Invoke();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn menu_labels_lose_their_mnemonics_and_keep_the_accelerator_apart() {
        use super::split_label;
        assert_eq!(split_label("&Abrir...\tCtrl+O"), ("Abrir...".into(), "Ctrl+O".into()));
        assert_eq!(split_label("Salvar && sair"), ("Salvar & sair".into(), String::new()));
        assert_eq!(split_label("E&xibir"), ("Exibir".into(), String::new()));
    }
}
