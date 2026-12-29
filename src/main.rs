#![windows_subsystem = "windows"]

mod ui;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::net::TcpListener;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use daoluda::board::ConfigStore;
use daoluda::input::InputTracker;
use daoluda::site::looks_like_supported_input;

use ui::app::{AppState, TIMER_PASTE_FLASH, TIMER_PASTE_RECEIPT};
use ui::canvas::GdiplusGuard;
use ui::paint::{HitId, PaintState, COLLAPSED_CLIENT_H};
use ui::win32::*;

const ID_EDIT_INPUT: usize = 101;
const ID_CMD_START: usize = 106;
const MIN_WIN_W: i32 = 600;
const INSTANCE_PORT: u16 = 47615;
const WM_SETFOCUS_EDIT: u32 = 0x0007;
const WM_KILLFOCUS_EDIT: u32 = 0x0008;

static mut ORIG_EDIT_PROC: usize = 0;

unsafe extern "system" fn edit_subclass(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize {
    let parent = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as Hwnd;
    if msg == WM_SETFOCUS_EDIT || msg == WM_KILLFOCUS_EDIT {
        if !parent.is_null() {
            let st_ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut AppState;
            if !st_ptr.is_null() {
                (*st_ptr).edit_focused = msg == WM_SETFOCUS_EDIT;
                (*st_ptr).redraw();
            }
        }
        InvalidateRect(hwnd, ptr::null(), 1);
    }
    if msg == WM_KEYDOWN && (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0 {
        if wp == b'A' as usize {
            SendMessageW(hwnd, EM_SETSEL, 0, -1);
            return 0;
        }
        if wp == b'V' as usize && !parent.is_null() {
            let st_ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut AppState;
            if !st_ptr.is_null() {
                (*st_ptr).paste_from_edit();
                return 0;
            }
        }
        if wp == VK_RETURN && !parent.is_null() {
            PostMessageW(parent, WM_COMMAND, ID_CMD_START, 0);
            return 0;
        }
    }
    if msg == WM_CHAR && wp == 0x16 {
        return 0;
    }
    if msg == WM_PASTE && !parent.is_null() {
        let st_ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut AppState;
        if !st_ptr.is_null() {
            (*st_ptr).paste_from_edit();
            return 0;
        }
    }
    let res = CallWindowProcW(ORIG_EDIT_PROC, hwnd, msg, wp, lp);
    if msg == 0x000C && !parent.is_null() {
        InvalidateRect(parent, ptr::null(), 0);
    }
    if msg == WM_PAINT && GetWindowTextLengthW(hwnd) == 0 && !parent.is_null() {
        let st_ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut AppState;
        if !st_ptr.is_null() {
            let hdc = GetDC(hwnd);
            if !hdc.is_null() {
                let mut rc = Rect::default();
                GetClientRect(hwnd, &mut rc);
                rc.left += 2;
                let old_f = SelectObject(hdc, (*st_ptr).font_ui);
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, rgb(148, 163, 184));
                let ph = wide("粘贴公众号文章、抖音、小红书或 X 链接，也可拖入音视频");
                DrawTextW(hdc, ph.as_ptr(), (ph.len() - 1) as i32, &mut rc, 0x0000);
                SelectObject(hdc, old_f);
                ReleaseDC(hwnd, hdc);
            }
        }
    }
    res
}

fn mouse_xy(lp: isize) -> (i32, i32) {
    ((lp as u32 & 0xFFFF) as i16 as i32, ((lp as u32 >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *ptr;
    match msg {
        WM_ERASEBKGND => 1,
        WM_SIZE => { st.layout(); 0 }
        WM_GETMINMAXINFO => {
            let min_client_h = if st.store.data.panel_expanded { 480 } else { COLLAPSED_CLIENT_H };
            let mut adj = Rect { left: 0, top: 0, right: 0, bottom: st.sc(min_client_h) };
            AdjustWindowRectExForDpi(&mut adj, WS_OVERLAPPEDWINDOW, 0, 0, st.dpi as u32);
            (*(lp as *mut MinMaxInfo)).min_track = Point { x: st.sc(MIN_WIN_W), y: adj.bottom - adj.top };
            0
        }
        WM_CTLCOLOREDIT => {
            if st.input_is_previous_run() {
                SetBkColor(wp as Hdc, rgb(248, 250, 252));
                SetTextColor(wp as Hdc, rgb(100, 116, 139));
                st.brush_edit_muted as isize
            } else {
                SetBkColor(wp as Hdc, rgb(255, 255, 255));
                SetTextColor(wp as Hdc, rgb(15, 23, 42));
                st.brush_edit as isize
            }
        }
        WM_KEYDOWN => {
            if wp == b'V' as usize && (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0 && !st.busy {
                st.on_hit(HitId::BtnPaste);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SETCURSOR => {
            if (lp & 0xFFFF) == 1 && st.hovered.is_some() {
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND as *const u16));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEMOVE => {
            if !st.tracking_mouse {
                let mut tme = TrackMouseEvent { size: std::mem::size_of::<TrackMouseEvent>() as u32, flags: TME_LEAVE, hwnd, hover_ms: 0 };
                TrackMouseEvent(&mut tme);
                st.tracking_mouse = true;
            }
            let (x, y) = mouse_xy(lp);
            let next = st.current_layout().hit_test(x, y).filter(|h| !h.disabled).map(|h| h.id);
            if next != st.hovered {
                st.hovered = next;
                st.redraw();
            }
            0
        }
        WM_MOUSELEAVE => {
            st.tracking_mouse = false;
            if st.hovered.take().is_some() || st.pressed.take().is_some() {
                st.redraw();
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_xy(lp);
            if let Some(hit) = st.current_layout().hit_test(x, y).filter(|h| !h.disabled) {
                st.pressed = Some(hit.id);
                SetCapture(hwnd);
                st.redraw();
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(down) = st.pressed.take() {
                ReleaseCapture();
                let (x, y) = mouse_xy(lp);
                let hit_same = st.current_layout().hit_test(x, y).is_some_and(|h| h.id == down && !h.disabled);
                st.redraw();
                if hit_same {
                    st.on_hit(down);
                }
            }
            0
        }
        WM_PAINT => {
            let mut ps = std::mem::zeroed::<PaintStruct>();
            let hdc = BeginPaint(hwnd, &mut ps);
            PaintState {
                hwnd, dpi: st.dpi, save_dir: &st.store.data.save_dir,
                extract_subtitle: st.store.data.extract_subtitle,
                bgm_only: st.store.data.bgm_only,
                whole_mix: st.store.data.whole_mix, show_browser: st.store.data.show_browser,
                wechat_format: st.store.data.wechat_format,
                xiaohongshu_mode: st.store.data.xiaohongshu_mode,
                detected: st.detected_platforms(),
                panel_expanded: st.store.data.panel_expanded, busy: st.busy,
                cancelling: st.cancel.load(Ordering::Relaxed), has_input: st.has_input(),
                edit_focused: st.edit_focused,
                previous_run_input: st.input_is_previous_run(),
                paste_flash: st.paste_flash,
                paste_receipt: st.paste_receipt,
                hovered: st.hovered, pressed: st.pressed,
                notice: &st.notice, notice_is_err: st.notice_is_err, scroll_y: st.scroll_y,
                board: st.board.as_ref(),
            }.render(hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEWHEEL => {
            if st.store.data.panel_expanded {
                let delta = ((wp >> 16) as u16) as i16 as i32;
                let rows = st.board.as_ref().map_or(0, |b| b.rows.len()) as i32;
                let max_scroll = (rows * st.sc(68) - st.sc(180)).max(0);
                st.scroll_y = (st.scroll_y - delta / 3).clamp(0, max_scroll);
                st.redraw();
            }
            0
        }
        WM_DROPFILES => {
            let files = read_dropped_files(wp as *mut c_void);
            st.on_drop_files(files);
            0
        }
        WM_TIMER => {
            if wp == TIMER_PASTE_FLASH {
                st.clear_paste_flash();
            } else if wp == TIMER_PASTE_RECEIPT {
                st.clear_paste_receipt();
            } else {
                st.update_live_summary();
                st.redraw();
            }
            0
        }
        WM_APP_EVENT => { st.drain_events(); 0 }
        WM_COMMAND => {
            if (wp & 0xFFFF) == ID_CMD_START {
                st.toggle_download();
            } else if (wp & 0xFFFF) == ID_EDIT_INPUT && ((wp >> 16) & 0xFFFF) == 0x0300 {
                if !st.setting_input {
                    st.on_user_edit();
                }
                st.layout();
            }
            0
        }
        WM_CLOSE => {
            if st.busy {
                let q = wide("退出会停止正在下载的任务，确定退出吗？");
                let t = wide("退出确认");
                if MessageBoxW(hwnd, q.as_ptr(), t.as_ptr(), MB_YESNO | MB_ICONQUESTION) != IDYES {
                    return 0;
                }
                st.closing = true;
                if !st.cancel.load(Ordering::Relaxed) { st.toggle_download(); }
                return 0;
            }
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    let Ok(_instance_lock) = TcpListener::bind(("127.0.0.1", INSTANCE_PORT)) else {
        let msg = wide("导录达已经在运行了，请查看任务栏窗口。");
        let title = wide("导录达");
        unsafe { MessageBoxW(ptr::null_mut(), msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION); }
        return;
    };

    let _gdip = GdiplusGuard::init();
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        CoInitializeEx(ptr::null_mut(), 2);
        let inst = GetModuleHandleW(ptr::null());
        let cls = wide("DaoludaMainWnd");
        let icon = LoadIconW(inst, 1 as *const u16);
        let wc = WndClassW {
            style: 3, proc: wnd_proc, cls_extra: 0, wnd_extra: 0, inst,
            icon, cursor: LoadCursorW(ptr::null_mut(), IDC_ARROW as *const u16),
            bg: ptr::null_mut(), menu: ptr::null(), class: cls.as_ptr(),
        };
        RegisterClassW(&wc);

        let base_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        let mut store = ConfigStore::new(base_dir.join("config.json"));
        store.load();
        store.data.panel_expanded = false;

        let title = wide("导录达");
        let hwnd = CreateWindowExW(
            0, cls.as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            180, 120, MIN_WIN_W, 350, ptr::null_mut(), ptr::null_mut(), inst, ptr::null_mut(),
        );
        DragAcceptFiles(hwnd, 1);
        style_caption(hwnd);

        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let sc = |px: i32| (px * dpi + 48) / 96;
        let mut adj = Rect { left: 0, top: 0, right: 0, bottom: sc(COLLAPSED_CLIENT_H) };
        AdjustWindowRectExForDpi(&mut adj, WS_OVERLAPPEDWINDOW, 0, 0, dpi as u32);
        SetWindowPos(hwnd, ptr::null_mut(), 0, 0, sc(MIN_WIN_W), adj.bottom - adj.top, SWP_NOMOVE | SWP_NOZORDER);

        let font_ui = create_font(sc(14), false);
        let brush_edit = CreateSolidBrush(rgb(255, 255, 255));
        let brush_edit_muted = CreateSolidBrush(rgb(248, 250, 252));
        let c_edit = wide("EDIT");
        let empty = wide("");
        let edit_input = CreateWindowExW(
            0, c_edit.as_ptr(), empty.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN,
            0, 0, 10, 10, hwnd, ID_EDIT_INPUT as *mut c_void, inst, ptr::null_mut(),
        );
        SendMessageW(edit_input, WM_SETFONT, font_ui as usize, 1);
        SetWindowLongPtrW(edit_input, GWLP_USERDATA, hwnd as isize);
        ORIG_EDIT_PROC = SetWindowLongPtrW(edit_input, GWLP_WNDPROC, edit_subclass as *const () as usize as isize) as usize;

        let mut state = Box::new(AppState {
            hwnd, base_dir, store, dpi, font_ui, brush_edit, brush_edit_muted, edit_input,
            last_edit_rect: Rect::default(),
            events: Arc::new(Mutex::new(VecDeque::new())),
            cancel: Arc::new(AtomicBool::new(false)),
            board: None, busy: false, closing: false, edit_focused: false,
            setting_input: false, input_tracker: InputTracker::new(),
            paste_flash: None, paste_receipt: None,
            tracking_mouse: false, hovered: None, pressed: None, started: None,
            notice: String::new(), notice_is_err: false, scroll_y: 0,
        });

        let clip = read_clipboard(hwnd);
        if looks_like_supported_input(&clip) {
            state.apply_startup_clipboard(clip.trim());
        }

        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        (*state_ptr).layout();
        ShowWindow(hwnd, 5);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);

        let mut msg = std::mem::zeroed::<Msg>();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = Box::from_raw(state_ptr);
    }
}
