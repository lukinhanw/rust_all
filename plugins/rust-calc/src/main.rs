//! rust-calc: fast native Win32 + GDI+ calculator in the WinRust look (replaces calc.exe via IFEO).
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
#[macro_use]
extern crate winrust_common;

mod engine;

use engine::{Calc, ErrKind, Mode, Op, Unary};
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use winrust_common::style::{self, card, icon_face, mix, on_accent, pal, style, ui_face};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::DwmSetWindowAttribute,
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipFillPath, GdipSetPixelOffsetMode,
            GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics, GpPath, GpSolidFill, PixelOffsetModeHalf, SmoothingModeAntiAlias,
        },
    },
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData},
        LibraryLoader::GetModuleHandleW,
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const CLASS: &str = "WinRustCalc";
const WM_MOUSELEAVE: u32 = 0x02A3;
const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnAct {
    Mode(Mode),
    DegRad,
    PinTop,
    HistoryToggle,
    HistPick(usize),
    HistClear,
    MemClear,
    MemRecall,
    MemAdd,
    MemSub,
    MemStore,
    Digit(char),
    Dot,
    Back,
    ClearEntry,
    ClearAll,
    BinOp(Op),
    UnOp(Unary),
    Equals,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Chip,
    Digit,
    Func,
    Accent,
    Plain,
}

struct Hit {
    rc: RECT,
    act: BtnAct,
}

thread_local! {
    static CALC: RefCell<Calc> = RefCell::new(Calc::new());
    static HITS: RefCell<Vec<Hit>> = const { RefCell::new(Vec::new()) };
    static HOVER: Cell<Option<usize>> = const { Cell::new(None) };
    static DOWN: Cell<Option<usize>> = const { Cell::new(None) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static TOPMOST: Cell<bool> = const { Cell::new(false) };
    static SHOW_HIST: Cell<bool> = const { Cell::new(false) };
    static HIST_SCROLL: Cell<i32> = const { Cell::new(0) };
}

fn sc(v: i32) -> i32 {
    (v as f32 * SCALE.get()).round() as i32
}

fn rr(v: i32) -> i32 {
    if style().square() { 0 } else { sc(v) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn title() -> &'static str {
    t!("Калькулятор", "Calculator", ja: "電卓", pt: "Calculadora", zh: "计算器")
}

fn err_text(e: ErrKind) -> &'static str {
    match e {
        ErrKind::DivZero => t!("Деление на ноль", "Cannot divide by zero", ja: "0 で割ることはできません", pt: "Não é possível dividir por zero", zh: "不能除以零"),
        ErrKind::Domain => t!("Неверный ввод", "Invalid input", ja: "無効な入力です", pt: "Entrada inválida", zh: "无效输入"),
        ErrKind::Overflow => t!("Переполнение", "Overflow", ja: "オーバーフロー", pt: "Estouro numérico", zh: "溢出"),
    }
}

unsafe fn fill(dc: HDC, r: RECT, c: u32, rad: i32) {
    let rad = if style().square() { 0 } else { rad };
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if rad <= 0 || GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        let b = CreateSolidBrush(c);
        FillRect(dc, &r, b);
        DeleteObject(b);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let (x, y, d) = (r.left as f32, r.top as f32, (rad as f32).min(w).min(h));
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(0xFF000000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255), &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

unsafe fn text(dc: HDC, s: &str, mut r: RECT, c: u32, flags: u32) {
    SetTextColor(dc, c);
    let w = wide(s);
    DrawTextW(dc, w.as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

unsafe fn text_w(dc: HDC, f: HFONT, s: &str) -> i32 {
    let old = SelectObject(dc, f);
    let w = wide(s);
    let mut sz: SIZE = zeroed();
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len().saturating_sub(1) as i32, &mut sz);
    SelectObject(dc, old);
    sz.cx
}

unsafe fn frame(h: HWND) {
    let p = pal();
    let set = |attr: u32, v: u32| DwmSetWindowAttribute(h, attr, &v as *const u32 as _, 4);
    set(20, !style().light() as u32);
    set(35, p.bg);
    set(36, p.text);
    set(34, mix(p.bg, p.text, 0.1));
    set(33, if style().square() { 1 } else { 2 });
}

unsafe fn copy_clipboard(h: HWND, s: &str) {
    let w = wide(s);
    let bytes = w.len() * 2;
    let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if mem.is_null() {
        return;
    }
    let ptr = GlobalLock(mem) as *mut u16;
    if ptr.is_null() {
        return;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), ptr, w.len());
    GlobalUnlock(mem);
    if OpenClipboard(h) != 0 {
        EmptyClipboard();
        SetClipboardData(CF_UNICODETEXT, mem);
        CloseClipboard();
    }
}

unsafe fn paste_clipboard(h: HWND) -> Option<String> {
    if OpenClipboard(h) == 0 {
        return None;
    }
    let data = GetClipboardData(CF_UNICODETEXT);
    let mut out = None;
    if !data.is_null() {
        let ptr = GlobalLock(data) as *const u16;
        if !ptr.is_null() {
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 128 {
                len += 1;
            }
            out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)));
            GlobalUnlock(data);
        }
    }
    CloseClipboard();
    out
}

fn grid_buttons(mode: Mode) -> (usize, usize, Vec<(&'static str, BtnAct, Tone)>) {
    match mode {
        Mode::Standard => (
            4,
            6,
            vec![
                ("%", BtnAct::UnOp(Unary::Pct), Tone::Func),
                ("CE", BtnAct::ClearEntry, Tone::Func),
                ("C", BtnAct::ClearAll, Tone::Func),
                ("⌫", BtnAct::Back, Tone::Func),
                ("1/x", BtnAct::UnOp(Unary::Inv), Tone::Func),
                ("x²", BtnAct::UnOp(Unary::Sq), Tone::Func),
                ("√x", BtnAct::UnOp(Unary::Sqrt), Tone::Func),
                ("÷", BtnAct::BinOp(Op::Div), Tone::Func),
                ("7", BtnAct::Digit('7'), Tone::Digit),
                ("8", BtnAct::Digit('8'), Tone::Digit),
                ("9", BtnAct::Digit('9'), Tone::Digit),
                ("×", BtnAct::BinOp(Op::Mul), Tone::Func),
                ("4", BtnAct::Digit('4'), Tone::Digit),
                ("5", BtnAct::Digit('5'), Tone::Digit),
                ("6", BtnAct::Digit('6'), Tone::Digit),
                ("−", BtnAct::BinOp(Op::Sub), Tone::Func),
                ("1", BtnAct::Digit('1'), Tone::Digit),
                ("2", BtnAct::Digit('2'), Tone::Digit),
                ("3", BtnAct::Digit('3'), Tone::Digit),
                ("+", BtnAct::BinOp(Op::Add), Tone::Func),
                ("±", BtnAct::UnOp(Unary::Neg), Tone::Digit),
                ("0", BtnAct::Digit('0'), Tone::Digit),
                (",", BtnAct::Dot, Tone::Digit),
                ("=", BtnAct::Equals, Tone::Accent),
            ],
        ),
        Mode::Scientific => (
            5,
            7,
            vec![
                ("xʸ", BtnAct::BinOp(Op::Pow), Tone::Func),
                ("%", BtnAct::UnOp(Unary::Pct), Tone::Func),
                ("CE", BtnAct::ClearEntry, Tone::Func),
                ("C", BtnAct::ClearAll, Tone::Func),
                ("⌫", BtnAct::Back, Tone::Func),
                ("sin", BtnAct::UnOp(Unary::Sin), Tone::Func),
                ("cos", BtnAct::UnOp(Unary::Cos), Tone::Func),
                ("tan", BtnAct::UnOp(Unary::Tan), Tone::Func),
                ("n!", BtnAct::UnOp(Unary::Fact), Tone::Func),
                ("÷", BtnAct::BinOp(Op::Div), Tone::Func),
                ("π", BtnAct::UnOp(Unary::Pi), Tone::Func),
                ("1/x", BtnAct::UnOp(Unary::Inv), Tone::Func),
                ("x²", BtnAct::UnOp(Unary::Sq), Tone::Func),
                ("√x", BtnAct::UnOp(Unary::Sqrt), Tone::Func),
                ("×", BtnAct::BinOp(Op::Mul), Tone::Func),
                ("e", BtnAct::UnOp(Unary::Euler), Tone::Func),
                ("7", BtnAct::Digit('7'), Tone::Digit),
                ("8", BtnAct::Digit('8'), Tone::Digit),
                ("9", BtnAct::Digit('9'), Tone::Digit),
                ("−", BtnAct::BinOp(Op::Sub), Tone::Func),
                ("log", BtnAct::UnOp(Unary::Log10), Tone::Func),
                ("4", BtnAct::Digit('4'), Tone::Digit),
                ("5", BtnAct::Digit('5'), Tone::Digit),
                ("6", BtnAct::Digit('6'), Tone::Digit),
                ("+", BtnAct::BinOp(Op::Add), Tone::Func),
                ("ln", BtnAct::UnOp(Unary::Ln), Tone::Func),
                ("1", BtnAct::Digit('1'), Tone::Digit),
                ("2", BtnAct::Digit('2'), Tone::Digit),
                ("3", BtnAct::Digit('3'), Tone::Digit),
                ("±", BtnAct::UnOp(Unary::Neg), Tone::Digit),
                ("", BtnAct::Dot, Tone::Plain),
                ("0", BtnAct::Digit('0'), Tone::Digit),
                (",", BtnAct::Dot, Tone::Digit),
                ("=", BtnAct::Equals, Tone::Accent),
                ("=", BtnAct::Equals, Tone::Accent),
            ],
        ),
    }
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    let (cw, ch) = (cr.right, cr.bottom);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cw, ch));
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);

    let p = pal();
    let (card_c, func_c, line_c) = (card(), mix(p.bg, card(), 0.55), mix(p.bg, p.text, 0.10));
    let (face, gface) = (wide(ui_face()), wide(icon_face()));
    let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
    let (f_chip, f_expr, f_btn, f_digit, f_mem, f_glyph) = (
        font(&face, 12, 600),
        font(&face, 13, 400),
        font(&face, 15, 400),
        font(&face, 17, 600),
        font(&face, 11, 600),
        font(&gface, 14, 400),
    );
    let of = SelectObject(dc, f_chip);
    fill(dc, cr, p.bg, 0);
    style::backdrop(dc, cr, SCALE.get());

    let (mode, deg, has_mem, expr, disp, err, hist_len) = CALC.with_borrow(|c| {
        (c.mode, c.deg, c.memory.is_some(), c.expr().to_string(), c.display().to_string(), c.error, c.history.len())
    });
    let hov = HOVER.get();
    let down = DOWN.get();
    let mut hits: Vec<Hit> = Vec::new();
    let mut push_btn = |rc: RECT, act: BtnAct, label: &str, f: HFONT, tone: Tone, active: bool| {
        let idx = hits.len();
        let is_h = hov == Some(idx);
        let is_d = down == Some(idx);
        let base = match tone {
            Tone::Accent => p.accent,
            Tone::Digit => card_c,
            Tone::Func => func_c,
            Tone::Chip => if active { p.accent } else { func_c },
            Tone::Plain => p.bg,
        };
        let bg = if tone == Tone::Plain {
            if is_d { mix(p.bg, p.text, 0.14) } else if is_h { mix(p.bg, p.text, 0.08) } else { p.bg }
        } else if tone == Tone::Accent || (tone == Tone::Chip && active) {
            if is_d { mix(base, p.bg, 0.25) } else if is_h { mix(base, p.text, 0.12) } else { base }
        } else {
            if is_d { mix(base, p.text, 0.14) } else if is_h { mix(base, p.text, 0.08) } else { base }
        };
        if tone != Tone::Plain || is_h || is_d {
            fill(dc, rc, bg, rr(12));
        }
        let fg = if tone == Tone::Accent || (tone == Tone::Chip && active) {
            on_accent()
        } else if tone == Tone::Plain && !active {
            p.dim
        } else {
            p.text
        };
        SelectObject(dc, f);
        text(dc, label, rc, fg, DT_CENTER);
        hits.push(Hit { rc, act });
    };

    let pad = sc(12);
    // Top bar: mode chips + DEG/RAD + Pin-on-top + History
    let top_y = sc(10);
    let chip_h = sc(28);
    let std_lbl = t!("Стандарт", "Standard", ja: "標準", pt: "Padrão", zh: "标准");
    let sci_lbl = t!("Научный", "Scientific", ja: "関数電卓", pt: "Científica", zh: "科学");
    let w_std = text_w(dc, f_chip, std_lbl) + sc(22);
    let w_sci = text_w(dc, f_chip, sci_lbl) + sc(22);
    push_btn(RECT { left: pad, top: top_y, right: pad + w_std, bottom: top_y + chip_h }, BtnAct::Mode(Mode::Standard), std_lbl, f_chip, Tone::Chip, mode == Mode::Standard);
    push_btn(RECT { left: pad + w_std + sc(6), top: top_y, right: pad + w_std + sc(6) + w_sci, bottom: top_y + chip_h }, BtnAct::Mode(Mode::Scientific), sci_lbl, f_chip, Tone::Chip, mode == Mode::Scientific);

    let icon_w = sc(30);
    let hist_rc = RECT { left: cw - pad - icon_w, top: top_y, right: cw - pad, bottom: top_y + chip_h };
    let pin_rc = RECT { left: hist_rc.left - sc(6) - icon_w, top: top_y, right: hist_rc.left - sc(6), bottom: top_y + chip_h };
    push_btn(pin_rc, BtnAct::PinTop, "\u{E718}", f_glyph, if TOPMOST.get() { Tone::Chip } else { Tone::Plain }, TOPMOST.get());
    push_btn(hist_rc, BtnAct::HistoryToggle, "\u{E81C}", f_glyph, if SHOW_HIST.get() { Tone::Chip } else { Tone::Plain }, SHOW_HIST.get());
    if mode == Mode::Scientific {
        let deg_w = sc(44);
        let deg_rc = RECT { left: pin_rc.left - sc(6) - deg_w, top: top_y, right: pin_rc.left - sc(6), bottom: top_y + chip_h };
        push_btn(deg_rc, BtnAct::DegRad, if deg { "DEG" } else { "RAD" }, f_chip, Tone::Func, false);
    }

    // Display area
    let disp_top = top_y + chip_h + sc(10);
    let disp_bot = disp_top + sc(96);
    SelectObject(dc, f_expr);
    text(dc, &expr, RECT { left: pad + sc(4), top: disp_top, right: cw - pad - sc(4), bottom: disp_top + sc(22) }, p.dim, DT_RIGHT);

    let shown = err.map_or_else(|| disp.clone(), |e| err_text(e).to_string());
    let mut big_px = if err.is_some() { 22 } else { 44 };
    while big_px > 20 {
        let f_try = font(&face, big_px, 600);
        let w = text_w(dc, f_try, &shown);
        DeleteObject(f_try);
        if w <= cw - 2 * pad - sc(8) {
            break;
        }
        big_px -= 3;
    }
    let f_big = font(&face, big_px, 600);
    SelectObject(dc, f_big);
    text(dc, &shown, RECT { left: pad + sc(4), top: disp_top + sc(22), right: cw - pad - sc(4), bottom: disp_bot }, p.text, DT_RIGHT);
    DeleteObject(f_big);

    if SHOW_HIST.get() {
        let panel = RECT { left: pad, top: disp_bot + sc(6), right: cw - pad, bottom: ch - pad };
        fill(dc, panel, card_c, rr(14));
        let hdr_h = sc(34);
        SelectObject(dc, f_chip);
        text(dc, t!("История", "History", ja: "履歴", pt: "Histórico", zh: "历史记录"), RECT { left: panel.left + sc(12), top: panel.top + sc(4), right: panel.right - sc(80), bottom: panel.top + hdr_h }, p.dim, DT_LEFT);
        if hist_len > 0 {
            let clr_lbl = t!("Очистить", "Clear", ja: "クリア", pt: "Limpar", zh: "清除");
            let clr_w = text_w(dc, f_chip, clr_lbl) + sc(16);
            push_btn(RECT { left: panel.right - sc(8) - clr_w, top: panel.top + sc(4), right: panel.right - sc(8), bottom: panel.top + hdr_h - sc(2) }, BtnAct::HistClear, clr_lbl, f_chip, Tone::Plain, true);
        }
        fill(dc, RECT { left: panel.left + sc(10), top: panel.top + hdr_h, right: panel.right - sc(10), bottom: panel.top + hdr_h + 1 }, line_c, 0);
        if hist_len == 0 {
            SelectObject(dc, f_expr);
            text(dc, t!("Пока пусто", "No history yet", ja: "履歴はまだありません", pt: "Ainda sem histórico", zh: "暂无历史记录"), RECT { left: panel.left, top: panel.top + hdr_h, right: panel.right, bottom: panel.bottom }, p.dim, DT_CENTER);
        } else {
            let row_h = sc(54);
            let list_top = panel.top + hdr_h + sc(4);
            let max_sc = (hist_len as i32 * row_h - (panel.bottom - list_top)).max(0);
            let scroll = HIST_SCROLL.get().clamp(0, max_sc);
            HIST_SCROLL.set(scroll);
            let saved = SaveDC(dc);
            IntersectClipRect(dc, panel.left, list_top, panel.right, panel.bottom);
            CALC.with_borrow(|c| {
                for (i, item) in c.history.iter().enumerate() {
                    let y = list_top + i as i32 * row_h - scroll;
                    if y + row_h < list_top || y > panel.bottom {
                        continue;
                    }
                    let r = RECT { left: panel.left + sc(6), top: y, right: panel.right - sc(6), bottom: y + row_h - sc(2) };
                    let idx = hits.len();
                    if hov == Some(idx) {
                        fill(dc, r, mix(card_c, p.text, 0.08), rr(10));
                    }
                    SelectObject(dc, f_expr);
                    text(dc, &item.expr, RECT { left: r.left + sc(10), top: r.top + sc(4), right: r.right - sc(10), bottom: r.top + sc(22) }, p.dim, DT_RIGHT);
                    SelectObject(dc, f_digit);
                    text(dc, &item.result, RECT { left: r.left + sc(10), top: r.top + sc(20), right: r.right - sc(10), bottom: r.bottom - sc(4) }, p.text, DT_RIGHT);
                    hits.push(Hit { rc: r, act: BtnAct::HistPick(i) });
                }
            });
            RestoreDC(dc, saved);
        }
    } else {
        // Memory row
        let mem_top = disp_bot + sc(2);
        let mem_h = sc(28);
        let mem_w = (cw - 2 * pad - sc(16)) / 5;
        let mems = [
            ("MC", BtnAct::MemClear, has_mem),
            ("MR", BtnAct::MemRecall, has_mem),
            ("M+", BtnAct::MemAdd, true),
            ("M-", BtnAct::MemSub, true),
            ("MS", BtnAct::MemStore, true),
        ];
        for (i, &(lbl, act, active)) in mems.iter().enumerate() {
            let x = pad + i as i32 * (mem_w + sc(4));
            push_btn(RECT { left: x, top: mem_top, right: x + mem_w, bottom: mem_top + mem_h }, act, lbl, f_mem, Tone::Plain, active);
        }

        // Button grid
        let grid_top = mem_top + mem_h + sc(8);
        let grid_bot = ch - pad;
        let gap = sc(6);
        let (cols, rows, btns) = grid_buttons(mode);
        let cell_w = ((cw - 2 * pad - (cols as i32 - 1) * gap) / cols as i32).max(sc(24));
        let cell_h = ((grid_bot - grid_top - (rows as i32 - 1) * gap) / rows as i32).max(sc(24));
        for row in 0..rows {
            for col in 0..cols {
                let idx = row * cols + col;
                let (lbl, act, tone) = btns[idx];
                if mode == Mode::Scientific && row == 6 && col == 0 {
                    continue;
                }
                if mode == Mode::Scientific && row == 6 && col == 4 {
                    continue; // merged into col 3..4 '=' button
                }
                let x0 = pad + col as i32 * (cell_w + gap);
                let y0 = grid_top + row as i32 * (cell_h + gap);
                let x1 = if mode == Mode::Scientific && row == 6 && col == 3 {
                    x0 + 2 * cell_w + gap
                } else {
                    x0 + cell_w
                };
                let f = if tone == Tone::Digit { f_digit } else { f_btn };
                push_btn(RECT { left: x0, top: y0, right: x1, bottom: y0 + cell_h }, act, lbl, f, tone, false);
            }
        }
    }

    HITS.set(hits);
    BitBlt(wdc, 0, 0, cw, ch, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_chip, f_expr, f_btn, f_digit, f_mem, f_glyph] {
        DeleteObject(f);
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

unsafe fn run_action(h: HWND, act: BtnAct) {
    let mut need_resize = None;
    match act {
        BtnAct::Mode(m) => {
            SHOW_HIST.set(false);
            CALC.with_borrow_mut(|c| {
                if c.mode != m {
                    c.mode = m;
                    need_resize = Some(m);
                }
            });
        }
        BtnAct::DegRad => CALC.with_borrow_mut(|c| c.deg = !c.deg),
        BtnAct::PinTop => {
            let on = !TOPMOST.get();
            TOPMOST.set(on);
            SetWindowPos(h, if on { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        BtnAct::HistoryToggle => {
            SHOW_HIST.set(!SHOW_HIST.get());
            HIST_SCROLL.set(0);
        }
        BtnAct::HistPick(i) => {
            CALC.with_borrow_mut(|c| c.recall_history(i));
            SHOW_HIST.set(false);
        }
        BtnAct::HistClear => CALC.with_borrow_mut(|c| c.clear_history()),
        BtnAct::MemClear => CALC.with_borrow_mut(|c| c.mem_clear()),
        BtnAct::MemRecall => CALC.with_borrow_mut(|c| c.mem_recall()),
        BtnAct::MemAdd => CALC.with_borrow_mut(|c| c.mem_add()),
        BtnAct::MemSub => CALC.with_borrow_mut(|c| c.mem_sub()),
        BtnAct::MemStore => CALC.with_borrow_mut(|c| c.mem_store()),
        BtnAct::Digit(d) => CALC.with_borrow_mut(|c| c.digit(d)),
        BtnAct::Dot => CALC.with_borrow_mut(|c| c.dot()),
        BtnAct::Back => CALC.with_borrow_mut(|c| c.backspace()),
        BtnAct::ClearEntry => CALC.with_borrow_mut(|c| c.clear_entry()),
        BtnAct::ClearAll => CALC.with_borrow_mut(|c| c.clear_all()),
        BtnAct::BinOp(op) => CALC.with_borrow_mut(|c| c.op(op)),
        BtnAct::UnOp(u) => CALC.with_borrow_mut(|c| c.unary(u)),
        BtnAct::Equals => CALC.with_borrow_mut(|c| c.equals()),
    }
    if let Some(m) = need_resize {
        let mut r: RECT = zeroed();
        GetWindowRect(h, &mut r);
        let w = sc(if m == Mode::Scientific { 420 } else { 340 });
        let cur_h = r.bottom - r.top;
        SetWindowPos(h, null_mut(), 0, 0, w, cur_h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    InvalidateRect(h, null(), 0);
}

fn hit_at(x: i32, y: i32) -> Option<usize> {
    HITS.with_borrow(|v| v.iter().rposition(|h| x >= h.rc.left && x < h.rc.right && y >= h.rc.top && y < h.rc.bottom))
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: sc(300), y: sc(440) };
        }
        WM_MOUSEMOVE => {
            let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut te);
            let now = hit_at(x, y);
            if HOVER.replace(now) != now {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            if HOVER.replace(None).is_some() || DOWN.replace(None).is_some() {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            DOWN.set(hit_at(x, y));
            SetCapture(h);
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP => {
            let d = DOWN.take();
            ReleaseCapture();
            let now = hit_at(x, y);
            if d.is_some() && d == now {
                if let Some(act) = HITS.with_borrow(|v| now.and_then(|i| v.get(i).map(|x| x.act))) {
                    run_action(h, act);
                }
            } else {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_CAPTURECHANGED => {
            if DOWN.replace(None).is_some() {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEWHEEL if SHOW_HIST.get() => {
            let d = (wp >> 16) as i16 as i32;
            HIST_SCROLL.set((HIST_SCROLL.get() - d / 120 * sc(36)).max(0));
            InvalidateRect(h, null(), 0);
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            match wp as u16 {
                VK_RETURN => run_action(h, BtnAct::Equals),
                VK_BACK => run_action(h, BtnAct::Back),
                VK_ESCAPE => run_action(h, BtnAct::ClearAll),
                VK_DELETE => run_action(h, BtnAct::ClearEntry),
                VK_F9 => run_action(h, BtnAct::UnOp(Unary::Neg)),
                0x43 if ctrl => copy_clipboard(h, &CALC.with_borrow(|c| c.copy_text())),
                0x56 if ctrl => {
                    if let Some(s) = paste_clipboard(h) {
                        CALC.with_borrow_mut(|c| {
                            c.paste(&s);
                        });
                        InvalidateRect(h, null(), 0);
                    }
                }
                0x48 if ctrl => run_action(h, BtnAct::HistoryToggle),
                _ => return DefWindowProcW(h, msg, wp, lp),
            }
        }
        WM_CHAR => {
            if GetKeyState(VK_CONTROL as i32) >= 0 {
                if let Some(ch) = char::from_u32(wp as u32) {
                    match ch {
                        '0'..='9' => run_action(h, BtnAct::Digit(ch)),
                        '.' | ',' => run_action(h, BtnAct::Dot),
                        '+' => run_action(h, BtnAct::BinOp(Op::Add)),
                        '-' => run_action(h, BtnAct::BinOp(Op::Sub)),
                        '*' | 'x' | 'X' => run_action(h, BtnAct::BinOp(Op::Mul)),
                        '/' => run_action(h, BtnAct::BinOp(Op::Div)),
                        '%' => run_action(h, BtnAct::UnOp(Unary::Pct)),
                        '^' => run_action(h, BtnAct::BinOp(Op::Pow)),
                        '=' => run_action(h, BtnAct::Equals),
                        _ => {}
                    }
                }
            }
        }
        m if m == style::msg() => {
            style::reload();
            SetWindowTextW(h, wide(title()).as_ptr());
            frame(h);
            InvalidateRect(h, null(), 0);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

fn main() {
    unsafe {
        SetProcessDPIAware();
        let dc = GetDC(null_mut());
        SCALE.set((GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0).max(1.0));
        ReleaseDC(null_mut(), dc);

        let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, zeroed());
        inp.GdiplusVersion = 1;
        GdiplusStartup(&mut tok, &inp, null_mut());

        let hi = GetModuleHandleW(null());
        let cls = wide(CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: hi,
            hIcon: LoadIconW(hi, 1 as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);

        let st = WS_OVERLAPPEDWINDOW;
        let mut r = RECT { left: 0, top: 0, right: sc(340), bottom: sc(540) };
        AdjustWindowRect(&mut r, st, 0);
        let h = CreateWindowExW(
            0,
            cls.as_ptr(),
            wide(title()).as_ptr(),
            st | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            null_mut(),
            null_mut(),
            hi,
            null(),
        );
        if h.is_null() {
            return;
        }
        frame(h);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
