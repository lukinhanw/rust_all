//! Size of the desktop's icons: rust-explorer's desktop draws them, the desktop's own menu and rust-settings choose it.
//! %APPDATA%\WinRust\desktop-icon-size.txt holds the size in logical px; without it the older "small-icons" marker
//! (16 px) or the default (32 px) holds.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW};

/// The sizes offered, logical px: small, medium (default), large, extra large.
pub const SIZES: [i32; 4] = [16, 32, 48, 72];

fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("WinRust")
}

fn parse(s: &str) -> Option<i32> {
    s.trim().parse().ok().filter(|v| SIZES.contains(v))
}

/// The chosen size (logical px).
pub fn size() -> i32 {
    if let Some(v) = std::fs::read_to_string(dir().join("desktop-icon-size.txt")).ok().as_deref().and_then(parse) {
        return v;
    }
    if dir().join("small-icons").exists() { 16 } else { 32 }
}

/// Saves the size and tells the desktop to lay its icons out again.
pub fn set_size(px: i32) -> bool {
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    let ok = std::fs::write(d.join("desktop-icon-size.txt"), px.to_string()).is_ok();
    let _ = std::fs::remove_file(d.join("small-icons")); // the size file says it now
    unsafe { PostMessageW(HWND_BROADCAST, msg(), 0, 0) };
    ok
}

/// The message the desktop gets when the size changed.
pub fn msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    match M.load(Relaxed) {
        0 => {
            let n: Vec<u16> = "WinRustDesktopIconSize\0".encode_utf16().collect();
            let m = unsafe { RegisterWindowMessageW(n.as_ptr()) };
            M.store(m, Relaxed);
            m
        }
        m => m,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_offered_sizes_are_read() {
        assert_eq!(super::parse(" 48\r\n"), Some(48));
        assert_eq!(super::parse("50"), None);
        assert_eq!(super::parse(""), None);
    }
}
