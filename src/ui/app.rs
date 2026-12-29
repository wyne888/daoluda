use std::collections::VecDeque;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use daoluda::board::{BoardEvent, ConfigStore, Status, TaskBoard};
use daoluda::cdp::CdpSigner;
use daoluda::input::{InputTracker, PasteFlash, PasteReceipt, PasteSource};
use daoluda::site::{detect_input_platforms, download_inputs, DetectedPlatforms, WinHttpResolver};
use daoluda::pipeline::{run_batch, BatchOptions};
use daoluda::wechat::WechatFormat;
use daoluda::xiaohongshu::XiaohongshuMode;

use super::paint::{HitId, UiLayout, COLLAPSED_CLIENT_H, EXPANDED_CLIENT_H};
use super::win32::*;

pub const TIMER_TICK: usize = 1;
pub const TIMER_PASTE_FLASH: usize = 2;
pub const TIMER_PASTE_RECEIPT: usize = 3;

pub struct AppState {
    pub hwnd: Hwnd,
    pub base_dir: PathBuf,
    pub store: ConfigStore,
    pub dpi: i32,
    pub font_ui: Hfont,
    pub brush_edit: Hbrush,
    pub brush_edit_muted: Hbrush,
    pub edit_input: Hwnd,
    pub last_edit_rect: Rect,
    pub events: Arc<Mutex<VecDeque<BoardEvent>>>,
    pub cancel: Arc<AtomicBool>,
    pub board: Option<TaskBoard>,
    pub busy: bool,
    pub closing: bool,
    pub edit_focused: bool,
    pub setting_input: bool,
    pub input_tracker: InputTracker,
    pub paste_flash: Option<PasteFlash>,
    pub paste_receipt: Option<PasteReceipt>,
    pub tracking_mouse: bool,
    pub hovered: Option<HitId>,
    pub pressed: Option<HitId>,
    pub started: Option<Instant>,
    pub notice: String,
    pub notice_is_err: bool,
    pub scroll_y: i32,
}

impl Drop for AppState {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.font_ui);
            DeleteObject(self.brush_edit);
            DeleteObject(self.brush_edit_muted);
        }
    }
}

impl AppState {
    pub fn sc(&self, px: i32) -> i32 {
        (px * self.dpi + 48) / 96
    }

    pub fn get_input_text(&self) -> String {
        unsafe {
            let len = GetWindowTextLengthW(self.edit_input);
            if len <= 0 { return String::new(); }
            let mut buf = vec![0u16; len as usize + 1];
            let got = GetWindowTextW(self.edit_input, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..got.max(0) as usize])
        }
    }

    pub fn has_input(&self) -> bool {
        unsafe { GetWindowTextLengthW(self.edit_input) > 0 }
    }

    pub fn detected_platforms(&self) -> DetectedPlatforms {
        detect_input_platforms(&self.get_input_text())
    }

    pub fn current_layout(&self) -> UiLayout {
        let mut rc = Rect::default();
        unsafe { GetClientRect(self.hwnd, &mut rc); }
        UiLayout::compute(
            (rc.right - rc.left).max(1),
            (rc.bottom - rc.top).max(1),
            self.dpi,
            self.store.data.panel_expanded,
            self.busy,
            self.has_input(),
            self.detected_platforms(),
        )
    }

    pub fn layout(&mut self) {
        let lo = self.current_layout();
        let er = lo.edit_rect;
        if er.left != self.last_edit_rect.left
            || er.top != self.last_edit_rect.top
            || er.right != self.last_edit_rect.right
            || er.bottom != self.last_edit_rect.bottom
        {
            self.last_edit_rect = er;
            unsafe {
                MoveWindow(
                    self.edit_input,
                    er.left,
                    er.top,
                    (er.right - er.left).max(40),
                    (er.bottom - er.top).max(24),
                    1,
                );
            }
        }
        if let Some(hov) = self.hovered {
            if !lo.has_hit(hov) {
                self.hovered = None;
            }
        }
        self.redraw();
    }

    pub fn apply_panel_height(&self) {
        let target_client_h = self.sc(if self.store.data.panel_expanded { EXPANDED_CLIENT_H } else { COLLAPSED_CLIENT_H });
        let mut wr = Rect::default();
        let mut cr = Rect::default();
        unsafe {
            GetWindowRect(self.hwnd, &mut wr);
            GetClientRect(self.hwnd, &mut cr);
            let cur_w = wr.right - wr.left;
            let frame_h = (wr.bottom - wr.top) - (cr.bottom - cr.top);
            SetWindowPos(self.hwnd, ptr::null_mut(), 0, 0, cur_w, target_client_h + frame_h, SWP_NOMOVE | SWP_NOZORDER);
        }
    }

    pub fn set_busy(&mut self, active: bool) {
        self.busy = active;
        unsafe {
            EnableWindow(self.edit_input, i32::from(!active));
            if active { SetTimer(self.hwnd, TIMER_TICK, 500, ptr::null_mut()); } else { KillTimer(self.hwnd, TIMER_TICK); }
        }
        self.redraw();
    }

    pub fn toggle_download(&mut self) {
        if self.busy {
            self.cancel.store(true, Ordering::Relaxed);
            self.notice = "正在停止任务，请稍候…".to_owned();
            self.notice_is_err = false;
            self.redraw();
            return;
        }
        let raw_text = self.get_input_text();
        let inputs = download_inputs(&raw_text);
        if inputs.is_empty() {
            self.notice = "请先粘贴公众号文章、抖音、小红书或 X 链接，或选择本地音视频。".to_owned();
            self.notice_is_err = true;
            unsafe { SetFocus(self.edit_input); }
            self.redraw();
            return;
        }
        self.input_tracker.on_run_started(&raw_text);
        self.repaint_edit();
        self.start_batch(inputs);
    }

    pub fn start_batch(&mut self, inputs: Vec<String>) {
        if self.busy || inputs.is_empty() {
            return;
        }
        self.clear_paste_flash();
        self.clear_paste_receipt();
        let _ = self.store.save();
        self.cancel.store(false, Ordering::Relaxed);
        self.board = Some(TaskBoard::new(inputs.clone()));
        self.scroll_y = 0;
        self.started = Some(Instant::now());
        self.notice = format!("正在准备 {} 条任务…", inputs.len());
        self.notice_is_err = false;
        self.set_busy(true);

        let opts = BatchOptions {
            out_dir: PathBuf::from(&self.store.data.save_dir),
            base_dir: self.base_dir.clone(),
            workers: 4,
            whole_mix: self.store.data.whole_mix,
            show_browser: self.store.data.show_browser,
            extract_subtitle: self.store.data.extract_subtitle,
            bgm_only: self.store.data.bgm_only,
            wechat_format: self.store.data.wechat_format,
            xiaohongshu_mode: self.store.data.xiaohongshu_mode,
        };
        let events = Arc::clone(&self.events);
        let cancel = Arc::clone(&self.cancel);
        let hwnd_raw = self.hwnd as usize;

        thread::spawn(move || {
            let push = |ev: BoardEvent| {
                if let Ok(mut q) = events.lock() {
                    q.push_back(ev);
                }
                unsafe { PostMessageW(hwnd_raw as Hwnd, WM_APP_EVENT, 0, 0); }
            };
            let resolver = WinHttpResolver;
            let base = opts.base_dir.clone();
            let show = opts.show_browser;
            let cancel_ref = Arc::clone(&cancel);
            let res = run_batch(
                &inputs,
                &opts,
                &resolver,
                move || CdpSigner::launch(&base, show, &cancel_ref),
                &cancel,
                push,
            );
            if let Err(err) = res {
                if err == "cancelled" {
                    cancel.store(true, Ordering::Relaxed);
                } else {
                    push(BoardEvent::EngineFail { reason: err });
                }
            }
            push(BoardEvent::WorkerExit);
        });
    }

    pub fn drain_events(&mut self) {
        let drained: Vec<BoardEvent> = {
            let Ok(mut q) = self.events.lock() else { return };
            q.drain(..).collect()
        };
        for ev in drained {
            match ev {
                BoardEvent::WorkerExit => {
                    self.set_busy(false);
                    if let Some(board) = &mut self.board {
                        if self.cancel.load(Ordering::Relaxed) {
                            board.cancel_pending();
                            self.notice = format!("已取消  ·  {}", board.summary());
                            self.notice_is_err = false;
                        } else {
                            self.notice = board.summary();
                            self.notice_is_err = board.rows.iter().any(|r| r.status == Status::Failed);
                        }
                    }
                    let cur = self.get_input_text();
                    self.input_tracker.on_run_finished(&cur);
                    self.repaint_edit();
                    if self.closing {
                        unsafe { DestroyWindow(self.hwnd); }
                        return;
                    }
                }
                BoardEvent::EngineFail { reason } => {
                    if !self.cancel.load(Ordering::Relaxed) {
                        if let Some(board) = &mut self.board {
                            board.fail_pending(&reason);
                        }
                    }
                }
                other => {
                    if let Some(board) = &mut self.board {
                        board.on_event(other);
                    }
                }
            }
        }
        self.update_live_summary();
        self.redraw();
    }

    pub fn update_live_summary(&mut self) {
        if !self.busy || self.cancel.load(Ordering::Relaxed) {
            return;
        }
        let elapsed = self.started.map_or(0, |s| s.elapsed().as_secs());
        if let Some(board) = &self.board {
            if let Some(ci) = board.current {
                let row = &board.rows[ci];
                let step = match (row.status, row.pct) {
                    (Status::Resolving | Status::Transcribing, _) => row.detail.clone(),
                    (Status::Downloading, Some(p)) => format!("{} {p}%", row.status.label()),
                    _ => row.status.label().to_owned(),
                };
                self.notice = format!("{step}  ·  {}/{}  ·  {elapsed} 秒", ci + 1, board.rows.len());
            } else if elapsed > 0 {
                self.notice = format!("正在处理任务  ·  {elapsed} 秒");
            }
        }
    }

    pub fn on_hit(&mut self, id: HitId) {
        match id {
            HitId::ModeDouyinVideo => {
                self.store.data.bgm_only = false;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::ModeDouyinBgm => {
                self.store.data.bgm_only = true;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::ChkSub => {
                self.store.data.extract_subtitle = !self.store.data.extract_subtitle;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::ChkMix => {
                self.store.data.whole_mix = !self.store.data.whole_mix;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::ChkBrowser => {
                self.store.data.show_browser = !self.store.data.show_browser;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::ModeXhsMedia => {
                self.store.data.xiaohongshu_mode = XiaohongshuMode::Media;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::ModeXhsText => {
                self.store.data.xiaohongshu_mode = XiaohongshuMode::TextOnly;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::ModeXhsBoth => {
                self.store.data.xiaohongshu_mode = XiaohongshuMode::Both;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::BtnLocalSub => {
                let files = pick_media_files(self.hwnd, &self.store.data.save_dir);
                if !files.is_empty() {
                    self.input_tracker.on_external_run_started();
                    self.start_batch(files);
                }
            }
            HitId::FmtWechatHtml => {
                self.store.data.wechat_format = WechatFormat::Html;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::FmtWechatPdf => {
                self.store.data.wechat_format = WechatFormat::Pdf;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::FmtWechatBoth => {
                self.store.data.wechat_format = WechatFormat::Both;
                let _ = self.store.save();
                self.redraw();
            }
            HitId::BtnClear => {
                self.set_input_text_undoable("", false);
                self.input_tracker.on_cleared();
                self.clear_paste_flash();
                self.clear_paste_receipt();
                self.notice.clear();
                self.notice_is_err = false;
                self.repaint_edit();
                unsafe { SetFocus(self.edit_input); }
                self.layout();
            }
            HitId::BtnPaste => {
                self.paste_from_clipboard(PasteSource::Button);
            }
            HitId::BtnDir => {
                if let Some(dir) = pick_folder(self.hwnd) {
                    self.store.data.save_dir = dir;
                    let _ = self.store.save();
                    self.redraw();
                }
            }
            HitId::BtnOpen => {
                let dir = &self.store.data.save_dir;
                let _ = std::fs::create_dir_all(dir);
                let (op, path) = (wide("open"), wide(dir));
                unsafe { ShellExecuteW(self.hwnd, op.as_ptr(), path.as_ptr(), ptr::null(), ptr::null(), 1); }
            }
            HitId::BtnAction => self.toggle_download(),
            HitId::TogglePanel => {
                self.store.data.panel_expanded = !self.store.data.panel_expanded;
                let _ = self.store.save();
                self.apply_panel_height();
                self.redraw();
            }
        }
    }

    pub fn redraw(&self) {
        unsafe { InvalidateRect(self.hwnd, ptr::null(), 0); }
    }
}
