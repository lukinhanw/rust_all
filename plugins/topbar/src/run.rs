//! topbar: run (split out of main.rs; shares its items through `super::*`).
use super::*;

static TILE_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static SIZE_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0); // LWin 1, RWin 2, from every event the hook sees

/// The Win keys Windows still holds down although their release already went by.
fn stuck_win(seen: u8, system: u8) -> u8 {
    system & !seen
}

/// Updates the held-Win bitmask (`1` = LWin, `2` = RWin). Returns `(new_mask, first_down)`.
fn update_win_down(cur: u8, bit: u8, down: bool) -> (u8, bool) {
    if down {
        (cur | bit, (cur & bit) == 0)
    } else {
        (cur & !bit, false)
    }
}

/// Releases any Win key Windows still reports down after our hook already saw its release.
pub(crate) unsafe fn unstuck_win() {
    let sys = (GetAsyncKeyState(VK_LWIN as i32) < 0) as u8 | ((GetAsyncKeyState(VK_RWIN as i32) < 0) as u8) << 1;
    let stuck = stuck_win(WIN_DOWN.load(Relaxed), sys);
    for (bit, vk) in [(1, VK_LWIN), (2, VK_RWIN)] {
        if stuck & bit != 0 {
            win_release(vk);
        }
    }
}

/// The Windows "Run" box. `rundll32 shell32.dll,#61` cannot do it: ordinal 61 is RunFileDlg(hwnd, icon, dir, title,
/// prompt, flags) and rundll32 passes other arguments. Its own thread: the box runs a modal loop until closed.
pub(crate) fn run_dialog() {
    std::thread::spawn(|| unsafe {
        let sh = LoadLibraryW(wide("shell32.dll").as_ptr());
        if let Some(f) = GetProcAddress(sh, 61 as *const u8) {
            type RunFileDlg = unsafe extern "system" fn(HWND, HICON, *const u16, *const u16, *const u16, u32);
            std::mem::transmute::<_, RunFileDlg>(f)(null_mut(), null_mut(), null(), null(), null(), 0);
        }
    });
}

/// Win+R and the Start menu's "Run": rs-launcher's own Run mode when it runs (history, folder completion, the WinRust
/// look), else the Windows box.
pub(crate) unsafe fn run_box() {
    let mut h: HWND = null_mut();
    EnumWindows(Some(find_launcher), &mut h as *mut _ as LPARAM);
    if h.is_null() {
        return run_dialog();
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    AllowSetForegroundWindow(pid); // the card must take the keyboard, or the typing goes to the window below
    PostMessageW(h, WM_HOTKEY, 2, 0); // id 2: Run mode (1 is its Alt+Space)
}

static WIN_D_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Win key on its own opens our Start. Runs on its own thread so a busy bar can never stall the system keyboard.
pub(crate) unsafe extern "system" fn kb_hook(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n >= 0 {
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        let down0 = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
        // without explorer nobody handles the volume keys, and Surface's power + volume-up arrives as an injected Win+PrtSc
        // (the injected events are skipped below, so these two are taken before that check)
        if !EXPLORER_UP.load(Relaxed) {
            let vol = [(VK_VOLUME_UP, 0), (VK_VOLUME_DOWN, 1), (VK_VOLUME_MUTE, 2)].into_iter().find(|&(vk, _)| k.vkCode == vk as u32);
            if let Some((_, v)) = vol {
                if down0 {
                    PostMessageW(BAR.load(Relaxed) as HWND, VOLKEY, v, 0);
                }
                return 1;
            }
            if k.vkCode == VK_SNAPSHOT as u32 && k.flags & LLKHF_INJECTED != 0 {
                if down0 {
                    PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 1, 0);
                }
                return 1;
            }
        }
        let win_bit = match k.vkCode as u16 { VK_LWIN => 1, VK_RWIN => 2, _ => 0 };
        if win_bit != 0 && k.flags & LLKHF_INJECTED == 0 {
            let first_down = if down0 {
                let prev = WIN_DOWN.fetch_or(win_bit, Relaxed);
                update_win_down(prev, win_bit, true).1
            } else {
                WIN_DOWN.fetch_and(!win_bit, Relaxed);
                false
            };
            if down0 {
                if first_down {
                    WIN_ALONE.store(true, Relaxed);
                }
            } else if WIN_ALONE.swap(false, Relaxed) {
                PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
            }
            // Never pass hardware Win down/up to Windows: avoids relying on `SendInput` (which
            // kernel anti-cheat drivers drop), so Windows never opens its Start menu or sticks Win.
            return 1;
        }
        if down0 && k.flags & LLKHF_INJECTED == 0 {
            // a lost release leaves Win held: typing G then opened the Game Bar (#308)
            unstuck_win();
        }
        if k.flags & LLKHF_INJECTED == 0 {
            // Win+Shift+S is our own region clipper (also under Explorer); without explorer nobody opens the screen
            // capture either: PrtSc (when Windows is set to snip with it; otherwise it copies the screen by itself) does it here
            let held = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
            let win = WIN_DOWN.load(Relaxed) != 0;
            // Ctrl+Alt+T runs the same tiling action as the bar settings window, once per key press.
            if k.vkCode == b'T' as u32 {
                if !down0 {
                    if TILE_KEY_DOWN.swap(false, Relaxed) { return 1; }
                } else if held(VK_CONTROL) && held(VK_MENU) && !held(VK_SHIFT) && !win {
                    if !TILE_KEY_DOWN.swap(true, Relaxed) {
                        PostMessageW(BAR.load(Relaxed) as HWND, TILE_WINDOWS, 0, 0);
                    }
                    return 1;
                }
            }
            // Ctrl+Alt+S opens the window size presets menu for the active window, once per key press.
            if k.vkCode == b'S' as u32 {
                if !down0 {
                    if SIZE_KEY_DOWN.swap(false, Relaxed) { return 1; }
                } else if held(VK_CONTROL) && held(VK_MENU) && !held(VK_SHIFT) && !win {
                    if !SIZE_KEY_DOWN.swap(true, Relaxed) {
                        PostMessageW(BAR.load(Relaxed) as HWND, WIN_SIZE, 0, 0);
                    }
                    return 1;
                }
            }
            if !EXPLORER_UP.load(Relaxed) && k.vkCode == 0xB7 {
                if down0 {
                    PostMessageW(BAR.load(Relaxed) as HWND, CALC_KEY, 0, 0);
                }
                return 1;
            }
            let snip_key = !EXPLORER_UP.load(Relaxed) && k.vkCode == VK_SNAPSHOT as u32;
            let win_shift_s = k.vkCode == b'S' as u32 && down0 && win && held(VK_SHIFT);
            if snip_key || win_shift_s {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    PostMessageW(BAR.load(Relaxed) as HWND, SNIP, snip_key as usize, 0); // wp 1: PrtSc, 0: Win+Shift+S
                }
                return 1;
            }
            // Win+1..9: the n-th app button of the bar (Windows 11 taskbar behaviour)
            if (0x31..=0x39).contains(&k.vkCode) && win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_NUM, k.vkCode as usize - 0x31, 0);
                }
                return 1;
            }
            // Win+Space / Win+Shift+Space: switch keyboard layout directly since hardware Win is swallowed.
            if k.vkCode == VK_SPACE as u32 && win && !held(VK_CONTROL) && !held(VK_MENU) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    PostMessageW(BAR.load(Relaxed) as HWND, NEXT_LANG, held(VK_SHIFT) as usize, 0);
                }
                return 1;
            }
            // Win+V: open clipboard history directly since hardware Win is swallowed.
            if k.vkCode == b'V' as u32 && win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    PostMessageW(BAR.load(Relaxed) as HWND, CLIPHIST, 0, 0);
                }
                return 1;
            }
            // Win+D: show the desktop / bring the windows back.
            if k.vkCode == b'D' as u32 && win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    // auto-repeat while held must not minimize and restore again and again
                    if !WIN_D_HELD.swap(true, Relaxed) {
                        WIN_ALONE.store(false, Relaxed);
                        std::thread::spawn(winrust_common::desktop::toggle); // a hung window must not stall the keyboard
                    }
                } else {
                    WIN_D_HELD.store(false, Relaxed);
                }
                return 1;
            }
            if k.vkCode == b'D' as u32 && !down0 {
                WIN_D_HELD.store(false, Relaxed); // Win let go first
            }
            // Win+R: always our Run box
            if k.vkCode == b'R' as u32 && win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    run_box();
                }
                return 1;
            }
            // Win+S: our search card when it runs
            if k.vkCode == b'S' as u32 && win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                let h = FindWindowW(wide("rs_launcher").as_ptr(), null());
                if !h.is_null() {
                    if down0 {
                        WIN_ALONE.store(false, Relaxed);
                        let mut pid = 0;
                        GetWindowThreadProcessId(h, &mut pid);
                        AllowSetForegroundWindow(pid);
                        PostMessageW(h, WM_HOTKEY, 1, 0); // id 1: search mode, like its Alt+Space
                    }
                    return 1;
                }
            }
            // Win+X: our power-user menu
            if k.vkCode == b'X' as u32 && win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_X, 0, 0);
                }
                return 1;
            }
            // Win+E/I/L/P/Tab/Arrows: handled directly since hardware Win is swallowed.
            if win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                let act = match k.vkCode as u16 {
                    x if x == b'E' as u16 => Some(0),
                    x if x == b'I' as u16 => Some(1),
                    x if x == b'L' as u16 => Some(2),
                    x if x == b'P' as u16 => Some(3),
                    VK_LEFT => Some(4),
                    VK_RIGHT => Some(5),
                    VK_UP => Some(6),
                    VK_DOWN => Some(7),
                    VK_TAB => Some(8),
                    _ => None,
                };
                if let Some(a) = act {
                    if down0 {
                        WIN_ALONE.store(false, Relaxed);
                        if a == 2 {
                            WIN_DOWN.store(0, Relaxed); // LockWorkStation switches to secure desktop
                        }
                        PostMessageW(BAR.load(Relaxed) as HWND, WIN_ACT, a, 0);
                    }
                    return 1;
                }
            }
            if k.vkCode == b'X' as u32 && win && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_X, 0, 0);
                }
                return 1;
            }
            let down = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
            let bar = BAR.load(Relaxed) as HWND;
            // Alt+Tab: our own switcher. Without explorer Windows only flips to the next window blindly, and a fullscreen
            // game often takes the focus straight back.
            if k.vkCode == VK_TAB as u32 && k.flags & LLKHF_ALTDOWN != 0 && GetAsyncKeyState(VK_CONTROL as i32) >= 0 {
                if down {
                    SWITCHING.store(true, Relaxed);
                    PostMessageW(bar, ALT_TAB, (GetAsyncKeyState(VK_SHIFT as i32) < 0) as usize, 0);
                }
                return 1;
            }
            if SWITCHING.load(Relaxed) {
                if k.vkCode == VK_ESCAPE as u32 && down {
                    SWITCHING.store(false, Relaxed);
                    PostMessageW(bar, ALT_UP, 1, 0);
                    return 1;
                }
                // the switcher owns these keys while open (they must not reach the app behind it, #92)
                if matches!(k.vkCode as u16, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DELETE | VK_RETURN) {
                    if down {
                        match k.vkCode as u16 {
                            VK_LEFT | VK_UP => { PostMessageW(bar, ALT_TAB, 1, 0); }
                            VK_RIGHT | VK_DOWN => { PostMessageW(bar, ALT_TAB, 0, 0); }
                            VK_DELETE => { PostMessageW(bar, ALT_UP, 2, 0); }
                            _ => {
                                // Enter: switch now; the Alt release afterwards must not open the menu bar
                                SWITCHING.store(false, Relaxed);
                                PostMessageW(bar, ALT_UP, 0, 0);
                                keys(&[0xE8]);
                            }
                        }
                    }
                    return 1;
                }
                if matches!(k.vkCode as u16, VK_LMENU | VK_RMENU | VK_MENU) && !down {
                    SWITCHING.store(false, Relaxed);
                    keys(&[0xE8]); // the target app must not take the lone Alt release as "open the menu bar"
                    PostMessageW(bar, ALT_UP, 0, 0);
                }
            }
            if down {
                WIN_ALONE.store(false, Relaxed); // Win+something else: a shortcut, not a Start press
            }
        }
    }
    CallNextHookEx(null_mut(), n, w, l)
}

#[cfg(test)]
mod tests {
    use super::{stuck_win, update_win_down};

    #[test]
    fn only_a_released_win_key_is_stuck() {
        assert_eq!(stuck_win(0, 1), 1);
        assert_eq!(stuck_win(1, 1), 0); // really held
        assert_eq!(stuck_win(2, 3), 1);
        assert_eq!(stuck_win(1, 0), 0); // Windows cannot say (an elevated app in front)
    }

    #[test]
    fn win_down_tracks_lwin_and_rwin_independently() {
        assert_eq!(update_win_down(0, 1, true), (1, true));
        assert_eq!(update_win_down(1, 1, true), (1, false)); // auto-repeat does not re-arm
        assert_eq!(update_win_down(1, 2, true), (3, true));
        assert_eq!(update_win_down(3, 1, false), (2, false));
        assert_eq!(update_win_down(2, 2, false), (0, false));
    }
}

// ---------- drawing ----------
