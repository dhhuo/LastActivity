//! 启动前探测系统的 OpenGL 能力。
//!
//! 虚拟机、远程桌面、以及没装显卡驱动的机器上，WGL 只会给出微软的
//! "GDI Generic" 软件实现（OpenGL 1.1），而 egui/glow 需要 2.0 以上，
//! 直接创建上下文会失败、程序静默退出（双击没反应）。这里先探一次，
//! 探不到 2.0 就改用 wgpu（DX12 / WARP 软件渲染），保证在这种环境里
//! 也能打开界面。

use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC, HDC};
use windows_sys::Win32::Graphics::OpenGL::{
    glGetString, wglCreateContext, wglDeleteContext, wglMakeCurrent, ChoosePixelFormat,
    SetPixelFormat, PIXELFORMATDESCRIPTOR,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW,
};

const GL_VERSION: u32 = 0x1F02;
const PFD_DOUBLEBUFFER: u32 = 0x0000_0001;
const PFD_DRAW_TO_WINDOW: u32 = 0x0000_0004;
const PFD_SUPPORT_OPENGL: u32 = 0x0000_0020;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn release(hwnd: HWND, hdc: HDC, hglrc: Option<*mut std::ffi::c_void>) {
    if let Some(gl) = hglrc {
        wglMakeCurrent(hdc, ptr::null_mut());
        wglDeleteContext(gl);
    }
    if !hdc.is_null() {
        ReleaseDC(hwnd, hdc);
    }
    if !hwnd.is_null() {
        DestroyWindow(hwnd);
    }
}

/// 返回系统 OpenGL 主版本号；连上下文都建不起来时返回 None。
pub fn major_version() -> Option<u32> {
    unsafe {
        let class = wide("STATIC");
        let empty = wide("");
        let hwnd: HWND = CreateWindowExW(
            0,
            class.as_ptr(),
            empty.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            8,
            8,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }

        let hdc = GetDC(hwnd);
        if hdc.is_null() {
            DestroyWindow(hwnd);
            return None;
        }

        let mut pfd: PIXELFORMATDESCRIPTOR = std::mem::zeroed();
        pfd.nSize = std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16;
        pfd.nVersion = 1;
        pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
        pfd.iPixelType = 0; // PFD_TYPE_RGBA
        pfd.cColorBits = 32;
        pfd.cDepthBits = 24;
        pfd.cStencilBits = 8;

        let fmt = ChoosePixelFormat(hdc, &pfd);
        if fmt == 0 || SetPixelFormat(hdc, fmt, &pfd) == 0 {
            release(hwnd, hdc, None);
            return None;
        }

        let hglrc = wglCreateContext(hdc);
        if hglrc.is_null() {
            release(hwnd, hdc, None);
            return None;
        }
        if wglMakeCurrent(hdc, hglrc) == 0 {
            release(hwnd, hdc, Some(hglrc));
            return None;
        }

        let mut major = None;
        let raw = glGetString(GL_VERSION);
        if !raw.is_null() {
            let mut len = 0usize;
            while *raw.add(len) != 0 && len < 64 {
                len += 1;
            }
            let text = String::from_utf8_lossy(std::slice::from_raw_parts(raw, len)).to_string();
            major = text
                .split('.')
                .next()
                .and_then(|s| s.trim().parse::<u32>().ok());
        }

        release(hwnd, hdc, Some(hglrc));
        major
    }
}
