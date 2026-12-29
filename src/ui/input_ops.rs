use std::ptr;

use daoluda::input::{PasteAction, PasteFlash, PasteReceipt, PasteSource};

use super::app::{AppState, TIMER_PASTE_FLASH, TIMER_PASTE_RECEIPT};
use super::win32::*;

impl AppState {
    pub fn set_input_text(&mut self, text: &str) {
        self.setting_input = true;
        let w = wide(text);
        unsafe { SetWindowTextW(self.edit_input, w.as_ptr()); }
        self.setting_input = false;
    }

    pub fn set_input_text_undoable(&mut self, text: &str, scroll_end: bool) {
        self.setting_input = true;
        let w = wide(text);
        unsafe {
            SendMessageW(self.edit_input, EM_SETSEL, 0, -1);
            SendMessageW(self.edit_input, EM_REPLACESEL, 1, w.as_ptr() as isize);
            if scroll_end {
                let len = GetWindowTextLengthW(self.edit_input).max(0) as usize;
                SendMessageW(self.edit_input, EM_SETSEL, len, len as isize);
            } else {
                SendMessageW(self.edit_input, EM_SETSEL, 0, 0);
            }
            SendMessageW(self.edit_input, EM_SCROLLCARET, 0, 0);
        }
        self.setting_input = false;
    }

    pub fn input_is_previous_run(&self) -> bool {
        self.input_tracker.is_previous_run()
    }

    pub fn apply_startup_clipboard(&mut self, text: &str) {
        self.set_input_text(text);
        self.input_tracker.on_startup_autofill();
        self.notice = "已读取剪贴板中的链接".to_owned();
        self.notice_is_err = false;
        unsafe { SendMessageW(self.edit_input, EM_SETSEL, 0, -1); }
    }

    pub fn clear_paste_flash(&mut self) {
        unsafe { KillTimer(self.hwnd, TIMER_PASTE_FLASH); }
        if self.paste_flash.take().is_some() {
            self.redraw();
        }
    }

    pub fn clear_paste_receipt(&mut self) {
        unsafe { KillTimer(self.hwnd, TIMER_PASTE_RECEIPT); }
        if self.paste_receipt.take().is_some() {
            self.redraw();
        }
    }

    pub(super) fn trigger_paste_feedback(&mut self, flash: Option<PasteFlash>, receipt: Option<PasteReceipt>) {
        self.paste_flash = flash;
        self.paste_receipt = receipt;
        unsafe {
            if flash.is_some() {
                SetTimer(self.hwnd, TIMER_PASTE_FLASH, 150, ptr::null_mut());
            } else {
                KillTimer(self.hwnd, TIMER_PASTE_FLASH);
            }
            if receipt.is_some() {
                SetTimer(self.hwnd, TIMER_PASTE_RECEIPT, 1100, ptr::null_mut());
            } else {
                KillTimer(self.hwnd, TIMER_PASTE_RECEIPT);
            }
        }
    }

    pub(super) fn repaint_edit(&self) {
        unsafe { InvalidateRect(self.edit_input, ptr::null(), 1); }
    }

    pub fn on_user_edit(&mut self) {
        let was_prev = self.input_tracker.is_previous_run();
        let cur = self.get_input_text();
        if cur.trim().is_empty() {
            self.input_tracker.on_cleared();
        } else {
            self.input_tracker.on_manual_edit();
        }
        if self.notice_is_err {
            self.notice.clear();
            self.notice_is_err = false;
        }
        self.clear_paste_flash();
        self.clear_paste_receipt();
        if was_prev {
            self.repaint_edit();
        }
    }

    pub fn paste_from_edit(&mut self) {
        if self.busy {
            return;
        }
        let mut sel_start: u32 = 0;
        let mut sel_end: u32 = 0;
        let total_u16 = unsafe {
            SendMessageW(
                self.edit_input,
                EM_GETSEL,
                (&mut sel_start as *mut u32) as usize,
                (&mut sel_end as *mut u32) as isize,
            );
            GetWindowTextLengthW(self.edit_input).max(0) as u32
        };
        let source = if total_u16 == 0 || (sel_start == 0 && sel_end >= total_u16) {
            PasteSource::EditReplaceAll
        } else if sel_end > sel_start {
            PasteSource::EditPartialSelection
        } else {
            PasteSource::EditCursor { at_end: sel_end >= total_u16 }
        };
        self.paste_from_clipboard(source);
    }

    pub fn paste_from_clipboard(&mut self, source: PasteSource) {
        if self.busy {
            return;
        }
        let was_prev = self.input_tracker.is_previous_run();
        let clip = read_clipboard(self.hwnd);
        let cur = self.get_input_text();
        let outcome = self.input_tracker.apply_paste(&cur, &clip, source);
        match outcome.action {
            PasteAction::SetText { text, scroll_end } => {
                self.set_input_text_undoable(&text, scroll_end);
            }
            PasteAction::InsertAtSelection { text } => {
                self.setting_input = true;
                let w = wide(&text);
                unsafe { SendMessageW(self.edit_input, EM_REPLACESEL, 1, w.as_ptr() as isize); }
                self.setting_input = false;
            }
            PasteAction::KeepUnchanged => {}
        }
        self.notice = outcome.notice;
        self.notice_is_err = outcome.notice_is_err;
        self.trigger_paste_feedback(outcome.flash, outcome.receipt);
        if was_prev != self.input_tracker.is_previous_run() {
            self.repaint_edit();
        }
        unsafe { SetFocus(self.edit_input); }
        self.layout();
    }

    pub fn on_drop_files(&mut self, files: Vec<String>) {
        if self.busy || files.is_empty() {
            return;
        }
        let cur = self.get_input_text();
        let (next, replaced) = self.input_tracker.on_drop_files(&cur, &files);
        self.set_input_text_undoable(&next, !replaced);
        self.notice = if replaced {
            format!("已替换为 {} 个本地文件", files.len())
        } else {
            format!("已添加 {} 个本地文件", files.len())
        };
        self.notice_is_err = false;
        let receipt = if replaced { PasteReceipt::Replaced } else { PasteReceipt::Appended };
        self.trigger_paste_feedback(Some(PasteFlash::New), Some(receipt));
        self.repaint_edit();
        unsafe { SetFocus(self.edit_input); }
        self.layout();
    }
}
