//! Super WXP theme: modern Windows XP taskbar (glossy Luna blue bar, curved green Start cap,
//! expanded open-app tabs, and curved light sky-blue tray cap).
use super::*;
use windows_sys::Win32::Graphics::GdiPlus::*;

pub(crate) struct WxpLayout {
    pub start_w: i32,
    pub search: (i32, i32),
    pub taskview: (i32, i32),
    pub btns: Vec<(usize, i32, i32, f32)>, // (btn_idx in BTNS, left, right, spring expand progress)
    pub closed_w: i32,
    pub tray_cap_x: i32,
    pub apps: (i32, i32),
    pub gear: (i32, i32),
    pub lang: (i32, i32),
    pub wifi: (i32, i32),
    pub vol: (i32, i32),
    pub bat: (i32, i32),
    pub div_x: i32,
    pub clock: (i32, i32),
    pub showdesk: (i32, i32),
}

thread_local! {
    // Button key -> (pos, vel, last_ms) for spring expand/collapse bounce animation
    static EXP: RefCell<HashMap<isize, (f32, f32, u64)>> = RefCell::new(HashMap::new());
    static WXP_EXP_ICONS: RefCell<HashMap<i32, isize>> = RefCell::new(HashMap::new());
}

pub(crate) unsafe fn explorer_icon(px: i32) -> HICON {
    let px = px.max(16);
    if let Some(h) = WXP_EXP_ICONS.with_borrow(|m| m.get(&px).copied()) {
        return h as HICON;
    }
    let ic = winrust_common::w12icon::explorer_wxp(px);
    if !ic.is_null() {
        WXP_EXP_ICONS.with_borrow_mut(|m| m.insert(px, ic as isize));
    }
    ic
}

pub(crate) unsafe fn is_explorer_btn(b: &Btn) -> bool {
    if let Some(p) = b.pin {
        if PINS.with_borrow(|pins| pins.get(p).is_some_and(|pin| w12::is_explorer(&pin.target))) {
            return true;
        }
    }
    b.wins.iter().any(|&w| w12::is_explorer(&exe_of(w)))
}

fn btn_key(b: &Btn) -> isize {
    b.wins
        .first()
        .map(|&w| w as isize)
        .or_else(|| b.pin.map(|p| -(p as isize) - 1))
        .unwrap_or(0)
}

unsafe fn win_app_key(w: HWND) -> Option<String> {
    let raw = exe_of(w);
    let aumid = win_meta(w).0;
    if raw.is_empty() || (is_host(&raw) && aumid.is_empty()) {
        None
    } else {
        Some(format!("{raw}|{aumid}"))
    }
}

unsafe fn active_app_key(act_w: HWND) -> Option<String> {
    if act_w.is_null() || i18n::style::wxp_group() {
        return None;
    }
    win_app_key(act_w)
}

unsafe fn btn_expanded(b: &Btn, act_w: HWND, act_key: Option<&str>) -> bool {
    if !act_w.is_null() && b.wins.contains(&act_w) {
        return true;
    }
    let Some(ak) = act_key else { return false };
    b.wins.iter().any(|&w| win_app_key(w).as_deref() == Some(ak))
}

const HALF_P: f32 = 0.36;

unsafe fn btn_target(b: &Btn, act_w: HWND, act_key: Option<&str>) -> f32 {
    if btn_expanded(b, act_w, act_key) {
        1.0
    } else if !b.wins.is_empty() {
        HALF_P
    } else {
        0.0
    }
}

fn exp_of(b: &Btn) -> f32 {
    let key = btn_key(b);
    EXP.with_borrow(|m| m.get(&key).map_or(0.0, |&(p, _, _)| p.max(0.0)))
}

unsafe fn step_springs(act_w: HWND) {
    let now = now_ms();
    let act_key = active_app_key(act_w);
    let targets: Vec<(isize, f32)> = BTNS.with_borrow(|list| {
        list.iter()
            .skip(1)
            .map(|b| (btn_key(b), btn_target(b, act_w, act_key.as_deref())))
            .collect()
    });
    EXP.with_borrow_mut(|m| {
        m.retain(|k, _| targets.iter().any(|(tk, _)| tk == k));
        let mut animating = false;
        for (key, tgt) in targets {
            let entry = m.entry(key).or_insert((0.0, 0.0, now));
            let dt = (now.saturating_sub(entry.2).min(33) as f32) / 1000.0;
            entry.2 = now;
            if dt > 0.0 {
                let (k, d) = if tgt > entry.0 + 0.05 { (300.0, 16.5) } else { (340.0, 37.0) };
                let h = dt * 0.5;
                for _ in 0..2 {
                    let acc = k * (tgt - entry.0) - d * entry.1;
                    entry.1 += acc * h;
                    entry.0 += entry.1 * h;
                    if tgt == 0.0 && entry.0 < 0.0 {
                        entry.0 = 0.0;
                        entry.1 = 0.0;
                    }
                }
            }
            if (entry.0 - tgt).abs() < 0.002 && entry.1.abs() < 0.01 {
                entry.0 = tgt;
                entry.1 = 0.0;
            } else {
                animating = true;
            }
        }
        if animating {
            BUSY.set(true);
        }
    });
}

fn active_app() -> HWND {
    unsafe {
        let w = app_window();
        if w.is_null() || IsIconic(w) != 0 { null_mut() } else { w }
    }
}

/// Computes all horizontal regions of the Super WXP bar for width `w`.
pub(crate) fn layout(w: i32) -> WxpLayout {
    let start_w = sc(50);
    let search = (start_w + sc(10), start_w + sc(10) + sc(34));
    let taskview = (search.1 + sc(6), search.1 + sc(6) + sc(34));

    let showdesk = (w - sc(6), w);
    let clock_w = sc(148);
    let clock = (showdesk.0 - sc(4) - clock_w, showdesk.0 - sc(4));
    let div_x = clock.0 - sc(6);

    let has_bat = BAT.get().0 >= 0;
    let bat_w = if has_bat { sc(62) } else { 0 };
    let bat = (div_x - sc(6) - bat_w, div_x - sc(6));
    let vol = (bat.0 - sc(28), bat.0);
    let wifi = (vol.0 - sc(28), vol.0);
    let lang = (wifi.0 - sc(36), wifi.0);
    let gear = (lang.0 - sc(4) - sc(28), lang.0 - sc(4));

    let apps_w = sc(24) * tray_count() as i32;
    let apps = (gear.0 - sc(4) - apps_w, gear.0 - sc(4));
    let tray_cap_x = apps.0 - sc(18);

    let apps_x0 = taskview.1 + sc(10);
    let apps_max_x = (tray_cap_x - sc(8)).max(apps_x0);
    let avail = (apps_max_x - apps_x0).max(0);
    let gap = sc(4);

    let act_w = active_app();
    let mut btns = Vec::new();
    let mut closed_w_out = sc(38);
    BTNS.with_borrow(|list| {
        let count = list.len().saturating_sub(1);
        if count == 0 || avail <= 0 {
            return;
        }
        let closed_target = sc(38);
        let open_target = sc(196);
        let total_gaps = gap * (count as i32 - 1);
        let act_key = unsafe { active_app_key(act_w) };
        let mut full_n = 0i32;
        let mut half_n = 0i32;
        for b in list.iter().skip(1) {
            if !act_w.is_null() && unsafe { btn_expanded(b, act_w, act_key.as_deref()) } {
                full_n += 1;
            } else if !b.wins.is_empty() {
                half_n += 1;
            }
        }
        let safe_units = full_n as f32 * 1.15 + half_n as f32 * HALF_P;

        let min_needed = count as i32 * closed_target + total_gaps;
        let (closed_w, open_w) = if avail < min_needed {
            let cw = ((avail - total_gaps) / count as i32).max(sc(20));
            (cw, cw)
        } else if safe_units > 0.0 {
            let rem_extra = (avail - total_gaps - count as i32 * closed_target).max(0) as f32;
            let max_delta = (rem_extra / safe_units) as i32;
            let ow = (closed_target + max_delta).clamp(closed_target, open_target);
            (closed_target, ow)
        } else {
            (closed_target, closed_target)
        };
        closed_w_out = closed_w;

        let mut x = apps_x0;
        for (i, b) in list.iter().enumerate().skip(1) {
            let p = exp_of(b);
            let bw = closed_w + ((open_w - closed_w) as f32 * p).round() as i32;
            let right = (x + bw).min(apps_max_x);
            if x >= apps_max_x {
                break;
            }
            btns.push((i, x, right, p));
            x = right + gap;
        }
    });

    WxpLayout {
        start_w,
        search,
        taskview,
        btns,
        closed_w: closed_w_out,
        tray_cap_x,
        apps,
        gear,
        lang,
        wifi,
        vol,
        bat,
        div_x,
        clock,
        showdesk,
    }
}

pub(crate) fn hit(w: i32, x: i32) -> i32 {
    let l = layout(w);
    if x < 0 {
        return NONE;
    }
    if x < l.start_w {
        return 0;
    }
    if x >= l.search.0 && x < l.search.1 {
        return SEARCH;
    }
    if x >= l.taskview.0 && x < l.taskview.1 {
        return TASKVIEW;
    }
    for &(i, left, right, _) in &l.btns {
        if x >= left && x < right {
            return i as i32;
        }
    }
    if x >= l.showdesk.0 {
        return SHOWDESK;
    }
    if x >= l.clock.0 && x < l.clock.1 {
        return CLOCK;
    }
    if BAT.get().0 >= 0 && x >= l.bat.0 && x < l.bat.1 {
        return BAT_I;
    }
    if x >= l.vol.0 && x < l.vol.1 {
        return VOL_I;
    }
    if x >= l.wifi.0 && x < l.wifi.1 {
        return WIFI_I;
    }
    if x >= l.lang.0 && x < l.lang.1 {
        return LANG;
    }
    if x >= l.gear.0 && x < l.gear.1 {
        return GEAR;
    }
    if x >= l.apps.0 && x < l.apps.1 {
        return TAPP + (x - l.apps.0) / sc(24);
    }
    NONE
}

pub(crate) fn tip_x(w: i32, h: i32) -> i32 {
    let l = layout(w);
    match h {
        0 => l.start_w / 2,
        SEARCH => (l.search.0 + l.search.1) / 2,
        TASKVIEW => (l.taskview.0 + l.taskview.1) / 2,
        GEAR => (l.gear.0 + l.gear.1) / 2,
        LANG => (l.lang.0 + l.lang.1) / 2,
        WIFI_I => (l.wifi.0 + l.wifi.1) / 2,
        VOL_I => (l.vol.0 + l.vol.1) / 2,
        BAT_I => (l.bat.0 + l.bat.1) / 2,
        CLOCK => (l.clock.0 + l.clock.1) / 2,
        SHOWDESK => l.showdesk.0 + sc(3),
        t if (TAPP..TAPP + 100).contains(&t) => l.apps.0 + (t - TAPP) * sc(24) + sc(12),
        i if i >= 1 => l
            .btns
            .iter()
            .find(|&&(idx, _, _, _)| idx == i as usize)
            .map_or((l.taskview.1 + l.tray_cap_x) / 2, |&(_, left, right, _)| (left + right) / 2),
        _ => w / 2,
    }
}

pub(crate) fn btn_span(w: i32, i: usize) -> Option<(i32, i32)> {
    let l = layout(w);
    if i == 0 {
        return Some((0, l.start_w));
    }
    l.btns
        .iter()
        .find(|&&(idx, _, _, _)| idx == i)
        .map(|&(_, left, right, _)| (left, right))
}

/// Window title for an open Super WXP button (falls back to exe stem if title is empty).
pub(crate) unsafe fn btn_label(b: &Btn, fg: HWND) -> String {
    let target = if b.wins.contains(&fg) { Some(fg) } else { b.wins.first().copied() };
    let Some(w) = target else { return String::new() };
    let mut buf = [0u16; 256];
    let n = GetWindowTextW(w, buf.as_mut_ptr(), 256).max(0) as usize;
    let mut title = String::from_utf16_lossy(&buf[..n]).trim().to_string();
    if title.is_empty() {
        let exe = exe_of(w);
        title = std::path::Path::new(&exe)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
    }
    if b.wins.len() > 1 {
        format!("{title} ({})", b.wins.len())
    } else {
        title
    }
}

pub(crate) fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

pub(crate) unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    let d = (rad * 2.0).min(w).min(h).max(1.0);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn fill_vgrad_rect(g: *mut GpGraphics, x: i32, y: i32, w: i32, h: i32, top: u32, bot: u32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let mut br: *mut GpLineGradient = null_mut();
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

pub(crate) unsafe fn fill_vgrad_path(g: *mut GpGraphics, path: *mut GpPath, y0: i32, y1: i32, top: u32, bot: u32) {
    let mut br: *mut GpLineGradient = null_mut();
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

pub(crate) unsafe fn stroke_path(g: *mut GpGraphics, path: *mut GpPath, color: u32, width: f32) {
    let mut pen: *mut GpPen = null_mut();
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

unsafe fn start_cap_path(start_w: i32, h: i32) -> *mut GpPath {
    let arc_w = (h as f32 * 0.36).min(start_w as f32 * 0.42);
    let flat = (start_w as f32 - arc_w).max(0.0);
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathLine(path, 0.0, 0.0, flat, 0.0);
    GdipAddPathArc(path, flat - arc_w, 0.0, arc_w * 2.0, h as f32, 270.0, 180.0);
    GdipAddPathLine(path, flat, h as f32, 0.0, h as f32);
    GdipClosePathFigure(path);
    path
}

unsafe fn tray_cap_path(cap_x: i32, w: i32, h: i32) -> *mut GpPath {
    let arc_w = sc(16) as f32;
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathLine(path, w as f32, 0.0, cap_x as f32 + arc_w, 0.0);
    GdipAddPathArc(path, cap_x as f32, 0.0, arc_w * 2.0, h as f32, 270.0, -180.0);
    GdipAddPathLine(path, cap_x as f32 + arc_w, h as f32, w as f32, h as f32);
    GdipClosePathFigure(path);
    path
}

unsafe fn paint_xp_bar_bg(g: *mut GpGraphics, cr: RECT) {
    let (w, h) = (cr.right, cr.bottom);
    let y1 = (h as f32 * 0.22) as i32;
    let y2 = (h as f32 * 0.82) as i32;

    fill_vgrad_rect(g, 0, 0, w, y1.max(1), argb(rgb(64, 152, 255), 1.0), argb(rgb(24, 108, 232), 1.0));
    fill_vgrad_rect(g, 0, y1, w, (y2 - y1).max(1), argb(rgb(24, 108, 232), 1.0), argb(rgb(12, 82, 202), 1.0));
    fill_vgrad_rect(g, 0, y2, w, (h - y2).max(1), argb(rgb(12, 82, 202), 1.0), argb(rgb(6, 56, 156), 1.0));

    // Top sky highlight hairline
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(138, 202, 255), 0.85), 1.0, UnitPixel, &mut pen);
    GdipDrawLine(g, pen, 0.0, 0.0, w as f32, 0.0);
    GdipDeletePen(pen);
}

unsafe fn paint_start_cap(g: *mut GpGraphics, start_w: i32, h: i32, th: f32, tp: f32, open: bool) {
    // Soft shadow to the right of the curved dome
    let arc_w = (h as f32 * 0.36).min(start_w as f32 * 0.42);
    let flat = (start_w as f32 - arc_w).max(0.0);
    let mut sh_pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(4, 24, 72), 0.45), sc(3) as f32, UnitPixel, &mut sh_pen);
    GdipDrawArc(g, sh_pen, flat - arc_w + 1.5, 0.0, arc_w * 2.0, h as f32, -85.0, 170.0);
    GdipDeletePen(sh_pen);

    let boost = (0.18 * th + if open { 0.10 } else { 0.0 }).min(0.28);
    let press = 0.18 * tp;
    let c_top = mix(mix(rgb(112, 206, 82), rgb(150, 230, 118), boost), rgb(52, 138, 36), press);
    let c_mid = mix(mix(rgb(46, 166, 40), rgb(68, 190, 62), boost), rgb(28, 114, 24), press);
    let c_bot = mix(mix(rgb(18, 112, 18), rgb(30, 134, 28), boost), rgb(10, 72, 10), press);

    let path = start_cap_path(start_w, h);
    fill_vgrad_path(g, path, 0, h, argb(c_top, 1.0), argb(c_bot, 1.0));

    // Upper gloss highlight inside the green cap
    let gloss_h = (h as f32 * 0.44).max(4.0);
    let mut gloss_path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut gloss_path);
    let g_arc = arc_w * 0.85;
    GdipAddPathLine(gloss_path, 0.0, 1.0, flat, 1.0);
    GdipAddPathArc(gloss_path, flat - g_arc, 1.0, g_arc * 2.0, gloss_h * 1.9, 270.0, 90.0);
    GdipAddPathLine(gloss_path, flat + g_arc, gloss_h, 0.0, gloss_h);
    GdipClosePathFigure(gloss_path);
    fill_vgrad_path(g, gloss_path, 1, gloss_h as i32, argb(rgb(255, 255, 255), 0.34), argb(c_mid, 0.0));
    GdipDeletePath(gloss_path);

    // Subtle rim along the curved edge
    let mut rim_pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(188, 244, 168), 0.65), 1.0, UnitPixel, &mut rim_pen);
    GdipDrawArc(g, rim_pen, flat - arc_w - 0.5, 0.5, arc_w * 2.0, (h - 1) as f32, -88.0, 176.0);
    GdipDeletePen(rim_pen);
    GdipDeletePath(path);

    // Modern 4-color rounded Windows logo centered in the green cap
    let cx = start_w as f32 * 0.42;
    let cy = h as f32 * 0.5;
    let s = (sc(9) as f32 + 0.5) * (1.0 + 0.08 * th) * (1.0 - 0.14 * tp);
    let gap = (sc(1) as f32).max(1.2);
    let rad = sc(2) as f32;
    let quads = [
        (-1.0, -1.0, rgb(243, 83, 37)),  // Red-orange
        (0.0, -1.0, rgb(129, 188, 6)),   // Green
        (-1.0, 0.0, rgb(5, 166, 240)),   // Blue
        (0.0, 0.0, rgb(255, 186, 8)),    // Yellow
    ];
    for (dx, dy, col) in quads {
        let qx = cx + if dx < 0.0 { -s - gap } else { gap };
        let qy = cy + if dy < 0.0 { -s - gap } else { gap };
        let sh = round_path(qx + 0.6, qy + 1.0, s, s, rad);
        let mut sbr: *mut GpSolidFill = null_mut();
        GdipCreateSolidFill(argb(rgb(6, 40, 8), 0.35), &mut sbr);
        GdipFillPath(g, sbr as *mut GpBrush, sh);
        GdipDeleteBrush(sbr as *mut GpBrush);
        GdipDeletePath(sh);

        let qp = round_path(qx, qy, s, s, rad);
        fill_vgrad_path(
            g,
            qp,
            qy as i32,
            (qy + s) as i32 + 1,
            argb(mix(col, rgb(255, 255, 255), 0.18), 1.0),
            argb(mix(col, rgb(0, 0, 0), 0.10), 1.0),
        );
        GdipDeletePath(qp);
    }
}

unsafe fn paint_tray_cap(g: *mut GpGraphics, cap_x: i32, w: i32, h: i32) {
    let arc_w = sc(16) as f32;
    let mut sh_pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(4, 24, 72), 0.38), sc(3) as f32, UnitPixel, &mut sh_pen);
    GdipDrawArc(g, sh_pen, cap_x as f32 - 1.5, 0.0, arc_w * 2.0, h as f32, 95.0, 170.0);
    GdipDeletePen(sh_pen);

    let path = tray_cap_path(cap_x, w, h);
    fill_vgrad_path(
        g,
        path,
        0,
        h,
        argb(rgb(110, 198, 255), 1.0),
        argb(rgb(16, 112, 224), 1.0),
    );

    // Subtle upper sheen
    let gloss_h = (h as f32 * 0.42).max(4.0);
    fill_vgrad_rect(
        g,
        cap_x + sc(12),
        1,
        (w - cap_x - sc(12)).max(1),
        gloss_h as i32,
        argb(rgb(255, 255, 255), 0.18),
        argb(rgb(255, 255, 255), 0.0),
    );

    // Luminous rim along left curve & top edge
    let mut rim_pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(210, 240, 255), 0.72), 1.0, UnitPixel, &mut rim_pen);
    GdipDrawArc(g, rim_pen, cap_x as f32 + 0.5, 0.5, arc_w * 2.0, (h - 1) as f32, 92.0, 176.0);
    GdipDrawLine(g, rim_pen, (cap_x + sc(16)) as f32, 0.0, w as f32, 0.0);
    GdipDeletePen(rim_pen);
    GdipDeletePath(path);
}

unsafe fn paint_search_icon(g: *mut GpGraphics, r: RECT, th: f32) {
    let cx = (r.left + r.right) as f32 * 0.5 - sc(1) as f32;
    let cy = (r.top + r.bottom) as f32 * 0.5 - sc(1) as f32 - sc(1) as f32 * th;
    let rad = sc(7) as f32;

    // Angled warm gold handle (bottom-right)
    let mut hpen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(228, 178, 96), 1.0), sc(3) as f32, UnitPixel, &mut hpen);
    GdipSetPenStartCap(hpen, LineCapRound);
    GdipSetPenEndCap(hpen, LineCapRound);
    GdipDrawLine(
        g,
        hpen,
        cx + rad * 0.68,
        cy + rad * 0.68,
        cx + rad * 1.48,
        cy + rad * 1.48,
    );
    GdipDeletePen(hpen);

    // Lens fill
    let mut lbr: *mut GpLineGradient = null_mut();
    let lx = (cx - rad) as i32;
    let ly = (cy - rad) as i32;
    let ld = (rad * 2.0) as i32;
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

    // Crisp rim
    let mut rpen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(235, 250, 255), 0.92), 1.5, UnitPixel, &mut rpen);
    GdipDrawArc(g, rpen, cx - rad, cy - rad, rad * 2.0, rad * 2.0, 0.0, 360.0);
    GdipDeletePen(rpen);

    // Specular highlight dot
    let mut sbr: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb(rgb(255, 255, 255), 0.78), &mut sbr);
    GdipFillEllipse(g, sbr as *mut GpBrush, cx - rad * 0.52, cy - rad * 0.52, sc(4) as f32, sc(3) as f32);
    GdipDeleteBrush(sbr as *mut GpBrush);
}

unsafe fn paint_taskview_icon(g: *mut GpGraphics, r: RECT, th: f32) {
    let cx = (r.left + r.right) as f32 * 0.5;
    let cy = (r.top + r.bottom) as f32 * 0.5 - sc(1) as f32 * th;
    let sz = sc(12) as f32;
    let off = sc(2) as f32;
    let rad = sc(3) as f32;

    // Back translucent cyan-blue square
    let back = round_path(cx - sz * 0.5 + off, cy - sz * 0.5 - off, sz, sz, rad);
    fill_vgrad_path(
        g,
        back,
        (cy - sz) as i32,
        (cy + sz) as i32,
        argb(rgb(120, 218, 255), 0.85),
        argb(rgb(44, 152, 232), 0.85),
    );
    GdipDeletePath(back);

    // Front bright frosted white-blue square
    let front = round_path(cx - sz * 0.5 - off, cy - sz * 0.5 + off, sz, sz, rad);
    fill_vgrad_path(
        g,
        front,
        (cy - sz) as i32,
        (cy + sz) as i32,
        argb(rgb(255, 255, 255), 0.96),
        argb(rgb(184, 236, 255), 0.92),
    );
    stroke_path(g, front, argb(rgb(255, 255, 255), 0.85), 1.0);
    GdipDeletePath(front);
}

unsafe fn clock_line() -> String {
    let mut t: SYSTEMTIME = zeroed();
    GetLocalTime(&mut t);
    let (mut tb, mut db) = ([0u16; 32], [0u16; 48]);
    let tn = GetTimeFormatW(0x0400, 2, &t, null(), tb.as_mut_ptr(), 32).max(1) as usize - 1;
    let dn = GetDateFormatW(0x0400, 0, &t, wide("MMM dd yyyy").as_ptr(), db.as_mut_ptr(), 48).max(1) as usize - 1;
    format!(
        "{}  {}",
        String::from_utf16_lossy(&tb[..tn]),
        String::from_utf16_lossy(&db[..dn])
    )
}

pub(crate) unsafe fn paint(dc: HDC, cr: RECT, fonts: [HFONT; 4]) {
    let [f_txt, _f_small, f_glyph, f_bold] = fonts;
    let (w, h) = (cr.right, cr.bottom);
    let act_w = active_app();
    step_springs(act_w);
    let l = layout(w);
    let hot = HOT.get();
    let (top, bot) = (sc(3), h - sc(3));
    let mid = h / 2;

    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

        paint_xp_bar_bg(g, cr);
        paint_tray_cap(g, l.tray_cap_x, w, h);

        let start_th = hv(0, hot == 0);
        let start_tp = press_t(0);
        paint_start_cap(g, l.start_w, h, start_th, start_tp, fly::is_open(fly::Kind::Start));

        // Search & Task View
        for (key, span, is_search) in [(SEARCH, l.search, true), (TASKVIEW, l.taskview, false)] {
            let r = RECT { left: span.0, top: sc(4), right: span.1, bottom: h - sc(4) };
            let th = hv(key, hot == key);
            let tp = press_t(key);
            let k = 0.22 * th + 0.25 * tp;
            if k > 0.01 {
                fill_a(dc, r, rgb(255, 255, 255), sc(8), (k.min(1.0) * 255.0) as u8);
            }
            if is_search {
                paint_search_icon(g, r, th);
            } else {
                paint_taskview_icon(g, r, th);
            }
        }

        // App buttons: active (and its ungrouped siblings) expand full width; other open windows are half-expanded; closed pins stay icon-only
        let act_key = active_app_key(act_w);
        BTNS.with_borrow(|btns| {
            for &(i, left, right, p) in &l.btns {
                let Some(b) = btns.get(i) else { continue };
                let r = RECT { left, top, right, bottom: bot };
                let act = !act_w.is_null() && b.wins.contains(&act_w);
                let expanded = !act_w.is_null() && btn_expanded(b, act_w, act_key.as_deref());
                let att = !act && FLASH.with_borrow(|f| b.wins.iter().any(|w| f.contains(w)));
                let min = !b.wins.is_empty() && b.wins.iter().all(|&w| IsIconic(w) != 0);
                let (th, tp) = (hv(i as i32, hot == i as i32), press_t(i as i32));
                let vis = p.clamp(0.0, 1.0);
                let pill_vis = (vis / HALF_P).clamp(0.0, 1.0);
                let over = (p - 1.0).max(0.0);

                if att {
                    fill_round_grad(
                        g,
                        r,
                        sc(7) as f32,
                        argb(rgb(248, 166, 62), 0.92),
                        argb(rgb(212, 108, 22), 0.92),
                        Some(argb(rgb(255, 224, 172), 0.85)),
                    );
                } else if pill_vis > 0.02 {
                    let k = 0.22 * th + 0.25 * tp;
                    if k > 0.01 && pill_vis < 0.99 {
                        fill_a(dc, r, rgb(255, 255, 255), sc(8), (k.min(1.0) * (1.0 - pill_vis) * 255.0) as u8);
                    }
                    let (t_base, t_hot, b_base, b_hot, alpha, brd_rgb, brd_a, sheen_a) = if act {
                        (rgb(112, 178, 255), rgb(142, 198, 255), rgb(68, 136, 238), rgb(90, 154, 248), 0.98, rgb(230, 244, 255), 0.90, 0.20)
                    } else if expanded {
                        (rgb(82, 148, 242), rgb(108, 170, 250), rgb(42, 110, 218), rgb(62, 128, 232), 0.88, rgb(200, 228, 255), 0.68, 0.14)
                    } else {
                        let a = if min { 0.62 } else { 0.78 };
                        (rgb(54, 122, 224), rgb(78, 144, 238), rgb(26, 88, 194), rgb(44, 108, 212), a, rgb(154, 202, 252), 0.48, 0.10)
                    };
                    let c_top = argb(mix(mix(t_base, t_hot, th), rgb(255, 255, 255), 0.12 * tp), alpha * pill_vis);
                    let c_bot = argb(mix(mix(b_base, b_hot, th), rgb(255, 255, 255), 0.08 * tp), alpha * pill_vis);
                    let border = argb(brd_rgb, brd_a * pill_vis);
                    fill_round_grad(g, r, sc(7) as f32, c_top, c_bot, Some(border));
                    let sheen_h = ((r.bottom - r.top) as f32 * 0.42).max(3.0);
                    let sheen = round_path(r.left as f32 + 1.0, r.top as f32 + 1.0, (r.right - r.left - 2) as f32, sheen_h, sc(6) as f32);
                    fill_vgrad_path(g, sheen, r.top + 1, r.top + sheen_h as i32, argb(rgb(255, 255, 255), sheen_a * pill_vis), argb(rgb(255, 255, 255), 0.0));
                    GdipDeletePath(sheen);
                } else {
                    let k = 0.22 * th + 0.25 * tp;
                    if k > 0.01 {
                        fill_a(dc, r, rgb(255, 255, 255), sc(8), (k.min(1.0) * 255.0) as u8);
                    }
                }
                if dragging_btn() == Some(i) {
                    let dp = round_path(r.left as f32, r.top as f32, (r.right - r.left).max(1) as f32, (r.bottom - r.top).max(1) as f32, sc(7) as f32);
                    stroke_path(g, dp, argb(rgb(255, 255, 255), 0.92), 1.8);
                    GdipDeletePath(dp);
                }

                let ic = if is_explorer_btn(b) {
                    let wxp_ic = explorer_icon(icon_px().max(sc(32)));
                    if !wxp_ic.is_null() { wxp_ic } else { null_mut() }
                } else {
                    null_mut()
                };
                let ic = if !ic.is_null() {
                    ic
                } else {
                    let ic = match b.pin {
                        Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                        None => b.icon,
                    };
                    if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic }
                };
                let bw = right - left;
                let key = btn_key(b);
                let pop = 0.55 + 0.45 * appear(key);

                let closed_isz = icon_px().min(l.closed_w - sc(6)) as f32 * (1.0 - 0.18 * tp) * pop;
                let open_isz = (sc(22).min(h - sc(12))) as f32 * (1.0 - 0.14 * tp) * pop * (1.0 + 0.45 * over);
                let isz = (closed_isz + (open_isz - closed_isz) * pill_vis) as i32;
                let ix_closed = left + (l.closed_w - isz) / 2;
                let ix_open = left + sc(10);
                let ix = ix_closed + ((ix_open - ix_closed) as f32 * pill_vis).round() as i32;
                let iy_closed = mid - isz / 2 - sc(1) - (sc(1) as f32 * th) as i32;
                let iy_open = mid - isz / 2 - (sc(4) as f32 * over).round() as i32;
                let iy = iy_closed + ((iy_open - iy_closed) as f32 * pill_vis).round() as i32;

                if !ic.is_null() && isz > 0 {
                    DrawIconEx(dc, ix, iy, ic, isz, isz, 0, null_mut(), DI_NORMAL);
                }

                let tr = RECT {
                    left: ix + isz + sc(8),
                    top: r.top,
                    right: right - sc(8),
                    bottom: r.bottom,
                };
                if pill_vis > 0.25 && tr.right - tr.left >= sc(16) {
                    let title = btn_label(b, act_w);
                    let fg = if act || expanded {
                        rgb(255, 255, 255)
                    } else if min {
                        rgb(204, 228, 255)
                    } else {
                        rgb(234, 245, 255)
                    };
                    SelectObject(dc, if act { f_bold } else { f_txt });
                    text(dc, &title, tr, fg, DT_LEFT);
                }

                if !b.wins.is_empty() && pill_vis < 0.35 {
                    let fade = 1.0 - (pill_vis / 0.35);
                    let pw = sc(8);
                    let py = bot - sc(3);
                    let px = left + (bw.min(l.closed_w) - pw) / 2;
                    let (col, base_a) = if att {
                        (rgb(255, 232, 180), 235)
                    } else if min {
                        (rgb(196, 226, 255), 115)
                    } else {
                        (rgb(255, 255, 255), 225)
                    };
                    let alpha = (base_a as f32 * fade).round() as u8;
                    fill_a(dc, RECT { left: px, top: py, right: px + pw, bottom: py + sc(3) }, col, sc(3), alpha);
                    if b.wins.len() > 1 {
                        fill_a(dc, RECT { left: px + pw + sc(2), top: py, right: px + pw + sc(5), bottom: py + sc(3) }, col, sc(3), alpha);
                    }
                }
            }
        });

        GdipDeleteGraphics(g);
    }

    // Right-hand tray cap contents (white icons & text on the sky-blue cap)
    let white = rgb(255, 255, 255);
    let cell = |x0: i32, x1: i32| RECT { left: x0, top: sc(4), right: x1, bottom: h - sc(4) };
    let hov_pill = |key: i32, r: RECT| {
        let k = 0.22 * hv(key, hot == key) + 0.25 * press_t(key);
        if k > 0.01 {
            fill_a(dc, r, white, sc(7), (k.min(1.0) * 255.0) as u8);
        }
    };

    // Tray chevron + icons
    let cc = cell(l.apps.0, l.apps.0 + sc(24));
    hov_pill(TAPP, cc);
    let turn = ease(hv(TF_KEY, IsWindowVisible(TRAYFLY.get()) != 0));
    chevron(dc, (cc.left + cc.right) / 2, mid, sc(5), 180.0 * turn, white);

    let bar = bar_idx();
    TAPPS.with_borrow(|t| {
        for (k, &ix) in bar.iter().enumerate() {
            let (i, ti) = (k + 1, &t[ix]);
            let x = l.apps.0 + i as i32 * sc(24);
            hov_pill(TAPP + i as i32, cell(x, x + sc(24)));
            if !ti.icon.is_null() {
                DrawIconEx(dc, x + sc(4), mid - sc(8), ti.icon, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
            }
        }
    });

    // Settings gear
    let gr = cell(l.gear.0, l.gear.1);
    hov_pill(GEAR, gr);
    SelectObject(dc, f_glyph);
    text(dc, "\u{E713}", gr, white, DT_CENTER);

    // Language
    let lr = cell(l.lang.0, l.lang.1);
    hov_pill(LANG, lr);
    SelectObject(dc, f_txt);
    text(dc, &lang_name(), lr, white, DT_CENTER);

    // System group (wifi, volume, battery)
    let sys_left = l.wifi.0;
    let sys_right = if BAT.get().0 >= 0 { l.bat.1 } else { l.vol.1 };
    let grp = cell(sys_left, sys_right);
    let tg = hv(SYS_GRP, matches!(hot, WIFI_I | VOL_I | BAT_I) || fly::is_open(fly::Kind::Quick));
    let pg = press_t(WIFI_I).max(press_t(VOL_I)).max(press_t(BAT_I));
    let sk = 0.22 * tg + 0.25 * pg;
    if sk > 0.01 {
        fill_a(dc, grp, white, sc(7), (sk.min(1.0) * 255.0) as u8);
    }
    net_icon(dc, (l.wifi.0 + l.wifi.1) / 2, mid, sc(16), f_glyph);

    SelectObject(dc, f_glyph);
    let (vol, muted) = VOL.get();
    let vg = if muted || vol == 0 {
        "\u{E74F}"
    } else if vol < 34 {
        "\u{E993}"
    } else if vol < 67 {
        "\u{E994}"
    } else {
        "\u{E995}"
    };
    text(dc, vg, cell(l.vol.0, l.vol.1), if muted { rgb(255, 190, 190) } else { white }, DT_CENTER);

    let (pct, ac) = BAT.get();
    if pct >= 0 {
        let bx = l.bat.0 + sc(4);
        let (bw, bh, by) = (sc(20), sc(10), mid - sc(5));
        let col = if ac { rgb(170, 255, 185) } else if pct <= 15 { rgb(255, 175, 175) } else { white };
        fill(dc, RECT { left: bx, top: by, right: bx + bw, bottom: by + bh }, col, sc(3));
        fill(dc, RECT { left: bx + sc(1), top: by + sc(1), right: bx + bw - sc(1), bottom: by + bh - sc(1) }, rgb(28, 128, 232), sc(2));
        let fw = ((bw - sc(4)) * pct / 100).max(sc(1));
        fill(dc, RECT { left: bx + sc(2), top: by + sc(2), right: bx + sc(2) + fw, bottom: by + bh - sc(2) }, col, sc(1));
        fill(dc, RECT { left: bx + bw + sc(1), top: by + sc(3), right: bx + bw + sc(3), bottom: by + bh - sc(3) }, col, sc(1));
        SelectObject(dc, f_txt);
        text(dc, &format!("{pct}%"), cell(bx + bw + sc(6), l.bat.1), white, DT_LEFT);
    }

    // Thin translucent white divider before clock
    fill_a(
        dc,
        RECT { left: l.div_x, top: mid - sc(8), right: l.div_x + 1, bottom: mid + sc(8) },
        white,
        0,
        120,
    );

    // Single-line clock + date
    let cb = cell(l.clock.0, l.clock.1);
    let ck = 0.22 * hv(CLOCK, hot == CLOCK || fly::is_open(fly::Kind::Cal)) + 0.25 * press_t(CLOCK);
    if ck > 0.01 {
        fill_a(dc, cb, white, sc(7), (ck.min(1.0) * 255.0) as u8);
    }
    SelectObject(dc, f_txt);
    text(dc, &clock_line(), cb, white, DT_CENTER);
}


// ---------- Super WXP Start Menu ----------

pub(crate) const WXP_START_W: i32 = 540;
pub(crate) const WXP_START_H: i32 = 656;
pub(crate) const WXP_ROWS: usize = 11;
pub(crate) const WXP_SPLIT: i32 = 248;
pub(crate) const WXP_HEAD_H: i32 = 68;
pub(crate) const WXP_FOOT_H: i32 = 54;

pub(crate) unsafe fn fill_solid_path(g: *mut GpGraphics, path: *mut GpPath, color: u32) {
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(color, &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
}

unsafe fn fill_solid_rect(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, rad: f32, color: u32, border: Option<u32>) {
    let p = round_path(x, y, w, h, rad);
    fill_solid_path(g, p, color);
    if let Some(bc) = border {
        stroke_path(g, p, bc, 1.0);
    }
    GdipDeletePath(p);
}

/// Two-column modern XP Start Menu background: glossy blue header/footer, royal-blue left column,
/// and frosted sky-blue right column.
pub(crate) unsafe fn paint_start_frame(dc: HDC, cr: RECT) {
    let (w, h) = (cr.right, cr.bottom);
    let (head_h, foot_y, split) = (sc(WXP_HEAD_H), h - sc(WXP_FOOT_H), sc(WXP_SPLIT));
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

    // Top glossy Luna blue header
    fill_vgrad_rect(g, 0, 0, w, head_h, argb(rgb(46, 146, 246), 1.0), argb(rgb(14, 96, 204), 1.0));
    fill_vgrad_rect(g, 0, 0, w, sc(18), argb(rgb(255, 255, 255), 0.16), argb(rgb(255, 255, 255), 0.0));

    // Left column (royal XP blue)
    let mid_y = head_h + (foot_y - head_h) / 2;
    fill_vgrad_rect(g, 0, head_h, split, mid_y - head_h, argb(rgb(62, 152, 246), 1.0), argb(rgb(28, 118, 224), 1.0));
    fill_vgrad_rect(g, 0, mid_y, split, foot_y - mid_y, argb(rgb(28, 118, 224), 1.0), argb(rgb(12, 78, 174), 1.0));

    // Right column (frosted sky-blue)
    fill_vgrad_rect(
        g,
        split,
        head_h,
        w - split,
        mid_y - head_h,
        argb(rgb(235, 244, 254), 1.0),
        argb(rgb(191, 221, 251), 1.0),
    );
    fill_vgrad_rect(
        g,
        split,
        mid_y,
        w - split,
        foot_y - mid_y,
        argb(rgb(191, 221, 251), 1.0),
        argb(rgb(150, 195, 246), 1.0),
    );

    // Bottom glossy blue footer
    fill_vgrad_rect(g, 0, foot_y, w, h - foot_y, argb(rgb(31, 126, 235), 1.0), argb(rgb(10, 84, 196), 1.0));

    // Crisp seam hairlines
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(124, 198, 255), 0.72), 1.0, UnitPixel, &mut pen);
    GdipDrawLine(g, pen, 0.0, head_h as f32, w as f32, head_h as f32);
    GdipDrawLine(g, pen, 0.0, foot_y as f32, w as f32, foot_y as f32);
    GdipSetPenColor(pen, argb(rgb(255, 255, 255), 0.55));
    GdipDrawLine(g, pen, split as f32, head_h as f32, split as f32, foot_y as f32);

    // Outer luminous border
    let outer = round_path(0.5, 0.5, (w - 1) as f32, (h - 1) as f32, sc(14) as f32);
    GdipSetPenColor(pen, argb(rgb(118, 198, 255), 0.85));
    GdipDrawPath(g, pen, outer);
    GdipDeletePath(outer);
    GdipDeletePen(pen);
    GdipDeleteGraphics(g);
}

/// Header: avatar + username/subtitle on the left, frosted search field on the right.
pub(crate) unsafe fn paint_start_header(dc: HDC, w: i32, query: &str, sel_all: bool, kb_hot: bool, fonts: [HFONT; 4]) {
    let [f_txt, f_small, f_glyph, f_title] = fonts;
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

        // User avatar tile
        let (ax, ay, asz) = (sc(14) as f32, sc(10) as f32, sc(48) as f32);
        let av = round_path(ax, ay, asz, asz, sc(6) as f32);
        fill_vgrad_path(g, av, ay as i32, (ay + asz) as i32, argb(rgb(24, 72, 138), 1.0), argb(rgb(10, 28, 62), 1.0));
        stroke_path(g, av, argb(rgb(218, 240, 255), 0.90), 1.5);
        GdipDeletePath(av);

        // Stylized glowing user silhouette inside avatar
        let mut sbr: *mut GpSolidFill = null_mut();
        GdipCreateSolidFill(argb(rgb(120, 206, 255), 0.92), &mut sbr);
        let head_d = sc(14) as f32;
        GdipFillEllipse(g, sbr as *mut GpBrush, ax + (asz - head_d) * 0.5, ay + sc(9) as f32, head_d, head_d);
        let body = round_path(ax + sc(10) as f32, ay + sc(26) as f32, asz - sc(20) as f32, sc(16) as f32, sc(8) as f32);
        GdipFillPath(g, sbr as *mut GpBrush, body);
        GdipDeletePath(body);
        GdipDeleteBrush(sbr as *mut GpBrush);

        // Frosted search box
        let (sx, sy, sw, sh) = (sc(254) as f32, sc(17) as f32, (w - sc(270)) as f32, sc(34) as f32);
        let sb = round_path(sx, sy, sw, sh, sc(7) as f32);
        fill_vgrad_path(g, sb, sy as i32, (sy + sh) as i32, argb(rgb(255, 255, 255), 0.24), argb(rgb(220, 238, 255), 0.16));
        stroke_path(g, sb, argb(rgb(190, 228, 255), 0.58), 1.0);
        GdipDeletePath(sb);

        paint_search_icon(g, RECT { left: sc(260), top: sc(19), right: sc(284), bottom: sc(49) }, 0.0);
        GdipDeleteGraphics(g);
    }

    let user = std::env::var("USERNAME").unwrap_or_else(|_| "User".into());
    SelectObject(dc, f_title);
    text(dc, &user, RECT { left: sc(74), top: sc(12), right: sc(244), bottom: sc(36) }, rgb(255, 255, 255), DT_LEFT);
    SelectObject(dc, f_small);
    text(
        dc,
        t!("Администратор", "Administrator", ja: "管理者", pt: "Administrador", zh: "管理员"),
        RECT { left: sc(74), top: sc(35), right: sc(244), bottom: sc(54) },
        rgb(194, 226, 255),
        DT_LEFT,
    );

    SelectObject(dc, f_txt);
    let qrc = RECT { left: sc(290), top: sc(17), right: w - sc(50), bottom: sc(51) };
    if query.is_empty() {
        text(
            dc,
            t!("Быстрый поиск", "Search something quick", ja: "クイック検索", pt: "Pesquisa rápida", zh: "快速搜索"),
            qrc,
            rgb(218, 238, 255),
            DT_LEFT,
        );
    } else {
        text(dc, query, qrc, if sel_all { rgb(170, 255, 190) } else { rgb(255, 255, 255) }, DT_LEFT);
    }

    let kr = RECT { left: w - sc(48), top: sc(20), right: w - sc(20), bottom: sc(48) };
    if kb_hot {
        fill_a(dc, kr, rgb(255, 255, 255), sc(7), 56);
    }
    SelectObject(dc, f_glyph);
    text(dc, "\u{E765}", kr, rgb(230, 244, 255), DT_CENTER);
}

/// Left column section header ("Pinned programs" / "All ->").
pub(crate) unsafe fn paint_start_left_head(
    dc: HDC,
    showing_all: bool,
    searching: bool,
    all_hot: bool,
    all_rc: RECT,
    f_semi: HFONT,
    f_small: HFONT,
) {
    let title = if searching {
        t!("Результаты", "Results", ja: "検索結果", pt: "Resultados", zh: "搜索结果")
    } else if showing_all {
        t!("Все приложения", "All apps", ja: "すべてのアプリ", pt: "Todos os apps", zh: "所有应用")
    } else {
        t!("Закреплённые", "Pinned programs", ja: "ピン留め済み", pt: "Fixados", zh: "已固定")
    };
    SelectObject(dc, f_semi);
    text(dc, title, RECT { left: sc(16), top: sc(78), right: sc(172), bottom: sc(104) }, rgb(255, 255, 255), DT_LEFT);

    if searching {
        return;
    }
    if all_hot {
        fill_a(dc, all_rc, rgb(255, 255, 255), sc(8), 46);
    }
    let label = if showing_all {
        t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回")
    } else {
        t!("Все", "All", ja: "すべて", pt: "Todos", zh: "全部")
    };
    SelectObject(dc, f_small);
    text(
        dc,
        label,
        RECT { left: all_rc.left + sc(4), top: all_rc.top, right: all_rc.right - sc(24), bottom: all_rc.bottom },
        rgb(228, 242, 255),
        DT_RIGHT,
    );

    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        let d = sc(16) as f32;
        let cx = all_rc.right as f32 - sc(12) as f32;
        let cy = (all_rc.top + all_rc.bottom) as f32 * 0.5;
        let mut br: *mut GpLineGradient = null_mut();
        GdipCreateLineBrushI(
            &Point { X: (cx - d * 0.5) as i32, Y: (cy - d * 0.5) as i32 },
            &Point { X: (cx - d * 0.5) as i32, Y: (cy + d * 0.5) as i32 + 1 },
            argb(rgb(138, 206, 255), 0.95),
            argb(rgb(28, 108, 224), 0.95),
            WrapModeTileFlipXY,
            &mut br,
        );
        GdipFillEllipse(g, br as *mut GpBrush, cx - d * 0.5, cy - d * 0.5, d, d);
        GdipDeleteBrush(br as *mut GpBrush);

        let mut pen: *mut GpPen = null_mut();
        GdipCreatePen1(argb(rgb(255, 255, 255), 0.92), 1.4, UnitPixel, &mut pen);
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        let dir = if showing_all { -1.0 } else { 1.0 };
        GdipDrawLine(g, pen, cx - sc(3) as f32 * dir, cy, cx + sc(3) as f32 * dir, cy);
        GdipDrawLine(g, pen, cx + sc(1) as f32 * dir, cy - sc(3) as f32, cx + sc(3) as f32 * dir, cy);
        GdipDrawLine(g, pen, cx + sc(1) as f32 * dir, cy + sc(3) as f32, cx + sc(3) as f32 * dir, cy);
        GdipDeletePen(pen);
        GdipDeleteGraphics(g);
    }
}

unsafe fn paint_xp_folder(g: *mut GpGraphics, cx: f32, cy: f32, kind: u8) {
    let fw = sc(32) as f32;
    let fh = sc(24) as f32;
    let x = cx - fw * 0.5;
    let y = cy - fh * 0.5 + sc(1) as f32;

    // Back tab
    let tab = round_path(x, y - sc(4) as f32, fw * 0.45, sc(10) as f32, sc(3) as f32);
    fill_vgrad_path(g, tab, (y - sc(4) as f32) as i32, (y + sc(6) as f32) as i32, argb(rgb(246, 206, 94), 1.0), argb(rgb(218, 166, 48), 1.0));
    GdipDeletePath(tab);

    // Folder body
    let body = round_path(x, y, fw, fh, sc(4) as f32);
    fill_vgrad_path(g, body, y as i32, (y + fh) as i32, argb(rgb(255, 228, 126), 1.0), argb(rgb(232, 174, 46), 1.0));
    stroke_path(g, body, argb(rgb(198, 142, 28), 0.7), 1.0);
    GdipDeletePath(body);

    // Subtle badge matching the reference image
    let bx = cx + sc(5) as f32;
    let by = cy + sc(2) as f32;
    let bd = sc(14) as f32;
    match kind {
        0 => {
            // Documents: blue return/page accent
            let p = round_path(bx - bd * 0.5, by - bd * 0.5, bd, bd, bd * 0.5);
            fill_vgrad_path(g, p, (by - bd * 0.5) as i32, (by + bd * 0.5) as i32, argb(rgb(96, 186, 255), 0.96), argb(rgb(24, 108, 218), 0.96));
            stroke_path(g, p, argb(rgb(255, 255, 255), 0.85), 1.0);
            GdipDeletePath(p);
        }
        1 => {
            // Downloads: green circle with white down arrow
            let p = round_path(bx - bd * 0.5, by - bd * 0.5, bd, bd, bd * 0.5);
            fill_vgrad_path(g, p, (by - bd * 0.5) as i32, (by + bd * 0.5) as i32, argb(rgb(112, 216, 86), 0.98), argb(rgb(32, 152, 32), 0.98));
            stroke_path(g, p, argb(rgb(255, 255, 255), 0.85), 1.0);
            GdipDeletePath(p);
            let mut pen: *mut GpPen = null_mut();
            GdipCreatePen1(argb(rgb(255, 255, 255), 0.95), 1.6, UnitPixel, &mut pen);
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawLine(g, pen, bx, by - sc(3) as f32, bx, by + sc(3) as f32);
            GdipDrawLine(g, pen, bx - sc(3) as f32, by + sc(1) as f32, bx, by + sc(3) as f32);
            GdipDrawLine(g, pen, bx + sc(3) as f32, by + sc(1) as f32, bx, by + sc(3) as f32);
            GdipDeletePen(pen);
        }
        _ => {
            // Pictures: cyan glass lens badge
            let p = round_path(bx - bd * 0.5, by - bd * 0.5, bd, bd, bd * 0.5);
            fill_vgrad_path(g, p, (by - bd * 0.5) as i32, (by + bd * 0.5) as i32, argb(rgb(168, 236, 255), 0.96), argb(rgb(48, 166, 228), 0.96));
            stroke_path(g, p, argb(rgb(255, 255, 255), 0.9), 1.0);
            GdipDeletePath(p);
        }
    }
}

unsafe fn paint_xp_misc_icon(g: *mut GpGraphics, cx: f32, cy: f32, kind: u8) {
    match kind {
        0 => {
            // My PC: modern blue display monitor
            let (mw, mh) = (sc(30) as f32, sc(21) as f32);
            let mx = cx - mw * 0.5;
            let my = cy - mh * 0.5 - sc(2) as f32;
            let frame = round_path(mx, my, mw, mh, sc(3) as f32);
            fill_solid_path(g, frame, argb(rgb(64, 84, 112), 1.0));
            GdipDeletePath(frame);
            let scr = round_path(mx + 2.0, my + 2.0, mw - 4.0, mh - 4.0, sc(2) as f32);
            fill_vgrad_path(g, scr, my as i32, (my + mh) as i32, argb(rgb(122, 214, 255), 1.0), argb(rgb(28, 128, 228), 1.0));
            GdipDeletePath(scr);
            fill_solid_rect(g, cx - sc(3) as f32, my + mh, sc(6) as f32, sc(4) as f32, 1.0, argb(rgb(112, 134, 160), 1.0), None);
            fill_solid_rect(g, cx - sc(8) as f32, my + mh + sc(3) as f32, sc(16) as f32, sc(2) as f32, 1.0, argb(rgb(96, 116, 144), 1.0), None);
        }
        1 => {
            // Desktop: clean mini window card with blue top bar
            let (dw, dh) = (sc(30) as f32, sc(22) as f32);
            let dx = cx - dw * 0.5;
            let dy = cy - dh * 0.5;
            let card = round_path(dx, dy, dw, dh, sc(3) as f32);
            fill_vgrad_path(g, card, dy as i32, (dy + dh) as i32, argb(rgb(245, 250, 255), 1.0), argb(rgb(198, 224, 248), 1.0));
            stroke_path(g, card, argb(rgb(120, 172, 228), 0.8), 1.0);
            GdipDeletePath(card);
            fill_solid_rect(g, dx + 2.0, dy + 2.0, dw - 4.0, sc(6) as f32, 1.5, argb(rgb(42, 134, 236), 1.0), None);
        }
        _ => {
            // Recycle Bin: translucent icy basket
            let (bw, bh) = (sc(22) as f32, sc(24) as f32);
            let bx = cx - bw * 0.5;
            let by = cy - bh * 0.5 + sc(1) as f32;
            let bin = round_path(bx, by, bw, bh, sc(4) as f32);
            fill_vgrad_path(g, bin, by as i32, (by + bh) as i32, argb(rgb(236, 246, 255), 0.92), argb(rgb(168, 204, 240), 0.92));
            stroke_path(g, bin, argb(rgb(112, 158, 208), 0.78), 1.0);
            GdipDeletePath(bin);
            fill_solid_rect(g, bx - sc(2) as f32, by - sc(2) as f32, bw + sc(4) as f32, sc(4) as f32, 2.0, argb(rgb(198, 224, 250), 0.96), Some(argb(rgb(112, 158, 208), 0.75)));
        }
    }
}

unsafe fn paint_xp_quick_icon(g: *mut GpGraphics, cx: f32, cy: f32, kind: u8) {
    match kind {
        0 => {
            // Settings gear
            let d = sc(20) as f32;
            let p = round_path(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5);
            fill_vgrad_path(g, p, (cy - d * 0.5) as i32, (cy + d * 0.5) as i32, argb(rgb(176, 186, 198), 1.0), argb(rgb(104, 114, 128), 1.0));
            stroke_path(g, p, argb(rgb(78, 88, 102), 0.8), 1.0);
            GdipDeletePath(p);
            let inner = round_path(cx - sc(4) as f32, cy - sc(4) as f32, sc(8) as f32, sc(8) as f32, sc(4) as f32);
            fill_vgrad_path(g, inner, (cy - 4.0) as i32, (cy + 4.0) as i32, argb(rgb(120, 196, 255), 1.0), argb(rgb(42, 118, 208), 1.0));
            GdipDeletePath(inner);
        }
        1 => {
            // Run: modern XP green launch circle + arrow
            let d = sc(20) as f32;
            let p = round_path(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5);
            fill_vgrad_path(g, p, (cy - d * 0.5) as i32, (cy + d * 0.5) as i32, argb(rgb(112, 214, 86), 1.0), argb(rgb(28, 146, 30), 1.0));
            stroke_path(g, p, argb(rgb(255, 255, 255), 0.75), 1.0);
            GdipDeletePath(p);
            let mut pen: *mut GpPen = null_mut();
            GdipCreatePen1(argb(rgb(255, 255, 255), 0.96), 1.8, UnitPixel, &mut pen);
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawLine(g, pen, cx - sc(4) as f32, cy, cx + sc(4) as f32, cy);
            GdipDrawLine(g, pen, cx + sc(1) as f32, cy - sc(3) as f32, cx + sc(4) as f32, cy);
            GdipDrawLine(g, pen, cx + sc(1) as f32, cy + sc(3) as f32, cx + sc(4) as f32, cy);
            GdipDeletePen(pen);
        }
        _ => {
            // Control Panel: glossy blue orb with sliders mark
            let d = sc(20) as f32;
            let p = round_path(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5);
            fill_vgrad_path(g, p, (cy - d * 0.5) as i32, (cy + d * 0.5) as i32, argb(rgb(112, 194, 255), 1.0), argb(rgb(22, 102, 214), 1.0));
            stroke_path(g, p, argb(rgb(255, 255, 255), 0.78), 1.0);
            GdipDeletePath(p);
            let mut pen: *mut GpPen = null_mut();
            GdipCreatePen1(argb(rgb(255, 255, 255), 0.94), 1.6, UnitPixel, &mut pen);
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawLine(g, pen, cx - sc(4) as f32, cy - sc(2) as f32, cx + sc(4) as f32, cy - sc(2) as f32);
            GdipDrawLine(g, pen, cx - sc(4) as f32, cy + sc(2) as f32, cx + sc(4) as f32, cy + sc(2) as f32);
            GdipDeletePen(pen);
        }
    }
}

/// Right column: "For you" live summary card, "Shortcuts", "Miscellaneous", and Settings/Run/Control Panel links.
pub(crate) unsafe fn paint_start_right(dc: HDC, w: i32, hot_id: Option<&str>, fonts: [HFONT; 4]) {
    let [_f_txt, f_small, _f_glyph, f_semi] = fonts;
    let ink = rgb(20, 36, 62);
    let dim_ink = rgb(78, 104, 138);

    SelectObject(dc, f_semi);
    text(dc, t!("Для вас", "For you", ja: "おすすめ", pt: "Para você", zh: "为你推荐"), RECT { left: sc(264), top: sc(78), right: w - sc(16), bottom: sc(104) }, ink, DT_LEFT);

    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

        // Card 1: For you / Today
        fill_solid_rect(g, sc(262) as f32, sc(108) as f32, (w - sc(276)) as f32, sc(98) as f32, sc(10) as f32, argb(rgb(255, 255, 255), 0.66), Some(argb(rgb(255, 255, 255), 0.85)));
        // Calendar badge inside Card 1
        fill_solid_rect(g, sc(274) as f32, sc(120) as f32, sc(18) as f32, sc(18) as f32, sc(4) as f32, argb(rgb(42, 132, 236), 0.95), None);
        // Glossy blue Calendar button inside Card 1
        let cal_hot = hot_id == Some("calendar");
        let cal_rc = RECT { left: sc(398), top: sc(170), right: w - sc(26), bottom: sc(196) };
        fill_round_grad(
            g,
            cal_rc,
            sc(5) as f32,
            argb(if cal_hot { rgb(84, 168, 255) } else { rgb(48, 140, 242) }, 1.0),
            argb(if cal_hot { rgb(32, 114, 218) } else { rgb(18, 92, 198) }, 1.0),
            Some(argb(rgb(180, 224, 255), 0.8)),
        );

        // Card 2: Shortcuts
        fill_solid_rect(g, sc(262) as f32, sc(216) as f32, (w - sc(276)) as f32, sc(112) as f32, sc(10) as f32, argb(rgb(255, 255, 255), 0.62), Some(argb(rgb(255, 255, 255), 0.82)));
        for (idx, tag) in [(0u8, "documents"), (1, "downloads"), (2, "pictures")] {
            let tx = sc(270 + idx as i32 * 84);
            if hot_id == Some(tag) {
                fill_solid_rect(g, tx as f32, sc(248) as f32, sc(80) as f32, sc(72) as f32, sc(8) as f32, argb(rgb(56, 148, 248), 0.18), Some(argb(rgb(56, 148, 248), 0.35)));
            }
            paint_xp_folder(g, tx as f32 + sc(40) as f32, sc(274) as f32, idx);
        }

        // Card 3: Miscellaneous
        fill_solid_rect(g, sc(262) as f32, sc(338) as f32, (w - sc(276)) as f32, sc(112) as f32, sc(10) as f32, argb(rgb(255, 255, 255), 0.62), Some(argb(rgb(255, 255, 255), 0.82)));
        for (idx, tag) in [(0u8, "mypc"), (1, "desktop"), (2, "recycle")] {
            let tx = sc(270 + idx as i32 * 84);
            if hot_id == Some(tag) {
                fill_solid_rect(g, tx as f32, sc(370) as f32, sc(80) as f32, sc(72) as f32, sc(8) as f32, argb(rgb(56, 148, 248), 0.18), Some(argb(rgb(56, 148, 248), 0.35)));
            }
            paint_xp_misc_icon(g, tx as f32 + sc(40) as f32, sc(396) as f32, idx);
        }

        // Bottom 3 quick links
        for (idx, tag) in [(0u8, "settings"), (1, "run"), (2, "control")] {
            let ly = sc(462 + idx as i32 * 42);
            if hot_id == Some(tag) {
                fill_solid_rect(g, sc(262) as f32, ly as f32, (w - sc(276)) as f32, sc(40) as f32, sc(8) as f32, argb(rgb(255, 255, 255), 0.45), Some(argb(rgb(255, 255, 255), 0.72)));
            }
            paint_xp_quick_icon(g, sc(282) as f32, (ly + sc(20)) as f32, idx);
        }

        GdipDeleteGraphics(g);
    }

    // Card 1 text (today's date + system status)
    let mut t: SYSTEMTIME = zeroed();
    GetLocalTime(&mut t);
    let mut db = [0u16; 64];
    let dn = GetDateFormatW(0x0400, 2, &t, null(), db.as_mut_ptr(), 64).max(1) as usize - 1;
    let date_str = String::from_utf16_lossy(&db[..dn]);
    let mut tb = [0u16; 32];
    let tn = GetTimeFormatW(0x0400, 2, &t, null(), tb.as_mut_ptr(), 32).max(1) as usize - 1;
    let time_str = String::from_utf16_lossy(&tb[..tn]);

    SelectObject(dc, f_semi);
    text(dc, &date_str, RECT { left: sc(298), top: sc(118), right: w - sc(24), bottom: sc(140) }, ink, DT_LEFT);

    let net_str = match net() {
        Link::Wifi(q) => tf!("Wi‑Fi {q}%", "Wi‑Fi {q}%", ja: "Wi‑Fi {q}%", pt: "Wi‑Fi {q}%", zh: "Wi‑Fi {q}%"),
        Link::NoInternet(_) => t!("Sem internet", "No internet", ja: "インターネットなし", pt: "Sem internet", zh: "无网络").into(),
        Link::Cable => t!("Cabo conectado", "Cable connected", ja: "有線接続", pt: "Cabo conectado", zh: "已连接网线").into(),
        Link::Offline => t!("Desconectado", "Offline", ja: "未接続", pt: "Offline", zh: "离线").into(),
    };
    let bat_str = match BAT.get() {
        (p, true) if p >= 0 => format!(" · {p}% ⚡"),
        (p, false) if p >= 0 => format!(" · {p}%"),
        _ => String::new(),
    };
    SelectObject(dc, f_small);
    text(dc, &format!("{time_str} · {net_str}{bat_str}"), RECT { left: sc(274), top: sc(144), right: w - sc(24), bottom: sc(166) }, dim_ink, DT_LEFT);
    text(dc, t!("Открыть", "Calendar", ja: "カレンダー", pt: "Calendário", zh: "日历"), RECT { left: sc(398), top: sc(170), right: w - sc(26), bottom: sc(196) }, rgb(255, 255, 255), DT_CENTER);

    // Card 2 labels
    SelectObject(dc, f_semi);
    text(dc, t!("Ярлыки", "Shortcuts", ja: "ショートカット", pt: "Atalhos", zh: "快捷方式"), RECT { left: sc(274), top: sc(224), right: w - sc(24), bottom: sc(246) }, ink, DT_LEFT);
    SelectObject(dc, f_small);
    for (idx, lbl) in [
        t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档"),
        t!("Загрузки", "Downloads", ja: "ダウンロード", pt: "Downloads", zh: "下载"),
        t!("Картинки", "Pictures", ja: "ピクチャ", pt: "Imagens", zh: "图片"),
    ]
    .into_iter()
    .enumerate()
    {
        let tx = sc(270 + idx as i32 * 84);
        text(dc, lbl, RECT { left: tx, top: sc(298), right: tx + sc(80), bottom: sc(318) }, ink, DT_CENTER);
    }

    // Card 3 labels
    SelectObject(dc, f_semi);
    text(dc, t!("Разное", "Miscellaneous", ja: "その他", pt: "Diversos", zh: "其他"), RECT { left: sc(274), top: sc(346), right: w - sc(24), bottom: sc(368) }, ink, DT_LEFT);
    SelectObject(dc, f_small);
    for (idx, lbl) in [
        t!("Мой ПК", "My PC", ja: "PC", pt: "Meu PC", zh: "此电脑"),
        t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de Trab.", zh: "桌面"),
        t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站"),
    ]
    .into_iter()
    .enumerate()
    {
        let tx = sc(270 + idx as i32 * 84);
        text(dc, lbl, RECT { left: tx, top: sc(420), right: tx + sc(80), bottom: sc(440) }, ink, DT_CENTER);
    }

    // Bottom 3 quick link labels
    SelectObject(dc, f_semi);
    for (idx, lbl) in [
        t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置"),
        t!("Выполнить…", "Run...", ja: "ファイル名を指定して実行…", pt: "Executar...", zh: "运行..."),
        t!("Панель управления", "Control Panel", ja: "コントロール パネル", pt: "Painel de Controle", zh: "控制面板"),
    ]
    .into_iter()
    .enumerate()
    {
        let ly = sc(462 + idx as i32 * 42);
        text(dc, lbl, RECT { left: sc(304), top: ly, right: w - sc(20), bottom: ly + sc(40) }, ink, DT_LEFT);
    }
}

/// Footer: Sleep/Restart icon buttons on the left, Shutdown & Lock This PC pill buttons on the right.
pub(crate) unsafe fn paint_start_footer(
    dc: HDC,
    w: i32,
    h: i32,
    confirm: i32,
    hot_pow: Option<u8>,
    f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
) {
    let white = rgb(255, 255, 255);
    let draw_pill = |rc: RECT, glyph: &str, label: &str, hot: bool, armed: bool| {
        if hot || armed {
            fill_a(dc, rc, if armed { BAD } else { white }, sc(8), if armed { 210 } else { 52 });
        }
        let icon_box = RECT { left: rc.left, top: rc.top + sc(1), right: rc.left + sc(34), bottom: rc.bottom - sc(1) };
        fill_a(dc, icon_box, if armed { BAD } else { white }, sc(7), if armed { 230 } else if hot { 82 } else { 54 });
        SelectObject(dc, f_glyph);
        text(dc, glyph, icon_box, white, DT_CENTER);
        if !label.is_empty() {
            SelectObject(dc, f_txt);
            text(dc, label, RECT { left: icon_box.right + sc(8), top: rc.top, right: rc.right - sc(4), bottom: rc.bottom }, white, DT_LEFT);
        }
    };

    if confirm == 2 || confirm == 3 {
        let msg = if confirm == 2 {
            t!("Нажмите ещё раз для перезагрузки", "Click again to restart", ja: "もう一度クリックで再起動", pt: "Clique de novo para reiniciar", zh: "再次点击以重启")
        } else {
            t!("Нажмите ещё раз для выключения", "Click again to shut down", ja: "もう一度クリックでシャットダウン", pt: "Clique de novo para desligar", zh: "再次点击以关机")
        };
        SelectObject(dc, f_small);
        text(dc, msg, RECT { left: sc(16), top: h - sc(44), right: sc(240), bottom: h - sc(10) }, rgb(255, 232, 180), DT_LEFT);
    } else {
        draw_pill(RECT { left: sc(16), top: h - sc(44), right: sc(50), bottom: h - sc(10) }, "\u{E708}", "", hot_pow == Some(1), false);
        draw_pill(RECT { left: sc(56), top: h - sc(44), right: sc(90), bottom: h - sc(10) }, "\u{E777}", "", hot_pow == Some(2), false);
    }

    draw_pill(
        RECT { left: sc(246), top: h - sc(45), right: sc(376), bottom: h - sc(9) },
        "\u{E7E8}",
        t!("Выключение", "Shutdown", ja: "シャットダウン", pt: "Desligar", zh: "关机"),
        hot_pow == Some(3),
        confirm == 3,
    );
    draw_pill(
        RECT { left: sc(386), top: h - sc(45), right: sc(524), bottom: h - sc(9) },
        "\u{E72E}",
        t!("Блокировка", "Lock This PC", ja: "PC をロック", pt: "Bloquear PC", zh: "锁定电脑"),
        hot_pow == Some(0),
        false,
    );
    let _ = w;
}
