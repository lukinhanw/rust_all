// Maximized windows with round corners: Windows 11 squares the corners of a maximized window, so a window that gets
// maximized is turned at once into a normal window the size of the work area, which keeps them (like macOS's zoom).
// Maximizing it again brings back the size it had before.
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::atomic::{AtomicU8, Ordering::Relaxed},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
    UI::{Accessibility::HWINEVENTHOOK, WindowsAndMessaging::*},
};

/// Posted to the bar by the event thread: the window in `wp` was just maximized.
pub(crate) const ROUND_MAX: u32 = WM_APP + 21;

/// The margin (logical px) a zoomed window keeps from the menu bar and the screen's sides.
const GAP: i32 = 8;

static ON: AtomicU8 = AtomicU8::new(0xFF); // 0 off, 1 on, 0xFF not read yet

fn on_file() -> std::path::PathBuf {
    crate::appdata_file("topbar-roundmax.txt")
}

/// On unless turned off in the settings.
pub(crate) fn on() -> bool {
    if ON.load(Relaxed) == 0xFF {
        ON.store(std::fs::read_to_string(on_file()).map_or(true, |s| s.trim() != "0") as u8, Relaxed);
    }
    ON.load(Relaxed) == 1
}

/// Active only for the dock style when turned on.
pub(crate) fn active() -> bool {
    active_for(winrust_common::style::style(), on())
}

fn active_for(s: winrust_common::style::Style, dock_on: bool) -> bool {
    s == winrust_common::style::Style::Dock && dock_on
}

pub(crate) fn set_on(v: bool) {
    ON.store(v as u8, Relaxed);
    let _ = std::fs::write(on_file(), if v { "1" } else { "0" });
    unsafe { sync() };
}

/// Apps left alone: %APPDATA%\topbar-roundmax-skip.txt, one exe name per line (opera.exe).
fn skipped(exe: &str) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_lowercase();
    std::fs::read_to_string(crate::appdata_file("topbar-roundmax-skip.txt"))
        .is_ok_and(|s| s.lines().any(|l| l.trim().eq_ignore_ascii_case(&name)))
}

thread_local! {
    // window -> (its normal place before we zoomed it, its normal place once zoomed); placement coordinates
    static ZOOMS: RefCell<HashMap<usize, (RECT, RECT)>> = RefCell::new(HashMap::new());
    // the event thread: windows already seen maximized (one message per maximize, not per move)
    static SEEN: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

unsafe fn notify_bar() {
    let bar = crate::BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        crate::fs_update(bar);
    }
}

pub(crate) unsafe fn forget(w: HWND) {
    if ZOOMS.with_borrow_mut(|z| z.remove(&(w as usize))).is_some() {
        notify_bar();
    }
}

pub(crate) unsafe fn unzoom(w: HWND) -> bool {
    let Some((old, _)) = ZOOMS.with_borrow_mut(|z| z.remove(&(w as usize))) else {
        return false;
    };
    let mut p: WINDOWPLACEMENT = zeroed();
    p.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(w, &mut p) != 0 {
        p.flags = 0;
        p.showCmd = SW_SHOWNORMAL as u32;
        p.rcNormalPosition = old;
        SetWindowPlacement(w, &p);
    }
    notify_bar();
    true
}

/// Is `w` one of the windows we zoomed (still at that size)? The dock treats it like a maximized one.
pub(crate) unsafe fn zoomed(w: HWND) -> bool {
    if !active() {
        return false;
    }
    let Some((_, z)) = ZOOMS.with_borrow(|z| z.get(&(w as usize)).copied()) else { return false };
    let mut p: WINDOWPLACEMENT = zeroed();
    p.length = size_of::<WINDOWPLACEMENT>() as u32;
    GetWindowPlacement(w, &mut p) != 0 && p.showCmd == SW_SHOWNORMAL as u32 && same(p.rcNormalPosition, z)
}

/// Starts the event thread. LOCATIONCHANGE comes for every caret and cursor move, so it is watched on a thread of its own
/// that only posts to the bar when a window turns maximized.
pub(crate) fn start() {
    std::thread::spawn(|| unsafe {
        use windows_sys::Win32::UI::Accessibility::SetWinEventHook;
        SetWinEventHook(0x8002, 0x8002, null_mut(), Some(event), 0, 0, 2); // EVENT_OBJECT_SHOW (opens maximized)
        SetWinEventHook(0x800B, 0x800B, null_mut(), Some(event), 0, 0, 2); // EVENT_OBJECT_LOCATIONCHANGE
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    });
}

unsafe extern "system" fn event(_: HWINEVENTHOOK, _: u32, w: HWND, id: i32, child: i32, _: u32, _: u32) {
    if id != 0 || child != 0 || w.is_null() || GetAncestor(w, GA_PARENT) != GetDesktopWindow() {
        return; // whole top-level windows only
    }
    let max = IsZoomed(w) != 0 && IsWindowVisible(w) != 0;
    let changed = SEEN.with_borrow_mut(|s| if max { s.insert(w as usize) } else { s.remove(&(w as usize)) });
    let bar = crate::BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        if max && changed && active() {
            PostMessageW(bar, ROUND_MAX, w as usize, 0);
        } else if changed && winrust_common::style::style() == winrust_common::style::Style::W12 {
            PostMessageW(bar, crate::w12_corners::CORNER_SYNC, 0, 0);
        }
    }
}

thread_local! {
    static PENDING: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// The event comes while the window is still in the middle of maximizing (its style already says so): acting then got
/// tangled with the maximize itself (the window ended up at the maximized size with a normal state, and maximizing it
/// again did not restore it). A moment later it is done.
pub(crate) unsafe fn later(w: HWND) {
    unsafe extern "system" fn tick(_: HWND, _: u32, id: usize, _: u32) {
        KillTimer(null_mut(), id);
        for w in PENDING.with_borrow_mut(std::mem::take) {
            zoom(w as HWND);
        }
    }
    let first = PENDING.with_borrow_mut(|p| {
        let first = p.is_empty();
        if !p.contains(&(w as usize)) {
            p.push(w as usize);
        }
        first
    });
    if first {
        SetTimer(null_mut(), 0, 60, Some(tick));
    }
}

/// Applies or undoes roundmax after the theme or setting changes.
pub(crate) unsafe fn sync() {
    if active() {
        all_now();
    } else {
        restore_all();
    }
}

/// Turns windows we zoomed back into normal maximized windows (leaving alone any the user moved/resized).
unsafe fn restore_all() {
    for (h, (old, z)) in ZOOMS.with_borrow_mut(std::mem::take) {
        let w = h as HWND;
        if IsWindow(w) == 0 {
            continue;
        }
        let mut p: WINDOWPLACEMENT = zeroed();
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(w, &mut p) == 0 || !same(p.rcNormalPosition, z) {
            continue;
        }
        p.rcNormalPosition = old;
        if p.showCmd == SW_SHOWNORMAL as u32 {
            p.flags = 0;
            p.showCmd = SW_SHOWMAXIMIZED as u32;
        } else if p.showCmd == SW_SHOWMINIMIZED as u32 {
            p.flags = WPF_RESTORETOMAXIMIZED;
        } else {
            continue;
        }
        SetWindowPlacement(w, &p);
    }
    notify_bar();
}

/// The windows maximized already (the bar starts, the setting is turned on).
pub(crate) unsafe fn all_now() {
    if !active() {
        return;
    }
    let mut wins = Vec::new();
    crate::collect_windows(&mut wins);
    for w in wins {
        if IsZoomed(w) != 0 && IsWindowVisible(w) != 0 {
            zoom(w);
        }
    }
}

fn same(a: RECT, b: RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

/// `w` was maximized: make it a normal window covering the work area, or, maximized from that size, give it back the size
/// it had before.
pub(crate) unsafe fn zoom(w: HWND) {
    ZOOMS.with_borrow_mut(|z| z.retain(|&h, _| IsWindow(h as HWND) != 0));
    if !active() || IsZoomed(w) == 0 || IsWindowVisible(w) == 0 || GetAncestor(w, GA_PARENT) != GetDesktopWindow() {
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    let st = GetWindowLongW(w, GWL_STYLE) as u32;
    // a framed, resizable app window: not a borderless "maximized" player or game, not one of our own windows
    if pid == std::process::id() || st & WS_CAPTION != WS_CAPTION || st & WS_THICKFRAME == 0 || GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
        return;
    }
    if skipped(&crate::exe_of(w)) {
        return;
    }
    let mut p: WINDOWPLACEMENT = zeroed();
    p.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(w, &mut p) == 0 {
        return;
    }
    let before = p.rcNormalPosition;
    // maximized again while zoomed: back to its old size, the way Windows restores (with its animation)
    if let Some((old, _)) = ZOOMS.with_borrow_mut(|z| z.remove(&(w as usize))).filter(|&(_, z)| same(before, z)) {
        p.flags = 0;
        p.showCmd = SW_SHOWNORMAL as u32;
        p.rcNormalPosition = old;
        SetWindowPlacement(w, &p);
        notify_bar();
        return;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    // a margin on top and at the sides (the bottom already keeps clear of the dock), so it floats like the dock does
    let (w0, g) = (mi.rcWork, crate::sc(GAP));
    let a = RECT { left: w0.left + g, top: w0.top + g, right: w0.right - g, bottom: w0.bottom };
    let (aw, ah) = (a.right - a.left, a.bottom - a.top);
    // a real restore (dropping WS_MAXIMIZE by hand left user32 thinking it was still maximized: maximizing it again did
    // nothing), straight to the target area. Placement rectangles are in workspace coordinates: off by the primary work area.
    let mut pw: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut pw as *mut _ as *mut _, 0);
    p.flags = 0;
    p.showCmd = SW_SHOWNORMAL as u32;
    p.rcNormalPosition = RECT { left: a.left - pw.left, top: a.top - pw.top, right: a.right - pw.left, bottom: a.bottom - pw.top };
    SetWindowPlacement(w, &p);
    // the visible frame on the target area: the window grows by its invisible resize borders
    let (mut r, f) = (zeroed::<RECT>(), crate::frame(w));
    GetWindowRect(w, &mut r);
    let (l, t, rr, b) = (f.left - r.left, f.top - r.top, r.right - f.right, r.bottom - f.bottom);
    SetWindowPos(w, null_mut(), a.left - l, a.top - t, aw + l + rr, ah + t + b, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    if GetWindowPlacement(w, &mut p) != 0 {
        ZOOMS.with_borrow_mut(|z| z.insert(w as usize, (before, p.rcNormalPosition)));
    }
    notify_bar();
}

#[cfg(test)]
mod tests {
    use super::active_for;
    use winrust_common::style::Style;

    #[test]
    fn active_follows_style() {
        assert!(active_for(Style::Dock, true));
        assert!(!active_for(Style::Dock, false));
        assert!(!active_for(Style::W12, true));
        assert!(!active_for(Style::SuperWxp, true));
        assert!(!active_for(Style::Normal, true));
    }
}
