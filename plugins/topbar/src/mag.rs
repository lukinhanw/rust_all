//! The dock's magnification, like macOS's: the icons near the pointer grow (up to max() times, fading out over RANGE
//! slots to each side; off, small, medium or large in the bar settings) and push their neighbours aside; the button under the pointer stays under it. The dock window is taller
//! and wider than its glass panel (head(), reserve()): the grown icons have room above it and the wider row at its sides.
//! That room is fully transparent, so clicks there reach the windows behind.

use super::*;
use std::sync::atomic::AtomicU8;
use windows_sys::Win32::Graphics::GdiPlus::{GdipCreateBitmapFromScan0, GdipDrawImageRectI, GdipSetInterpolationMode, GpBitmap, GpImage};

const RANGE: f32 = 2.5; // in slots (button + gap)
const LEVELS: [f32; 4] = [1.0, 1.3, 1.6, 2.0]; // off, small, medium (default), large
static LEVEL: AtomicU8 = AtomicU8::new(0xFF); // 0xFF: not read yet

fn level_file() -> PathBuf {
    crate::appdata_file("topbar-magnify.txt")
}
/// The magnification chosen in the bar settings: 0 off, 1 small, 2 medium (default), 3 large.
pub fn level() -> u8 {
    if LEVEL.load(Relaxed) == 0xFF {
        LEVEL.store(std::fs::read_to_string(level_file()).ok().and_then(|s| s.trim().parse().ok()).filter(|&v: &u8| v < 4).unwrap_or(2), Relaxed);
    }
    LEVEL.load(Relaxed)
}
pub fn set_level(v: u8) {
    LEVEL.store(v.min(3), Relaxed);
    let _ = std::fs::write(level_file(), v.min(3).to_string());
}
/// How many times the button under the pointer grows (1 = off).
fn max() -> f32 {
    LEVELS[level() as usize]
}
const KEY: i32 = -3000; // hover-fade key of the magnification itself (see hv)

thread_local! {
    static X: Cell<i32> = const { Cell::new(0) }; // pointer x in the dock window
    static IN: Cell<bool> = const { Cell::new(false) }; // pointer over the dock
    static T: Cell<f32> = const { Cell::new(0.0) }; // eased magnification 0..1, advanced once per paint
    static BIG: RefCell<HashMap<String, HICON>> = RefCell::new(HashMap::new()); // app icons loaded at the magnified size
    static GP: RefCell<HashMap<isize, (isize, Vec<u8>)>> = RefCell::new(HashMap::new()); // HICON -> GDI+ bitmap and its pixels
}

pub fn hover(x: i32) {
    X.set(x);
    IN.set(true);
}
pub fn leave() {
    IN.set(false);
}
/// Moves the magnification one frame toward the pointer being over the dock or not; once per paint.
pub unsafe fn step() -> f32 {
    let t = hv(KEY, IN.get() && dock());
    T.set(t);
    t
}
pub fn on() -> bool {
    T.get() > 0.01
}

/// Room above the glass panel for a grown button.
pub fn head() -> i32 {
    if dock() && max() > 1.0 { ((bar_h() - sc(8)) as f32 * (max() - 1.0)).ceil() as i32 + sc(4) } else { 0 }
}
/// Room at each side of the glass panel for the row grown wider (at most about RANGE slots' worth of growth).
pub fn reserve() -> i32 {
    if dock() { ((max() - 1.0) * (dock_bw() + sc(4)) as f32 * (RANGE + 0.5)).ceil() as i32 } else { 0 }
}

/// How much a button `d` slots from the pointer grows: 1 under it, 0 from RANGE on, smooth in between.
fn curve(d: f32) -> f32 {
    if d.abs() >= RANGE {
        return 0.0;
    }
    let c = (d / RANGE * std::f32::consts::FRAC_PI_2).cos();
    c * c
}

/// `n` buttons `bw` wide, `gap` apart, the first at `x0`, magnified by `t` (0..1) up to `max` times around the pointer at
/// `mx`: each button's (left, width, scale). The growth left of the pointer moves the row's start left, so the button
/// under the pointer stays.
pub fn slots(n: usize, x0: i32, bw: i32, gap: i32, mx: i32, t: f32, max: f32) -> Vec<(f32, f32, f32)> {
    let slot = (bw + gap) as f32;
    let left = |i: usize| x0 as f32 + i as f32 * slot;
    let scale: Vec<f32> = (0..n).map(|i| 1.0 + (max - 1.0) * t * curve((mx as f32 - left(i) - bw as f32 / 2.0) / slot)).collect();
    let shift: f32 = scale.iter().enumerate().map(|(i, s)| (s - 1.0) * slot * ((mx as f32 - left(i)) / slot).clamp(0.0, 1.0)).sum();
    let mut x = x0 as f32 - shift;
    scale
        .iter()
        .map(|&s| {
            let r = (x, bw as f32 * s, s);
            x += slot * s;
            r
        })
        .collect()
}

/// The dock's buttons right now.
pub fn now(l: &Layout) -> Vec<(f32, f32, f32)> {
    slots(BTNS.with_borrow(|b| b.len()), l.x0, l.bw, l.gap, X.get(), T.get(), max())
}

/// The dock button under `x`, or NONE.
pub fn hit(l: &Layout, x: i32) -> i32 {
    now(l).iter().position(|&(lx, w, _)| (x as f32) >= lx && (x as f32) < lx + w).map_or(NONE, |i| i as i32)
}

/// The icon of button `b` at the magnified size (cached by the file it comes from), null when there is no file to ask
/// (an app in a generic host keeps its window's icon).
pub unsafe fn big(b: &Btn) -> HICON {
    // the icon pack's picture of the app (apps\<exe name>.png), when it has one
    let exe = match b.pin {
        Some(p) => PINS.with_borrow(|pins| pins.get(p).map(|p| p.target.clone())).unwrap_or_default(),
        None => b.wins.first().map(|&w| exe_of(w)).unwrap_or_default(),
    };
    if let Some(stem) = std::path::Path::new(&exe).file_stem() {
        let h = winrust_common::icons::hicon("apps", &stem.to_string_lossy(), (icon_px() as f32 * max()).ceil() as i32);
        if !h.is_null() {
            return h;
        }
    }
    let src = match b.pin {
        Some(p) => PINS.with_borrow(|pins| pins.get(p).map(|p| resolve_cmd(&wstr_of(&p.lnk)))),
        None => b.wins.first().map(|&w| exe_of(w)).filter(|e| !e.is_empty() && !is_host(e)),
    };
    let Some(src) = src else { return null_mut() };
    let px = (icon_px() as f32 * max()).ceil() as i32;
    BIG.with_borrow_mut(|m| *m.entry(format!("{px}|{src}")).or_insert_with(|| item_icon(&src, px)))
}

/// Draws `ic` `size` px wide with GDI+'s bicubic filter: the dock's icons are loaded at the magnified size and drawn
/// smaller or larger every frame, and DrawIconEx resizes with a jagged nearest-pixel stretch. Icons without an alpha
/// channel (old mask icons) still go through DrawIconEx.
pub unsafe fn draw(dc: HDC, ic: HICON, x: i32, y: i32, size: i32) {
    // ponytail: cached by handle value, never freed; a destroyed icon's handle reused for another would show the old picture
    let bmp = GP.with_borrow_mut(|m| m.entry(ic as isize).or_insert_with(|| gp_bitmap(ic)).0);
    let mut g: *mut GpGraphics = null_mut();
    if bmp == 0 || GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        DrawIconEx(dc, x, y, ic, size, size, 0, null_mut(), DI_NORMAL);
        return;
    }
    GdipSetInterpolationMode(g, 7); // InterpolationModeHighQualityBicubic
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    GdipDrawImageRectI(g, bmp as *mut GpImage, x, y, size, size);
    GdipDeleteGraphics(g);
}

/// A GDI+ bitmap of an icon's colour pixels with their alpha, (0, empty) when it has no alpha channel.
unsafe fn gp_bitmap(ic: HICON) -> (isize, Vec<u8>) {
    let mut ii: ICONINFO = zeroed();
    if GetIconInfo(ic, &mut ii) == 0 {
        return (0, vec![]);
    }
    let mut out = (0, vec![]);
    let mut bm: BITMAP = zeroed();
    if !ii.hbmColor.is_null() && GetObjectW(ii.hbmColor, size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _) != 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let sdc = GetDC(null_mut());
        let got = GetDIBits(sdc, ii.hbmColor, 0, h as u32, px.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
        ReleaseDC(null_mut(), sdc);
        if got != 0 && px.chunks_exact(4).any(|p| p[3] != 0) {
            let mut b: *mut GpBitmap = null_mut();
            // 0x26200A = PixelFormat32bppARGB; GDI+ reads the pixels from `px`, which the cache keeps alive with it
            if GdipCreateBitmapFromScan0(w, h, w * 4, 0x26200A, px.as_ptr(), &mut b) == 0 && !b.is_null() {
                out = (b as isize, px);
            }
        }
    }
    if !ii.hbmColor.is_null() {
        DeleteObject(ii.hbmColor);
    }
    if !ii.hbmMask.is_null() {
        DeleteObject(ii.hbmMask);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::slots;
    const MAG: f32 = 1.6;

    #[test]
    fn the_button_under_the_pointer_grows_most_and_stays_under_it() {
        // 7 buttons 40 wide, 4 apart, from x 10; the pointer on the middle of the 4th (left 142, middle 162)
        let s = slots(7, 10, 40, 4, 162, 1.0, MAG);
        assert!((s[3].2 - MAG).abs() < 1e-3);
        assert!(s[2].2 > 1.0 && s[2].2 < s[3].2 && s[1].2 < s[2].2); // fading with distance
        assert!((s[2].2 - s[4].2).abs() < 1e-3); // the same on both sides
        assert!((s[0].2 - 1.0).abs() < 1e-3 && (s[6].2 - 1.0).abs() < 1e-3); // out of reach
        let (l, w, _) = s[3];
        assert!(l < 162.0 && l + w > 162.0); // still under the pointer
        assert!(((l + w / 2.0) - 162.0).abs() < 2.0); // and about centred on it
    }

    #[test]
    fn without_magnification_the_row_is_the_plain_one() {
        let s = slots(3, 10, 40, 4, 50, 0.0, MAG);
        assert_eq!(s, vec![(10.0, 40.0, 1.0), (54.0, 40.0, 1.0), (98.0, 40.0, 1.0)]);
    }

    #[test]
    fn grown_buttons_never_overlap() {
        for mx in (0..400).step_by(7) {
            let s = slots(8, 10, 40, 4, mx, 1.0, 2.0);
            for p in s.windows(2) {
                assert!(p[0].0 + p[0].1 <= p[1].0 + 1e-3, "pointer at {mx}");
            }
        }
    }
}
