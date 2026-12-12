//! Picker mode (`rust-explorer --pick <req> <res>`) for Super WXP / W12 themed File Open,
//! Open Folder, and Save File dialogs invoked by `rust-filedialog.dll`.
#![allow(unsafe_op_in_unsafe_fn)]

use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use windows_sys::Win32::{
    Graphics::{Gdi::*, GdiPlus::*},
    UI::Input::KeyboardAndMouse::*,
};
use winrust_common::{
    filedialog::{FilterSpec, PickKind, PickRequest, PickResponse, apply_default_ext, matches_filter},
    t, tf,
};

const HIT_NONE: i32 = -1;
const HIT_OK: i32 = 0;
const HIT_CANCEL: i32 = 1;
const HIT_FILTER: i32 = 2;

static PICK_ON: AtomicBool = AtomicBool::new(false);
static PICK_STATE: OnceLock<Mutex<PickState>> = OnceLock::new();

struct PickState {
    req: PickRequest,
    res_path: PathBuf,
    written: bool,
    filter_index: u32,
    bar_hwnd: isize,
    edit_hwnd: isize,
    old_edit_proc: isize,
    edit_brush: isize,
    selected_paths: Vec<PathBuf>,
    hot: i32,
    press: i32,
}

pub fn init_from_args() -> bool {
    let mut args = env::args().skip(1);
    if args.next().as_deref() != Some("--pick") {
        return false;
    }
    let (Some(req_arg), Some(res_arg)) = (args.next(), args.next()) else {
        return false;
    };
    let std::result::Result::Ok(req_text) = fs::read_to_string(&req_arg) else {
        return false;
    };
    let Some(req) = PickRequest::decode(&req_text) else {
        return false;
    };
    unsafe { env::set_var("RX_NO_HOOK", "1") };
    let filter_index = req.filter_index.max(1);
    let _ = PICK_STATE.set(Mutex::new(PickState {
        req,
        res_path: PathBuf::from(res_arg),
        written: false,
        filter_index,
        bar_hwnd: 0,
        edit_hwnd: 0,
        old_edit_proc: 0,
        edit_brush: 0,
        selected_paths: Vec::new(),
        hot: HIT_NONE,
        press: HIT_NONE,
    }));
    PICK_ON.store(true, Relaxed);
    true
}

pub fn on() -> bool {
    PICK_ON.load(Relaxed)
}

fn with_state<R>(f: impl FnOnce(&PickState) -> R) -> Option<R> {
    PICK_STATE.get()?.lock().ok().map(|g| f(&g))
}

fn with_state_mut<R>(f: impl FnOnce(&mut PickState) -> R) -> Option<R> {
    PICK_STATE.get()?.lock().ok().map(|mut g| f(&mut g))
}

pub fn is_folder() -> bool {
    with_state(|s| s.req.kind == PickKind::OpenFolder).unwrap_or(false)
}

pub fn is_save() -> bool {
    with_state(|s| s.req.kind == PickKind::SaveFile).unwrap_or(false)
}

pub fn is_multi() -> bool {
    with_state(|s| s.req.multi && s.req.kind == PickKind::OpenFile).unwrap_or(false)
}

pub fn show_hidden() -> bool {
    with_state(|s| s.req.show_hidden).unwrap_or(false)
}

pub fn bar_h() -> i32 {
    if on() { ui::sc(88) } else { 0 }
}

fn localize_stock_title(raw: &str) -> Option<&'static str> {
    let cleaned = raw.replace('&', "");
    let key = cleaned.trim().trim_end_matches(['.', ':']).trim().to_ascii_lowercase();
    Some(match key.as_str() {
        "open file" | "open files" => {
            t!("Открыть файл", "Open File", ja: "ファイルを開く", pt: "Abrir arquivo", zh: "打开文件")
        }
        "open folder" => {
            t!("Открыть папку", "Open Folder", ja: "フォルダーを開く", pt: "Abrir pasta", zh: "打开文件夹")
        }
        "select folder" | "choose folder" | "pick folder" => {
            t!("Выбор папки", "Select Folder", ja: "フォルダーの選択", pt: "Selecionar pasta", zh: "选择文件夹")
        }
        "save file" | "save as" => {
            t!("Сохранить как", "Save As", ja: "名前を付けて保存", pt: "Salvar como", zh: "另存为")
        }
        "add folder to workspace" => {
            t!("Добавить папку в рабочую область", "Add Folder to Workspace", ja: "ワークスペースにフォルダーを追加", pt: "Adicionar pasta ao espaço de trabalho", zh: "将文件夹添加到工作区")
        }
        "open" => t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开"),
        "save" => t!("Сохранить", "Save", ja: "保存", pt: "Salvar", zh: "保存"),
        _ => return None,
    })
}

fn localize_filter_name(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "all files (*.*)" => t!("Все файлы (*.*)", "All Files (*.*)", ja: "すべてのファイル (*.*)", pt: "Todos os arquivos (*.*)", zh: "所有文件 (*.*)").into(),
        "all files" => t!("Все файлы", "All Files", ja: "すべてのファイル", pt: "Todos os arquivos", zh: "所有文件").into(),
        _ => name.to_string(),
    }
}

pub fn title() -> String {
    with_state(|s| {
        let raw = s.req.title.trim();
        if !raw.is_empty() {
            return localize_stock_title(raw)
                .map(str::to_string)
                .unwrap_or_else(|| raw.to_string());
        }
        match s.req.kind {
            PickKind::OpenFolder => t!("Выбор папки", "Select Folder", ja: "フォルダーの選択", pt: "Selecionar pasta", zh: "选择文件夹").into(),
            PickKind::SaveFile => t!("Сохранить как", "Save As", ja: "名前を付けて保存", pt: "Salvar como", zh: "另存为").into(),
            PickKind::OpenFile => t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开").into(),
        }
    })
    .unwrap_or_default()
}

fn localize_stock_label(raw: &str) -> Option<&'static str> {
    let cleaned = raw.replace('&', "");
    let key = cleaned.trim().trim_end_matches(['.', ':']).trim().to_ascii_lowercase();
    Some(match key.as_str() {
        "select folder" | "choose folder" | "pick folder" | "open folder" => {
            t!("Выбрать папку", "Select Folder", ja: "フォルダーの選択", pt: "Selecionar pasta", zh: "选择文件夹")
        }
        "select" | "choose" => t!("Выбрать", "Select", ja: "選択", pt: "Selecionar", zh: "选择"),
        "open" => t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开"),
        "save" | "save as" => t!("Сохранить", "Save", ja: "保存", pt: "Salvar", zh: "保存"),
        "add" => t!("Добавить", "Add", ja: "追加", pt: "Adicionar", zh: "添加"),
        "add folder" => t!("Добавить папку", "Add Folder", ja: "フォルダーを追加", pt: "Adicionar pasta", zh: "添加文件夹"),
        "cancel" => t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消"),
        "close" => t!("Закрыть", "Close", ja: "閉じる", pt: "Fechar", zh: "关闭"),
        "folder" => t!("Папка:", "Folder:", ja: "フォルダー:", pt: "Pasta:", zh: "文件夹:"),
        "file name" | "filename" => t!("Имя файла:", "File name:", ja: "ファイル名:", pt: "Nome:", zh: "文件名:"),
        _ => return None,
    })
}

pub fn ok_label() -> String {
    with_state(|s| {
        let raw = s.req.ok_label.trim();
        if !raw.is_empty() {
            return localize_stock_label(raw)
                .map(str::to_string)
                .unwrap_or_else(|| raw.replace('&', ""));
        }
        match s.req.kind {
            PickKind::OpenFolder => t!("Выбрать папку", "Select Folder", ja: "フォルダーの選択", pt: "Selecionar pasta", zh: "选择文件夹").into(),
            PickKind::SaveFile => t!("Сохранить", "Save", ja: "保存", pt: "Salvar", zh: "保存").into(),
            PickKind::OpenFile => t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开").into(),
        }
    })
    .unwrap_or_else(|| "OK".into())
}

pub fn cancel_label() -> String {
    with_state(|s| {
        let raw = s.req.cancel_label.trim();
        if !raw.is_empty() {
            return localize_stock_label(raw)
                .map(str::to_string)
                .unwrap_or_else(|| raw.replace('&', ""));
        }
        t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消").into()
    })
    .unwrap_or_else(|| t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消").into())
}

pub fn file_name_label() -> String {
    with_state(|s| {
        let raw = s.req.file_name_label.trim();
        if !raw.is_empty() {
            return localize_stock_label(raw)
                .map(str::to_string)
                .unwrap_or_else(|| raw.replace('&', ""));
        }
        if s.req.kind == PickKind::OpenFolder {
            t!("Папка:", "Folder:", ja: "フォルダー:", pt: "Pasta:", zh: "文件夹:").into()
        } else {
            t!("Имя файла:", "File name:", ja: "ファイル名:", pt: "Nome:", zh: "文件名:").into()
        }
    })
    .unwrap_or_else(|| "Nome:".into())
}

fn resolve_initial_dir(dir: &str) -> PathBuf {
    if !dir.is_empty() {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p;
        }
    }
    sh::known_dir(&windows::Win32::UI::Shell::FOLDERID_Documents)
        .filter(|p| p.is_dir())
        .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_dir()))
        .unwrap_or_else(|| PathBuf::from(r"C:\"))
}

pub fn initial_dir() -> PathBuf {
    let dir = with_state(|s| s.req.initial_dir.clone()).unwrap_or_default();
    resolve_initial_dir(&dir)
}

pub fn active_filter() -> Option<FilterSpec> {
    with_state(|s| {
        if s.req.filters.is_empty() {
            return None;
        }
        let idx = s.filter_index.saturating_sub(1) as usize;
        s.req.filters.get(idx).or_else(|| s.req.filters.first()).cloned()
    })
    .flatten()
}

pub fn filter_allows(dir: &Path, name: &str, is_dir: bool) -> bool {
    if !on() || is_dir {
        return true;
    }
    if is_folder() {
        return name.len() >= 4
            && name[name.len() - 4..].eq_ignore_ascii_case(".lnk")
            && sh::lnk_target(&dir.join(name)).is_some_and(|t| t.is_dir());
    }
    match active_filter() {
        Some(f) => matches_filter(name, &f.spec),
        None => true,
    }
}

pub unsafe fn center_over_owner(win: HWND) {
    let (cw, ch) = (ui::sc(940), ui::sc(620));
    let owner = with_state(|s| s.req.owner_hwnd as HWND).unwrap_or(ptr::null_mut());
    let mut target_rect: RECT = std::mem::zeroed();
    let has_owner = !owner.is_null() && IsWindow(owner) != 0 && GetWindowRect(owner, &mut target_rect) != 0;
    let mon = if has_owner {
        MonitorFromRect(&target_rect, MONITOR_DEFAULTTONEAREST)
    } else {
        MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
    };
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(mon, &mut mi);
    let wa = mi.rcWork;
    let w = cw.min((wa.right - wa.left).max(ui::sc(480)));
    let h = ch.min((wa.bottom - wa.top).max(ui::sc(360)));
    let (cx, cy) = if has_owner {
        ((target_rect.left + target_rect.right - w) / 2, (target_rect.top + target_rect.bottom - h) / 2)
    } else {
        ((wa.left + wa.right - w) / 2, (wa.top + wa.bottom - h) / 2)
    };
    let x = cx.clamp(wa.left, (wa.right - w).max(wa.left));
    let y = cy.clamp(wa.top, (wa.bottom - h).max(wa.top));
    SetWindowPos(win, ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_SHOWWINDOW);
    SetForegroundWindow(win);
}

fn leaf_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

fn set_edit_text(text: &str) {
    let edit = with_state(|s| s.edit_hwnd as HWND).unwrap_or(ptr::null_mut());
    if !edit.is_null() {
        unsafe { SetWindowTextW(edit, w(text).as_ptr()) };
    }
}

fn get_edit_text() -> String {
    let edit = with_state(|s| s.edit_hwnd as HWND).unwrap_or(ptr::null_mut());
    if edit.is_null() {
        return String::new();
    }
    unsafe {
        let len = GetWindowTextLengthW(edit) as usize;
        let mut buf = vec![0u16; len + 1];
        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32) as usize;
        String::from_utf16_lossy(&buf[..n]).trim().to_string()
    }
}

pub fn set_dir_text(dir: &Path) {
    if on() && is_folder() {
        set_edit_text(&leaf_name(dir));
    }
}

pub fn sync_selection(main: HWND) {
    if !on() {
        return;
    }
    let (list, dir, rows) = ST.with_borrow(|st| {
        let mut sel = Vec::new();
        let mut i = -1isize;
        loop {
            i = put(st.list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize);
            let Some(r) = usize::try_from(i).ok().and_then(|idx| st.rows.get(idx)) else {
                break;
            };
            if !r.hdr {
                sel.push((r.name.clone(), r.dir));
            }
        }
        (st.list, st.dir.clone(), sel)
    });
    let _ = list;
    let paths: Vec<PathBuf> = rows.iter().map(|(n, _)| dir.join(n)).collect();
    with_state_mut(|s| s.selected_paths = paths);

    if is_folder() {
        if rows.len() == 1 && rows[0].1 {
            set_edit_text(&rows[0].0);
        } else if rows.is_empty() {
            set_edit_text(&leaf_name(&dir));
        }
    } else {
        let files: Vec<&str> = rows.iter().filter(|(_, d)| !*d).map(|(n, _)| n.as_str()).collect();
        if files.len() == 1 {
            set_edit_text(files[0]);
        } else if files.len() > 1 && is_multi() {
            let formatted = files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" ");
            set_edit_text(&formatted);
        }
    }
    let bar = with_state(|s| s.bar_hwnd as HWND).unwrap_or(ptr::null_mut());
    if !bar.is_null() {
        unsafe { InvalidateRect(bar, ptr::null(), 0) };
    }
    let _ = main;
}

pub fn activate_file(main: HWND, p: PathBuf) {
    if !on() || is_folder() {
        return;
    }
    if !is_save() {
        let must_exist = with_state(|s| s.req.file_must_exist).unwrap_or(true);
        if must_exist && !p.is_file() {
            return;
        }
        finish_accept(main, vec![p]);
    } else {
        let overwrite = with_state(|s| s.req.overwrite_prompt).unwrap_or(true);
        if overwrite && p.exists() && !confirm_overwrite(main, &p) {
            return;
        }
        finish_accept(main, vec![p]);
    }
}

fn confirm_overwrite(main: HWND, path: &Path) -> bool {
    let name = leaf_name(path);
    let msg = tf!(
        "Файл «{}» уже существует.\nЗаменить его?",
        "\"{}\" already exists.\nDo you want to replace it?",
        ja: "「{}」は既に存在します。\n上書きしますか？",
        pt: "\"{}\" já existe.\nDeseja substituí-lo?",
        zh: "“{}”已存在。\n要替换它吗？",
        name
    );
    let cap = title();
    unsafe { MessageBoxW(main, w(&msg).as_ptr(), w(&cap).as_ptr(), MB_YESNO | MB_ICONWARNING) == IDYES }
}

fn warn_invalid(main: HWND, msg: &str) {
    let cap = title();
    unsafe { MessageBoxW(main, w(msg).as_ptr(), w(&cap).as_ptr(), MB_OK | MB_ICONWARNING) };
}

fn parse_multi_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in text.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            if !in_quotes && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else if in_quotes {
            cur.push(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn confirm(main: HWND, dir: &Path) {
    let Some((kind, multi, file_must_exist, path_must_exist, overwrite_prompt, default_ext, sel_paths)) =
        with_state(|s| {
            (
                s.req.kind,
                s.req.multi,
                s.req.file_must_exist,
                s.req.path_must_exist,
                s.req.overwrite_prompt,
                s.req.default_ext.clone(),
                s.selected_paths.clone(),
            )
        })
    else {
        return;
    };

    let raw = get_edit_text();
    let trimmed = raw.trim().trim_matches('"');

    match kind {
        PickKind::OpenFolder => {
            if sel_paths.len() == 1 && sel_paths[0].is_dir() && leaf_name(&sel_paths[0]).eq_ignore_ascii_case(trimmed) {
                finish_accept(main, vec![sel_paths[0].clone()]);
                return;
            }
            if trimmed.is_empty() || leaf_name(dir).eq_ignore_ascii_case(trimmed) {
                finish_accept(main, vec![dir.to_path_buf()]);
                return;
            }
            let cand = if Path::new(trimmed).is_absolute() {
                PathBuf::from(trimmed)
            } else {
                dir.join(trimmed)
            };
            if cand.is_dir() {
                finish_accept(main, vec![cand]);
            } else if !path_must_exist {
                finish_accept(main, vec![cand]);
            } else {
                warn_invalid(
                    main,
                    t!(
                        "Указанная папка не найдена.",
                        "The specified folder does not exist.",
                        ja: "指定されたフォルダーが見つかりません。",
                        pt: "A pasta especificada não foi encontrada.",
                        zh: "找不到指定的文件夹。"
                    ),
                );
            }
        }
        PickKind::OpenFile => {
            if multi && raw.contains('"') {
                let names = parse_multi_names(&raw);
                if names.len() > 1 {
                    let mut out = Vec::with_capacity(names.len());
                    for n in names {
                        let p = if Path::new(&n).is_absolute() { PathBuf::from(n) } else { dir.join(n) };
                        if file_must_exist && !p.is_file() {
                            warn_invalid(
                                main,
                                t!(
                                    "Один или несколько файлов не найдены.",
                                    "One or more selected files do not exist.",
                                    ja: "選択されたファイルが見つかりません。",
                                    pt: "Um ou mais arquivos selecionados não existem.",
                                    zh: "找不到一个或多个所选文件。"
                                ),
                            );
                            return;
                        }
                        out.push(p);
                    }
                    if !out.is_empty() {
                        finish_accept(main, out);
                        return;
                    }
                }
            }
            if trimmed.is_empty() {
                let files: Vec<PathBuf> = sel_paths.iter().filter(|p| p.is_file()).cloned().collect();
                if !files.is_empty() {
                    finish_accept(main, if multi { files } else { vec![files[0].clone()] });
                    return;
                }
                if let Some(d) = sel_paths.first().filter(|p| p.is_dir()) {
                    load(main, d.clone());
                }
                return;
            }
            let cand = if Path::new(trimmed).is_absolute() {
                PathBuf::from(trimmed)
            } else {
                dir.join(trimmed)
            };
            if cand.is_dir() {
                load(main, cand);
                return;
            }
            if file_must_exist && !cand.is_file() {
                warn_invalid(
                    main,
                    t!(
                        "Файл не найден. Проверьте имя файла.",
                        "File not found. Check the file name and try again.",
                        ja: "ファイルが見つかりません。ファイル名を確認してください。",
                        pt: "Arquivo não encontrado. Verifique o nome e tente novamente.",
                        zh: "找不到文件。请检查文件名并重试。"
                    ),
                );
                return;
            }
            finish_accept(main, vec![cand]);
        }
        PickKind::SaveFile => {
            if trimmed.is_empty() {
                return;
            }
            let cand = if Path::new(trimmed).is_absolute() {
                PathBuf::from(trimmed)
            } else {
                dir.join(trimmed)
            };
            if cand.is_dir() {
                load(main, cand);
                return;
            }
            let spec = active_filter().map(|f| f.spec);
            let with_ext = apply_default_ext(
                &cand.to_string_lossy(),
                spec.as_deref(),
                Some(default_ext.as_str()),
            );
            let final_path = PathBuf::from(with_ext);
            if path_must_exist && !final_path.parent().is_some_and(|p| p.is_dir()) {
                warn_invalid(
                    main,
                    t!(
                        "Указанный путь не существует.",
                        "The specified path does not exist.",
                        ja: "指定されたパスが存在しません。",
                        pt: "O caminho especificado não existe.",
                        zh: "指定的路径不存在。"
                    ),
                );
                return;
            }
            if overwrite_prompt && final_path.exists() && !confirm_overwrite(main, &final_path) {
                return;
            }
            finish_accept(main, vec![final_path]);
        }
    }
}

fn finish_accept(main: HWND, paths: Vec<PathBuf>) {
    with_state_mut(|s| {
        if s.written {
            return;
        }
        let resp = PickResponse {
            accepted: true,
            filter_index: s.filter_index.max(1),
            paths: paths.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
        };
        let _ = fs::write(&s.res_path, resp.encode());
        s.written = true;
    });
    unsafe { DestroyWindow(main) };
}

pub fn cancel(main: HWND) {
    write_cancel_if_pending();
    unsafe { DestroyWindow(main) };
}

pub fn write_cancel_if_pending() {
    if !on() {
        return;
    }
    with_state_mut(|s| {
        if s.written {
            return;
        }
        let resp = PickResponse {
            accepted: false,
            filter_index: s.filter_index.max(1),
            paths: Vec::new(),
        };
        let _ = fs::write(&s.res_path, resp.encode());
        s.written = true;
    });
}

// ---------- RxPickBar window & layout ----------

struct BarLayout {
    input_pill: RECT,
    edit: RECT,
    filter_pill: RECT,
    ok_btn: RECT,
    cancel_btn: RECT,
    status_rect: RECT,
    label_rect: RECT,
}

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn bar_layout(cw: i32, ch: i32, has_filters: bool) -> BarLayout {
    let pad = ui::sc(14);
    let label_w = ui::sc(88);
    let row1_y0 = ui::sc(10);
    let row1_y1 = ui::sc(40);
    let filter_w = if has_filters { ui::sc(220).min((cw / 4).max(ui::sc(140))) } else { 0 };
    let filter_gap = if has_filters { ui::sc(10) } else { 0 };

    let label_rect = rc(pad, row1_y0, pad + label_w, row1_y1);
    let input_right = (cw - pad - filter_w - filter_gap).max(label_rect.right + ui::sc(120));
    let input_pill = rc(label_rect.right + ui::sc(6), row1_y0, input_right, row1_y1);
    let edit = rc(input_pill.left + ui::sc(10), input_pill.top + ui::sc(6), input_pill.right - ui::sc(10), input_pill.bottom - ui::sc(5));
    let filter_pill = if has_filters {
        rc(input_pill.right + filter_gap, row1_y0, cw - pad, row1_y1)
    } else {
        rc(0, 0, 0, 0)
    };

    let btn_h = ui::sc(30);
    let btn_y1 = ch - ui::sc(10);
    let btn_y0 = btn_y1 - btn_h;
    let cancel_w = ui::sc(104);
    let ok_w = ui::sc(152);
    let cancel_btn = rc(cw - pad - cancel_w, btn_y0, cw - pad, btn_y1);
    let ok_btn = rc(cancel_btn.left - ui::sc(10) - ok_w, btn_y0, cancel_btn.left - ui::sc(10), btn_y1);
    let status_rect = rc(pad, btn_y0, (ok_btn.left - ui::sc(12)).max(pad), btn_y1);

    BarLayout {
        input_pill,
        edit,
        filter_pill,
        ok_btn,
        cancel_btn,
        status_rect,
        label_rect,
    }
}

pub unsafe fn create_bar(main: HWND, inst: HINSTANCE) {
    let bar = CreateWindowExW(
        0,
        w("RxPickBar").as_ptr(),
        ptr::null(),
        WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
        0,
        0,
        0,
        0,
        main,
        0 as _,
        inst,
        ptr::null(),
    );
    let edit = CreateWindowExW(
        0,
        w("EDIT").as_ptr(),
        ptr::null(),
        WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
        0,
        0,
        0,
        0,
        bar,
        0 as _,
        inst,
        ptr::null(),
    );
    SendMessageW(edit, WM_SETFONT, ui::font(13, 400, ui::ui_face()) as usize, 1);
    let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, pick_edit_proc as *const () as isize);
    let init_text = with_state_mut(|s| {
        s.bar_hwnd = bar as isize;
        s.edit_hwnd = edit as isize;
        s.old_edit_proc = old;
        if !s.req.initial_name.is_empty() {
            s.req.initial_name.clone()
        } else if s.req.kind == PickKind::OpenFolder {
            leaf_name(&resolve_initial_dir(&s.req.initial_dir))
        } else {
            String::new()
        }
    })
    .unwrap_or_default();
    if !init_text.is_empty() {
        SetWindowTextW(edit, w(&init_text).as_ptr());
    }
}

pub unsafe fn place_bar(cw: i32, ch: i32) {
    let (bar, edit, has_filters) = with_state(|s| {
        (
            s.bar_hwnd as HWND,
            s.edit_hwnd as HWND,
            !s.req.filters.is_empty() && s.req.kind != PickKind::OpenFolder,
        )
    })
    .unwrap_or((ptr::null_mut(), ptr::null_mut(), false));
    if bar.is_null() {
        return;
    }
    let bh = bar_h();
    MoveWindow(bar, 0, (ch - bh).max(0), cw, bh, 1);
    let l = bar_layout(cw, bh, has_filters);
    if !edit.is_null() {
        let eh = ui::sc(19);
        MoveWindow(
            edit,
            l.edit.left,
            (l.input_pill.top + l.input_pill.bottom - eh) / 2,
            (l.edit.right - l.edit.left).max(0),
            eh,
            1,
        );
    }
    InvalidateRect(bar, ptr::null(), 0);
}

unsafe extern "system" fn pick_edit_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if wp == 13 && matches!(m, WM_KEYDOWN | WM_CHAR) {
        if m == WM_KEYDOWN {
            let main = GetAncestor(h, GA_ROOT);
            confirm(main, &cur_dir());
        }
        return 0;
    }
    if wp == 27 && matches!(m, WM_KEYDOWN | WM_CHAR) {
        if m == WM_KEYDOWN {
            let main = GetAncestor(h, GA_ROOT);
            cancel(main);
        }
        return 0;
    }
    if m == WM_CHAR && wp == 0x7F {
        crate::delete_word(h);
        return 0;
    }
    if m == WM_SETFOCUS || m == WM_KILLFOCUS {
        let bar = GetParent(h);
        if !bar.is_null() {
            InvalidateRect(bar, ptr::null(), 0);
        }
    }
    let old = with_state(|s| s.old_edit_proc).unwrap_or(0);
    CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(old), h, m, wp, lp)
}

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    winrust_common::style::rgb(r, g, b)
}

fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    let mut path: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    let d = (rad * 2.0).min(w).min(h).max(1.0);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn fill_round_grad(g: *mut GpGraphics, r: RECT, rad: f32, top: u32, bot: u32, border: u32) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let path = round_path(r.left as f32, r.top as f32, w, h, rad);
    let mut br: *mut GpLineGradient = ptr::null_mut();
    GdipCreateLineBrushI(
        &Point { X: 0, Y: r.top },
        &Point { X: 0, Y: r.bottom.max(r.top + 1) },
        top,
        bot,
        WrapModeTileFlipXY,
        &mut br,
    );
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    let mut pen: *mut GpPen = ptr::null_mut();
    GdipCreatePen1(border, 1.0, UnitPixel, &mut pen);
    GdipDrawPath(g, pen, path);
    GdipDeletePen(pen);
    GdipDeletePath(path);
}

unsafe fn paint_bar(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    let (cw, ch) = (cr.right.max(1), cr.bottom.max(1));
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cw, ch));
    let old = SelectObject(dc, bmp);

    let (has_filters, filter_label, hot, press, edit_focused) = with_state(|s| {
        let hf = !s.req.filters.is_empty() && s.req.kind != PickKind::OpenFolder;
        let fl = if hf {
            let idx = s.filter_index.saturating_sub(1) as usize;
            s.req
                .filters
                .get(idx)
                .or_else(|| s.req.filters.first())
                .map(|f| localize_filter_name(&f.name))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let focused = s.edit_hwnd != 0 && GetFocus() == (s.edit_hwnd as HWND);
        (hf, fl, s.hot, s.press, focused)
    })
    .unwrap_or((false, String::new(), HIT_NONE, HIT_NONE, false));

    let l = bar_layout(cw, ch, has_filters);
    let is_wxp = wxp::on();

    if is_wxp {
        let mut g: *mut GpGraphics = ptr::null_mut();
        if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            // Light ice-blue gradient bar matching Super WXP chrome
            let mut bg: *mut GpLineGradient = ptr::null_mut();
            GdipCreateLineBrushI(
                &Point { X: 0, Y: 0 },
                &Point { X: 0, Y: ch },
                argb(rgb(238, 246, 255), 1.0),
                argb(rgb(218, 234, 252), 1.0),
                WrapModeTileFlipXY,
                &mut bg,
            );
            GdipFillRectangleI(g, bg as *mut GpBrush, 0, 0, cw, ch);
            GdipDeleteBrush(bg as *mut GpBrush);

            let mut pen: *mut GpPen = ptr::null_mut();
            GdipCreatePen1(argb(rgb(176, 206, 240), 1.0), 1.0, UnitPixel, &mut pen);
            GdipDrawLine(g, pen, 0.0, 0.0, cw as f32, 0.0);
            GdipDeletePen(pen);

            // Input pill
            let input_border = if edit_focused {
                argb(rgb(36, 118, 224), 1.0)
            } else {
                argb(rgb(164, 194, 228), 1.0)
            };
            fill_round_grad(
                g,
                l.input_pill,
                ui::sc(6) as f32,
                argb(rgb(255, 255, 255), 1.0),
                argb(rgb(250, 252, 255), 1.0),
                input_border,
            );

            // Filter dropdown pill
            if has_filters {
                let (t, b, rim) = if hot == HIT_FILTER || press == HIT_FILTER {
                    (argb(rgb(255, 255, 255), 1.0), argb(rgb(226, 240, 255), 1.0), argb(rgb(72, 146, 232), 1.0))
                } else {
                    (argb(rgb(252, 254, 255), 1.0), argb(rgb(232, 242, 254), 1.0), argb(rgb(164, 194, 228), 1.0))
                };
                fill_round_grad(g, l.filter_pill, ui::sc(6) as f32, t, b, rim);
            }

            // Glossy Luna Blue OK button
            let (ok_t, ok_b, ok_rim) = if press == HIT_OK {
                (argb(rgb(34, 112, 218), 1.0), argb(rgb(64, 152, 246), 1.0), argb(rgb(18, 78, 174), 1.0))
            } else if hot == HIT_OK {
                (argb(rgb(96, 182, 255), 1.0), argb(rgb(36, 126, 236), 1.0), argb(rgb(22, 92, 194), 1.0))
            } else {
                (argb(rgb(72, 160, 252), 1.0), argb(rgb(24, 108, 224), 1.0), argb(rgb(20, 84, 182), 1.0))
            };
            fill_round_grad(g, l.ok_btn, ui::sc(6) as f32, ok_t, ok_b, ok_rim);

            // Silver-ice Cancel button
            let (cn_t, cn_b, cn_rim) = if press == HIT_CANCEL {
                (argb(rgb(214, 228, 246), 1.0), argb(rgb(238, 246, 255), 1.0), argb(rgb(120, 154, 196), 1.0))
            } else if hot == HIT_CANCEL {
                (argb(rgb(255, 255, 255), 1.0), argb(rgb(224, 238, 254), 1.0), argb(rgb(104, 156, 218), 1.0))
            } else {
                (argb(rgb(252, 254, 255), 1.0), argb(rgb(228, 238, 250), 1.0), argb(rgb(156, 182, 214), 1.0))
            };
            fill_round_grad(g, l.cancel_btn, ui::sc(6) as f32, cn_t, cn_b, cn_rim);

            GdipDeleteGraphics(g);
        }
    } else {
        let base = ui::pal().bg;
        let b = CreateSolidBrush(base);
        FillRect(dc, &cr, b);
        DeleteObject(b);
        ui::fill(dc, rc(0, 0, cw, 1), ui::pal().line, 0);
        ui::fill(dc, l.input_pill, if edit_focused { ui::pal().accent } else { ui::pal().line }, ui::sc(8));
        ui::fill(dc, rc(l.input_pill.left + 1, l.input_pill.top + 1, l.input_pill.right - 1, l.input_pill.bottom - 1), ui::pal().bg, ui::sc(6));
        if has_filters {
            ui::fill(dc, l.filter_pill, ui::pal().hover, ui::sc(8));
        }
        ui::fill(dc, l.ok_btn, ui::pal().accent, ui::sc(8));
        ui::fill(dc, l.cancel_btn, ui::pal().hover, ui::sc(8));
    }

    SetBkMode(dc, TRANSPARENT as i32);
    let f_txt = ui::font(13, 400, ui::ui_face()) as HFONT;
    let f_bold = ui::font(13, 600, ui::ui_face()) as HFONT;
    let f_small = ui::font(10, 400, winrust_common::style::icon_face()) as HFONT;
    let of = SelectObject(dc, f_txt as HGDIOBJ);

    let ink = if is_wxp { rgb(24, 40, 68) } else { ui::pal().text };
    let dim_ink = if is_wxp { rgb(84, 108, 138) } else { ui::pal().dim };

    ui::text(dc, &file_name_label(), l.label_rect, ink, DT_LEFT);

    if has_filters {
        ui::text(
            dc,
            &filter_label,
            rc(l.filter_pill.left + ui::sc(10), l.filter_pill.top, l.filter_pill.right - ui::sc(26), l.filter_pill.bottom),
            ink,
            DT_LEFT,
        );
        SelectObject(dc, f_small as HGDIOBJ);
        ui::text(
            dc,
            "\u{E70D}",
            rc(l.filter_pill.right - ui::sc(24), l.filter_pill.top, l.filter_pill.right - ui::sc(6), l.filter_pill.bottom),
            dim_ink,
            DT_CENTER,
        );
    }

    let item_count = ST.with(|c| c.try_borrow().map_or(0, |st| st.rows.iter().filter(|r| !r.hdr).count()));
    let status_txt = if item_count == 1 {
        t!("1 объект", "1 item", ja: "1 個の項目", pt: "1 item", zh: "1 个项目").to_string()
    } else {
        tf!("{} объектов", "{} items", ja: "{} 個の項目", pt: "{} itens", zh: "{} 个项目", item_count)
    };
    SelectObject(dc, f_txt as HGDIOBJ);
    ui::text(dc, &status_txt, l.status_rect, dim_ink, DT_LEFT);

    SelectObject(dc, f_bold as HGDIOBJ);
    ui::text(dc, &ok_label(), l.ok_btn, 0x00FF_FFFF, DT_CENTER);
    SelectObject(dc, f_txt as HGDIOBJ);
    ui::text(dc, &cancel_label(), l.cancel_btn, ink, DT_CENTER);

    BitBlt(wdc, 0, 0, cw, ch, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_txt, f_bold, f_small] {
        DeleteObject(f as HGDIOBJ);
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

unsafe fn open_filter_menu(bar: HWND, pill: RECT) {
    let filters = with_state(|s| (s.req.filters.clone(), s.filter_index)).unwrap_or_default();
    if filters.0.is_empty() {
        return;
    }
    let m = CreatePopupMenu();
    for (i, f) in filters.0.iter().enumerate() {
        let mark = if (i as u32 + 1) == filters.1 { menu::Mark::Dot } else { menu::Mark::None };
        menu::add(m, i + 1, &localize_filter_name(&f.name), None, None, mark);
    }
    let mut pt = POINT { x: pill.left, y: pill.top };
    ClientToScreen(bar, &mut pt);
    let picked = menu::track_at(m, bar, pt.x, pt.y);
    if picked > 0 {
        with_state_mut(|s| s.filter_index = picked as u32);
        let main = GetAncestor(bar, GA_ROOT);
        reload(main);
        InvalidateRect(bar, ptr::null(), 0);
    }
}

pub unsafe extern "system" fn bar_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    let hit_at = |x: i32, y: i32| -> i32 {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(h, &mut cr);
        let hf = with_state(|s| !s.req.filters.is_empty() && s.req.kind != PickKind::OpenFolder).unwrap_or(false);
        let l = bar_layout(cr.right, cr.bottom, hf);
        if inside(&l.ok_btn, x, y) {
            HIT_OK
        } else if inside(&l.cancel_btn, x, y) {
            HIT_CANCEL
        } else if hf && inside(&l.filter_pill, x, y) {
            HIT_FILTER
        } else {
            HIT_NONE
        }
    };

    match m {
        WM_PAINT => {
            paint_bar(h);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let k = hit_at(x, y);
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);
            let changed = with_state_mut(|s| {
                let prev = s.hot;
                s.hot = k;
                prev != k
            })
            .unwrap_or(false);
            if changed {
                InvalidateRect(h, ptr::null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            with_state_mut(|s| {
                s.hot = HIT_NONE;
                s.press = HIT_NONE;
            });
            InvalidateRect(h, ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(h, &mut cr);
            let hf = with_state(|s| !s.req.filters.is_empty() && s.req.kind != PickKind::OpenFolder).unwrap_or(false);
            let l = bar_layout(cr.right, cr.bottom, hf);
            if inside(&l.input_pill, x, y) {
                let edit = with_state(|s| s.edit_hwnd as HWND).unwrap_or(ptr::null_mut());
                if !edit.is_null() {
                    SetFocus(edit);
                }
                return 0;
            }
            let k = hit_at(x, y);
            with_state_mut(|s| s.press = k);
            SetCapture(h);
            InvalidateRect(h, ptr::null(), 0);
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            let k = hit_at(x, y);
            let pressed = with_state_mut(|s| {
                let p = s.press;
                s.press = HIT_NONE;
                p
            })
            .unwrap_or(HIT_NONE);
            InvalidateRect(h, ptr::null(), 0);
            if k != HIT_NONE && k == pressed {
                let main = GetAncestor(h, GA_ROOT);
                match k {
                    HIT_OK => confirm(main, &cur_dir()),
                    HIT_CANCEL => cancel(main),
                    HIT_FILTER => {
                        let mut cr: RECT = std::mem::zeroed();
                        GetClientRect(h, &mut cr);
                        let l = bar_layout(cr.right, cr.bottom, true);
                        open_filter_menu(h, l.filter_pill);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            let (fg, bg) = if wxp::on() { (rgb(24, 40, 68), rgb(255, 255, 255)) } else { (ui::pal().text, ui::pal().bg) };
            SetTextColor(dc, fg);
            SetBkColor(dc, bg);
            with_state_mut(|s| {
                if s.edit_brush == 0 {
                    s.edit_brush = CreateSolidBrush(bg) as isize;
                }
                s.edit_brush
            })
            .unwrap_or(0)
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_names_parses_quoted_and_unquoted_tokens() {
        assert_eq!(parse_multi_names(r#""a b.txt" "c.rs" plain.md"#), vec!["a b.txt", "c.rs", "plain.md"]);
    }

    #[test]
    fn resolve_initial_dir_picks_existing_dir_without_locking_state() {
        let tmp = std::env::temp_dir();
        let resolved = resolve_initial_dir(&tmp.to_string_lossy());
        assert_eq!(resolved, tmp);
        assert_eq!(leaf_name(&resolved), tmp.file_name().unwrap().to_string_lossy());
    }

    #[test]
    fn stock_dialog_labels_localize_and_custom_labels_pass_through() {
        assert!(localize_stock_label("&Select folder").is_some());
        assert!(localize_stock_label("  &Cancel  ").is_some());
        assert!(localize_stock_label("Folder:").is_some());
        assert_eq!(localize_stock_label("Custom Action"), None);
        assert!(localize_stock_title("Open File").is_some());
        assert!(localize_stock_title("Open Folder").is_some());
        assert_eq!(localize_stock_title("My Custom Title"), None);
        assert_ne!(localize_filter_name("All Files (*.*)"), "");
    }
}
