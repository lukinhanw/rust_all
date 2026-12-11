// W12 rounded corners for real maximized and fullscreen windows: 4 tiny click-through, anti-aliased layered
// corner overlays placed over the primary work area (matching the desktop wallpaper when maximized) or the
// primary monitor (black bezel corners when a window is in real fullscreen).
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::Once,
    time::{Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::DwmGetWindowAttribute,
        Gdi::*,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

/// Posted to the bar when a window maximizes/restores while W12 is active.
pub(crate) const CORNER_SYNC: u32 = WM_APP + 22;

/// Logical corner radius (px) for maximized and fullscreen windows in W12.
const RAD: i32 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Maximized(i32, i32, i32, i32),
    Fullscreen(i32, i32, i32, i32),
}

impl Target {
    fn rect(self) -> RECT {
        let (l, t, r, b) = match self {
            Target::Maximized(l, t, r, b) | Target::Fullscreen(l, t, r, b) => (l, t, r, b),
        };
        RECT { left: l, top: t, right: r, bottom: b }
    }
}

#[derive(Default)]
struct State {
    hwnds: [usize; 4],
    shown: bool,
    target: Option<Target>,
    size: i32,
    wall_time: Option<SystemTime>,
    wall_check: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

static CLASS_INIT: Once = Once::new();

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn ensure_windows() -> [HWND; 4] {
    STATE.with_borrow_mut(|st| {
        if st.hwnds[0] != 0 && IsWindow(st.hwnds[0] as HWND) != 0 {
            return st.hwnds.map(|h| h as HWND);
        }
        let cls = crate::wide("WinRustW12Corner");
        let hi = GetModuleHandleW(null());
        CLASS_INIT.call_once(|| {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hi,
                lpszClassName: cls.as_ptr(),
                ..zeroed()
            };
            RegisterClassW(&wc);
        });
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        for slot in &mut st.hwnds {
            if *slot == 0 || IsWindow(*slot as HWND) == 0 {
                let h = CreateWindowExW(ex, cls.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
                *slot = h as usize;
            }
        }
        st.hwnds.map(|h| h as HWND)
    })
}

unsafe fn hide_all() {
    STATE.with_borrow_mut(|st| {
        if !st.shown {
            return;
        }
        for &h in &st.hwnds {
            let hw = h as HWND;
            if !hw.is_null() && IsWindow(hw) != 0 {
                ShowWindow(hw, SW_HIDE);
            }
        }
        st.shown = false;
        st.target = None;
    });
}

pub(crate) unsafe fn destroy() {
    STATE.with_borrow_mut(|st| {
        for slot in &mut st.hwnds {
            let hw = *slot as HWND;
            if !hw.is_null() && IsWindow(hw) != 0 {
                DestroyWindow(hw);
            }
            *slot = 0;
        }
        st.shown = false;
        st.target = None;
        st.size = 0;
        st.wall_time = None;
        st.wall_check = None;
    });
}

fn corner_rects(r: RECT, size: i32) -> [(i32, i32); 4] {
    [
        (r.left, r.top),
        (r.right - size, r.top),
        (r.left, r.bottom - size),
        (r.right - size, r.bottom - size),
    ]
}

/// 4x4 subpixel coverage in `[0.0, 1.0]` for pixels OUTSIDE the rounded corner arc (`1.0` = opaque mask, `0.0` = transparent).
fn corner_coverage(corner: usize, x: i32, y: i32, size: i32, rad: i32) -> f32 {
    if rad <= 0 || size <= 0 {
        return 0.0;
    }
    const OFF: [f32; 4] = [0.125, 0.375, 0.625, 0.875];
    let r = rad as f32;
    let s = size as f32;
    let r2 = r * r;
    let mut out = 0u32;
    for &oy in &OFF {
        let fy = y as f32 + oy;
        for &ox in &OFF {
            let fx = x as f32 + ox;
            let inside = match corner {
                0 => fx >= r || fy >= r || (fx - r) * (fx - r) + (fy - r) * (fy - r) <= r2,
                1 => fx <= s - r || fy >= r || (fx - (s - r)) * (fx - (s - r)) + (fy - r) * (fy - r) <= r2,
                2 => fx >= r || fy <= s - r || (fx - r) * (fx - r) + (fy - (s - r)) * (fy - (s - r)) <= r2,
                _ => fx <= s - r || fy <= s - r || (fx - (s - r)) * (fx - (s - r)) + (fy - (s - r)) * (fy - (s - r)) <= r2,
            };
            if !inside {
                out += 1;
            }
        }
    }
    out as f32 / 16.0
}

fn fill_src(bw: i32, bh: i32, mw: i32, mh: i32) -> (i32, i32, i32, i32) {
    if bw <= 0 || bh <= 0 || mw <= 0 || mh <= 0 {
        return (0, 0, bw.max(1), bh.max(1));
    }
    if bw as i64 * mh as i64 > bh as i64 * mw as i64 {
        let sw = (bh as i64 * mw as i64 / mh as i64).max(1) as i32;
        ((bw - sw) / 2, 0, sw, bh)
    } else {
        let sh = (bw as i64 * mh as i64 / mw as i64).max(1) as i32;
        (0, (bh - sh) / 2, bw, sh)
    }
}

fn wall_patch_src(bw: i32, bh: i32, mw: i32, mh: i32, cx: i32, cy: i32, size: i32) -> (i32, i32, i32, i32) {
    let (fx, fy, fw, fh) = fill_src(bw, bh, mw.max(1), mh.max(1));
    let mw = mw.max(1) as i64;
    let mh = mh.max(1) as i64;
    let sx = (fx as i64 + cx.max(0) as i64 * fw as i64 / mw).clamp(0, (bw - 1).max(0) as i64) as i32;
    let sy = (fy as i64 + cy.max(0) as i64 * fh as i64 / mh).clamp(0, (bh - 1).max(0) as i64) as i32;
    let sw = ((size.max(1) as i64 * fw as i64 + mw - 1) / mw).max(1).min((bw - sx).max(1) as i64) as i32;
    let sh = ((size.max(1) as i64 * fh as i64 + mh - 1) / mh).max(1).min((bh - sy).max(1) as i64) as i32;
    (sx, sy, sw, sh)
}

unsafe fn any_maximized_on_primary() -> bool {
    struct Ctx {
        found: bool,
        self_pid: u32,
        desktop: HWND,
    }
    unsafe extern "system" fn each(w: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        let ctx = &mut *(lp as *mut Ctx);
        if IsWindowVisible(w) == 0 || IsZoomed(w) == 0 || IsIconic(w) != 0 {
            return 1;
        }
        if GetAncestor(w, GA_PARENT) != ctx.desktop {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == ctx.self_pid {
            return 1;
        }
        if GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(w, 14, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 {
            return 1;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(w, cls.as_mut_ptr(), 64).max(0) as usize;
        if matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return 1;
        }
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 && (mi.rcMonitor.left, mi.rcMonitor.top) == (0, 0) {
            ctx.found = true;
            return 0;
        }
        1
    }
    let mut ctx = Ctx {
        found: false,
        self_pid: std::process::id(),
        desktop: GetDesktopWindow(),
    };
    let mut h = GetWindow(ctx.desktop, GW_CHILD);
    let mut guard = 0usize;
    while !h.is_null() && !ctx.found && guard < 4096 {
        guard += 1;
        each(h, &mut ctx as *mut _ as isize);
        h = GetWindow(h, GW_HWNDNEXT);
    }
    if !ctx.found {
        EnumWindows(Some(each), &mut ctx as *mut _ as isize);
    }
    ctx.found
}

fn wallpaper_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"rs-shell\wallpaper.bmp"))
}

unsafe fn paint_corner(hwnd: HWND, corner: usize, x: i32, y: i32, size: i32, rad: i32, src_bmp: HBITMAP, bw: i32, bh: i32, mw: i32, mh: i32, fallback: u32) {
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size,
        biHeight: -size,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..zeroed()
    };
    let mut bits = null_mut();
    let scr = GetDC(null_mut());
    let dst_bmp = CreateDIBSection(scr, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if dst_bmp.is_null() || bits.is_null() {
        if !dst_bmp.is_null() {
            DeleteObject(dst_bmp);
        }
        ReleaseDC(null_mut(), scr);
        return;
    }
    let ddc = CreateCompatibleDC(scr);
    let old_dst = SelectObject(ddc, dst_bmp);
    if !src_bmp.is_null() && bw > 0 && bh > 0 && mw > 0 && mh > 0 {
        let sdc = CreateCompatibleDC(scr);
        let old_src = SelectObject(sdc, src_bmp);
        SetStretchBltMode(ddc, HALFTONE);
        let (sx, sy, sw, sh) = wall_patch_src(bw, bh, mw, mh, x, y, size);
        StretchBlt(ddc, 0, 0, size, size, sdc, sx, sy, sw, sh, SRCCOPY);
        SelectObject(sdc, old_src);
        DeleteDC(sdc);
        GdiFlush();
    } else {
        let br = CreateSolidBrush(fallback);
        let rc = RECT { left: 0, top: 0, right: size, bottom: size };
        FillRect(ddc, &rc, br);
        DeleteObject(br);
        GdiFlush();
    }

    let px = std::slice::from_raw_parts_mut(bits as *mut u8, (size * size * 4) as usize);
    for py in 0..size {
        for px_x in 0..size {
            let cov = corner_coverage(corner, px_x, py, size, rad);
            let a = (cov * 255.0).round().clamp(0.0, 255.0) as u32;
            let idx = (py as usize * size as usize + px_x as usize) * 4;
            if a == 0 {
                px[idx] = 0;
                px[idx + 1] = 0;
                px[idx + 2] = 0;
                px[idx + 3] = 0;
            } else {
                let b = px[idx] as u32;
                let g = px[idx + 1] as u32;
                let r = px[idx + 2] as u32;
                px[idx] = (b * a / 255) as u8;
                px[idx + 1] = (g * a / 255) as u8;
                px[idx + 2] = (r * a / 255) as u8;
                px[idx + 3] = a as u8;
            }
        }
    }

    let mut pt_dst = POINT { x, y };
    let mut pt_src = POINT { x: 0, y: 0 };
    let mut sz = SIZE { cx: size, cy: size };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, scr, &mut pt_dst, &mut sz, ddc, &mut pt_src, 0, &blend, ULW_ALPHA);
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);

    SelectObject(ddc, old_dst);
    DeleteDC(ddc);
    DeleteObject(dst_bmp);
    ReleaseDC(null_mut(), scr);
}

pub(crate) unsafe fn sync(bar: HWND) {
    if winrust_common::style::style() != winrust_common::style::Style::W12 {
        hide_all();
        return;
    }
    let mw = GetSystemMetrics(SM_CXSCREEN);
    let mh = GetSystemMetrics(SM_CYSCREEN);
    let target = if crate::fullscreen_now(bar) {
        Target::Fullscreen(0, 0, mw, mh)
    } else if any_maximized_on_primary() {
        let mut wa: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut _, 0);
        Target::Maximized(wa.left, wa.top, wa.right, wa.bottom)
    } else {
        hide_all();
        return;
    };

    let rad = crate::sc(RAD).max(2);
    let size = rad + 1;

    let (need_redraw, wall_t, is_fs) = STATE.with_borrow_mut(|st| {
        let is_fs = matches!(target, Target::Fullscreen(..));
        let mut wall_t = st.wall_time;
        if !is_fs {
            let check_now = st.target != Some(target) || st.wall_check.is_none_or(|t| t.elapsed().as_secs() >= 3);
            if check_now {
                wall_t = wallpaper_path().and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
                st.wall_check = Some(Instant::now());
            }
        }
        let redraw = !st.shown || st.target != Some(target) || st.size != size || (!is_fs && wall_t != st.wall_time);
        (redraw, wall_t, is_fs)
    });

    let hwnds = ensure_windows();
    if !need_redraw {
        if is_fs {
            for h in hwnds {
                SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        return;
    }

    let (mut src_bmp, mut bw, mut bh) = (null_mut(), 0, 0);
    if !is_fs {
        if let Some(p) = wallpaper_path() {
            src_bmp = LoadImageW(null_mut(), crate::wide(&p.to_string_lossy()).as_ptr(), IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE | LR_CREATEDIBSECTION) as HBITMAP;
            if !src_bmp.is_null() {
                let mut bm: BITMAP = zeroed();
                GetObjectW(src_bmp, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
                (bw, bh) = (bm.bmWidth, bm.bmHeight);
            }
        }
    }
    let fallback = if is_fs { 0 } else { GetSysColor(COLOR_BACKGROUND) };
    let pts = corner_rects(target.rect(), size);
    for (i, &(x, y)) in pts.iter().enumerate() {
        paint_corner(hwnds[i], i, x, y, size, rad, src_bmp, bw, bh, mw, mh, fallback);
    }
    if !src_bmp.is_null() {
        DeleteObject(src_bmp);
    }

    STATE.with_borrow_mut(|st| {
        st.shown = true;
        st.target = Some(target);
        st.size = size;
        if !is_fs {
            st.wall_time = wall_t;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{corner_coverage, corner_rects, fill_src, wall_patch_src};
    use windows_sys::Win32::Foundation::RECT;

    #[test]
    fn corner_coverage_masks_all_four_corners() {
        let (size, rad) = (11, 10);
        assert_eq!(corner_coverage(0, 0, 0, size, rad), 1.0);
        assert_eq!(corner_coverage(0, size - 1, size - 1, size, rad), 0.0);

        assert_eq!(corner_coverage(1, size - 1, 0, size, rad), 1.0);
        assert_eq!(corner_coverage(1, 0, size - 1, size, rad), 0.0);

        assert_eq!(corner_coverage(2, 0, size - 1, size, rad), 1.0);
        assert_eq!(corner_coverage(2, size - 1, 0, size, rad), 0.0);

        assert_eq!(corner_coverage(3, size - 1, size - 1, size, rad), 1.0);
        assert_eq!(corner_coverage(3, 0, 0, size, rad), 0.0);

        // Edge pixel along the arc should be anti-aliased strictly between 0 and 1.
        let edge = corner_coverage(0, 2, 3, size, rad);
        assert!(edge > 0.0 && edge < 1.0, "expected partial coverage, got {edge}");
    }

    #[test]
    fn corner_rects_align_to_bounds() {
        let r = RECT { left: 0, top: 0, right: 1920, bottom: 1020 };
        assert_eq!(corner_rects(r, 11), [(0, 0), (1909, 0), (0, 1009), (1909, 1009)]);
    }

    #[test]
    fn wall_patch_maps_monitor_corners_into_fill_crop() {
        assert_eq!(fill_src(1920, 1080, 1920, 1080), (0, 0, 1920, 1080));
        assert_eq!(wall_patch_src(1920, 1080, 1920, 1080, 0, 0, 11), (0, 0, 11, 11));
        assert_eq!(wall_patch_src(1920, 1080, 1920, 1080, 1909, 1009, 11), (1909, 1009, 11, 11));
    }
}
