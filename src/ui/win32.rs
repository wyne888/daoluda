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
pub const EM_GETSEL: u32 = 0x00B0;
pub const EM_SETSEL: u32 = 0x00B1;
pub const EM_SCROLLCARET: u32 = 0x00B7;
pub const EM_REPLACESEL: u32 = 0x00C2;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_GETMINMAXINFO: u32 = 0x0024;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_CTLCOLOREDIT: u32 = 0x0133;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_DROPFILES: u32 = 0x0233;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_PASTE: u32 = 0x0302;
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
const OFN_ALLOWMULTISELECT: u32 = 0x0000_0200;
const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_EXPLORER: u32 = 0x0008_0000;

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
#[repr(C)]
struct OpenFileNameW {
    struct_size: u32,
    hwnd_owner: Hwnd,
    h_instance: Hinstance,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_ext: u16,
    def_ext: *const u16,
    cust_data: isize,
    hook: *mut c_void,
    template_name: *const u16,
    pv_reserved: *mut c_void,
    dw_reserved: u32,
    flags_ex: u32,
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
    pub fn DragAcceptFiles(hwnd: Hwnd, accept: i32);
    pub fn DragQueryFileW(hdrop: *mut c_void, index: u32, file: *mut u16, cch: u32) -> u32;
    pub fn DragFinish(hdrop: *mut c_void);
}
#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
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

pub fn pick_media_files(hwnd: Hwnd, initial_dir: &str) -> Vec<String> {
    let filter: Vec<u16> = "音视频文件 (*.mp4;*.m4a;*.mp3;*.aac;*.mkv;*.mov;*.webm;*.wav)\0*.mp4;*.m4a;*.mp3;*.aac;*.mkv;*.mov;*.webm;*.wav\0所有文件 (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title = wide("选择要提取字幕的本地音视频（可多选）");
    let init = if !initial_dir.trim().is_empty() && std::path::Path::new(initial_dir).is_dir() {
        Some(wide(initial_dir))
    } else {
        None
    };
    let mut buf = vec![0u16; 32_768];
    let mut ofn = OpenFileNameW {
        struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: hwnd,
        h_instance: ptr::null_mut(),
        filter: filter.as_ptr(),
        custom_filter: ptr::null_mut(),
        max_custom_filter: 0,
        filter_index: 1,
        file: buf.as_mut_ptr(),
        max_file: buf.len() as u32,
        file_title: ptr::null_mut(),
        max_file_title: 0,
        initial_dir: init.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
        title: title.as_ptr(),
        flags: OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        file_offset: 0,
        file_ext: 0,
        def_ext: ptr::null(),
        cust_data: 0,
        hook: ptr::null_mut(),
        template_name: ptr::null(),
        pv_reserved: ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let mut start = 0usize;
    while start < buf.len() {
        let end = buf[start..].iter().position(|&c| c == 0).map_or(buf.len(), |i| start + i);
        if end == start {
            break;
        }
        parts.push(String::from_utf16_lossy(&buf[start..end]));
        start = end + 1;
    }
    match parts.len() {
        0 => Vec::new(),
        1 => parts,
        _ => {
            let dir = std::path::Path::new(&parts[0]);
            parts[1..].iter().map(|name| dir.join(name).to_string_lossy().into_owned()).collect()
        }
    }
}

pub fn read_dropped_files(hdrop: *mut c_void) -> Vec<String> {
    let mut files = Vec::new();
    unsafe {
        let count = DragQueryFileW(hdrop, u32::MAX, ptr::null_mut(), 0);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, ptr::null_mut(), 0);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize + 1];
            let got = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
            if got > 0 {
                files.push(String::from_utf16_lossy(&buf[..got as usize]));
            }
        }
        DragFinish(hdrop);
    }
    files
}
