//! The icon pack: macOS-style icons in place of Windows' own. plugin-launcher installs the WhiteSur icons (GPL-3.0, see
//! assets\icons\whitesur\README.md) to %ProgramData%\WinRust\icons; the user's own PNGs in %APPDATA%\WinRust\icons, same
//! layout, win over them. Layout: folders\<name>.png (folder, documents, downloads, desktop, ...), types\<extension>.png,
//! apps\<exe name without .exe>.png, all lower-case.
#![allow(unsafe_op_in_unsafe_fn)]

use std::{cell::RefCell, collections::HashMap, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Graphics::{Gdi::*, GdiPlus::*},
    UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO},
};

fn roots() -> impl Iterator<Item = PathBuf> {
    [("APPDATA", r"WinRust\icons"), ("ProgramData", r"WinRust\icons")].into_iter().filter_map(|(v, sub)| std::env::var_os(v).map(|p| PathBuf::from(p).join(sub)))
}

/// The macOS WhiteSur icon pack is active only in the Floating Dock style.
pub fn enabled_for(s: crate::style::Style) -> bool {
    s == crate::style::Style::Dock
}

pub fn enabled() -> bool {
    enabled_for(crate::style::style())
}

/// The PNG for `name` of `kind` ("folders", "types", "apps"): the user's, else the pack's; None when neither has one.
pub fn file(kind: &str, name: &str) -> Option<PathBuf> {
    if !enabled() {
        return None;
    }
    let n = format!("{}.png", name.to_lowercase());
    roots().map(|r| r.join(kind).join(&n)).find(|p| p.is_file())
}

thread_local! {
    static CACHE: RefCell<HashMap<(String, String, i32), isize>> = RefCell::new(HashMap::new());
}

/// The icon for `name` of `kind` at `px` x `px`, scaled with GDI+'s bicubic filter (cached; never destroyed). Null when
/// there is none. GDI+ must be started.
pub fn hicon(kind: &str, name: &str, px: i32) -> HICON {
    if !enabled() {
        return null_mut();
    }
    let key = (kind.to_string(), name.to_lowercase(), px);
    if let Some(h) = CACHE.with_borrow(|c| c.get(&key).copied()) {
        return h as HICON;
    }
    let h = file(kind, name).map_or(null_mut(), |f| unsafe { load(&f, px) });
    CACHE.with_borrow_mut(|c| c.insert(key, h as isize));
    h
}

/// A PNG as an icon of `px` x `px` (its alpha kept).
unsafe fn load(path: &std::path::Path, px: i32) -> HICON {
    let wide: Vec<u16> = path.as_os_str().encode_wide_z();
    let mut src: *mut GpBitmap = null_mut();
    if px <= 0 || GdipCreateBitmapFromFile(wide.as_ptr(), &mut src) != 0 || src.is_null() {
        return null_mut();
    }
    // a 32-bit DIB the icon is made from; GDI+ draws into it through a bitmap over the same pixels
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: px, biHeight: -px, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
    let mut bits = null_mut();
    let color = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let mut out: HICON = null_mut();
    if !color.is_null() && !bits.is_null() {
        let mut dst: *mut GpBitmap = null_mut();
        // 0x26200A = PixelFormat32bppARGB: straight alpha, what an icon's colour bitmap holds
        if GdipCreateBitmapFromScan0(px, px, px * 4, 0x26200A, bits as *mut u8, &mut dst) == 0 && !dst.is_null() {
            let mut g: *mut GpGraphics = null_mut();
            if GdipGetImageGraphicsContext(dst as *mut GpImage, &mut g) == 0 && !g.is_null() {
                GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
                GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
                GdipDrawImageRectI(g, src as *mut GpImage, 0, 0, px, px);
                GdipDeleteGraphics(g);
            }
            GdipDisposeImage(dst as *mut GpImage);
            GdiFlush();
            let mask = CreateBitmap(px, px, 1, 1, std::ptr::null()); // ignored: the colour bitmap carries the alpha
            let mut ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
            out = CreateIconIndirect(&mut ii);
            DeleteObject(mask);
        }
    }
    if !color.is_null() {
        DeleteObject(color);
    }
    GdipDisposeImage(src as *mut GpImage);
    out
}

trait WideZ {
    fn encode_wide_z(&self) -> Vec<u16>;
}
impl WideZ for std::ffi::OsStr {
    fn encode_wide_z(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain([0]).collect()
    }
}

/// Which picture of the pack a file or folder gets: (kind, name), None for files whose type has none (they keep the
/// shell's icon, programs and shortcuts their own). `special` names a known folder (documents, downloads, ...).
pub fn pick(ext: &str, dir: bool, special: Option<&str>) -> Option<(&'static str, String)> {
    if dir {
        return Some(("folders", special.unwrap_or("folder").to_string()));
    }
    let e = ext.to_lowercase();
    (!e.is_empty() && !matches!(e.as_str(), "lnk" | "url")).then(|| ("types", e))
}

#[cfg(test)]
mod tests {
    #[test]
    fn folders_get_their_special_picture_and_shortcuts_keep_their_own() {
        use super::pick;
        assert_eq!(pick("", true, None), Some(("folders", "folder".into())));
        assert_eq!(pick("", true, Some("downloads")), Some(("folders", "downloads".into())));
        assert_eq!(pick("PDF", false, None), Some(("types", "pdf".into())));
        assert_eq!(pick("lnk", false, None), None);
        assert_eq!(pick("", false, None), None);
    }

    #[test]
    fn pack_icons_only_in_dock_style() {
        use crate::style::Style;
        assert!(super::enabled_for(Style::Dock));
        assert!(!super::enabled_for(Style::SuperWxp));
        assert!(!super::enabled_for(Style::Normal));
    }
}
