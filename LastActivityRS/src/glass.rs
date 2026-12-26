//! Windows 毛玻璃背景：给窗口挂上系统的亚克力/Mica 模糊。
//!
//! egui 自己不会做背景模糊，这里直接向 DWM 申请。三级降级：Win11 的
//! `DWMWA_SYSTEMBACKDROP_TYPE`（亚克力）→ 老接口 `SetWindowCompositionAttribute`
//! 的 `ACCENT_ENABLE_ACRYLICBLURBEHIND` → 都不支持就保持纯色（界面本身还有半透明层）。
//!
//! 全部是最佳努力：任何一步失败都静默跳过，不影响程序功能。

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicI8, AtomicIsize, Ordering};
use std::sync::Once;

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMSBT_TRANSIENTWINDOW: i32 = 3; // 亚克力

const ACCENT_ENABLE_ACRYLICBLURBEHIND: i32 = 4;

#[repr(C)]
struct AccentPolicy {
    accent_state: i32,
    accent_flags: i32,
    gradient_color: u32,
    animation_id: i32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: i32,
    pv_data: *mut c_void,
    cb_data: usize,
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(
        cb: extern "system" fn(isize, isize) -> i32,
        lparam: isize,
    ) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn SetWindowCompositionAttribute(
        hwnd: isize,
        data: *mut WindowCompositionAttribData,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: isize,
        attr: u32,
        value: *const c_void,
        size: u32,
    ) -> i32;
}

struct Finder {
    pid: u32,
    found: isize,
}

extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
    let finder = unsafe { &mut *(lparam as *mut Finder) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == finder.pid {
        finder.found = hwnd;
        return 0; // 找到就停
    }
    1
}

fn own_window() -> isize {
    let mut finder = Finder {
        pid: unsafe { GetCurrentProcessId() },
        found: 0,
    };
    unsafe {
        EnumWindows(enum_proc, &mut finder as *mut Finder as isize);
    }
    finder.found
}

/// 申请系统级模糊。每帧可调，只有主题变了才真正下发。
pub fn enable(dark: bool) {
    static ONCE: Once = Once::new();
    static HWND: AtomicIsize = AtomicIsize::new(0);
    static TINTED: AtomicI8 = AtomicI8::new(-1);

    ONCE.call_once(|| {
        let hwnd = own_window();
        HWND.store(hwnd, Ordering::Relaxed);
        if hwnd != 0 {
            // 深色标题栏，避免浅色系统主题下出现白边
            let dark_title: i32 = if dark { 1 } else { 0 };
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark_title as *const i32 as *const c_void,
                    std::mem::size_of::<i32>() as u32,
                );
            }
        }
    });

    let hwnd = HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    let wanted: i8 = if dark { 1 } else { 0 };
    if TINTED.load(Ordering::Relaxed) == wanted {
        return;
    }
    if set_tint(hwnd, dark) {
        TINTED.store(wanted, Ordering::Relaxed);
    }
}

/// 亚克力底色的透明度：深色用黑、浅色用白。
fn set_tint(hwnd: isize, dark: bool) -> bool {
    unsafe {
        // WCA_ACCENT_POLICY 由我们给底色，标题栏与客户区是同一层玻璃，
        // 不会出现"标题栏一片亮、里面一片黑"的断层。
        let mut policy = AccentPolicy {
            accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            accent_flags: 0,
            // AABBGGRR
            gradient_color: if dark { 0xF4_00_00_00 } else { 0xF4_FF_FF_FF },
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: 19, // WCA_ACCENT_POLICY
            pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        if SetWindowCompositionAttribute(hwnd, &mut data) != 0 {
            return true;
        }

        // 退回：Win11 的亚克力背景（底色由系统主题决定）
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        ) == 0
    }
}
