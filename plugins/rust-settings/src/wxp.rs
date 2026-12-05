//! Super WXP (modern Windows XP Luna) visual theme for rust-settings.
use std::ptr::null_mut;
use winrust_common::style::{Style, rgb, style};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus::*},
    UI::WindowsAndMessaging::*,
};

use crate::sys::wide;

pub const TITLE_H: i32 = 38;
pub const NAV_TOP: i32 = 44;
pub const ROWS_TOP: i32 = 84;

pub fn on() -> bool {
    style() == Style::SuperWxp
}

fn p(v: i32, dpi: i32) -> i32 {
    (v as f64 * (dpi as f64 / 96.0)).round() as i32
}

fn pf(v: i32, dpi: i32) -> f32 {
    v as f32 * (dpi as f32 / 96.0)
}

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | ((c >> 16) & 255)
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| (((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t).round() as u32;
    ch(0) | (ch(8) << 8) | (ch(16) << 16)
}

unsafe fn text(dc: HDC, font: isize, s: &str, mut r: RECT, color: u32, flags: u32) {
    unsafe {
        SelectObject(dc, font as _);
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, color);
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
    }
}

unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    unsafe {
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
}

unsafe fn top_round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    unsafe {
        let mut path: *mut GpPath = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let d = (rad * 2.0).min(w).min(h * 2.0).max(1.0);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathLine(path, x + w, y + h, x, y + h);
        GdipClosePathFigure(path);
        path
    }
}

unsafe fn bot_round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    unsafe {
        let mut path: *mut GpPath = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let d = (rad * 2.0).min(w).min(h * 2.0).max(1.0);
        GdipAddPathLine(path, x, y, x + w, y);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }
}

unsafe fn fill_vgrad_rect(g: *mut GpGraphics, x: i32, y: i32, w: i32, h: i32, top: u32, bot: u32) {
    unsafe {
        if w <= 0 || h <= 0 {
            return;
        }
        let mut br: *mut GpLineGradient = null_mut();
        let p0 = PointF { X: x as f32, Y: y as f32 };
        let p1 = PointF { X: x as f32, Y: (y + h) as f32 };
        if GdipCreateLineBrush(&p0, &p1, top, bot, WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
            GdipFillRectangle(g, br as *mut GpBrush, x as f32, y as f32, w as f32, h as f32);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn fill_vgrad_path(g: *mut GpGraphics, path: *mut GpPath, y0: f32, y1: f32, top: u32, bot: u32) {
    unsafe {
        let mut br: *mut GpLineGradient = null_mut();
        let p0 = PointF { X: 0.0, Y: y0 };
        let p1 = PointF { X: 0.0, Y: y1.max(y0 + 1.0) };
        if GdipCreateLineBrush(&p0, &p1, top, bot, WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn fill_hgrad_path(g: *mut GpGraphics, path: *mut GpPath, x0: f32, x1: f32, left: u32, right: u32) {
    unsafe {
        let mut br: *mut GpLineGradient = null_mut();
        let p0 = PointF { X: x0, Y: 0.0 };
        let p1 = PointF { X: x1.max(x0 + 1.0), Y: 0.0 };
        if GdipCreateLineBrush(&p0, &p1, left, right, WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn fill_solid_path(g: *mut GpGraphics, path: *mut GpPath, color: u32) {
    unsafe {
        let mut br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(color, &mut br) == Ok && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn stroke_path(g: *mut GpGraphics, path: *mut GpPath, color: u32, width: f32) {
    unsafe {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(color, width, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
    }
}

unsafe fn fill_round_grad(g: *mut GpGraphics, r: RECT, rad: f32, top: u32, bot: u32, border: Option<u32>) {
    unsafe {
        let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let path = round_path(r.left as f32, r.top as f32, w, h, rad);
        fill_vgrad_path(g, path, r.top as f32, r.bottom as f32, top, bot);
        if let Some(bc) = border {
            stroke_path(g, path, bc, 1.0);
        }
        GdipDeletePath(path);
    }
}

#[derive(Clone, Copy)]
struct BoxMap {
    x0: f32,
    y0: f32,
    s: f32,
}

impl BoxMap {
    fn from_rect(r: RECT) -> Self {
        let w = (r.right - r.left) as f32;
        let h = (r.bottom - r.top) as f32;
        let s = w.min(h).max(1.0);
        Self { x0: r.left as f32 + (w - s) * 0.5, y0: r.top as f32 + (h - s) * 0.5, s }
    }
    fn x(self, nx: f32) -> f32 { self.x0 + nx * self.s }
    fn y(self, ny: f32) -> f32 { self.y0 + ny * self.s }
    fn w(self, nw: f32) -> f32 { nw * self.s }
    fn pt(self, nx: f32, ny: f32) -> PointF { PointF { X: self.x(nx), Y: self.y(ny) } }
}

unsafe fn fill_ellipse_grad(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, top: u32, bot: u32) {
    unsafe {
        let mut br: *mut GpLineGradient = null_mut();
        let p0 = PointF { X: x, Y: y };
        let p1 = PointF { X: x, Y: (y + h).max(y + 1.0) };
        if GdipCreateLineBrush(&p0, &p1, top, bot, WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
            GdipFillEllipse(g, br as *mut GpBrush, x, y, w, h);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn fill_ellipse_solid(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, color: u32) {
    unsafe {
        let mut br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(color, &mut br) == Ok && !br.is_null() {
            GdipFillEllipse(g, br as *mut GpBrush, x, y, w, h);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn stroke_ellipse(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, color: u32, width: f32) {
    unsafe {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(color, width, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            GdipDrawEllipse(g, pen, x, y, w, h);
            GdipDeletePen(pen);
        }
    }
}

unsafe fn fill_poly_grad(g: *mut GpGraphics, pts: &[PointF], y0: f32, y1: f32, top: u32, bot: u32) {
    unsafe {
        let mut br: *mut GpLineGradient = null_mut();
        let p0 = PointF { X: 0.0, Y: y0 };
        let p1 = PointF { X: 0.0, Y: y1.max(y0 + 1.0) };
        if GdipCreateLineBrush(&p0, &p1, top, bot, WrapModeTileFlipXY, &mut br) == Ok && !br.is_null() {
            GdipFillPolygon(g, br as *mut GpBrush, pts.as_ptr(), pts.len() as i32, FillModeAlternate);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn fill_poly_solid(g: *mut GpGraphics, pts: &[PointF], color: u32) {
    unsafe {
        let mut br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(color, &mut br) == Ok && !br.is_null() {
            GdipFillPolygon(g, br as *mut GpBrush, pts.as_ptr(), pts.len() as i32, FillModeAlternate);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
}

unsafe fn stroke_poly(g: *mut GpGraphics, pts: &[PointF], color: u32, width: f32) {
    unsafe {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(color, width, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            GdipDrawPolygon(g, pen, pts.as_ptr(), pts.len() as i32);
            GdipDeletePen(pen);
        }
    }
}

unsafe fn draw_line(g: *mut GpGraphics, x0: f32, y0: f32, x1: f32, y1: f32, color: u32, width: f32) {
    unsafe {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(color, width, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawLine(g, pen, x0, y0, x1, y1);
            GdipDeletePen(pen);
        }
    }
}

unsafe fn draw_arc(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32, color: u32, width: f32) {
    unsafe {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(color, width, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawArc(g, pen, x, y, w, h, start, sweep);
            GdipDeletePen(pen);
        }
    }
}

unsafe fn paint_xp_settings_gear(g: *mut GpGraphics, r: RECT) {
    unsafe {
        let m = BoxMap::from_rect(r);
        let (cx, cy) = (m.x(0.5), m.y(0.5));
        let mut pts = Vec::with_capacity(16);
        for i in 0..16 {
            let a = (i as f32) * std::f32::consts::PI / 8.0 - 0.19;
            let rad = if i % 2 == 0 { m.w(0.44) } else { m.w(0.32) };
            pts.push(PointF { X: cx + rad * a.cos(), Y: cy + rad * a.sin() });
        }
        let mut sh = pts.clone();
        for p in &mut sh {
            p.Y += m.w(0.05);
        }
        fill_poly_solid(g, &sh, argb(rgb(8, 28, 72), 0.34));
        fill_poly_grad(g, &pts, m.y(0.06), m.y(0.94), argb(rgb(250, 252, 255), 1.0), argb(rgb(142, 160, 186), 1.0));
        stroke_poly(g, &pts, argb(rgb(88, 108, 138), 0.95), 1.0);

        fill_ellipse_grad(g, m.x(0.28), m.y(0.28), m.w(0.44), m.w(0.44), argb(rgb(138, 218, 255), 1.0), argb(rgb(22, 108, 222), 1.0));
        stroke_ellipse(g, m.x(0.28), m.y(0.28), m.w(0.44), m.w(0.44), argb(rgb(245, 250, 255), 0.92), 1.1);
        fill_ellipse_solid(g, m.x(0.36), m.y(0.33), m.w(0.18), m.w(0.12), argb(rgb(255, 255, 255), 0.55));
    }
}

unsafe fn paint_xp_icon(g: *mut GpGraphics, page: usize, r: RECT) {
    unsafe {
        let m = BoxMap::from_rect(r);
        let rim_w = (m.s * 0.045).max(1.0);
        match page {
            0 => {
                // Tela: XP silver monitor with Bliss sky/hill screen
                let stand = [m.pt(0.34, 0.78), m.pt(0.66, 0.78), m.pt(0.76, 0.93), m.pt(0.24, 0.93)];
                fill_poly_grad(g, &stand, m.y(0.78), m.y(0.93), argb(rgb(228, 236, 248), 1.0), argb(rgb(132, 150, 176), 1.0));
                stroke_poly(g, &stand, argb(rgb(88, 108, 138), 0.9), 1.0);

                let bez = rc(m.x(0.06) as i32, m.y(0.10) as i32, m.x(0.94) as i32, m.y(0.78) as i32);
                let sh = rc(bez.left, bez.top + 2, bez.right, bez.bottom + 2);
                fill_round_grad(g, sh, m.w(0.10), argb(rgb(8, 28, 72), 0.28), argb(rgb(8, 28, 72), 0.28), None);
                fill_round_grad(g, bez, m.w(0.10), argb(rgb(244, 248, 254), 1.0), argb(rgb(154, 172, 198), 1.0), Some(argb(rgb(96, 118, 148), 0.95)));

                let scr = rc(m.x(0.13) as i32, m.y(0.17) as i32, m.x(0.87) as i32, m.y(0.69) as i32);
                fill_round_grad(g, scr, m.w(0.04), argb(rgb(122, 208, 255), 1.0), argb(rgb(24, 112, 222), 1.0), Some(argb(rgb(22, 74, 148), 0.85)));
                let hill = [m.pt(0.14, 0.68), m.pt(0.14, 0.56), m.pt(0.46, 0.49), m.pt(0.86, 0.57), m.pt(0.86, 0.68)];
                fill_poly_grad(g, &hill, m.y(0.49), m.y(0.68), argb(rgb(130, 228, 86), 1.0), argb(rgb(42, 152, 44), 1.0));
                fill_ellipse_solid(g, m.x(0.18), m.y(0.20), m.w(0.38), m.w(0.16), argb(rgb(255, 255, 255), 0.34));
            }
            1 => {
                // Som: Classic 3D speaker + glowing cyan sound waves
                let cone = [m.pt(0.08, 0.38), m.pt(0.26, 0.38), m.pt(0.54, 0.16), m.pt(0.54, 0.84), m.pt(0.26, 0.62), m.pt(0.08, 0.62)];
                let mut sh = cone.clone();
                for p in &mut sh { p.Y += m.w(0.04); }
                fill_poly_solid(g, &sh, argb(rgb(8, 28, 72), 0.30));
                fill_poly_grad(g, &cone, m.y(0.16), m.y(0.84), argb(rgb(250, 252, 255), 1.0), argb(rgb(138, 154, 178), 1.0));
                stroke_poly(g, &cone, argb(rgb(74, 96, 128), 0.95), rim_w);
                let box_p = [m.pt(0.08, 0.38), m.pt(0.26, 0.38), m.pt(0.26, 0.62), m.pt(0.08, 0.62)];
                fill_poly_grad(g, &box_p, m.y(0.38), m.y(0.62), argb(rgb(96, 122, 158), 1.0), argb(rgb(48, 68, 98), 1.0));

                let sw = (m.s * 0.085).max(1.5);
                draw_arc(g, m.x(0.46), m.y(0.29), m.w(0.24), m.w(0.42), -52.0, 104.0, argb(rgb(132, 238, 255), 1.0), sw);
                draw_arc(g, m.x(0.54), m.y(0.18), m.w(0.38), m.w(0.64), -54.0, 108.0, argb(rgb(255, 224, 106), 0.96), sw);
            }
            2 => {
                // Energia: Emerald-green glossy battery + golden lightning bolt
                let cap = rc(m.x(0.36) as i32, m.y(0.07) as i32, m.x(0.64) as i32, m.y(0.18) as i32);
                fill_round_grad(g, cap, m.w(0.04), argb(rgb(246, 250, 255), 1.0), argb(rgb(148, 166, 190), 1.0), Some(argb(rgb(88, 110, 138), 0.9)));

                let body = rc(m.x(0.22) as i32, m.y(0.16) as i32, m.x(0.78) as i32, m.y(0.92) as i32);
                let sh = rc(body.left, body.top + 2, body.right, body.bottom + 2);
                fill_round_grad(g, sh, m.w(0.10), argb(rgb(8, 28, 72), 0.28), argb(rgb(8, 28, 72), 0.28), None);
                fill_round_grad(g, body, m.w(0.10), argb(rgb(142, 240, 92), 1.0), argb(rgb(24, 138, 36), 1.0), Some(argb(rgb(206, 252, 186), 0.9)));
                fill_ellipse_solid(g, m.x(0.28), m.y(0.20), m.w(0.12), m.w(0.56), argb(rgb(255, 255, 255), 0.28));

                let bolt = [m.pt(0.55, 0.26), m.pt(0.36, 0.54), m.pt(0.50, 0.54), m.pt(0.42, 0.80), m.pt(0.66, 0.48), m.pt(0.51, 0.48)];
                fill_poly_grad(g, &bolt, m.y(0.26), m.y(0.80), argb(rgb(255, 248, 132), 1.0), argb(rgb(246, 164, 16), 1.0));
                stroke_poly(g, &bolt, argb(rgb(168, 96, 8), 0.9), 1.0);
            }
            3 => {
                // Rede: Glossy Earth globe + continents + silver rim
                fill_ellipse_solid(g, m.x(0.10), m.y(0.13), m.w(0.80), m.w(0.80), argb(rgb(8, 28, 72), 0.28));
                fill_ellipse_grad(g, m.x(0.10), m.y(0.08), m.w(0.80), m.w(0.80), argb(rgb(118, 214, 255), 1.0), argb(rgb(18, 92, 208), 1.0));

                let c1 = [m.pt(0.22, 0.30), m.pt(0.42, 0.22), m.pt(0.48, 0.42), m.pt(0.36, 0.54), m.pt(0.24, 0.48)];
                let c2 = [m.pt(0.54, 0.34), m.pt(0.76, 0.28), m.pt(0.80, 0.56), m.pt(0.64, 0.68), m.pt(0.52, 0.52)];
                fill_poly_grad(g, &c1, m.y(0.22), m.y(0.54), argb(rgb(138, 238, 102), 0.95), argb(rgb(42, 152, 52), 0.95));
                fill_poly_grad(g, &c2, m.y(0.28), m.y(0.68), argb(rgb(138, 238, 102), 0.95), argb(rgb(42, 152, 52), 0.95));

                fill_ellipse_solid(g, m.x(0.22), m.y(0.13), m.w(0.38), m.w(0.20), argb(rgb(255, 255, 255), 0.38));
                stroke_ellipse(g, m.x(0.10), m.y(0.08), m.w(0.80), m.w(0.80), argb(rgb(236, 248, 255), 0.92), rim_w);
            }
            4 => {
                // Bluetooth: Glossy sapphire pill/gem + white Bluetooth rune
                let pill = rc(m.x(0.20) as i32, m.y(0.08) as i32, m.x(0.80) as i32, m.y(0.92) as i32);
                let sh = rc(pill.left, pill.top + 2, pill.right, pill.bottom + 2);
                fill_round_grad(g, sh, m.w(0.30), argb(rgb(8, 28, 72), 0.28), argb(rgb(8, 28, 72), 0.28), None);
                fill_round_grad(g, pill, m.w(0.30), argb(rgb(108, 198, 255), 1.0), argb(rgb(16, 86, 204), 1.0), Some(argb(rgb(228, 244, 255), 0.92)));
                fill_ellipse_solid(g, m.x(0.28), m.y(0.13), m.w(0.44), m.w(0.24), argb(rgb(255, 255, 255), 0.30));

                let bw = (m.s * 0.08).max(1.4);
                let p_top = m.pt(0.50, 0.24);
                let p_bot = m.pt(0.50, 0.76);
                let p_ur = m.pt(0.68, 0.37);
                let p_lr = m.pt(0.68, 0.63);
                let p_ul = m.pt(0.33, 0.38);
                let p_ll = m.pt(0.33, 0.62);
                let c = argb(rgb(255, 255, 255), 0.98);
                draw_line(g, p_top.X, p_top.Y, p_bot.X, p_bot.Y, c, bw);
                draw_line(g, p_top.X, p_top.Y, p_ur.X, p_ur.Y, c, bw);
                draw_line(g, p_ur.X, p_ur.Y, p_ll.X, p_ll.Y, c, bw);
                draw_line(g, p_ul.X, p_ul.Y, p_lr.X, p_lr.Y, c, bw);
                draw_line(g, p_lr.X, p_lr.Y, p_bot.X, p_bot.Y, c, bw);
            }
            5 => {
                // Apps: Classic XP golden software box + gleaming silver CD-ROM
                fill_ellipse_solid(g, m.x(0.36), m.y(0.16), m.w(0.56), m.w(0.56), argb(rgb(8, 28, 72), 0.25));
                fill_ellipse_grad(g, m.x(0.36), m.y(0.12), m.w(0.56), m.w(0.56), argb(rgb(248, 252, 255), 1.0), argb(rgb(154, 194, 240), 1.0));
                stroke_ellipse(g, m.x(0.36), m.y(0.12), m.w(0.56), m.w(0.56), argb(rgb(102, 138, 184), 0.9), rim_w);
                fill_ellipse_solid(g, m.x(0.57), m.y(0.33), m.w(0.14), m.w(0.14), argb(rgb(42, 112, 210), 0.85));

                let bx = rc(m.x(0.08) as i32, m.y(0.34) as i32, m.x(0.64) as i32, m.y(0.88) as i32);
                let sh = rc(bx.left, bx.top + 2, bx.right, bx.bottom + 2);
                fill_round_grad(g, sh, m.w(0.08), argb(rgb(8, 28, 72), 0.28), argb(rgb(8, 28, 72), 0.28), None);
                fill_round_grad(g, bx, m.w(0.08), argb(rgb(255, 224, 120), 1.0), argb(rgb(224, 138, 22), 1.0), Some(argb(rgb(154, 88, 12), 0.9)));
                let flap = [m.pt(0.10, 0.44), m.pt(0.62, 0.44), m.pt(0.54, 0.34), m.pt(0.18, 0.34)];
                fill_poly_solid(g, &flap, argb(rgb(255, 244, 188), 0.65));
            }
            6 => {
                // Windows Update: XP 4-color glossy security shield
                let outer = [m.pt(0.50, 0.08), m.pt(0.86, 0.20), m.pt(0.82, 0.58), m.pt(0.50, 0.92), m.pt(0.18, 0.58), m.pt(0.14, 0.20)];
                let mut sh = outer.clone();
                for p in &mut sh { p.Y += m.w(0.04); }
                fill_poly_solid(g, &sh, argb(rgb(8, 28, 72), 0.30));
                fill_poly_grad(g, &outer, m.y(0.08), m.y(0.92), argb(rgb(250, 252, 255), 1.0), argb(rgb(148, 166, 190), 1.0));
                stroke_poly(g, &outer, argb(rgb(88, 108, 138), 0.95), rim_w);

                let q1 = [m.pt(0.21, 0.24), m.pt(0.49, 0.16), m.pt(0.49, 0.49), m.pt(0.23, 0.49)];
                let q2 = [m.pt(0.51, 0.16), m.pt(0.79, 0.24), m.pt(0.77, 0.49), m.pt(0.51, 0.49)];
                let q3 = [m.pt(0.24, 0.51), m.pt(0.49, 0.51), m.pt(0.49, 0.83), m.pt(0.26, 0.58)];
                let q4 = [m.pt(0.51, 0.51), m.pt(0.76, 0.51), m.pt(0.74, 0.58), m.pt(0.51, 0.83)];
                fill_poly_grad(g, &q1, m.y(0.16), m.y(0.49), argb(rgb(255, 114, 92), 1.0), argb(rgb(214, 48, 32), 1.0));
                fill_poly_grad(g, &q2, m.y(0.16), m.y(0.49), argb(rgb(142, 232, 92), 1.0), argb(rgb(56, 166, 36), 1.0));
                fill_poly_grad(g, &q3, m.y(0.51), m.y(0.83), argb(rgb(92, 188, 255), 1.0), argb(rgb(24, 112, 224), 1.0));
                fill_poly_grad(g, &q4, m.y(0.51), m.y(0.83), argb(rgb(255, 226, 92), 1.0), argb(rgb(232, 160, 18), 1.0));
                fill_ellipse_solid(g, m.x(0.26), m.y(0.20), m.w(0.32), m.w(0.14), argb(rgb(255, 255, 255), 0.34));
            }
            7 => {
                // Personalização: Ivory artist palette + colorful paint dots + brush
                fill_ellipse_solid(g, m.x(0.10), m.y(0.18), m.w(0.78), m.w(0.68), argb(rgb(8, 28, 72), 0.26));
                fill_ellipse_grad(g, m.x(0.10), m.y(0.14), m.w(0.78), m.w(0.68), argb(rgb(255, 250, 236), 1.0), argb(rgb(220, 202, 168), 1.0));
                stroke_ellipse(g, m.x(0.10), m.y(0.14), m.w(0.78), m.w(0.68), argb(rgb(154, 134, 102), 0.92), rim_w);

                fill_ellipse_solid(g, m.x(0.24), m.y(0.30), m.w(0.14), m.w(0.14), argb(rgb(236, 62, 54), 1.0));
                fill_ellipse_solid(g, m.x(0.44), m.y(0.22), m.w(0.14), m.w(0.14), argb(rgb(248, 194, 34), 1.0));
                fill_ellipse_solid(g, m.x(0.64), m.y(0.30), m.w(0.14), m.w(0.14), argb(rgb(64, 188, 76), 1.0));
                fill_ellipse_solid(g, m.x(0.60), m.y(0.54), m.w(0.15), m.w(0.15), argb(rgb(42, 134, 242), 1.0));
                fill_ellipse_solid(g, m.x(0.26), m.y(0.54), m.w(0.14), m.w(0.14), argb(rgb(36, 98, 188), 0.45));

                let bw = (m.s * 0.11).max(2.0);
                draw_line(g, m.x(0.32), m.y(0.76), m.x(0.76), m.y(0.24), argb(rgb(168, 96, 42), 1.0), bw);
                draw_line(g, m.x(0.74), m.y(0.26), m.x(0.86), m.y(0.12), argb(rgb(68, 198, 255), 1.0), bw * 1.15);
            }
            _ => {
                // Sobre: Iconic XP crystal-blue glass 'i' orb
                fill_ellipse_solid(g, m.x(0.10), m.y(0.13), m.w(0.80), m.w(0.80), argb(rgb(8, 28, 72), 0.28));
                fill_ellipse_grad(g, m.x(0.10), m.y(0.08), m.w(0.80), m.w(0.80), argb(rgb(124, 214, 255), 1.0), argb(rgb(18, 90, 212), 1.0));
                fill_ellipse_solid(g, m.x(0.20), m.y(0.12), m.w(0.42), m.w(0.22), argb(rgb(255, 255, 255), 0.42));
                stroke_ellipse(g, m.x(0.10), m.y(0.08), m.w(0.80), m.w(0.80), argb(rgb(238, 248, 255), 0.94), rim_w);

                let c = argb(rgb(255, 255, 255), 0.98);
                fill_ellipse_solid(g, m.x(0.44), m.y(0.26), m.w(0.12), m.w(0.12), c);
                let sw = (m.s * 0.11).max(2.0);
                draw_line(g, m.x(0.50), m.y(0.46), m.x(0.50), m.y(0.72), c, sw);
            }
        }
    }
}

unsafe fn paint_chevron_badge(g: *mut GpGraphics, cx: f32, cy: f32, rad: f32, down: bool) {
    unsafe {
        let path = round_path(cx - rad, cy - rad, rad * 2.0, rad * 2.0, rad);
        fill_solid_path(g, path, argb(rgb(255, 255, 255), 0.24));
        stroke_path(g, path, argb(rgb(255, 255, 255), 0.55), 1.0);
        GdipDeletePath(path);

        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(rgb(255, 255, 255), 0.96), 1.6, UnitPixel, &mut pen) == Ok && !pen.is_null() {
            let d = rad * 0.42;
            let dy = if down { -d * 0.35 } else { d * 0.35 };
            let tip = if down { cy + d * 0.55 } else { cy - d * 0.55 };
            GdipDrawLine(g, pen, cx - d, cy + dy, cx, tip);
            GdipDrawLine(g, pen, cx, tip, cx + d, cy + dy);
            GdipDeletePen(pen);
        }
    }
}

pub fn cap_rects(cw: i32, dpi: i32) -> [RECT; 3] {
    let w = p(26, dpi);
    let h = p(22, dpi);
    let y = (p(TITLE_H, dpi) - h) / 2;
    let gap = p(4, dpi);
    let r_end = cw - p(10, dpi);
    let mut out = [RECT { left: 0, top: 0, right: 0, bottom: 0 }; 3];
    for i in 0..3 {
        let right = r_end - (2 - i as i32) * (w + gap);
        out[i] = rc(right - w, y, right, y + h);
    }
    out
}

pub fn cap_hit(cw: i32, dpi: i32, x: i32, y: i32) -> Option<usize> {
    cap_rects(cw, dpi)
        .iter()
        .position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}

unsafe fn frame_metrics() -> (i32, i32) {
    unsafe {
        let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
        (GetSystemMetrics(SM_CXSIZEFRAME) + pad, GetSystemMetrics(SM_CYSIZEFRAME) + pad)
    }
}

pub unsafe fn nc_calc(hwnd: HWND, lp: LPARAM) -> LRESULT {
    unsafe {
        let r = &mut (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0];
        let (fx, fy) = frame_metrics();
        r.left += fx;
        r.right -= fx;
        r.bottom -= fy;
        if IsZoomed(hwnd) != 0 {
            r.top += fy;
        }
        0
    }
}

pub unsafe fn nc_hit(hwnd: HWND, lp: LPARAM, dpi: i32, def: LRESULT) -> LRESULT {
    unsafe {
        if def != HTCLIENT as LRESULT {
            return def;
        }
        let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
        ScreenToClient(hwnd, &mut pt);
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut cr);
        let (fx, fy) = frame_metrics();
        if IsZoomed(hwnd) == 0 && pt.y < fy {
            return (if pt.x < fx * 2 {
                HTTOPLEFT
            } else if pt.x >= cr.right - fx * 2 {
                HTTOPRIGHT
            } else {
                HTTOP
            }) as LRESULT;
        }
        if pt.y < p(TITLE_H, dpi) {
            if cap_hit(cr.right, dpi, pt.x, pt.y).is_some() {
                return HTCLIENT as LRESULT;
            }
            return HTCAPTION as LRESULT;
        }
        HTCLIENT as LRESULT
    }
}

pub unsafe fn paint_titlebar(
    dc: HDC,
    cw: i32,
    dpi: i32,
    title_text: &str,
    zoomed: bool,
    cap_hover: Option<usize>,
    f_title: isize,
    f_icon_s: isize,
) {
    unsafe {
        let th = p(TITLE_H, dpi);
        let caps = cap_rects(cw, dpi);
        let badge = rc(p(11, dpi), (th - p(24, dpi)) / 2, p(35, dpi), (th + p(24, dpi)) / 2);

        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            fill_vgrad_rect(g, 0, 0, cw, th, argb(rgb(72, 162, 255), 1.0), argb(rgb(18, 98, 214), 1.0));
            fill_vgrad_rect(g, 0, 0, cw, p(11, dpi), argb(rgb(255, 255, 255), 0.22), argb(rgb(255, 255, 255), 0.0));

            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(rgb(144, 200, 255), 0.9), 1.0, UnitPixel, &mut pen) == Ok && !pen.is_null() {
                GdipDrawLine(g, pen, 0.0, (th - 1) as f32, cw as f32, (th - 1) as f32);
                GdipDeletePen(pen);
            }

            paint_xp_settings_gear(g, badge);

            for (i, c) in caps.iter().enumerate() {
                let h = if cap_hover == Some(i) { 1.0 } else { 0.0 };
                let (top, bot, rim) = if i == 2 {
                    (
                        argb(mix(rgb(246, 102, 86), rgb(255, 134, 120), h), 1.0),
                        argb(mix(rgb(208, 36, 24), rgb(232, 54, 40), h), 1.0),
                        argb(rgb(255, 214, 208), 0.88),
                    )
                } else {
                    (
                        argb(mix(rgb(114, 190, 255), rgb(150, 214, 255), h), 1.0),
                        argb(mix(rgb(42, 130, 234), rgb(68, 156, 248), h), 1.0),
                        argb(rgb(220, 242, 255), 0.86),
                    )
                };
                fill_round_grad(g, *c, pf(5, dpi), top, bot, Some(rim));
            }
            GdipDeleteGraphics(g);
        }

        let tr = rc(badge.right + p(10, dpi), 0, caps[0].left - p(12, dpi), th);
        let shadow = rc(tr.left, tr.top + 1, tr.right, tr.bottom + 1);
        text(dc, f_title, title_text, shadow, rgb(10, 48, 122), DT_LEFT);
        text(dc, f_title, title_text, tr, rgb(255, 255, 255), DT_LEFT);

        for (i, c) in caps.iter().enumerate() {
            let gch = match i {
                0 => "\u{E921}",
                1 if zoomed => "\u{E923}",
                1 => "\u{E922}",
                _ => "\u{E8BB}",
            };
            text(dc, f_icon_s, gch, *c, rgb(255, 255, 255), DT_CENTER);
        }
    }
}

pub unsafe fn paint_sidebar_bg(dc: HDC, side_w: i32, top_y: i32, ch: i32, dpi: i32, f_sec: isize) {
    unsafe {
        let h = (ch - top_y).max(1);
        let mid = top_y + h / 2;
        let hdr_y = top_y + p(12, dpi);
        let hdr_h = p(26, dpi);
        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            fill_vgrad_rect(g, 0, top_y, side_w, (mid - top_y).max(1), argb(rgb(88, 166, 250), 1.0), argb(rgb(36, 120, 226), 1.0));
            fill_vgrad_rect(g, 0, mid, side_w, (ch - mid).max(1), argb(rgb(36, 120, 226), 1.0), argb(rgb(12, 74, 166), 1.0));

            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(rgb(154, 204, 252), 0.92), 1.0, UnitPixel, &mut pen) == Ok && !pen.is_null() {
                GdipDrawLine(g, pen, (side_w - 1) as f32, top_y as f32, (side_w - 1) as f32, ch as f32);
                GdipDeletePen(pen);
            }

            paint_chevron_badge(g, pf(22, dpi), (hdr_y + hdr_h / 2) as f32, pf(8, dpi), true);
            GdipDeleteGraphics(g);
        }

        let cat = t!("Категории", "Categories", ja: "カテゴリ", pt: "Categorias", zh: "类别");
        text(dc, f_sec, cat, rc(p(36, dpi), hdr_y, side_w - p(12, dpi), hdr_y + hdr_h), rgb(224, 242, 255), DT_LEFT);
    }
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn paint_nav_item(
    dc: HDC,
    r: RECT,
    dpi: i32,
    title: &str,
    page_idx: usize,
    sel: bool,
    hovered: bool,
    f_body: isize,
    f_body_bold: isize,
) {
    unsafe {
        let s = p(26, dpi);
        let tr = rc(r.left + p(8, dpi), (r.top + r.bottom - s) / 2, r.left + p(8, dpi) + s, (r.top + r.bottom + s) / 2);

        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            if sel {
                let path = round_path(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, pf(8, dpi));
                fill_hgrad_path(g, path, r.left as f32, r.right as f32, argb(rgb(255, 255, 255), 0.97), argb(rgb(218, 236, 255), 0.94));
                stroke_path(g, path, argb(rgb(255, 255, 255), 0.95), 1.0);
                GdipDeletePath(path);
            } else if hovered {
                let path = round_path(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, pf(8, dpi));
                fill_solid_path(g, path, argb(rgb(255, 255, 255), 0.16));
                stroke_path(g, path, argb(rgb(255, 255, 255), 0.25), 1.0);
                GdipDeletePath(path);
            }

            paint_xp_icon(g, page_idx, tr);
            GdipDeleteGraphics(g);
        }

        let fg = if sel { rgb(18, 42, 88) } else { rgb(238, 247, 255) };
        let font = if sel { f_body_bold } else { f_body };
        text(dc, font, title, rc(tr.right + p(12, dpi), r.top, r.right - p(8, dpi), r.bottom), fg, DT_LEFT);
    }
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn paint_content_bg(
    dc: HDC,
    side_w: i32,
    top_y: i32,
    cw: i32,
    ch: i32,
    dpi: i32,
    cl: i32,
    cr: i32,
    page_title: &str,
    page_idx: usize,
    f_title: isize,
) {
    unsafe {
        let ts = p(38, dpi);
        let hdr_mid = top_y + p(40, dpi);
        let tile = rc(cl + p(4, dpi), hdr_mid - ts / 2, cl + p(4, dpi) + ts, hdr_mid + ts / 2);
        let div_y = top_y + p(74, dpi);

        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            fill_vgrad_rect(g, side_w, top_y, (cw - side_w).max(1), (ch - top_y).max(1), argb(rgb(246, 250, 255), 1.0), argb(rgb(228, 240, 253), 1.0));
            paint_xp_icon(g, page_idx, tile);

            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(rgb(198, 220, 246), 0.9), 1.0, UnitPixel, &mut pen) == Ok && !pen.is_null() {
                GdipDrawLine(g, pen, cl as f32, div_y as f32, cr as f32, div_y as f32);
                GdipDeletePen(pen);
            }
            GdipDeleteGraphics(g);
        }

        text(dc, f_title, page_title, rc(tile.right + p(14, dpi), top_y + p(12, dpi), cr, top_y + p(68, dpi)), rgb(16, 56, 128), DT_LEFT);
    }
}

pub unsafe fn paint_header_bar(dc: HDC, r: RECT, dpi: i32, title: &str, f_sec: isize) {
    unsafe {
        let hh = p(34, dpi);
        let top = r.bottom - hh;
        let w = (r.right - r.left) as f32;
        let rad = pf(8, dpi);

        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            let path = top_round_path(r.left as f32, top as f32, w, hh as f32, rad);
            fill_vgrad_path(g, path, top as f32, r.bottom as f32, argb(rgb(70, 157, 251), 1.0), argb(rgb(20, 108, 224), 1.0));
            stroke_path(g, path, argb(rgb(42, 124, 226), 0.9), 1.0);
            GdipDeletePath(path);

            let gp = top_round_path(r.left as f32 + 1.0, top as f32 + 1.0, (w - 2.0).max(1.0), pf(12, dpi), (rad - 1.0).max(1.0));
            fill_vgrad_path(g, gp, top as f32 + 1.0, top as f32 + pf(13, dpi), argb(rgb(255, 255, 255), 0.22), argb(rgb(255, 255, 255), 0.0));
            GdipDeletePath(gp);

            GdipDeleteGraphics(g);
        }

        text(dc, f_sec, title, rc(r.left + p(16, dpi), top, r.right - p(16, dpi), r.bottom), rgb(255, 255, 255), DT_LEFT);
    }
}

pub unsafe fn paint_card_row_bg(dc: HDC, r: RECT, dpi: i32, first: bool, has_header: bool, last: bool, hovered: bool) {
    unsafe {
        let (x, y, w, h) = (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let rad = pf(8, dpi);
        let top_rounded = first && !has_header;

        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            let path = match (top_rounded, last) {
                (true, true) => round_path(x, y, w, h, rad),
                (true, false) => top_round_path(x, y, w, h, rad),
                (false, true) => bot_round_path(x, y, w, h, rad),
                (false, false) => null_mut(),
            };

            let mut fill_br: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb(rgb(255, 255, 255), 0.97), &mut fill_br) == Ok && !fill_br.is_null() {
                if !path.is_null() {
                    GdipFillPath(g, fill_br as *mut GpBrush, path);
                } else {
                    GdipFillRectangle(g, fill_br as *mut GpBrush, x, y, w, h);
                }
                GdipDeleteBrush(fill_br as *mut GpBrush);
            }

            if hovered {
                let hp = round_path(x + pf(4, dpi), y + pf(3, dpi), (w - pf(8, dpi)).max(1.0), (h - pf(6, dpi)).max(1.0), pf(6, dpi));
                fill_solid_path(g, hp, argb(rgb(224, 240, 255), 1.0));
                GdipDeletePath(hp);
            }

            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(rgb(184, 212, 245), 1.0), 1.0, UnitPixel, &mut pen) == Ok && !pen.is_null() {
                let (yr0, yr1) = (if top_rounded { y + rad } else { y }, if last { y + h - rad } else { y + h });
                GdipDrawLine(g, pen, x, yr0, x, yr1);
                GdipDrawLine(g, pen, x + w - 1.0, yr0, x + w - 1.0, yr1);
                if top_rounded {
                    let d = (rad * 2.0).min(w).min(h * 2.0).max(1.0);
                    GdipDrawArc(g, pen, x, y, d, d, 180.0, 90.0);
                    GdipDrawLine(g, pen, x + rad, y, x + w - rad, y);
                    GdipDrawArc(g, pen, x + w - 1.0 - d, y, d, d, 270.0, 90.0);
                }
                if last {
                    let d = (rad * 2.0).min(w).min(h * 2.0).max(1.0);
                    GdipDrawArc(g, pen, x + w - 1.0 - d, y + h - 1.0 - d, d, d, 0.0, 90.0);
                    GdipDrawLine(g, pen, x + rad, y + h - 1.0, x + w - rad, y + h - 1.0);
                    GdipDrawArc(g, pen, x, y + h - 1.0 - d, d, d, 90.0, 90.0);
                }
                GdipDeletePen(pen);
            }

            if !first {
                let mut sep_pen: *mut GpPen = null_mut();
                if GdipCreatePen1(argb(rgb(218, 232, 248), 1.0), 1.0, UnitPixel, &mut sep_pen) == Ok && !sep_pen.is_null() {
                    GdipDrawLine(g, sep_pen, x + pf(16, dpi), y, x + w - pf(16, dpi), y);
                    GdipDeletePen(sep_pen);
                }
            }

            if !path.is_null() {
                GdipDeletePath(path);
            }
            GdipDeleteGraphics(g);
        }
    }
}

pub unsafe fn paint_switch(dc: HDC, r: RECT, inner: RECT, dpi: i32, on: Option<bool>) {
    unsafe {
        let (w, h) = (p(42, dpi), p(24, dpi));
        let (l, tp) = (inner.right - w, r.top + (r.bottom - r.top - h) / 2);
        let lit = on == Some(true);
        let (top, bot, rim) = if lit {
            (rgb(54, 144, 246), rgb(22, 102, 218), rgb(24, 96, 204))
        } else if on.is_none() {
            (rgb(220, 230, 242), rgb(206, 218, 234), rgb(186, 202, 222))
        } else {
            (rgb(198, 214, 234), rgb(176, 196, 220), rgb(156, 180, 208))
        };

        let k = h - p(4, dpi);
        let kx = if lit { l + w - k - p(2, dpi) } else { l + p(2, dpi) };
        let knob = rc(kx, tp + p(2, dpi), kx + k, tp + p(2, dpi) + k);

        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            fill_round_grad(g, rc(l, tp, l + w, tp + h), h as f32 * 0.5, argb(top, 1.0), argb(bot, 1.0), Some(argb(rim, 0.9)));
            let k_top = if on.is_none() { rgb(238, 244, 250) } else { rgb(255, 255, 255) };
            let k_bot = if on.is_none() { rgb(224, 232, 242) } else { rgb(232, 242, 255) };
            fill_round_grad(g, knob, k as f32 * 0.5, argb(k_top, 1.0), argb(k_bot, 1.0), Some(argb(rgb(160, 192, 230), 0.75)));
            GdipDeleteGraphics(g);
        }
    }
}

pub unsafe fn paint_slider(dc: HDC, l: i32, rt: i32, cy: i32, dpi: i32, v: Option<f32>) {
    unsafe {
        let h = p(5, dpi);
        let x = l + ((rt - l) as f32 * v.unwrap_or(0.0)) as i32;
        let kr = p(9, dpi);

        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == Ok && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

            fill_round_grad(g, rc(l, cy - h / 2, rt, cy + h / 2), h as f32 * 0.5, argb(rgb(200, 218, 242), 1.0), argb(rgb(214, 230, 248), 1.0), None);
            if x > l + 2 {
                fill_round_grad(g, rc(l, cy - h / 2, x, cy + h / 2), h as f32 * 0.5, argb(rgb(64, 152, 248), 1.0), argb(rgb(24, 110, 224), 1.0), None);
            }
            if v.is_some() {
                fill_round_grad(
                    g,
                    rc(x - kr, cy - kr, x + kr, cy + kr),
                    kr as f32,
                    argb(rgb(255, 255, 255), 1.0),
                    argb(rgb(226, 238, 252), 1.0),
                    Some(argb(rgb(42, 128, 234), 0.95)),
                );
            }
            GdipDeleteGraphics(g);
        }
    }
}
