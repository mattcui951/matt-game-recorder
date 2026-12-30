//! Stand-in for the WebView2 runtime, compiled by the window test in `core.rs`. Creating an
//! environment fails after two seconds, answered with a posted window message like the real one,
//! so wry waits for it with its nested message loop. No browser starts.
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::ptr::null_mut;

type Hwnd = *mut c_void;
type WndProc = extern "system" fn(Hwnd, u32, usize, isize) -> isize;

#[link(name = "user32")]
extern "system" {
    fn CreateWindowExA(ex: u32, class: *const u8, name: *const u8, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Hwnd, menu: Hwnd, module: Hwnd, param: *mut c_void) -> Hwnd;
    fn SetWindowLongPtrA(hwnd: Hwnd, index: i32, value: isize) -> isize;
    fn DefWindowProcA(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn PostMessageA(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> i32;
}

/// The start of a COM completion handler.
#[repr(C)]
struct Handler {
    vtbl: *const Methods,
}

#[repr(C)]
struct Methods {
    query_interface: usize,
    add_ref: extern "system" fn(*mut Handler) -> u32,
    release: extern "system" fn(*mut Handler) -> u32,
    invoke: extern "system" fn(*mut Handler, i32, *mut c_void) -> i32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleExA(flags: u32, address: *const u8, module: *mut Hwnd) -> i32;
}

const HWND_MESSAGE: Hwnd = -3_isize as Hwnd;
const GWLP_WNDPROC: i32 = -4;
const WM_APP: u32 = 0x8000;

extern "system" fn answer(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize {
    if msg != WM_APP {
        return unsafe { DefWindowProcA(hwnd, msg, w, l) };
    }
    let handler = l as *mut Handler;
    unsafe {
        // "Success" without an environment: wry reports an error. After a failure code the
        // loader would try again, with a folder name it has already freed.
        ((*(*handler).vtbl).invoke)(handler, 0, null_mut());
        ((*(*handler).vtbl).release)(handler);
    }
    0
}

#[no_mangle]
unsafe extern "system" fn CreateWebViewEnvironmentWithOptionsInternal(_: bool, _: i32, _: *const u16, _: *mut c_void, handler: *mut Handler) -> i32 {
    // The loader frees this library when the call returns: pin it (flags PIN | FROM_ADDRESS).
    GetModuleHandleExA(5, answer as WndProc as *const u8, &mut null_mut());
    ((*(*handler).vtbl).add_ref)(handler);
    // The test counts these windows to know how many webviews were asked for.
    let name = format!("mgr-webview2-stub-{}\0", std::process::id());
    let hwnd = CreateWindowExA(0, c"STATIC".as_ptr().cast(), name.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null_mut());
    SetWindowLongPtrA(hwnd, GWLP_WNDPROC, answer as WndProc as isize);
    let (hwnd, handler) = (hwnd as usize, handler as isize);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        PostMessageA(hwnd as Hwnd, WM_APP, 0, handler);
    });
    0
}

#[no_mangle]
extern "system" fn DllCanUnloadNow() -> i32 {
    1 // S_FALSE
}
