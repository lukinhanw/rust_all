//! The W12 Start menu: a narrow rail on the left (the user's picture, Start, Apps, Create, a folder, Settings, power) and
//! a light page beside it: a search field, the apps used recently, two cards (the date, time and the PC's status; the
//! last file opened) and two app folders ("Essentials": the apps pinned to Start; "Most used": counted launches).
//! Typing searches every app; Apps lists them all; Create offers a few quick new things.
use super::*;
use crate::wxp::{argb, fill_solid_path, round_path, stroke_path};
use windows_sys::Win32::Graphics::GdiPlus::*;

pub(super) const W: i32 = 700;
pub(super) const H: i32 = 680;
const X0: i32 = 108; // the page's left edge (right of the rail)
const XR: i32 = W - 24; // its right edge
const XM: i32 = (X0 + XR) / 2; // between the two cards / folders
const LIST_ROWS: usize = 11;

static LAST_FILE: Mutex<Option<(String, String)>> = Mutex::new(None);
static LAST_FILE_GEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static AVATAR_PTR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RECENT_NAMES: Mutex<Option<Vec<String>>> = Mutex::new(None);

thread_local! {
    static PAGE: Cell<u8> = const { Cell::new(0) }; // 0 Start, 1 every app, 2 Create
    static POW: Cell<bool> = const { Cell::new(false) }; // the power choices are open
}

/// Start just opened: back to the first page, and the newest file looked up in the background.
pub(super) fn on_open() {
    PAGE.set(0);
    POW.set(false);
    let gen_ = LAST_FILE_GEN.fetch_add(1, Relaxed) + 1;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let found = last_file();
        if LAST_FILE_GEN.load(Relaxed) == gen_ {
            *LAST_FILE.lock().unwrap() = found;
            super::invalidate_open_fly();
        }
    });
}

/// Every app is listed (the Apps page), instead of only the ones pinned to Start.
pub(super) fn all_apps() -> bool {
    PAGE.get() == 1
}

/// The search or the app list is on screen (the arrow keys, Enter and the wheel move in it).
fn listing() -> bool {
    PAGE.get() == 1 || QUERY.with_borrow(|q| !q.is_empty())
}

// ---------- what is shown ----------

/// The newest file in the user's Recent folder that still exists: (its path, its name).
unsafe fn last_file() -> Option<(String, String)> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Recent");
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir).ok()?.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(20).find_map(|(_, p)| {
        let target = lnk_target(&wide(&p.to_string_lossy()));
        let t = std::path::Path::new(&target);
        (!target.is_empty() && t.is_file()).then(|| (target.clone(), p.file_stem().unwrap_or_default().to_string_lossy().into_owned()))
    })
}

fn recent_file() -> PathBuf {
    appdata_file("topbar-recent.txt")
}

fn recent_names() -> Vec<String> {
    RECENT_NAMES
        .lock()
        .unwrap()
        .get_or_insert_with(|| std::fs::read_to_string(recent_file()).unwrap_or_default().lines().map(str::to_string).collect())
        .clone()
}

/// Remembers an app launch (by name) for "Recently used": newest first, at most 24.
pub(crate) fn note_launch(name: &str) {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return;
    }
    let mut g = RECENT_NAMES.lock().unwrap();
    let v = g.get_or_insert_with(|| std::fs::read_to_string(recent_file()).unwrap_or_default().lines().map(str::to_string).collect());
    v.retain(|l| !l.is_empty() && *l != name);
    v.insert(0, name);
    v.truncate(24);
    let _ = std::fs::write(recent_file(), v.join("\n") + "\n");
}

fn by_name(apps: &[(String, Vec<u16>)], name: &str) -> Option<usize> {
    apps.iter().position(|a| a.0.eq_ignore_ascii_case(name))
}

/// The most launched apps (indexes into APPS), at most `n`.
fn most_used(n: usize) -> Vec<usize> {
    let apps = APPS.lock().unwrap();
    let mut v: Vec<(u32, usize)> = apps.iter().enumerate().map(|(i, a)| (uses(&a.0.to_lowercase()), i)).filter(|x| x.0 > 0).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(n).map(|x| x.1).collect()
}

/// The apps opened last, then the most used ones until there are six.
fn recent_apps() -> Vec<usize> {
    let names = recent_names();
    let mut v: Vec<usize> = {
        let apps = APPS.lock().unwrap();
        names.iter().filter_map(|n| by_name(&apps, n)).collect()
    };
    v.dedup();
    let mut seen = vec![];
    v.retain(|i| if seen.contains(i) { false } else { seen.push(*i); true });
    for i in most_used(12) {
        if v.len() >= 6 {
            break;
        }
        if !v.contains(&i) {
            v.push(i);
        }
    }
    v.truncate(6);
    v
}

/// "Essentials": the apps pinned to Start; with none pinned, a few system apps.
fn essentials() -> Vec<usize> {
    let pinned = PINNED.lock().unwrap().clone();
    let apps = APPS.lock().unwrap();
    let mut v: Vec<usize> = pinned.iter().filter_map(|p| {
        let w = wide(p);
        apps.iter().position(|a| a.1 == w)
    }).collect();
    if pinned.is_empty() {
        for id in ["immersivecontrolpanel", "windows.photos", "windowsalarms", "windowscalculator", "windowsstore", "windowsnotepad"] {
            if let Some(i) = apps.iter().position(|a| wstr(&a.1).to_lowercase().contains(id)) {
                v.push(i);
            }
        }
    }
    v.truncate(6);
    v
}

/// An app's icon at `px` (loaded asynchronously on a background worker, cached).
unsafe fn big_icon(path: &[u16], px: i32) -> HICON {
    super::start_icon_async(path, px, 1)
}

/// The user's account picture (Windows keeps it under Public\AccountPictures\<SID>), loaded once off the UI thread.
unsafe fn avatar() -> *mut GpImage {
    match AVATAR_PTR.load(Relaxed) {
        0 => {
            if AVATAR_PTR.compare_exchange(0, 1, Relaxed, Relaxed).is_ok() {
                std::thread::spawn(|| unsafe {
                    let mut img: *mut GpImage = null_mut();
                    if let Some(f) = avatar_file() {
                        let mut bmp: *mut GpBitmap = null_mut();
                        if GdipCreateBitmapFromFile(wide(&f).as_ptr(), &mut bmp) == 0 {
                            img = bmp as *mut GpImage;
                        }
                    }
                    AVATAR_PTR.store(if img.is_null() { 2 } else { img as usize }, Relaxed);
                    super::invalidate_open_fly();
                });
            }
            null_mut()
        }
        1 | 2 => null_mut(),
        p => p as *mut GpImage,
    }
}

fn avatar_file() -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_RT_REG_EXPAND_SZ, RegGetValueW};
    let home = std::env::var("USERPROFILE").ok()?.to_lowercase();
    let pub_dir = PathBuf::from(std::env::var_os("PUBLIC")?).join("AccountPictures");
    for d in std::fs::read_dir(&pub_dir).ok()?.flatten().filter(|d| d.path().is_dir()) {
        let sid = d.file_name().to_string_lossy().into_owned();
        // the folder is this user's when the profile list says its profile is ours
        let key = wide(&format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}"));
        let mut b = [0u16; 520];
        let mut n = (b.len() * 2) as u32;
        let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide("ProfileImagePath").as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, null_mut(), b.as_mut_ptr().cast(), &mut n) } == 0;
        if !ok || expand_env(&wstr(&b)).to_lowercase() != home {
            continue;
        }
        let mut pics: Vec<PathBuf> = std::fs::read_dir(d.path()).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jpg") || x.eq_ignore_ascii_case("png"))).collect();
        pics.sort_by_key(|p| !p.to_string_lossy().contains("Image192"));
        return pics.first().map(|p| p.to_string_lossy().into_owned());
    }
    None
}

// ---------- geometry (logical px; r() scales) ----------

fn nav_rect(i: u8) -> RECT {
    match i {
        0 => r(13, 14, 69, 70),
        1..=3 => {
            let y = 84 + 70 * (i as i32 - 1);
            r(6, y, 76, y + 64)
        }
        _ => {
            let y = H - 14 - 54 * (7 - i as i32);
            r(15, y, 67, y + 50)
        }
    }
}

/// The two folder cards' icon cells: 3 columns, 2 rows under a header.
fn folder_cells(left: i32, right: i32) -> Vec<RECT> {
    let cw = (right - left - 16) / 3;
    (0..6).map(|k| {
        let (cx, cy) = (left + 8 + cw * (k % 3), 492 + 80 * (k / 3));
        r(cx, cy, cx + cw, cy + 76)
    }).collect()
}

pub(super) fn rects() -> Vec<(RECT, Act)> {
    let mut v: Vec<(RECT, Act)> = (0..7u8).map(|i| (nav_rect(i), Act::W12Nav(i))).collect();
    v.push((r(XR - 42, 30, XR - 10, 62), Act::Keyboard));
    if listing() {
        let y0 = if QUERY.with_borrow(|q| q.is_empty()) { 124 } else { 88 };
        let (f, s) = (filtered(), SCROLL.get());
        v.extend((0..LIST_ROWS).filter(|i| s + i < f.len()).map(|i| (r(X0 - 4, y0 + 40 * i as i32, XR, y0 + 40 * (i as i32 + 1)), Act::App(s + i))));
    } else if PAGE.get() == 2 {
        for k in 0..4 {
            let (x, y) = (if k % 2 == 0 { X0 } else { XM + 8 }, 124 + 136 * (k / 2));
            v.push((r(x, y, if k % 2 == 0 { XM - 8 } else { XR }, y + 120), Act::W12Create(k as u8)));
        }
    } else {
        let cw = (XR - X0) / 6;
        v.extend(recent_apps().into_iter().enumerate().map(|(k, i)| (r(X0 + cw * k as i32, 112, X0 + cw * (k as i32 + 1), 192), Act::W12Run(0, i))));
        v.push((r(X0 + 16, 340, X0 + 176, 372), Act::W12Card(0)));
        v.push((r(XM + 24, 340, XM + 184, 372), Act::W12Card(1)));
        v.push((r(XM - 48, 448, XM - 16, 480), Act::W12Edit));
        v.extend(essentials().into_iter().zip(folder_cells(X0, XM - 8)).map(|(i, rc)| (rc, Act::W12Run(1, i))));
        v.extend(most_used(6).into_iter().zip(folder_cells(XM + 8, XR)).map(|(i, rc)| (rc, Act::W12Run(2, i))));
    }
    if POW.get() {
        // the power choices, over everything (act_at looks from the end)
        let top = H - 14 - 54 - 4 * 40 - 12;
        v.extend((0..4u8).map(|p| (r(96, top + 6 + 40 * p as i32, 296, top + 6 + 40 * (p as i32 + 1)), Act::Power(p))));
    }
    v
}

// ---------- actions ----------

/// Opens an app of the list by its index in APPS (and counts it).
unsafe fn run_app(i: usize) {
    let Some(app) = APPS.lock().unwrap().get(i).cloned() else { return };
    if wstr(&app.1).starts_with("shell:") {
        bump_name(&app.0);
    }
    open(&app.1);
    close();
}

/// Handles a W12-only element; true when it did.
pub(super) unsafe fn run(a: Act) -> bool {
    match a {
        Act::W12Nav(i) => {
            if i != 6 {
                POW.set(false);
            }
            match i {
                0 => {
                    open(&wide("ms-settings:accounts"));
                    close();
                }
                1..=3 => {
                    PAGE.set(i - 1);
                    QUERY.set(String::new());
                    SCROLL.set(0);
                    SEL.set(0);
                }
                4 => {
                    open(&wide(&crate::w12::explorer_cmd()));
                    close();
                }
                5 => {
                    open(&wide("ms-settings:"));
                    close();
                }
                _ => {
                    POW.set(!POW.get());
                    CONFIRM.set(-1);
                }
            }
        }
        Act::W12Run(_, i) => run_app(i),
        Act::W12Card(0) => toggle(Kind::Cal),
        Act::W12Card(_) => {
            match LAST_FILE.lock().unwrap().clone() {
                Some((path, _)) => open(&wide(&path)),
                None => open(&wide(&crate::w12::explorer_cmd())),
            }
            close();
        }
        Act::W12Create(k) => {
            close();
            crate::w12::create(k as usize);
        }
        Act::W12Edit => {
            // the folder holds the apps pinned to Start: every app, right-click → Add to Start
            PAGE.set(1);
            NOTE.set(t!("Правый щелчок по приложению → «Добавить в Пуск»", "Right-click an app → Add to Start", ja: "アプリを右クリック → スタートに追加", pt: "Clique com o botão direito num app → Adicionar ao Iniciar", zh: "右键点击应用 → 添加到开始菜单").into());
        }
        _ => return false,
    }
    true
}

/// Right click on an app of the page: open it, or add it to / take it out of the Essentials.
pub(super) unsafe fn app_menu(hw: HWND, i: usize, x: i32, y: i32) {
    let Some(path) = APPS.lock().unwrap().get(i).map(|a| wstr(&a.1)) else { return };
    let m = CreatePopupMenu();
    AppendMenuW(m, MF_STRING, 1, wide(t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开")).as_ptr());
    let label = if start_pinned(&path) { t!("Убрать из «Основных»", "Remove from Essentials", ja: "「基本」から削除", pt: "Remover dos Essenciais", zh: "从“常用”中移除") } else { t!("Добавить в «Основные»", "Add to Essentials", ja: "「基本」に追加", pt: "Adicionar aos Essenciais", zh: "添加到“常用”") };
    AppendMenuW(m, MF_STRING, 2, wide(label).as_ptr());
    let mut pt = POINT { x, y };
    ClientToScreen(hw, &mut pt);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hw, null());
    DestroyMenu(m);
    match cmd {
        1 => run_app(i),
        2 => start_toggle(&path),
        _ => {}
    }
}

// ---------- painting ----------

unsafe fn gp(dc: HDC) -> *mut GpGraphics {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 {
        return null_mut();
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    g
}

/// The two panels, logical px: the rail and the page.
const RAIL: (i32, i32, i32, i32) = (0, 0, 82, H);
const PAGE_R: (i32, i32, i32, i32) = (90, 0, W, H);
const PANEL_RAD: i32 = 14;

/// The window's shape: the two panels with nothing around or between them (the desktop shows through).
pub(super) fn region() -> HRGN {
    unsafe {
        let one = |p: (i32, i32, i32, i32)| CreateRoundRectRgn(sc(p.0), sc(p.1), sc(p.2) + 1, sc(p.3) + 1, sc(2 * PANEL_RAD), sc(2 * PANEL_RAD));
        let (a, b) = (one(RAIL), one(PAGE_R));
        CombineRgn(a, a, b, RGN_OR);
        DeleteObject(b);
        a
    }
}

/// A panel filling its part of the window, with a light rim along its edge.
unsafe fn panel(g: *mut GpGraphics, p: (i32, i32, i32, i32)) {
    let rc = r(p.0, p.1, p.2, p.3);
    let path = round_path(rc.left as f32 + 0.5, rc.top as f32 + 0.5, (rc.right - rc.left) as f32 - 1.0, (rc.bottom - rc.top) as f32 - 1.0, sc(PANEL_RAD) as f32);
    fill_solid_path(g, path, argb(if p == RAIL { rgb(240, 243, 250) } else { rgb(248, 250, 254) }, 1.0));
    stroke_path(g, path, argb(rgb(214, 220, 232), 1.0), 1.0);
    GdipDeletePath(path);
}

/// A rounded card: a soft shadow, `fill` (or a left-to-right gradient `fill` -> `to`), a hairline rim.
unsafe fn card(g: *mut GpGraphics, rc: RECT, rad: i32, fill: u32, to: Option<u32>, rim: u32) {
    let (x, y, w, h) = (rc.left as f32, rc.top as f32, (rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    for (dy, a) in [(sc(3) as f32, 0.035), (sc(1) as f32, 0.05)] {
        let p = round_path(x, y + dy, w, h, rad as f32);
        fill_solid_path(g, p, argb(rgb(20, 30, 70), a));
        GdipDeletePath(p);
    }
    let p = round_path(x, y, w, h, rad as f32);
    match to {
        Some(to) => {
            let mut br: *mut GpLineGradient = null_mut();
            GdipCreateLineBrushI(&Point { X: rc.left, Y: rc.top }, &Point { X: rc.right.max(rc.left + 1), Y: rc.bottom }, argb(fill, 1.0), argb(to, 1.0), WrapModeTileFlipXY, &mut br);
            GdipFillPath(g, br as *mut GpBrush, p);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        None => fill_solid_path(g, p, argb(fill, 1.0)),
    }
    stroke_path(g, p, argb(rim, 1.0), 1.0);
    GdipDeletePath(p);
}

/// The user's picture in a circle; their initial on the accent when there is none.
unsafe fn paint_avatar(dc: HDC, g: *mut GpGraphics, rc: RECT, f: HFONT, ring: f32) {
    let (x, y, d) = (rc.left as f32, rc.top as f32, (rc.right - rc.left) as f32);
    let img = avatar();
    if ring > 0.01 {
        let mut pen: *mut GpPen = null_mut();
        GdipCreatePen1(argb(pal().accent, ring), sc(2) as f32, UnitPixel, &mut pen);
        GdipDrawEllipse(g, pen, x - sc(3) as f32, y - sc(3) as f32, d + sc(6) as f32, d + sc(6) as f32);
        GdipDeletePen(pen);
    }
    if !img.is_null() {
        let mut p: *mut GpPath = null_mut();
        GdipCreatePath(FillModeAlternate, &mut p);
        GdipAddPathEllipse(p, x, y, d, d);
        GdipSetClipPath(g, p, CombineModeReplace);
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        GdipDrawImageRect(g, img, x, y, d, d);
        GdipResetClip(g);
        GdipDeletePath(p);
        return;
    }
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb(pal().accent, 1.0), &mut br);
    GdipFillEllipse(g, br as *mut GpBrush, x, y, d, d);
    GdipDeleteBrush(br as *mut GpBrush);
    let name = std::env::var("USERNAME").unwrap_or_default();
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    SelectObject(dc, f);
    text(dc, &initial, rc, rgb(255, 255, 255), DT_CENTER);
}

pub(super) unsafe fn paint(dc: HDC, cr: RECT) {
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let face = wide(ui_face());
    let gface = wide(winrust_common::style::icon_face());
    let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
    let (f_txt, f_small, f_semi, f_head, f_big) = (font(&face, 14, 400), font(&face, 12, 400), font(&face, 14, 600), font(&face, 18, 600), font(&face, 22, 600));
    let (f_glyph, f_gbig) = (font(&gface, 16, 400), font(&gface, 20, 400));
    let ink = pal().text;
    let dim = pal().dim;
    let accent = pal().accent;

    // two panels, the rail and the page; the window's region is just them, so the desktop shows around and between them
    fill(dc, cr, rgb(248, 250, 254), 0);
    let g = gp(dc);
    if g.is_null() {
        return;
    }
    panel(g, RAIL);
    panel(g, PAGE_R);

    // the rail
    paint_avatar(dc, g, nav_rect(0), f_head, ease(hv(1_000_000 + 1, hot(Act::W12Nav(0)))));
    let labels = [t!("Пуск", "Start", ja: "スタート", pt: "Início", zh: "开始"), t!("Приложения", "Apps", ja: "アプリ", pt: "Apps", zh: "应用"), t!("Создать", "Create", ja: "作成", pt: "Criar", zh: "创建")];
    for i in 1..=6u8 {
        let rc = nav_rect(i);
        let on = (1..=3).contains(&i) && PAGE.get() == i - 1 && QUERY.with_borrow(|q| q.is_empty()) || (i == 6 && POW.get());
        let k = ease(hv(1_000_000 + 10 + i as i32, hot(Act::W12Nav(i))));
        if on {
            card(g, rc, sc(10), rgb(255, 255, 255), None, rgb(255, 255, 255));
            if i <= 3 {
                fill(dc, RECT { left: rc.left - sc(4), top: rc.top + sc(14), right: rc.left - sc(1), bottom: rc.bottom - sc(14) }, accent, sc(3));
            }
        } else if k > 0.01 {
            fill_a(dc, rc, rgb(255, 255, 255), sc(10), (k * 200.0) as u8);
        }
        let col = if on && i <= 3 { accent } else { mix(dim, ink, 0.55) };
        let glyph = ["", "\u{E80F}", "\u{E71D}", "\u{E70F}", "\u{E8B7}", "\u{E713}", "\u{E7E8}"][i as usize];
        SelectObject(dc, f_gbig);
        if i <= 3 {
            text(dc, glyph, RECT { bottom: rc.top + sc(38), ..rc }, col, DT_CENTER);
            SelectObject(dc, f_small);
            text(dc, labels[i as usize - 1], RECT { top: rc.top + sc(36), bottom: rc.bottom - sc(4), ..rc }, col, DT_CENTER);
        } else {
            text(dc, glyph, rc, col, DT_CENTER);
        }
    }

    // the search field
    let sf = r(X0, 22, XR, 70);
    card(g, sf, sc(24), rgb(255, 255, 255), None, rgb(226, 231, 242));
    fill(dc, RECT { left: sf.left + sc(24), top: sf.bottom - sc(2), right: sf.right - sc(24), bottom: sf.bottom }, mix(accent, rgb(255, 255, 255), 0.35), sc(2));
    SelectObject(dc, f_gbig);
    text(dc, "\u{E721}", RECT { left: sf.left + sc(14), right: sf.left + sc(48), ..sf }, ink, DT_CENTER);
    let q = QUERY.with_borrow(|q| q.clone());
    SelectObject(dc, f_txt);
    let tr = RECT { left: sf.left + sc(54), right: sf.right - sc(52), ..sf };
    if q.is_empty() {
        text(dc, t!("Искать что угодно", "Search about anything", ja: "何でも検索", pt: "Pesquise qualquer coisa", zh: "搜索任何内容"), tr, dim, DT_LEFT);
    } else {
        text(dc, &q, tr, if SELALL.get() { accent } else { ink }, DT_LEFT);
    }
    let kr = r(XR - 42, 30, XR - 10, 62);
    let kk = ease(hv(1_000_000 + 20, hot(Act::Keyboard)));
    if kk > 0.01 {
        fill_a(dc, kr, rgb(30, 40, 70), sc(16), (kk * 20.0) as u8);
    }
    SelectObject(dc, f_glyph);
    text(dc, "\u{E765}", kr, if hot(Act::Keyboard) { ink } else { dim }, DT_CENTER);

    let section = |y: i32, title: &str, sub: Option<&str>| {
        SelectObject(dc, f_head);
        text(dc, title, r(X0 + 2, y, XR, y + 28), ink, DT_LEFT);
        if let Some(s) = sub {
            SelectObject(dc, f_txt);
            text(dc, s, r(X0 + 2, y + 28, XR, y + 50), dim, DT_LEFT);
        }
    };
    let rs = rects();

    if listing() {
        // search results / every app: rows with the icon and the name
        if q.is_empty() {
            section(84, t!("Все приложения", "All apps", ja: "すべてのアプリ", pt: "Todos os apps", zh: "所有应用"), None);
            let note = NOTE.with_borrow(|n| n.clone());
            if !note.is_empty() {
                SelectObject(dc, f_small);
                text(dc, &note, r(XM - 40, 84, XR, 112), dim, DT_RIGHT);
            }
        }
        let f = filtered();
        if f.is_empty() {
            SelectObject(dc, f_txt);
            text(dc, t!("Приложения не найдены", "No apps found", ja: "アプリが見つかりません", pt: "Nenhum app encontrado", zh: "未找到应用"), r(X0 + 2, 92, XR, 124), dim, DT_LEFT);
        }
        let apps = APPS.lock().unwrap().clone();
        for (rc, a) in &rs {
            let Act::App(i) = *a else { continue };
            let Some(app) = f.get(i).and_then(|&ai| apps.get(ai)) else { continue };
            let sel = i == SEL.get() && !q.is_empty();
            let k = ease(hv(1_000_000 + 100 + i as i32, hot(*a)));
            if sel || k > 0.01 {
                fill_a(dc, *rc, if sel { accent } else { rgb(30, 40, 70) }, sc(8), if sel { 26 } else { (k * 16.0) as u8 });
            }
            if sel {
                fill(dc, RECT { left: rc.left, top: rc.top + sc(10), right: rc.left + sc(3), bottom: rc.bottom - sc(10) }, accent, sc(3));
            }
            let isz = sc(26);
            let ic = big_icon(&app.1, isz);
            if !ic.is_null() {
                DrawIconEx(dc, rc.left + sc(12), (rc.top + rc.bottom - isz) / 2, ic, isz, isz, 0, null_mut(), DI_NORMAL);
            }
            SelectObject(dc, f_txt);
            text(dc, &app.0, RECT { left: rc.left + sc(50), right: rc.right - sc(90), ..*rc }, ink, DT_LEFT);
            if sel {
                SelectObject(dc, f_small);
                text(dc, "Enter ↵", RECT { left: rc.right - sc(90), right: rc.right - sc(12), ..*rc }, dim, DT_RIGHT);
            }
        }
    } else if PAGE.get() == 2 {
        section(84, t!("Создать", "Create", ja: "作成", pt: "Criar", zh: "创建"), None);
        let tiles = [
            ("\u{E70B}", t!("Новая заметка", "New note", ja: "新しいメモ", pt: "Nova nota", zh: "新建笔记"), t!("Блокнот", "Notepad", ja: "メモ帳", pt: "Bloco de Notas", zh: "记事本"), rgb(0, 120, 212)),
            ("\u{E790}", t!("Новый рисунок", "New drawing", ja: "新しい絵", pt: "Novo desenho", zh: "新建绘图"), "Paint", rgb(196, 70, 140)),
            ("\u{E722}", t!("Снимок экрана", "Screenshot", ja: "スクリーンショット", pt: "Captura de tela", zh: "截图"), t!("Ножницы", "Snipping", ja: "切り取り", pt: "Recorte", zh: "截图"), rgb(16, 140, 90)),
            ("\u{E8B7}", t!("Новое окно", "New window", ja: "新しいウィンドウ", pt: "Nova janela", zh: "新窗口"), t!("Проводник", "File Explorer", ja: "エクスプローラー", pt: "Explorador de Arquivos", zh: "文件资源管理器"), rgb(214, 140, 20)),
        ];
        for (rc, a) in &rs {
            let Act::W12Create(k) = *a else { continue };
            let (gl, t1, t2, c) = tiles[k as usize];
            let hk = ease(hv(1_000_000 + 200 + k as i32, hot(*a)));
            card(g, *rc, sc(12), mix(rgb(255, 255, 255), c, 0.05 + 0.06 * hk), Some(mix(rgb(255, 255, 255), c, 0.14 + 0.08 * hk)), rgb(255, 255, 255));
            let cc = RECT { left: rc.left + sc(18), top: rc.top + sc(18), right: rc.left + sc(62), bottom: rc.top + sc(62) };
            fill(dc, cc, c, sc(44));
            SelectObject(dc, f_gbig);
            text(dc, gl, cc, rgb(255, 255, 255), DT_CENTER);
            SelectObject(dc, f_semi);
            text(dc, t1, RECT { left: rc.left + sc(18), top: rc.top + sc(70), right: rc.right - sc(12), bottom: rc.top + sc(92) }, ink, DT_LEFT);
            SelectObject(dc, f_small);
            text(dc, t2, RECT { left: rc.left + sc(18), top: rc.top + sc(92), right: rc.right - sc(12), bottom: rc.top + sc(110) }, dim, DT_LEFT);
        }
    } else {
        let apps = APPS.lock().unwrap().clone();
        let icon_cell = |rc: RECT, i: usize, a: Act, px: i32, label: bool, key: i32| {
            let Some(app) = apps.get(i) else { return };
            let k = ease(hv(key, hot(a)));
            if k > 0.01 {
                fill_a(dc, rc, rgb(30, 40, 70), sc(10), (k * 14.0) as u8);
            }
            let ic = big_icon(&app.1, px);
            let iy = if label { rc.top + sc(10) } else { (rc.top + rc.bottom - px) / 2 } - (sc(2) as f32 * k) as i32;
            if !ic.is_null() {
                DrawIconEx(dc, (rc.left + rc.right - px) / 2, iy, ic, px, px, 0, null_mut(), DI_NORMAL);
            }
            if label {
                SelectObject(dc, f_txt);
                text(dc, &app.0, RECT { left: rc.left + sc(4), top: iy + px + sc(6), right: rc.right - sc(4), bottom: iy + px + sc(28) }, ink, DT_CENTER);
            }
        };

        // recently used
        section(80, t!("Недавние", "Recently used", ja: "最近使ったもの", pt: "Usados recentemente", zh: "最近使用"), None);
        let mut any = false;
        for (n, (rc, a)) in rs.iter().filter(|(_, a)| matches!(a, Act::W12Run(0, _))).enumerate() {
            if let Act::W12Run(_, i) = *a {
                icon_cell(*rc, i, *a, sc(40), true, 1_000_000 + 300 + n as i32);
                any = true;
            }
        }
        if !any {
            SelectObject(dc, f_txt);
            text(dc, t!("Здесь появятся приложения, которые вы открываете", "The apps you open show up here", ja: "開いたアプリがここに表示されます", pt: "Os apps que você abrir aparecem aqui", zh: "你打开的应用会显示在这里"), r(X0 + 2, 120, XR, 150), dim, DT_LEFT);
        }

        // for you: the date, time and status; the last file
        section(206, t!("Для вас", "For you", ja: "おすすめ", pt: "Para você", zh: "为你推荐"), Some(t!("Дата, состояние ПК и последний файл.", "The date, your PC's status and your last file.", ja: "日付、PC の状態、最後のファイル。", pt: "A data, o status do PC e o último arquivo.", zh: "日期、电脑状态和最近的文件。")));
        let (ca, cb) = (r(X0, 262, XM - 8, 390), r(XM + 8, 262, XR, 390));
        card(g, ca, sc(12), rgb(236, 242, 255), Some(rgb(212, 224, 252)), rgb(255, 255, 255));
        card(g, cb, sc(12), rgb(255, 245, 238), Some(rgb(250, 214, 196)), rgb(255, 255, 255));
        let mut t: SYSTEMTIME = zeroed();
        GetLocalTime(&mut t);
        let (mut tb, mut db) = ([0u16; 32], [0u16; 80]);
        let tn = GetTimeFormatW(0x0400, 2, &t, null(), tb.as_mut_ptr(), 32).max(1) as usize - 1;
        let dn = GetDateFormatW(0x0400, 2, &t, null(), db.as_mut_ptr(), 80).max(1) as usize - 1; // long date
        let date = String::from_utf16_lossy(&db[..dn]);
        let date = date.rsplit_once(" de ").filter(|(_, y)| y.trim().len() == 4).map_or(date.clone(), |(d, _)| d.to_string()); // no year
        SelectObject(dc, f_txt);
        text(dc, t!("Сегодня", "Today", ja: "今日", pt: "Hoje", zh: "今天"), RECT { left: ca.left + sc(16), top: ca.top + sc(12), right: ca.right - sc(16), bottom: ca.top + sc(34) }, ink, DT_LEFT);
        SelectObject(dc, f_big);
        text(dc, &String::from_utf16_lossy(&tb[..tn]), RECT { left: ca.left + sc(16), top: ca.top + sc(8), right: ca.right - sc(16), bottom: ca.top + sc(38) }, ink, DT_RIGHT);
        SelectObject(dc, f_semi);
        text(dc, &date, RECT { left: ca.left + sc(16), top: ca.top + sc(36), right: ca.right - sc(16), bottom: ca.top + sc(58) }, ink, DT_LEFT);
        let netw = match net() {
            Link::Wifi(_) | Link::Cable => t!("Интернет подключён", "Online", ja: "オンライン", pt: "Conectado à internet", zh: "已联网"),
            Link::NoInternet(_) => t!("Нет интернета", "No internet", ja: "インターネットなし", pt: "Sem internet", zh: "无 Internet"),
            Link::Offline => t!("Нет сети", "Offline", ja: "オフライン", pt: "Sem conexão", zh: "未连接"),
        };
        let (pct, _) = BAT.get();
        let (vol, muted) = VOL.get();
        let status = if pct >= 0 { format!("{netw} · {pct}%") } else if vol < 0 { netw.to_string() } else if muted { format!("{netw} · {}", t!("Звук выкл.", "Muted", ja: "ミュート", pt: "Sem som", zh: "静音")) } else { format!("{netw} · Volume {vol}%") };
        SelectObject(dc, f_small);
        text(dc, &status, RECT { left: ca.left + sc(16), top: ca.top + sc(56), right: ca.right - sc(16), bottom: ca.top + sc(74) }, dim, DT_LEFT);

        let file = LAST_FILE.lock().unwrap().clone();
        SelectObject(dc, f_txt);
        text(dc, t!("Продолжить с того места", "Pick up where you left off", ja: "前回の続きから", pt: "Continue de onde parou", zh: "从上次离开的地方继续"), RECT { left: cb.left + sc(16), top: cb.top + sc(12), right: cb.right - sc(16), bottom: cb.top + sc(34) }, ink, DT_LEFT);
        SelectObject(dc, f_semi);
        let fname = file.as_ref().map_or(t!("Нет недавних файлов", "No recent files", ja: "最近のファイルはありません", pt: "Nenhum arquivo recente", zh: "没有最近的文件").to_string(), |f| f.1.clone());
        text(dc, &fname, RECT { left: cb.left + sc(16), top: cb.top + sc(36), right: cb.right - sc(16), bottom: cb.top + sc(58) }, ink, DT_LEFT);

        // the cards' buttons
        let btn = |rc: RECT, a: Act, c: u32, glyph: &str, label: &str, key: i32| {
            let k = ease(hv(key, hot(a)));
            fill(dc, rc, mix(c, rgb(0, 0, 0), 0.12 * k), sc(8));
            SelectObject(dc, f_glyph);
            text(dc, glyph, RECT { right: rc.left + sc(34), ..rc }, rgb(255, 255, 255), DT_CENTER);
            SelectObject(dc, f_small);
            text(dc, label, RECT { left: rc.left + sc(34), right: rc.right - sc(8), ..rc }, rgb(255, 255, 255), DT_LEFT);
        };
        btn(r(X0 + 16, 340, X0 + 176, 372), Act::W12Card(0), rgb(38, 92, 170), "\u{E787}", t!("Открыть календарь", "Open calendar", ja: "カレンダーを開く", pt: "Abrir calendário", zh: "打开日历"), 1_000_000 + 400);
        btn(r(XM + 24, 340, XM + 184, 372), Act::W12Card(1), rgb(222, 106, 56), "\u{E8E5}", if file.is_some() { t!("Открыть файл", "Open file", ja: "ファイルを開く", pt: "Abrir arquivo", zh: "打开文件") } else { t!("Открыть проводник", "Open Explorer", ja: "エクスプローラーを開く", pt: "Abrir o Explorador", zh: "打开资源管理器") }, 1_000_000 + 401);

        // the pinned app folders
        section(408, t!("Папки приложений", "Pinned app folders", ja: "ピン留めしたアプリ フォルダー", pt: "Pastas de apps fixadas", zh: "固定的应用文件夹"), None);
        for (n, (left, right, title)) in [(X0, XM - 8, t!("Основные", "Essentials", ja: "基本", pt: "Essenciais", zh: "常用")), (XM + 8, XR, t!("Самые используемые", "Most used", ja: "よく使うもの", pt: "Mais usados", zh: "最常用"))].into_iter().enumerate() {
            let fc = r(left, 442, right, H - 22);
            card(g, fc, sc(12), rgb(244, 246, 251), None, rgb(255, 255, 255));
            let head = RECT { bottom: fc.top + sc(44), ..fc };
            let p = round_path(head.left as f32, head.top as f32, (head.right - head.left) as f32, (head.bottom - head.top) as f32 + sc(12) as f32, sc(12) as f32);
            fill_solid_path(g, p, argb(rgb(255, 255, 255), 1.0));
            GdipDeletePath(p);
            fill(dc, RECT { top: head.bottom, bottom: head.bottom + sc(12), ..head }, rgb(244, 246, 251), 0);
            fill(dc, RECT { top: head.bottom, bottom: head.bottom + 1, ..head }, rgb(230, 234, 242), 0);
            SelectObject(dc, f_semi);
            text(dc, title, RECT { left: head.left + sc(16), right: head.right - sc(48), ..head }, ink, DT_LEFT);
            if n == 0 {
                let er = r(XM - 48, 448, XM - 16, 480);
                let k = ease(hv(1_000_000 + 410, hot(Act::W12Edit)));
                if k > 0.01 {
                    fill_a(dc, er, rgb(30, 40, 70), sc(8), (k * 18.0) as u8);
                }
                SelectObject(dc, f_glyph);
                text(dc, "\u{E70F}", er, mix(dim, ink, 0.5), DT_CENTER);
            }
        }
        let mut cnt = [0usize; 3];
        for (rc, a) in &rs {
            if let Act::W12Run(s @ 1..=2, i) = *a {
                cnt[s as usize] += 1;
                icon_cell(*rc, i, *a, sc(36), false, 1_000_000 + 500 + 10 * s as i32 + cnt[s as usize] as i32);
            }
        }
        SelectObject(dc, f_small);
        if cnt[1] == 0 {
            text(dc, t!("Добавьте приложения карандашом", "Add apps with the pencil", ja: "鉛筆でアプリを追加", pt: "Adicione apps pelo lápis", zh: "用铅笔添加应用"), r(X0 + 16, 540, XM - 24, 570), dim, DT_CENTER);
        }
        if cnt[2] == 0 {
            text(dc, t!("Появятся после запусков", "Shows up as you launch apps", ja: "アプリを起動すると表示されます", pt: "Aparecem conforme você abre apps", zh: "打开应用后显示"), r(XM + 24, 540, XR - 16, 570), dim, DT_CENTER);
        }
    }

    // the power choices
    if POW.get() {
        let top = H - 14 - 54 - 4 * 40 - 12;
        let pc = r(90, top, 302, top + 4 * 40 + 12);
        card(g, pc, sc(12), rgb(255, 255, 255), None, rgb(226, 231, 242));
        let names = [
            t!("Заблокировать", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁定"),
            t!("Спящий режим", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠"),
            t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启"),
            t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机"),
        ];
        for (rc, a) in &rs {
            let Act::Power(p) = *a else { continue };
            let armed = CONFIRM.get() == p as i32;
            let k = ease(hv(1_000_000 + 600 + p as i32, hot(*a)));
            if armed {
                fill(dc, *rc, mix(rgb(255, 255, 255), BAD, 0.16), sc(8));
            } else if k > 0.01 {
                fill_a(dc, *rc, rgb(30, 40, 70), sc(8), (k * 16.0) as u8);
            }
            SelectObject(dc, f_glyph);
            text(dc, ["\u{E72E}", "\u{E708}", "\u{E777}", "\u{E7E8}"][p as usize], RECT { right: rc.left + sc(40), ..*rc }, if armed { BAD } else { ink }, DT_CENTER);
            SelectObject(dc, f_txt);
            let label = if armed { t!("Нажмите ещё раз", "Click again", ja: "もう一度クリック", pt: "Clique de novo", zh: "再次点击") } else { names[p as usize] };
            text(dc, label, RECT { left: rc.left + sc(42), ..*rc }, if armed { BAD } else { ink }, DT_LEFT);
        }
    }

    GdipDeleteGraphics(g);
    for f in [f_txt, f_small, f_semi, f_head, f_big, f_glyph, f_gbig] {
        DeleteObject(f);
    }
}

/// The arrow keys and the wheel work only while a list is on screen.
pub(super) fn keys_move() -> bool {
    listing()
}
