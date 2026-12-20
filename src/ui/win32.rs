use std::ffi::c_void;
use std::ptr;

pub type Hwnd = *mut c_void;
pub type Hdc = *mut c_void;
pub type Hinstance = *mut c_void;
pub type Hbrush = *mut c_void;
pub type Hfont = *mut c_void;
pub type Hbitmap = *mut c_void;
pub type Hglobal = *mut c_void;
pub type Hicon = *mut c_void;

pub const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const ES_MULTILINE: u32 = 0x0004;
pub const ES_AUTOVSCROLL: u32 = 0x0040;
pub const ES_WANTRETURN: u32 = 0x1000;
pub const EM_SETSEL: u32 = 0x00B1;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_GETMINMAXINFO: u32 = 0x0024;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_CTLCOLOREDIT: u32 = 0x0133;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_APP_EVENT: u32 = 0x8001;
pub const GWLP_USERDATA: i32 = -21;
pub const GWLP_WNDPROC: i32 = -4;
pub const CF_UNICODETEXT: u32 = 13;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_RETURN: usize = 0x0D;
pub const MB_OK: u32 = 0x0000;
pub const MB_YESNO: u32 = 0x0004;
pub const MB_ICONINFORMATION: u32 = 0x0040;
pub const MB_ICONQUESTION: u32 = 0x0020;
pub const IDYES: i32 = 6;
pub const SRCCOPY: u32 = 0x00CC_0020;
pub const TRANSPARENT: i32 = 1;
pub const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
pub const BIF_NEWDIALOGSTYLE: u32 = 0x0040;
pub const IDC_ARROW: usize = 32512;
pub const IDC_HAND: usize = 32649;
pub const SWP_NOMOVE: u32 = 0x0002;
pub const SWP_NOZORDER: u32 = 0x0004;
pub const TME_LEAVE: u32 = 0x0002;
pub const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub const DWMWA_CAPTION_COLOR: u32 = 35;

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
#[repr(C)]
pub struct Point { pub x: i32, pub y: i32 }
#[repr(C)]
pub struct MinMaxInfo { pub r: Point, pub m: Point, pub p: Point, pub min_track: Point, pub max: Point }
#[repr(C)]
pub struct Msg { pub hwnd: Hwnd, pub msg: u32, pub wp: usize, pub lp: isize, pub time: u32, pub pt: Point }
#[repr(C)]
pub struct PaintStruct { pub hdc: Hdc, pub erase: i32, pub rc: Rect, pub restore: i32, pub inc: i32, pub res: [u8; 32] }
#[repr(C)]
pub struct TrackMouseEvent { pub size: u32, pub flags: u32, pub hwnd: Hwnd, pub hover_ms: u32 }
#[repr(C)]
pub struct WndClassW {
    pub style: u32, pub proc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    pub cls_extra: i32, pub wnd_extra: i32, pub inst: Hinstance, pub icon: Hicon,
    pub cursor: *mut c_void, pub bg: Hbrush, pub menu: *const u16, pub class: *const u16,
}
#[repr(C)]
pub struct BrowseInfoW {
    pub owner: Hwnd, pub root: *mut c_void, pub display: *mut u16, pub title: *const u16,
    pub flags: u32, pub cb: *mut c_void, pub lparam: isize, pub image: i32,
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Hinstance;
    pub fn GlobalLock(h: Hglobal) -> *const u16;
    pub fn GlobalUnlock(h: Hglobal) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(reserved: *mut c_void, init: u32) -> i32;
    pub fn CoTaskMemFree(pv: *mut c_void);
}
#[link(name = "shell32")]
extern "system" {
    pub fn SHBrowseForFolderW(bi: *mut BrowseInfoW) -> *mut c_void;
    pub fn SHGetPathFromIDListW(pidl: *mut c_void, path: *mut u16) -> i32;
    pub fn ShellExecuteW(h: Hwnd, op: *const u16, file: *const u16, p: *const u16, d: *const u16, show: i32) -> isize;
}
#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(hwnd: Hwnd, attr: u32, val: *const c_void, size: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    pub fn CreateFontW(h: i32, w: i32, e: i32, o: i32, wt: i32, it: u32, u: u32, s: u32, cs: u32, op: u32, cp: u32, q: u32, p: u32, face: *const u16) -> Hfont;
    pub fn CreateSolidBrush(color: u32) -> Hbrush;
    pub fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    pub fn CreateCompatibleBitmap(hdc: Hdc, w: i32, h: i32) -> Hbitmap;
    pub fn SelectObject(hdc: Hdc, obj: *mut c_void) -> *mut c_void;
    pub fn DeleteObject(obj: *mut c_void) -> i32;
    pub fn DeleteDC(hdc: Hdc) -> i32;
    pub fn BitBlt(dst: Hdc, x: i32, y: i32, w: i32, h: i32, src: Hdc, sx: i32, sy: i32, rop: u32) -> i32;
    pub fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
    pub fn SetBkColor(hdc: Hdc, color: u32) -> u32;
    pub fn SetTextColor(hdc: Hdc, color: u32) -> u32;
}
#[link(name = "user32")]
extern "system" {
    pub fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
    pub fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    pub fn RegisterClassW(wc: *const WndClassW) -> u16;
    pub fn CreateWindowExW(ex: u32, cls: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Hwnd, menu: *mut c_void, inst: Hinstance, lp: *mut c_void) -> Hwnd;
    pub fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    pub fn UpdateWindow(hwnd: Hwnd) -> i32;
    pub fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    pub fn DestroyWindow(hwnd: Hwnd) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(msg: *const Msg) -> i32;
    pub fn DispatchMessageW(msg: *const Msg) -> isize;
    pub fn DefWindowProcW(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize;
    pub fn CallWindowProcW(prev: usize, hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize;
    pub fn SetWindowLongPtrW(hwnd: Hwnd, idx: i32, val: isize) -> isize;
    pub fn GetWindowLongPtrW(hwnd: Hwnd, idx: i32) -> isize;
    pub fn SendMessageW(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize;
    pub fn PostMessageW(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> i32;
    pub fn SetWindowTextW(hwnd: Hwnd, txt: *const u16) -> i32;
    pub fn GetWindowTextLengthW(hwnd: Hwnd) -> i32;
    pub fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    pub fn MoveWindow(hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    pub fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    pub fn GetWindowRect(hwnd: Hwnd, rc: *mut Rect) -> i32;
    pub fn AdjustWindowRectExForDpi(rc: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    pub fn EnableWindow(hwnd: Hwnd, enable: i32) -> i32;
    pub fn SetFocus(hwnd: Hwnd) -> Hwnd;
    pub fn SetCapture(hwnd: Hwnd) -> Hwnd;
    pub fn ReleaseCapture() -> i32;
    pub fn TrackMouseEvent(tme: *mut TrackMouseEvent) -> i32;
    pub fn GetClientRect(hwnd: Hwnd, rc: *mut Rect) -> i32;
    pub fn InvalidateRect(hwnd: Hwnd, rc: *const Rect, erase: i32) -> i32;
    pub fn BeginPaint(hwnd: Hwnd, ps: *mut PaintStruct) -> Hdc;
    pub fn EndPaint(hwnd: Hwnd, ps: *const PaintStruct) -> i32;
    pub fn GetDC(hwnd: Hwnd) -> Hdc;
    pub fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    pub fn DrawTextW(hdc: Hdc, text: *const u16, len: i32, rc: *mut Rect, fmt: u32) -> i32;
    pub fn LoadCursorW(inst: Hinstance, id: *const u16) -> *mut c_void;
    pub fn SetCursor(cursor: *mut c_void) -> *mut c_void;
    pub fn LoadIconW(inst: Hinstance, id: *const u16) -> Hicon;
    pub fn MessageBoxW(hwnd: Hwnd, text: *const u16, title: *const u16, flags: u32) -> i32;
    pub fn SetTimer(hwnd: Hwnd, id: usize, ms: u32, cb: *mut c_void) -> usize;
    pub fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
    pub fn OpenClipboard(hwnd: Hwnd) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn GetClipboardData(fmt: u32) -> Hglobal;
    pub fn GetKeyState(vk: i32) -> i16;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn create_font(px: i32, bold: bool) -> Hfont {
    let face = wide("Microsoft YaHei UI");
    unsafe { CreateFontW(-px, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) }
}

pub fn style_caption(hwnd: Hwnd) {
    unsafe {
        let dark: u32 = 0;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const u32).cast(), 4);
        let cap: u32 = rgb(244, 246, 249);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&cap as *const u32).cast(), 4);
    }
}

pub fn read_clipboard(hwnd: Hwnd) -> String {
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return String::new();
        }
        let mut out = String::new();
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h);
            if !p.is_null() {
                let mut len = 0usize;
                while *p.add(len) != 0 {
                    len += 1;
                }
                out = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}

pub fn pick_folder(hwnd: Hwnd) -> Option<String> {
    let title = wide("选择保存目录");
    let mut display = vec![0u16; 260];
    let mut bi = BrowseInfoW {
        owner: hwnd, root: ptr::null_mut(), display: display.as_mut_ptr(),
        title: title.as_ptr(), flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        cb: ptr::null_mut(), lparam: 0, image: 0,
    };
    unsafe {
        let pidl = SHBrowseForFolderW(&mut bi);
        if pidl.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr());
        CoTaskMemFree(pidl);
        if ok == 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}
