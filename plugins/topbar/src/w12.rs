//! W12 theme: a floating bar of separate light-glass capsules, left to right: a quick action ("Create a new note ·
//! Notepad"), the pinned and open apps, search / Start / Task View, the system apps (Settings, Explorer, Photos,
//! Calculator...), and the status icons. A capsule with nothing in it is not drawn. The window is glass like the dock's
//! (per-pixel alpha, see crate::glass): the capsules are translucent white, the gaps between them clear.
use super::*;
use crate::wxp::{argb, fill_solid_path, fill_vgrad_path, round_path, stroke_path};
use windows_sys::Win32::Graphics::GdiPlus::*;

/// Hit id of the quick action.
pub(crate) const QUICK: i32 = -18;
/// Hit ids of the AI usage capsule columns (Claude, Antigravity, GPT).
pub(crate) const AI_CLAUDE: i32 = -19;
pub(crate) const AI_AGY: i32 = -20;
pub(crate) const AI_GPT: i32 = -21;
/// Hit id of system app `k` while it has no window open (with a window it is that window's button index).
pub(crate) const SYS0: i32 = -2500;
const TRAY_CELL: i32 = 34; // a status icon cell, before scaling

// ---------- settings ----------

/// A system app the fourth capsule can show.
struct SysApp {
    names: [&'static str; 5], // ru, en, ja, pt, zh
    aumid: &'static str,      // Store app id ("" = none)
    exe: &'static str,        // a program to run instead (environment variables allowed; "" = none)
    exes: &'static [&'static str], // file names of its windows' programs (lower case)
}

const KNOWN: [SysApp; 7] = [
    SysApp { names: ["Параметры", "Settings", "設定", "Configurações", "设置"], aumid: "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", exe: "", exes: &["systemsettings.exe", "rust-settings.exe"] },
    SysApp { names: ["Проводник", "File Explorer", "エクスプローラー", "Explorador de Arquivos", "文件资源管理器"], aumid: "", exe: "", exes: &["rust-explorer.exe", "explorer.exe"] },
    SysApp { names: ["Фотографии", "Photos", "フォト", "Fotos", "照片"], aumid: "Microsoft.Windows.Photos_8wekyb3d8bbwe!App", exe: "", exes: &["photos.exe", "microsoft.photos.exe"] },
    SysApp { names: ["Калькулятор", "Calculator", "電卓", "Calculadora", "计算器"], aumid: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", exe: r"%windir%\System32\calc.exe", exes: &["rust-calc.exe", "calculatorapp.exe", "calculator.exe", "calc.exe"] },
    SysApp { names: ["Терминал", "Terminal", "ターミナル", "Terminal", "终端"], aumid: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", exe: r"%windir%\System32\cmd.exe", exes: &["windowsterminal.exe"] },
    SysApp { names: ["Блокнот", "Notepad", "メモ帳", "Bloco de Notas", "记事本"], aumid: "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", exe: r"%windir%\notepad.exe", exes: &["notepad.exe"] },
    SysApp { names: ["Paint", "Paint", "ペイント", "Paint", "画图"], aumid: "Microsoft.Paint_8wekyb3d8bbwe!App", exe: r"%windir%\System32\mspaint.exe", exes: &["mspaint.exe"] },
];

fn pick(n: &[&'static str; 5]) -> &'static str {
    t!(n[0], n[1], ja: n[2], pt: n[3], zh: n[4])
}

/// The quick actions the first capsule can run: (title, subtitle) of each; the last one hides the capsule.
fn quick_names(k: usize) -> (&'static str, &'static str) {
    match k {
        0 => (t!("Новая заметка", "Create a new note", ja: "新しいメモを作成", pt: "Criar nova nota", zh: "新建笔记"), t!("Блокнот", "Notepad", ja: "メモ帳", pt: "Bloco de Notas", zh: "记事本")),
        1 => (t!("Новое окно", "New window", ja: "新しいウィンドウ", pt: "Nova janela", zh: "新窗口"), t!("Проводник", "File Explorer", ja: "エクスプローラー", pt: "Explorador de Arquivos", zh: "文件资源管理器")),
        2 => (t!("Снимок экрана", "Take a screenshot", ja: "画面を切り取る", pt: "Capturar a tela", zh: "截取屏幕"), t!("Ножницы", "Snipping", ja: "切り取り", pt: "Recorte", zh: "截图")),
        3 => (t!("Открыть терминал", "Open a terminal", ja: "ターミナルを開く", pt: "Abrir o terminal", zh: "打开终端"), t!("Терминал", "Terminal", ja: "ターミナル", pt: "Terminal", zh: "终端")),
        _ => (t!("Скрыть", "Hide it", ja: "非表示", pt: "Ocultar", zh: "隐藏"), ""),
    }
}
const QUICK_N: usize = 5; // the actions plus "hide"

#[derive(Clone, Debug, PartialEq, Eq)]
struct Cfg {
    quick: u8,
    apps: u32,
    custom: Vec<String>,
    ai: bool,
}

thread_local! {
    static CFG: RefCell<Option<Cfg>> = const { RefCell::new(None) }; // (quick action, bit k = system app k shown, custom app paths, ai capsule)
    static ICONS: RefCell<HashMap<(u8, usize, i32), (isize, String)>> = RefCell::new(HashMap::new()); // (kind, k, px) -> icon, what to open
    static MATCH: RefCell<HashMap<usize, Option<usize>>> = RefCell::new(HashMap::new()); // window -> system app it belongs to
}

fn cfg_file() -> PathBuf {
    appdata_file("topbar-w12.txt")
}

/// "quick=0\napps=0,1,2,3\ncustom=...\nai=1" -> Cfg; unknown or broken lines keep the defaults.
fn parse_cfg(s: &str) -> Cfg {
    let (mut quick, mut apps, mut custom, mut ai) = (0u8, 0b1111u32, Vec::<String>::new(), true);
    for l in s.lines() {
        match l.split_once('=') {
            Some(("quick", v)) => quick = v.trim().parse().ok().filter(|&v: &u8| (v as usize) < QUICK_N).unwrap_or(0),
            Some(("apps", v)) => apps = v.split(',').filter_map(|k| k.trim().parse::<u32>().ok()).filter(|&k| (k as usize) < KNOWN.len()).fold(0, |m, k| m | 1 << k),
            Some(("ai", v)) => ai = v.trim() != "0",
            Some(("custom", v)) => {
                let p = v.trim();
                if !p.is_empty() && custom.len() < 48 && !custom.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                    custom.push(p.to_string());
                }
            }
            _ => {}
        }
    }
    Cfg { quick, apps, custom, ai }
}

fn cfg() -> Cfg {
    if let Some(c) = CFG.with_borrow(|c| c.clone()) {
        return c;
    }
    let c = parse_cfg(&std::fs::read_to_string(cfg_file()).unwrap_or_default());
    CFG.set(Some(c.clone()));
    c
}

fn save_cfg(c: Cfg) {
    let apps: Vec<String> = (0..KNOWN.len()).filter(|k| c.apps & 1 << k != 0).map(|k| k.to_string()).collect();
    let mut out = format!("quick={}\napps={}\nai={}\n", c.quick, apps.join(","), u8::from(c.ai));
    for p in &c.custom {
        out.push_str("custom=");
        out.push_str(p);
        out.push('\n');
    }
    let _ = std::fs::write(cfg_file(), out);
    CFG.set(Some(c));
}

fn clear_caches() {
    ICONS.with_borrow_mut(|m| m.retain(|&(kind, _, _), _| kind != 0));
    MATCH.with_borrow_mut(|m| m.clear());
}

fn custom_name(path: &str) -> String {
    std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or(path).to_string()
}

pub(crate) fn quick() -> usize {
    cfg().quick as usize
}
pub(crate) fn set_quick(k: usize) {
    let mut c = cfg();
    c.quick = k.min(QUICK_N - 1) as u8;
    save_cfg(c);
}
fn sys_shown(k: usize) -> bool {
    cfg().apps & 1 << k != 0
}
pub(crate) fn toggle_sys(k: usize) {
    let mut c = cfg();
    c.apps ^= 1 << k;
    save_cfg(c);
}
pub(crate) fn ai_shown() -> bool {
    cfg().ai
}
pub(crate) fn toggle_ai() {
    let mut c = cfg();
    c.ai = !c.ai;
    save_cfg(c);
}
pub(crate) unsafe fn ai_menu(cx: i32) {
    let items = vec![
        fly::MItem::new(t!("Обновить сейчас", "Refresh now", ja: "今すぐ更新", pt: "Atualizar agora", zh: "立即刷新")),
        fly::MItem::new(t!("Скрыть монитор ИИ", "Hide AI usage monitor", ja: "AI 使用モニターを隠す", pt: "Ocultar monitor de IA", zh: "隐藏 AI 用量监控")),
    ];
    fly::menu(cx, None, items, |i| {
        if i == 0 {
            crate::ai_usage::refresh_now();
        } else {
            toggle_ai();
            crate::settings::relook(true);
        }
    });
}
pub(crate) fn custom_items() -> Vec<String> {
    cfg().custom.iter().map(|p| custom_name(p)).collect()
}
pub(crate) fn add_custom(path: String) -> bool {
    let p = path.trim().to_string();
    if p.is_empty() {
        return false;
    }
    let mut c = cfg();
    if c.custom.len() >= 48 || c.custom.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
        return false;
    }
    c.custom.push(p);
    save_cfg(c);
    clear_caches();
    true
}
pub(crate) fn remove_custom(idx: usize) {
    let mut c = cfg();
    if idx < c.custom.len() {
        c.custom.remove(idx);
        save_cfg(c);
        clear_caches();
    }
}
pub(crate) unsafe fn pick_and_add_custom(owner: HWND) -> bool {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_NODEREFERENCELINKS, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let mut buf = [0u16; 1024];
    let filter: Vec<u16> = "Apps (*.exe;*.lnk;*.bat;*.cmd)\0*.exe;*.lnk;*.bat;*.cmd\0All (*.*)\0*.*\0\0".encode_utf16().collect();
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_NODEREFERENCELINKS;
    if GetOpenFileNameW(&mut ofn) != 0 {
        return add_custom(wstr_of(&buf));
    }
    false
}

/// The quick action rows and the system app rows of the bar settings page: (label, on).
pub(crate) fn quick_items() -> Vec<(String, bool)> {
    (0..QUICK_N).map(|k| {
        let (a, b) = quick_names(k);
        (if b.is_empty() { a.to_string() } else { format!("{a} · {b}") }, quick() == k)
    }).collect()
}
pub(crate) fn sys_items() -> Vec<(String, bool)> {
    KNOWN.iter().enumerate().map(|(k, a)| (pick(&a.names).to_string(), sys_shown(k))).collect()
}

// ---------- what to open, and icons ----------

pub(crate) fn program_files(sub: &str) -> Option<String> {
    std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(sub)).filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
}

pub(crate) fn explorer_cmd() -> String {
    program_files(r"rust-explorer\rust-explorer.exe").unwrap_or_else(|| expand_env(r"%windir%\explorer.exe"))
}

/// The style's own File Explorer icon at `px` (cached).
pub(crate) unsafe fn explorer_icon(px: i32) -> HICON {
    if let Some((h, _)) = ICONS.with_borrow(|m| m.get(&(2, 0, px)).cloned()) {
        return h as HICON;
    }
    let ic = winrust_common::w12icon::explorer(px);
    ICONS.with_borrow_mut(|m| m.insert((2, 0, px), (ic as isize, String::new())));
    ic
}

/// A program that is File Explorer (WinRust's or Windows'), by its path or file name.
pub(crate) fn is_explorer(exe: &str) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    KNOWN[1].exes.contains(&name.as_str())
}

/// Icon of system/custom app `k` at `px`, and what opens it; null when the app is not on this PC (cached).
unsafe fn sys_icon(k: usize, px: i32) -> (HICON, String) {
    if let Some((h, c)) = ICONS.with_borrow(|m| m.get(&(0, k, px)).cloned()) {
        // Calculator: WinRust Calculator may have been installed or removed since the bar started; a stale entry kept
        // opening the Store Calculator until the bar restarted
        let stale = k == 3 && match program_files(RUST_CALC) {
            Some(e) => !e.eq_ignore_ascii_case(&c),
            None => is_rust_calc(&c),
        };
        if !stale {
            return (h as HICON, c);
        }
    }
    let found = if k >= KNOWN.len() {
        match cfg().custom.get(k - KNOWN.len()) {
            Some(path) => (item_icon(path, px), path.clone()),
            None => return (null_mut(), String::new()),
        }
    } else {
    let a = &KNOWN[k];
    if k == 1 {
        let e = explorer_cmd();
        (explorer_icon(px), e)
    } else if k == 0 {
        // Settings: the system gear; WinRust's own Settings window opens for "ms-settings:" when it is installed
        let id = format!(r"shell:AppsFolder\{}", a.aumid);
        let ic = item_icon(&id, px);
        let ic = if ic.is_null() { program_files(r"rust-settings\rust-settings.exe").map_or(null_mut(), |e| item_icon(&e, px)) } else { ic };
        (ic, "ms-settings:".to_string())
    } else if k == 3 {
        if let Some(e) = program_files(RUST_CALC) {
            (item_icon(&e, px), e)
        } else {
            let id = format!(r"shell:AppsFolder\{}", a.aumid);
            let ic = item_icon(&id, px);
            if !ic.is_null() {
                (ic, id)
            } else {
                let e = expand_env(a.exe);
                if a.exe.is_empty() || !std::path::Path::new(&e).is_file() { (null_mut(), String::new()) } else { (item_icon(&e, px), e) }
            }
        }
    } else {
        let id = format!(r"shell:AppsFolder\{}", a.aumid);
        let ic = if a.aumid.is_empty() { null_mut() } else { item_icon(&id, px) };
        if !ic.is_null() {
            (ic, id)
        } else {
            let e = expand_env(a.exe);
            if a.exe.is_empty() || !std::path::Path::new(&e).is_file() { (null_mut(), String::new()) } else { (item_icon(&e, px), e) }
        }
    }
    };
    ICONS.with_borrow_mut(|m| m.insert((0, k, px), (found.0 as isize, found.1.clone())));
    found
}

/// Icon of the quick action at `px` (cached).
unsafe fn quick_icon(k: usize, px: i32) -> HICON {
    if let Some((h, _)) = ICONS.with_borrow(|m| m.get(&(1, k, px)).cloned()) {
        return h as HICON;
    }
    let src = match k {
        0 => {
            let id = r"shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App";
            let ic = item_icon(id, px);
            if ic.is_null() { item_icon(&expand_env(r"%windir%\notepad.exe"), px) } else { ic }
        }
        1 => explorer_icon(px),
        3 => {
            let ic = item_icon(r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", px);
            if ic.is_null() { item_icon(&expand_env(r"%windir%\System32\cmd.exe"), px) } else { ic }
        }
        _ => null_mut(),
    };
    ICONS.with_borrow_mut(|m| m.insert((1, k, px), (src as isize, String::new())));
    src
}

/// The Store app `id` when it is installed, else the program `exe`.
unsafe fn open_app(id: &str, exe: &str) {
    let id = format!(r"shell:AppsFolder\{id}");
    if item_icon(&id, sc(16)).is_null() { open(&wide(&expand_env(exe))) } else { open(&wide(&id)) }
}

/// Something new: 0 a note (Notepad), 1 a drawing (Paint), 2 a screenshot, 3 a File Explorer window.
pub(crate) unsafe fn create(k: usize) {
    match k {
        0 => open_app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", r"%windir%\notepad.exe"),
        1 => open_app("Microsoft.Paint_8wekyb3d8bbwe!App", r"%windir%\System32\mspaint.exe"),
        2 => crate::clip::start(),
        _ => open(&wide(&explorer_cmd())),
    }
}

/// Runs the quick action.
pub(crate) unsafe fn run_quick() {
    match quick() {
        0 => create(0),
        1 => create(3),
        2 => create(2),
        3 => open_app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", r"%windir%\System32\cmd.exe"),
        _ => {}
    }
}

/// Opens system app `k` (it has no window yet).
pub(crate) unsafe fn open_sys(k: usize) {
    let (_, cmd) = sys_icon(k, icon_px());
    if !cmd.is_empty() {
        open(&wide(&cmd));
    }
}

/// Opens WinRust Calculator if installed, else falls back to system calc.exe.
pub(crate) unsafe fn open_calc() {
    let cmd = program_files(RUST_CALC).unwrap_or_else(|| expand_env(r"%windir%\System32\calc.exe"));
    open(&wide(&cmd));
}

const RUST_CALC: &str = r"rust-calc\rust-calc.exe";

fn is_rust_calc(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(r"\rust-calc.exe")
}

/// The Store Calculator's app id (any version of its package family).
fn is_store_calc(aumid: &str) -> bool {
    aumid.to_ascii_lowercase().starts_with("microsoft.windowscalculator_8wekyb3d8bbwe!")
}

/// WinRust Calculator, when it is installed, for a Store app id that is the Windows Calculator. The installer redirects
/// calc.exe (IFEO), but a Store app started by its app id (a pin, Start, search, recent apps) skips that redirect.
pub(crate) fn calc_instead_of(aumid: &str) -> Option<String> {
    if is_store_calc(aumid) { program_files(RUST_CALC) } else { None }
}

/// Right click on the quick action: pick another one.
pub(crate) unsafe fn quick_menu(cx: i32) {
    let items = quick_items().into_iter().map(|(n, on)| fly::MItem::new(n).on(on)).collect();
    fly::menu(cx, None, items, |i| {
        set_quick(i);
        crate::settings::relook(true);
    });
}

/// Right click on a system app: which ones the capsule shows.
pub(crate) unsafe fn sys_menu(cx: i32) {
    let custom = custom_items();
    let n_known = KNOWN.len();
    let n_custom = custom.len();
    let mut items: Vec<_> = sys_items().into_iter().map(|(n, on)| fly::MItem::new(n).on(on)).collect();
    items.extend(custom.into_iter().map(|n| fly::MItem::new(n).on(true)));
    items.push(fly::MItem::new(t!("Добавить приложение...", "Add an app...", ja: "アプリを追加...", pt: "Adicionar aplicativo...", zh: "添加应用...")));
    fly::menu(cx, None, items, move |i| {
        if i < n_known {
            toggle_sys(i);
            crate::settings::relook(true);
        } else if i < n_known + n_custom {
            remove_custom(i - n_known);
            crate::settings::relook(true);
        } else if pick_and_add_custom(null_mut()) {
            crate::settings::relook(true);
        }
    });
}

/// Tooltip of a W12-only element.
pub(crate) fn tip(h: i32) -> Option<String> {
    if h == AI_CLAUDE {
        return Some(crate::ai_usage::tooltip_for(0));
    }
    if h == AI_AGY {
        return Some(crate::ai_usage::tooltip_for(1));
    }
    if h == AI_GPT {
        return Some(crate::ai_usage::tooltip_for(2));
    }
    if h == QUICK {
        let (a, b) = quick_names(quick());
        return Some(format!("{a} · {b}"));
    }
    let k = h.checked_sub(SYS0).filter(|&k| k >= 0)? as usize;
    if let Some(a) = KNOWN.get(k) {
        return Some(pick(&a.names).to_string());
    }
    cfg().custom.get(k - KNOWN.len()).map(|p| custom_name(p))
}

/// The system/custom app a bar button belongs to (by its windows' program or app id, or its pin's target).
unsafe fn sys_of(b: &Btn) -> Option<usize> {
    let custom = cfg().custom;
    let custom_match = |exe: &str, lnk: Option<&str>| -> Option<usize> {
        let name = exe.rsplit(['\\', '/']).next().unwrap_or("");
        custom.iter().position(|p| {
            if let Some(l) = lnk {
                if !l.is_empty() && l.eq_ignore_ascii_case(p) {
                    return true;
                }
            }
            let target = if p.to_ascii_lowercase().ends_with(".lnk") { lnk_target(&wide(p)) } else { p.clone() };
            let cname = target.rsplit(['\\', '/']).next().unwrap_or("");
            !cname.is_empty() && name.eq_ignore_ascii_case(cname)
        }).map(|idx| KNOWN.len() + idx)
    };
    let by_exe = |exe: &str, id: &str, lnk: Option<&str>| {
        let name = exe.rsplit(['\\', '/']).next().unwrap_or("");
        KNOWN.iter().position(|a| (!a.aumid.is_empty() && a.aumid.eq_ignore_ascii_case(id)) || (!name.is_empty() && a.exes.iter().any(|x| x.eq_ignore_ascii_case(name))))
            .or_else(|| custom_match(exe, lnk))
    };
    if let Some(&w) = b.wins.first() {
        if let Some(m) = MATCH.with_borrow(|m| m.get(&(w as usize)).copied()) {
            return m;
        }
        let m = by_exe(&exe_of(w), &win_meta(w).0, None);
        MATCH.with_borrow_mut(|c| {
            if c.len() > 512 {
                c.clear();
            }
            c.insert(w as usize, m);
        });
        return m;
    }
    b.pin.and_then(|p| PINS.with_borrow(|pins| pins.get(p).and_then(|p| {
        let lnk = wstr_of(&p.lnk);
        by_exe(&p.target, &p.aumid, Some(&lnk))
    })))
}

// ---------- layout ----------

pub(crate) struct W12Layout {
    pub caps: Vec<(i32, i32)>,         // each capsule drawn, left / right
    pub ai: Option<(i32, i32)>,
    pub quick: Option<(i32, i32)>,
    pub apps: Vec<(usize, i32, i32)>,  // (button index in BTNS, left, right)
    pub core: [(i32, i32, i32); 3],    // (hit id, left, right): search, Start, Task View
    pub sys: Vec<(i32, usize, i32, i32)>, // (hit id, system app, left, right)
    pub tray: Vec<(i32, i32, i32)>,    // (hit id, left, right): gear, tray icons, wifi, volume, battery, chevron, clock
    pub total: i32,
}

/// Width of an icon cell.
fn cw() -> i32 {
    bar_h() - sc(6)
}
fn gap() -> i32 {
    sc(6)
}
fn pad() -> i32 {
    sc(5)
}

/// Everything laid out for a window `w` wide (the bar is as wide as its capsules: `width()`), centred in it.
pub(crate) fn layout(w: i32) -> W12Layout {
    let (cw, gap, pad) = (cw(), gap(), pad());
    // the system apps: one with a window open takes that window's button out of the apps capsule. A pin of one with no
    // window (an Explorer pin) is the system app's own icon: it is not shown twice, and a window of the app wins its place
    let mut shown: Vec<usize> = (0..KNOWN.len()).filter(|&k| sys_shown(k)).collect();
    shown.extend(KNOWN.len()..(KNOWN.len() + cfg().custom.len()));
    let mut taken: Vec<(usize, usize, bool)> = vec![]; // (system app, button, it has windows)
    let mut apps_idx: Vec<usize> = vec![];
    BTNS.with_borrow(|b| {
        for (i, btn) in b.iter().enumerate().skip(1) {
            let wins = !btn.wins.is_empty();
            match unsafe { sys_of(btn) }.filter(|k| shown.contains(k)) {
                Some(k) => match taken.iter_mut().find(|t| t.0 == k) {
                    None => taken.push((k, i, wins)),
                    Some(t) if !t.2 && wins => *t = (k, i, true), // the windowless pin steps aside
                    Some(_) if wins => apps_idx.push(i),          // a second program of the same app
                    Some(_) => {}                                 // a pin: the system app's icon stands for it
                },
                None => apps_idx.push(i),
            }
        }
    });
    let sys_ids: Vec<(i32, usize)> = shown.iter().filter_map(|&k| match taken.iter().find(|t| t.0 == k) {
        Some(&(_, i, _)) => Some((i as i32, k)),
        None => (!unsafe { sys_icon(k, icon_px()) }.0.is_null()).then_some((SYS0 + k as i32, k)),
    }).collect();
    let ai_w = if ai_shown() { sc(234) } else { 0 };
    let quick_w = if quick() < QUICK_N - 1 { sc(206) } else { 0 };
    let tray_n = bar_idx().len() as i32;
    let cell = sc(TRAY_CELL);
    let tray_w = 2 * pad + sc(30) + tray_n * sc(28) + cell * (3 + (BAT.get().0 >= 0) as i32) + sc(78);
    // apps cells shrink when everything would not fit on the screen
    let cx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let n_caps = 3 + (ai_w > 0) as i32 + (quick_w > 0) as i32 + (!apps_idx.is_empty()) as i32 + (!sys_ids.is_empty()) as i32;
    let fixed = ai_w + quick_w + (3 + sys_ids.len() as i32) * cw + tray_w + 2 * pad * (n_caps - 2) + gap * (n_caps - 1);
    let acw = if apps_idx.is_empty() { cw } else { ((cx - sc(16) - fixed - 2 * pad) / apps_idx.len() as i32).clamp(sc(28), cw) };

    let mut x = 0;
    let mut caps = vec![];
    let mut open = |x: &mut i32, inner: i32| {
        let l = *x;
        *x += inner;
        caps.push((l, *x));
        *x += gap;
        l
    };
    let ai = (ai_w > 0).then(|| {
        let l = open(&mut x, ai_w);
        (l, l + ai_w)
    });
    let quick = (quick_w > 0).then(|| {
        let l = open(&mut x, quick_w);
        (l, l + quick_w)
    });
    let mut apps = vec![];
    if !apps_idx.is_empty() {
        let l = open(&mut x, 2 * pad + acw * apps_idx.len() as i32) + pad;
        apps = apps_idx.iter().enumerate().map(|(k, &i)| (i, l + k as i32 * acw, l + (k as i32 + 1) * acw)).collect();
    }
    let l = open(&mut x, 2 * pad + 3 * cw) + pad;
    let core = [(SEARCH, l, l + cw), (0, l + cw, l + 2 * cw), (TASKVIEW, l + 2 * cw, l + 3 * cw)];
    let mut sys = vec![];
    if !sys_ids.is_empty() {
        let l = open(&mut x, 2 * pad + cw * sys_ids.len() as i32) + pad;
        sys = sys_ids.iter().enumerate().map(|(n, &(id, k))| (id, k, l + n as i32 * cw, l + (n as i32 + 1) * cw)).collect();
    }
    let mut t = open(&mut x, tray_w) + pad;
    let mut tray = vec![];
    let mut put = |id: i32, w: i32| {
        tray.push((id, t, t + w));
        t += w;
    };
    put(GEAR, sc(30));
    for k in 0..tray_n {
        put(TAPP + 1 + k, sc(28));
    }
    put(WIFI_I, cell);
    put(VOL_I, cell);
    if BAT.get().0 >= 0 {
        put(BAT_I, cell);
    }
    put(TAPP, cell);
    put(CLOCK, sc(78));
    let total = x - gap;
    // centred in the window (it is as wide as the capsules, so this is 0 but while it resizes)
    let off = (w - total) / 2;
    let sh = |v: (i32, i32)| (v.0 + off, v.1 + off);
    W12Layout {
        caps: caps.into_iter().map(sh).collect(),
        ai: ai.map(sh),
        quick: quick.map(sh),
        apps: apps.into_iter().map(|(i, l, r)| (i, l + off, r + off)).collect(),
        core: core.map(|(i, l, r)| (i, l + off, r + off)),
        sys: sys.into_iter().map(|(i, k, l, r)| (i, k, l + off, r + off)).collect(),
        tray: tray.into_iter().map(|(i, l, r)| (i, l + off, r + off)).collect(),
        total,
    }
}

/// How wide the bar window is.
pub(crate) fn width() -> i32 {
    layout(0).total
}

fn ai_col_spans(a: i32, b: i32) -> [(i32, i32, i32); 3] {
    let inner_l = a + sc(10);
    let col_gap = sc(8);
    let col_w = ((b - a - sc(20) - col_gap * 2) / 3).max(sc(48));
    let x1 = inner_l + col_w + col_gap / 2;
    let x2 = inner_l + 2 * (col_w + col_gap) - col_gap / 2;
    [(AI_CLAUDE, a, x1), (AI_AGY, x1, x2), (AI_GPT, x2, b)]
}

fn spans(l: &W12Layout) -> impl Iterator<Item = (i32, i32, i32)> + '_ {
    l.ai.into_iter()
        .flat_map(|(a, b)| ai_col_spans(a, b))
        .chain(l.quick.map(|(a, b)| (QUICK, a, b)))
        .chain(l.apps.iter().map(|&(i, a, b)| (i as i32, a, b)))
        .chain(l.core.iter().copied())
        .chain(l.sys.iter().map(|&(i, _, a, b)| (i, a, b)))
        .chain(l.tray.iter().copied())
}

pub(crate) fn hit(w: i32, x: i32) -> i32 {
    let l = layout(w);
    spans(&l).find(|&(_, a, b)| x >= a && x < b).map_or(NONE, |(i, _, _)| i)
}

pub(crate) fn tip_x(w: i32, h: i32) -> i32 {
    let l = layout(w);
    spans(&l).find(|&(i, _, _)| i == h).map_or(w / 2, |(_, a, b)| (a + b) / 2)
}

pub(crate) fn btn_span(w: i32, i: usize) -> Option<(i32, i32)> {
    let l = layout(w);
    spans(&l).find(|&(h, _, _)| h == i as i32).map(|(_, a, b)| (a, b))
}

/// The apps capsule's buttons, for dragging them into another order.
pub(crate) fn bounds(w: i32) -> Vec<(usize, i32, i32)> {
    layout(w).apps
}

/// Right edge (bar-local x) of the rightmost capsule (the tray/clock block).
pub(crate) fn right_edge(w: i32) -> i32 {
    layout(w).caps.last().map_or(w, |&(_, r)| r)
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

fn capsule_alphas(opacity_pct: u8) -> (f32, f32, f32, f32, f32) {
    let op = (opacity_pct as f32 / 100.0).clamp(0.1, 1.0);
    (0.80 * op, 0.72 * op, 0.75 * op, 0.05 * op, 0.07 * op)
}

/// A capsule: a soft shadow under it, frosted white glass, a light rim.
unsafe fn capsule(g: *mut GpGraphics, l: i32, r: i32, top: i32, bot: i32) {
    let (x, w, h, rad) = (l as f32, (r - l) as f32, (bot - top) as f32, sc(10) as f32);
    let (a_top, a_bot, a_rim, a_sh1, a_sh2) = capsule_alphas(i18n::style::bar_opacity());
    for (dy, a) in [(sc(2) as f32, a_sh1), (sc(1) as f32, a_sh2)] {
        let p = round_path(x, top as f32 + dy, w, h, rad);
        fill_solid_path(g, p, argb(rgb(10, 20, 50), a));
        GdipDeletePath(p);
    }
    let p = round_path(x, top as f32, w, h, rad);
    fill_vgrad_path(g, p, top, bot, argb(rgb(255, 255, 255), a_top), argb(rgb(244, 247, 253), a_bot));
    stroke_path(g, p, argb(rgb(255, 255, 255), a_rim), 1.0);
    GdipDeletePath(p);
}

/// The hover / pressed tint of a cell (a little darker, the light glass has no lighter).
unsafe fn tint(dc: HDC, key: i32, hot: bool, r: RECT) {
    let k = 0.7 * hv(key, hot) + 0.8 * press_t(key);
    if k > 0.01 {
        fill_a(dc, r, rgb(30, 40, 70), sc(8), (k.min(1.0) * 22.0) as u8);
    }
}

/// Start: four rounded tiles in a light-to-deep blue.
unsafe fn start_logo(g: *mut GpGraphics, cx: f32, cy: f32, th: f32, tp: f32) {
    let s = sc(9) as f32 * (1.0 + 0.08 * th) * (1.0 - 0.15 * tp);
    let gap = (sc(1) as f32 * 1.5).max(1.5);
    let rad = sc(2) as f32;
    for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 0.0)] {
        let (x, y) = (cx + if dx < 0.0 { -s - gap / 2.0 } else { gap / 2.0 }, cy + if dy < 0.0 { -s - gap / 2.0 } else { gap / 2.0 });
        let p = round_path(x, y, s, s, rad);
        fill_vgrad_path(g, p, y as i32, (y + s) as i32 + 1, argb(rgb(96, 196, 255), 1.0), argb(rgb(0, 112, 230), 1.0));
        GdipDeletePath(p);
    }
}

unsafe fn search_icon(g: *mut GpGraphics, cx: f32, cy: f32, th: f32) {
    let rad = sc(7) as f32;
    let (cx, cy) = (cx - sc(2) as f32, cy - sc(2) as f32 - sc(1) as f32 * th);
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(rgb(52, 56, 66), 1.0), (sc(2) as f32).max(1.6), UnitPixel, &mut pen);
    GdipDrawEllipse(g, pen, cx - rad, cy - rad, rad * 2.0, rad * 2.0);
    GdipSetPenWidth(pen, (sc(3) as f32).max(2.2));
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    GdipDrawLine(g, pen, cx + rad * 0.75, cy + rad * 0.75, cx + rad * 1.45, cy + rad * 1.45);
    GdipDeletePen(pen);
}

unsafe fn taskview_icon(g: *mut GpGraphics, cx: f32, cy: f32, th: f32) {
    let (s, off, rad) = (sc(13) as f32, sc(3) as f32, sc(3) as f32);
    let cy = cy - sc(1) as f32 * th;
    let back = round_path(cx - s / 2.0 + off, cy - s / 2.0 - off, s, s, rad);
    fill_vgrad_path(g, back, (cy - s) as i32, (cy + s) as i32, argb(rgb(150, 154, 164), 1.0), argb(rgb(92, 96, 108), 1.0));
    GdipDeletePath(back);
    let front = round_path(cx - s / 2.0 - off, cy - s / 2.0 + off, s, s, rad);
    fill_vgrad_path(g, front, (cy - s) as i32, (cy + s) as i32, argb(rgb(252, 252, 254), 1.0), argb(rgb(218, 222, 230), 1.0));
    stroke_path(g, front, argb(rgb(110, 116, 130), 0.9), 1.0);
    GdipDeletePath(front);
}

unsafe fn battery(g: *mut GpGraphics, cx: f32, cy: f32, pct: i32, ac: bool) {
    let (w, h) = (sc(20) as f32, sc(10) as f32);
    let (x, y) = (cx - w / 2.0 - sc(1) as f32, cy - h / 2.0);
    let col = rgb(40, 44, 54);
    let p = round_path(x, y, w, h, sc(3) as f32);
    stroke_path(g, p, argb(col, 1.0), (sc(1) as f32 * 1.3).max(1.2));
    GdipDeletePath(p);
    let fill = if ac { rgb(16, 150, 70) } else if pct <= 15 { rgb(210, 40, 40) } else { col };
    let fw = ((w - sc(4) as f32) * pct.clamp(0, 100) as f32 / 100.0).max(sc(1) as f32);
    let f = round_path(x + sc(2) as f32, y + sc(2) as f32, fw, h - sc(4) as f32, sc(1) as f32);
    fill_solid_path(g, f, argb(fill, 1.0));
    GdipDeletePath(f);
    let n = round_path(x + w + sc(1) as f32, cy - sc(2) as f32, sc(2) as f32, sc(4) as f32, 1.0);
    fill_solid_path(g, n, argb(col, 1.0));
    GdipDeletePath(n);
}

pub(crate) unsafe fn paint(dc: HDC, cr: RECT, fonts: [HFONT; 4]) {
    let [f_txt, f_small, f_glyph, f_bold] = fonts;
    let (w, h) = (cr.right, cr.bottom);
    let l = layout(w);
    let hot = HOT.get();
    let (top, bot) = (sc(1), h - sc(3)); // room under the capsules for their shadow
    let mid = (top + bot) / 2;
    let cell = |a: i32, b: i32| RECT { left: a + sc(2), top: top + sc(5), right: b - sc(2), bottom: bot - sc(5) };
    let ink = pal().text;
    let g = gp(dc);
    if g.is_null() {
        return;
    }
    for &(a, b) in &l.caps {
        capsule(g, a, b, top, bot);
    }

    // AI session usage capsule (Claude, Antigravity, GPT) on the far left
    if let Some((a, b)) = l.ai {
        let snap = crate::ai_usage::snapshot();
        let entries = [
            (AI_CLAUDE, "CLD", rgb(217, 119, 87), &snap.claude),
            (AI_AGY, "AGY", rgb(66, 133, 244), &snap.antigravity),
            (AI_GPT, "GPT", rgb(16, 163, 127), &snap.gpt),
        ];
        let inner_l = a + sc(10);
        let col_gap = sc(8);
        let col_w = ((b - a - sc(20) - col_gap * 2) / 3).max(sc(48));
        let bar_h = sc(5).max(3);
        let row_top = mid - sc(13);
        let bar_y = mid + sc(6);
        for (idx, &(col_id, lbl, brand, m)) in entries.iter().enumerate() {
            let x0 = inner_l + idx as i32 * (col_w + col_gap);
            let col_r = RECT { left: x0 - sc(3), top: top + sc(4), right: x0 + col_w + sc(3), bottom: bot - sc(4) };
            tint(dc, col_id, hot == col_id, col_r);
            let dot_s = sc(6).max(4);
            let dp = round_path(x0 as f32, (row_top + sc(4)) as f32, dot_s as f32, dot_s as f32, (dot_s / 2) as f32);
            fill_solid_path(g, dp, argb(brand, 0.95));
            GdipDeletePath(dp);
            SelectObject(dc, f_small);
            text(dc, lbl, RECT { left: x0 + dot_s + sc(3), top: row_top, right: x0 + col_w - sc(24), bottom: row_top + sc(15) }, ink, DT_LEFT);
            let (val_s, col) = match m.pct {
                Some(p) => {
                    let c = if p >= 90.0 { rgb(215, 45, 45) } else if p >= 75.0 { rgb(210, 120, 0) } else { brand };
                    (format!("{:.0}%", p.clamp(0.0, 100.0)), c)
                }
                None => ("--".to_string(), pal().dim),
            };
            SelectObject(dc, f_txt);
            text(dc, &val_s, RECT { left: x0 + col_w - sc(32), top: row_top - sc(1), right: x0 + col_w, bottom: row_top + sc(15) }, if m.pct.is_some_and(|p| p >= 75.0) { col } else { ink }, DT_RIGHT);
            let tp = round_path(x0 as f32, bar_y as f32, col_w as f32, bar_h as f32, (bar_h as f32) / 2.0);
            fill_solid_path(g, tp, argb(rgb(30, 40, 70), 0.14));
            GdipDeletePath(tp);
            if let Some(p) = m.pct {
                let fw = ((col_w as f32) * (p.clamp(0.0, 100.0) as f32 / 100.0)).max(bar_h as f32);
                let fp = round_path(x0 as f32, bar_y as f32, fw.min(col_w as f32), bar_h as f32, (bar_h as f32) / 2.0);
                fill_solid_path(g, fp, argb(col, 0.92));
                GdipDeletePath(fp);
            }
        }
    }

    // the quick action: its app's icon, a title and the app's name
    if let Some((a, b)) = l.quick {
        let r = RECT { left: a + sc(4), top: top + sc(4), right: b - sc(4), bottom: bot - sc(4) };
        tint(dc, QUICK, hot == QUICK, r);
        let px = sc(28);
        let ic = quick_icon(quick(), px);
        let ix = a + sc(12);
        if !ic.is_null() {
            DrawIconEx(dc, ix, mid - px / 2, ic, px, px, 0, null_mut(), DI_NORMAL);
        } else {
            SelectObject(dc, f_glyph);
            text(dc, "\u{E722}", RECT { left: ix, top: mid - px / 2, right: ix + px, bottom: mid + px / 2 }, ink, DT_CENTER);
        }
        let (t1, t2) = quick_names(quick());
        let tx = ix + px + sc(10);
        SelectObject(dc, f_bold);
        text(dc, t1, RECT { left: tx, top: mid - sc(17), right: b - sc(8), bottom: mid + sc(1) }, ink, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, t2, RECT { left: tx, top: mid, right: b - sc(8), bottom: mid + sc(17) }, pal().dim, DT_LEFT);
    }

    // a button of the apps or the system apps capsule
    let fg = GetForegroundWindow();
    let btn = |i: usize, a: i32, b: i32| {
        BTNS.with_borrow(|btns| {
            let Some(bt) = btns.get(i) else { return };
            let r = cell(a, b);
            let act = bt.wins.contains(&fg);
            let att = !act && FLASH.with_borrow(|f| bt.wins.iter().any(|w| f.contains(w)));
            let (th, tp, ta) = (hv(i as i32, hot == i as i32), press_t(i as i32), hv(2000 + i as i32, act));
            if ta > 0.01 {
                fill_a(dc, r, rgb(255, 255, 255), sc(8), (ta * 190.0) as u8);
            }
            tint(dc, i as i32, hot == i as i32, r);
            if att {
                fill_a(dc, r, pal().accent, sc(8), 60);
            }
            if dragging_btn() == Some(i) {
                let p = round_path(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, sc(8) as f32);
                stroke_path(g, p, argb(pal().accent, 0.9), 1.6);
                GdipDeletePath(p);
            }
            let ic = match bt.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => bt.icon,
            };
            let ic = if ic.is_null() { bt.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
            // File Explorer, a window or a pin of it, wears the style's own icon
            let ic = if sys_of(bt) == Some(1) { explorer_icon(icon_px()) } else { ic };
            let key = bt.pin.map(|p| -(p as isize) - 1).or_else(|| bt.wins.first().map(|&w| w as isize)).unwrap_or(0);
            let isz = (icon_px().min(b - a - sc(6)) as f32 * (1.0 - 0.18 * tp) * (0.55 + 0.45 * appear(key))) as i32;
            if !ic.is_null() && isz > 0 {
                DrawIconEx(dc, (a + b - isz) / 2, mid - isz / 2 - sc(2) - (sc(1) as f32 * th) as i32, ic, isz, isz, 0, null_mut(), DI_NORMAL);
            }
            if !bt.wins.is_empty() {
                // a short blue line under a running app, longer under the one in front
                let min = bt.wins.iter().all(|&w| IsIconic(w) != 0);
                let pw = sc(10) + (sc(8) as f32 * ta) as i32;
                let col = if act || att || !min { pal().accent } else { rgb(150, 156, 168) };
                let (cx, py) = ((a + b) / 2, bot - sc(7));
                fill(dc, RECT { left: cx - pw / 2, top: py, right: cx - pw / 2 + pw, bottom: py + sc(3) }, col, sc(3));
            }
        });
    };
    for &(i, a, b) in &l.apps {
        btn(i, a, b);
    }

    // search, Start, Task View
    for &(id, a, b) in &l.core {
        let r = cell(a, b);
        let on = hot == id || (id == 0 && fly::is_open(fly::Kind::Start));
        tint(dc, id, on, r);
        let (cx, cy) = ((a + b) as f32 / 2.0, mid as f32);
        let (th, tp) = (hv(id, hot == id), press_t(id));
        match id {
            SEARCH => search_icon(g, cx, cy, th),
            0 => start_logo(g, cx, cy, th, tp),
            _ => taskview_icon(g, cx, cy, th),
        }
    }

    // the system apps: with a window open they are that window's button
    for &(id, k, a, b) in &l.sys {
        if id >= 1 {
            btn(id as usize, a, b);
            continue;
        }
        let r = cell(a, b);
        tint(dc, id, hot == id, r);
        let (th, tp) = (hv(id, hot == id), press_t(id));
        let isz = (icon_px() as f32 * (1.0 - 0.18 * tp)) as i32;
        let (ic, _) = sys_icon(k, icon_px());
        if !ic.is_null() {
            DrawIconEx(dc, (a + b - isz) / 2, mid - isz / 2 - sc(2) - (sc(1) as f32 * th) as i32, ic, isz, isz, 0, null_mut(), DI_NORMAL);
        }
    }

    // status: gear, the tray icons kept on the bar, network, volume, battery, the hidden icons, the clock
    let quick_open = fly::is_open(fly::Kind::Quick);
    let bar = bar_idx();
    for &(id, a, b) in &l.tray {
        let r = cell(a, b);
        let on = hot == id || (matches!(id, WIFI_I | VOL_I | BAT_I) && quick_open) || (id == CLOCK && fly::is_open(fly::Kind::Cal));
        tint(dc, id, on, r);
        let cx = (a + b) / 2;
        match id {
            GEAR => {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E713}", r, mix(pal().dim, ink, 0.4), DT_CENTER);
            }
            WIFI_I => net_icon(dc, cx, mid, sc(16), f_glyph),
            VOL_I => {
                let (vol, muted) = VOL.get();
                let vg = if muted || vol == 0 { "\u{E74F}" } else if vol < 34 { "\u{E993}" } else if vol < 67 { "\u{E994}" } else { "\u{E995}" };
                SelectObject(dc, f_glyph);
                text(dc, vg, r, ink, DT_CENTER);
            }
            BAT_I => {
                let (pct, ac) = BAT.get();
                battery(g, cx as f32, mid as f32, pct, ac);
            }
            TAPP => {
                let turn = ease(hv(TF_KEY, IsWindowVisible(TRAYFLY.get()) != 0));
                chevron(dc, cx, mid, sc(5), 180.0 * (1.0 - turn), ink);
            }
            CLOCK => {
                let mut t: SYSTEMTIME = zeroed();
                GetLocalTime(&mut t);
                let (mut tb, mut db) = ([0u16; 32], [0u16; 48]);
                let tn = GetTimeFormatW(0x0400, 2, &t, null(), tb.as_mut_ptr(), 32).max(1) as usize - 1; // no seconds
                let dn = GetDateFormatW(0x0400, 1, &t, null(), db.as_mut_ptr(), 48).max(1) as usize - 1; // short date
                SelectObject(dc, f_txt);
                text(dc, &String::from_utf16_lossy(&tb[..tn]), RECT { left: a, top: mid - sc(16), right: b, bottom: mid }, ink, DT_CENTER);
                SelectObject(dc, f_small);
                text(dc, &String::from_utf16_lossy(&db[..dn]), RECT { left: a, top: mid, right: b, bottom: mid + sc(16) }, pal().dim, DT_CENTER);
            }
            t if t > TAPP && t < TAPP + 100 => {
                if let Some(&ix) = bar.get((t - TAPP - 1) as usize) {
                    TAPPS.with_borrow(|ti| {
                        if let Some(ti) = ti.get(ix).filter(|ti| !ti.icon.is_null()) {
                            DrawIconEx(dc, cx - sc(8), mid - sc(8), ti.icon, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
                        }
                    });
                }
            }
            _ => {}
        }
    }
    GdipDeleteGraphics(g);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parses_with_defaults() {
        assert_eq!(parse_cfg(""), Cfg { quick: 0, apps: 0b1111, custom: vec![], ai: true });
        assert_eq!(parse_cfg("quick=2\napps=1,3,6\nai=0"), Cfg { quick: 2, apps: 0b100_1010, custom: vec![], ai: false });
        assert_eq!(parse_cfg("quick=99\napps=x,0,42"), Cfg { quick: 0, apps: 0b1, custom: vec![], ai: true });
        assert_eq!(parse_cfg("apps=\nai=1"), Cfg { quick: 0, apps: 0, custom: vec![], ai: true });
        assert_eq!(
            parse_cfg("quick=1\napps=0\ncustom=C:\\Apps\\Foo.exe\ncustom=c:\\apps\\foo.exe\ncustom=  \ncustom=D:\\Bar.lnk"),
            Cfg { quick: 1, apps: 1, custom: vec!["C:\\Apps\\Foo.exe".into(), "D:\\Bar.lnk".into()], ai: true }
        );
    }

    #[test]
    fn store_calculator_ids_are_recognised() {
        assert!(is_store_calc("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(is_store_calc("microsoft.windowscalculator_8wekyb3d8bbwe!app"));
        assert!(!is_store_calc("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"));
        assert!(!is_store_calc("Microsoft.WindowsCalculatorPlus_x!App"));
        assert!(is_rust_calc(r"C:\Program Files\rust-calc\rust-calc.exe"));
        assert!(!is_rust_calc(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
    }

    #[test]
    fn capsule_alphas_scale_with_bar_opacity() {
        let a100 = capsule_alphas(100);
        let a70 = capsule_alphas(70);
        let a40 = capsule_alphas(40);
        assert!(a100.0 > a70.0 && a70.0 > a40.0);
        assert!(a100.2 > a70.2 && a70.2 > a40.2);
    }
}
