use daoluda::board::{Status, TaskBoard};
use daoluda::input::{PasteFlash, PasteReceipt};
use daoluda::site::DetectedPlatforms;
use daoluda::wechat::WechatFormat;
use daoluda::xiaohongshu::XiaohongshuMode;

use super::canvas::{argb, Canvas, RectF};
pub use super::layout::{ContextKind, ContextRow, HitId, UiLayout, COLLAPSED_CLIENT_H, EXPANDED_CLIENT_H};
use super::win32::{GetClientRect, Hdc, Hwnd, Rect};

const BG_APP: u32 = argb(255, 244, 246, 249);
const SURFACE: u32 = argb(255, 255, 255, 255);
const SURFACE_HOV: u32 = argb(255, 248, 250, 252);
const SURFACE_PRS: u32 = argb(255, 241, 245, 249);
const BORDER: u32 = argb(255, 226, 232, 240);
const BORDER_STRONG: u32 = argb(255, 203, 213, 225);
const INK: u32 = argb(255, 15, 23, 42);
const MUTED: u32 = argb(255, 100, 116, 139);
const DISABLED: u32 = argb(255, 148, 163, 184);
const CRIMSON: u32 = argb(255, 225, 29, 72);
const CRIMSON_HOV: u32 = argb(255, 244, 63, 94);
const CRIMSON_PRS: u32 = argb(255, 190, 18, 60);
const CRIMSON_BG: u32 = argb(255, 255, 241, 244);
const CRIMSON_BG_HOV: u32 = argb(255, 255, 228, 234);
const CRIMSON_BORDER: u32 = argb(255, 253, 164, 175);
const DARK_BTN: u32 = argb(255, 30, 41, 59);
const DARK_BTN_HOV: u32 = argb(255, 51, 65, 85);
const BLUE: u32 = argb(255, 37, 99, 235);
const BLUE_BG: u32 = argb(255, 239, 246, 255);
const GREEN: u32 = argb(255, 5, 122, 85);
const GREEN_BG: u32 = argb(255, 236, 253, 245);
const GREEN_BORDER: u32 = argb(255, 167, 243, 208);
const PURPLE: u32 = argb(255, 124, 58, 237);
const PURPLE_BG: u32 = argb(255, 245, 243, 255);
const WHITE: u32 = argb(255, 255, 255, 255);

pub struct PaintState<'a> {
    pub hwnd: Hwnd,
    pub dpi: i32,
    pub save_dir: &'a str,
    pub extract_subtitle: bool,
    pub bgm_only: bool,
    pub whole_mix: bool,
    pub show_browser: bool,
    pub wechat_format: WechatFormat,
    pub xiaohongshu_mode: XiaohongshuMode,
    pub detected: DetectedPlatforms,
    pub panel_expanded: bool,
    pub busy: bool,
    pub cancelling: bool,
    pub has_input: bool,
    pub edit_focused: bool,
    pub previous_run_input: bool,
    pub paste_flash: Option<PasteFlash>,
    pub paste_receipt: Option<PasteReceipt>,
    pub hovered: Option<HitId>,
    pub pressed: Option<HitId>,
    pub notice: &'a str,
    pub notice_is_err: bool,
    pub scroll_y: i32,
    pub board: Option<&'a TaskBoard>,
}

impl PaintState<'_> {
    fn sc(&self, px: f32) -> f32 {
        px * (self.dpi as f32) / 96.0
    }

    pub fn render(&self, hdc: Hdc) {
        let mut rc = Rect::default();
        unsafe { GetClientRect(self.hwnd, &mut rc); }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let layout = UiLayout::compute(
            w,
            h,
            self.dpi,
            self.panel_expanded,
            self.busy,
            self.has_input,
            self.detected,
        );
        let cv = Canvas::new(hdc, w, h);
        cv.clear(BG_APP);

        for row in &layout.context_rows {
            self.draw_context_row(&cv, &layout, *row);
        }
        self.draw_btn(&cv, &layout, HitId::BtnLocalSub, "提取本地字幕", BtnKind::Secondary);

        let card = layout.card_rect;
        cv.fill_round(card, self.sc(12.0), SURFACE);
        cv.stroke_round(card, self.sc(12.0), BORDER, 1.0);
        let title_y = layout.rect_of(HitId::BtnPaste).y;
        cv.draw_text(
            "链接或本地文件",
            RectF::new(layout.edit_well.x, title_y, self.sc(120.0), self.sc(28.0)),
            self.sc(13.5),
            true,
            INK,
            0,
        );

        self.draw_btn(&cv, &layout, HitId::BtnClear, "清空", BtnKind::Secondary);
        let (paste_label, paste_kind) = match self.paste_receipt {
            Some(r @ (PasteReceipt::Replaced | PasteReceipt::Pasted | PasteReceipt::Appended)) => {
                (r.label(), BtnKind::Confirmed)
            }
            Some(PasteReceipt::Duplicate) => (PasteReceipt::Duplicate.label(), BtnKind::Tinted),
            None => ("粘贴链接", BtnKind::Tinted),
        };
        self.draw_btn(&cv, &layout, HitId::BtnPaste, paste_label, paste_kind);

        let well = layout.edit_well;
        let well_bg = if self.previous_run_input { SURFACE_HOV } else { SURFACE };
        cv.fill_round(well, self.sc(8.0), well_bg);
        let (well_bd, well_bw) = match self.paste_flash {
            Some(PasteFlash::New) => (GREEN, 1.6),
            Some(PasteFlash::Duplicate) => (CRIMSON, 1.6),
            None if self.edit_focused && !self.previous_run_input => (CRIMSON, 1.4),
            None if self.edit_focused => (BORDER_STRONG, 1.2),
            None if self.previous_run_input => (BORDER, 1.0),
            None => (BORDER_STRONG, 1.0),
        };
        cv.stroke_round(well, self.sc(8.0), well_bd, well_bw);

        let dir_r = layout.rect_of(HitId::BtnDir);
        let save_rect = RectF::new(well.x, dir_r.y, (dir_r.x - well.x - self.sc(10.0)).max(self.sc(60.0)), dir_r.h);
        cv.draw_text(&format!("保存到 · {}", self.save_dir), save_rect, self.sc(12.2), false, MUTED, 0);

        self.draw_btn(&cv, &layout, HitId::BtnDir, "更改位置", BtnKind::Secondary);
        self.draw_btn(&cv, &layout, HitId::BtnOpen, "打开目录", BtnKind::Secondary);

        let (act_label, act_kind) = if self.busy && self.cancelling {
            ("正在取消", BtnKind::Dark)
        } else if self.busy {
            ("取消下载", BtnKind::Dark)
        } else if self.previous_run_input {
            let label = if self.detected.only_local_media() { "重新提取" } else { "重新下载" };
            (label, BtnKind::Dark)
        } else if self.detected.only_local_media() {
            ("提取字幕", BtnKind::Primary)
        } else {
            ("开始下载", BtnKind::Primary)
        };
        self.draw_btn(&cv, &layout, HitId::BtnAction, act_label, act_kind);

        self.draw_drawer_bar(&cv, &layout);
        if let Some(panel) = layout.list_panel {
            self.draw_task_panel(&cv, panel);
        }
        cv.flush();
    }

    fn draw_platform_badge(&self, cv: &Canvas, x: f32, row_y: f32, row_h: f32, w: f32, label: &str, fg: u32, bg: u32) {
        let h = self.sc(24.0);
        let r = RectF::new(x, row_y + (row_h - h) * 0.5, w, h);
        cv.fill_round(r, self.sc(6.0), bg);
        cv.draw_text(label, r, self.sc(11.3), true, if self.busy { DISABLED } else { fg }, 1);
    }

    fn draw_context_row(&self, cv: &Canvas, layout: &UiLayout, row: ContextRow) {
        let r = row.rect;
        match row.kind {
            ContextKind::Empty => {
                cv.draw_text(
                    "支持抖音 · 小红书 · 公众号 · X，粘贴后显示对应选项",
                    r,
                    self.sc(11.8),
                    false,
                    MUTED,
                    0,
                );
            }
            ContextKind::Douyin => {
                self.draw_platform_badge(cv, r.x, r.y, r.h, self.sc(40.0), "抖音", CRIMSON_PRS, CRIMSON_BG);
                if let Some(grp) = layout.douyin_mode_group {
                    self.draw_segmented(
                        cv,
                        layout,
                        grp,
                        &[
                            (HitId::ModeDouyinVideo, "视频", !self.bgm_only),
                            (HitId::ModeDouyinBgm, "仅 BGM", self.bgm_only),
                        ],
                    );
                }
                self.draw_toggle_chip(cv, layout, HitId::ChkMix, "整个合集", self.whole_mix);
                self.draw_toggle_chip(cv, layout, HitId::ChkSub, "提取字幕", self.extract_subtitle);
                self.draw_toggle_chip(cv, layout, HitId::ChkBrowser, "显示浏览器", self.show_browser);
            }
            ContextKind::Wechat => {
                self.draw_platform_badge(cv, r.x, r.y, r.h, self.sc(50.0), "公众号", GREEN, GREEN_BG);
                if let Some(grp) = layout.wechat_fmt_group {
                    self.draw_segmented(
                        cv,
                        layout,
                        grp,
                        &[
                            (HitId::FmtWechatHtml, "HTML", self.wechat_format == WechatFormat::Html),
                            (HitId::FmtWechatPdf, "PDF", self.wechat_format == WechatFormat::Pdf),
                            (HitId::FmtWechatBoth, "HTML+PDF", self.wechat_format == WechatFormat::Both),
                        ],
                    );
                }
            }
            ContextKind::Xiaohongshu { show_sub } => {
                self.draw_platform_badge(cv, r.x, r.y, r.h, self.sc(50.0), "小红书", CRIMSON_PRS, CRIMSON_BG);
                if let Some(grp) = layout.xhs_mode_group {
                    self.draw_segmented(
                        cv,
                        layout,
                        grp,
                        &[
                            (HitId::ModeXhsMedia, "媒体", self.xiaohongshu_mode == XiaohongshuMode::Media),
                            (HitId::ModeXhsText, "仅正文", self.xiaohongshu_mode == XiaohongshuMode::TextOnly),
                            (HitId::ModeXhsBoth, "媒体+正文", self.xiaohongshu_mode == XiaohongshuMode::Both),
                        ],
                    );
                }
                if show_sub {
                    self.draw_toggle_chip(cv, layout, HitId::ChkSub, "提取字幕", self.extract_subtitle);
                }
            }
            ContextKind::Twitter => {
                self.draw_platform_badge(cv, r.x, r.y, r.h, self.sc(62.0), "X / 推特", BLUE, BLUE_BG);
                self.draw_toggle_chip(cv, layout, HitId::ChkSub, "提取字幕", self.extract_subtitle);
            }
            ContextKind::LocalMedia => {
                let w = self.sc(74.0);
                self.draw_platform_badge(cv, r.x, r.y, r.h, w, "本地音视频", PURPLE, PURPLE_BG);
                let tx = r.x + w + self.sc(10.0);
                cv.draw_text(
                    "用必剪识别语音并导出 .srt / .txt",
                    RectF::new(tx, r.y, (r.x + r.w - tx).max(self.sc(40.0)), r.h),
                    self.sc(11.6),
                    false,
                    MUTED,
                    0,
                );
            }
        }
    }

    fn draw_segmented(&self, cv: &Canvas, layout: &UiLayout, grp: RectF, items: &[(HitId, &str, bool)]) {
        cv.fill_round(grp, self.sc(8.0), SURFACE);
        cv.stroke_round(grp, self.sc(8.0), BORDER, 1.0);
        let seg_rad = self.sc(6.0);
        for &(id, label, active) in items {
            let r = layout.rect_of(id);
            let hov = self.hovered == Some(id) && !self.busy;
            if active {
                let bg = if hov { CRIMSON_BG_HOV } else { CRIMSON_BG };
                cv.fill_round(r, seg_rad, bg);
                cv.stroke_round(r, seg_rad, CRIMSON_BORDER, 1.0);
            } else if hov {
                cv.fill_round(r, seg_rad, SURFACE_HOV);
            }
            let txt_col = if self.busy {
                DISABLED
            } else if active {
                CRIMSON_PRS
            } else if hov {
                INK
            } else {
                MUTED
            };
            cv.draw_text(label, r, self.sc(11.4), active, txt_col, 1);
        }
    }

    fn draw_toggle_chip(&self, cv: &Canvas, layout: &UiLayout, id: HitId, label: &str, checked: bool) {
        let r = layout.rect_of(id);
        let rad = self.sc(8.0);
        let hov = self.hovered == Some(id) && !self.busy;
        let (bg, bd, txt) = if checked {
            (if hov { CRIMSON_BG_HOV } else { CRIMSON_BG }, CRIMSON_BORDER, CRIMSON_PRS)
        } else {
            (if hov { SURFACE_HOV } else { SURFACE }, if hov { BORDER_STRONG } else { BORDER }, INK)
        };
        cv.fill_round(r, rad, bg);
        cv.stroke_round(r, rad, bd, 1.0);
        let dot_sz = self.sc(6.5);
        let dot_x = r.x + self.sc(9.0);
        let dot_y = r.y + (r.h - dot_sz) * 0.5;
        cv.fill_ellipse(dot_x, dot_y, dot_sz, dot_sz, if checked { CRIMSON } else { BORDER_STRONG });
        let tr = RectF::new(dot_x + dot_sz + self.sc(5.0), r.y, r.w - dot_sz - self.sc(16.0), r.h);
        cv.draw_text(label, tr, self.sc(11.5), checked, if self.busy { DISABLED } else { txt }, 0);
    }

    fn draw_btn(&self, cv: &Canvas, layout: &UiLayout, id: HitId, label: &str, kind: BtnKind) {
        let Some(hit) = layout.hits.iter().find(|h| h.id == id) else { return };
        let r = hit.rect;
        let rad = self.sc(8.0);
        let hov = self.hovered == Some(id) && !hit.disabled;
        let prs = self.pressed == Some(id) && !hit.disabled;
        match kind {
            BtnKind::Primary => {
                let bg = if prs { CRIMSON_PRS } else if hov { CRIMSON_HOV } else { CRIMSON };
                cv.fill_round(r, rad, bg);
                cv.draw_text(label, r, self.sc(13.0), true, WHITE, 1);
            }
            BtnKind::Dark => {
                let bg = if hov { DARK_BTN_HOV } else { DARK_BTN };
                cv.fill_round(r, rad, bg);
                cv.draw_text(label, r, self.sc(13.0), true, WHITE, 1);
            }
            BtnKind::Tinted => {
                let bg = if hit.disabled { SURFACE_HOV } else if prs || hov { CRIMSON_BG_HOV } else { CRIMSON_BG };
                let bd = if hit.disabled { BORDER } else { CRIMSON_BORDER };
                cv.fill_round(r, rad, bg);
                cv.stroke_round(r, rad, bd, 1.0);
                cv.draw_text(label, r, self.sc(12.2), true, if hit.disabled { DISABLED } else { CRIMSON_PRS }, 1);
            }
            BtnKind::Confirmed => {
                let bg = if hit.disabled { SURFACE_HOV } else { GREEN_BG };
                let bd = if hit.disabled { BORDER } else { GREEN_BORDER };
                cv.fill_round(r, rad, bg);
                cv.stroke_round(r, rad, bd, 1.0);
                cv.draw_text(label, r, self.sc(12.2), true, if hit.disabled { DISABLED } else { GREEN }, 1);
            }
            BtnKind::Secondary => {
                let bg = if hit.disabled { SURFACE_HOV } else if prs { SURFACE_PRS } else if hov { SURFACE_HOV } else { SURFACE };
                let bd = if hov { BORDER_STRONG } else { BORDER };
                cv.fill_round(r, rad, bg);
                cv.stroke_round(r, rad, bd, 1.0);
                cv.draw_text(label, r, self.sc(12.2), false, if hit.disabled { DISABLED } else { INK }, 1);
            }
        }
    }

    fn draw_drawer_bar(&self, cv: &Canvas, layout: &UiLayout) {
        let r = layout.drawer_bar;
        let rad = self.sc(12.0);
        let hov = self.hovered == Some(HitId::TogglePanel);
        cv.fill_round(r, rad, if hov { SURFACE_HOV } else { SURFACE });
        cv.stroke_round(r, rad, if hov { BORDER_STRONG } else { BORDER }, 1.0);

        let pad = self.sc(16.0);
        let title = if self.panel_expanded { "▾ 下载过程" } else { "▸ 下载过程" };
        cv.draw_text(title, RectF::new(r.x + pad, r.y, self.sc(92.0), r.h), self.sc(13.0), true, INK, 0);

        let summary_text = if !self.notice.is_empty() {
            self.notice
        } else if self.board.as_ref().is_some_and(|b| !b.rows.is_empty()) {
            "任务已完成"
        } else {
            "暂无任务"
        };
        let sum_col = if self.notice_is_err { CRIMSON_PRS } else { MUTED };
        let badge_w = self.sc(58.0);
        let sum_x = r.x + pad + self.sc(92.0);
        cv.draw_text(summary_text, RectF::new(sum_x, r.y, (r.x + r.w - pad - badge_w - sum_x - self.sc(8.0)).max(self.sc(40.0)), r.h), self.sc(12.2), false, sum_col, 0);

        let pill = RectF::new(r.x + r.w - pad - badge_w, r.y + (r.h - self.sc(24.0)) * 0.5, badge_w, self.sc(24.0));
        cv.fill_round(pill, self.sc(6.0), if hov { SURFACE_PRS } else { BG_APP });
        cv.draw_text(if self.panel_expanded { "收起" } else { "展开" }, pill, self.sc(11.6), true, MUTED, 1);

        if !self.panel_expanded {
            if let Some(pct) = self.active_pct() {
                let track = RectF::new(r.x + self.sc(14.0), r.y + r.h - self.sc(4.0), r.w - self.sc(28.0), self.sc(3.0));
                cv.fill_round(track, self.sc(1.5), BORDER);
                let fw = (track.w * f32::from(pct) / 100.0).max(self.sc(6.0));
                cv.fill_round(RectF::new(track.x, track.y, fw, track.h), self.sc(1.5), CRIMSON);
            }
        }
    }

    fn active_pct(&self) -> Option<u8> {
        let board = self.board?;
        let row = board.rows.get(board.current?)?;
        (row.status == Status::Downloading).then_some(row.pct?)
    }

    fn draw_task_panel(&self, cv: &Canvas, panel: RectF) {
        cv.fill_round(panel, self.sc(12.0), SURFACE);
        cv.stroke_round(panel, self.sc(12.0), BORDER, 1.0);
        let has_rows = self.board.as_ref().is_some_and(|b| !b.rows.is_empty());
        if !has_rows {
            let cy = panel.y + panel.h * 0.5;
            cv.draw_text("暂无下载任务", RectF::new(panel.x, cy - self.sc(22.0), panel.w, self.sc(24.0)), self.sc(13.5), true, INK, 1);
            cv.draw_text("粘贴公众号文章、抖音、小红书或 X 链接，点击「开始下载」", RectF::new(panel.x, cy + self.sc(4.0), panel.w, self.sc(22.0)), self.sc(12.2), false, MUTED, 1);
            return;
        }
        let Some(board) = self.board else { return };
        let pad = self.sc(16.0);
        let clip = RectF::new(panel.x + 2.0, panel.y + self.sc(8.0), panel.w - 4.0, (panel.h - self.sc(16.0)).max(1.0));
        cv.set_clip(clip);

        let row_h = self.sc(68.0);
        let mut y = panel.y + self.sc(14.0) - self.scroll_y as f32;
        for (idx, row) in board.rows.iter().enumerate() {
            if y + row_h > clip.y && y < clip.y + clip.h {
                if idx > 0 {
                    cv.draw_line(panel.x + pad, y - self.sc(5.0), panel.x + panel.w - pad, y - self.sc(5.0), BORDER, 1.0);
                }
                let (st_col, st_bg) = match row.status {
                    Status::Resolving => (BLUE, BLUE_BG),
                    Status::Downloading => (CRIMSON_PRS, CRIMSON_BG),
                    Status::Transcribing => (PURPLE, PURPLE_BG),
                    Status::Done => (GREEN, GREEN_BG),
                    Status::Failed => (CRIMSON_PRS, CRIMSON_BG),
                    _ => (MUTED, BG_APP),
                };
                let st_text = match (row.status, row.pct) {
                    (Status::Downloading, Some(p)) => format!("{} {p}%", row.status.label()),
                    _ => row.status.label().to_owned(),
                };
                let rx = panel.x + pad;
                let rw = panel.w - pad * 2.0;
                let pill_w = self.sc(86.0);
                let pill_r = RectF::new(rx + rw - pill_w, y + self.sc(1.0), pill_w, self.sc(22.0));
                cv.fill_round(pill_r, self.sc(6.0), st_bg);
                cv.draw_text(&st_text, pill_r, self.sc(11.5), true, st_col, 1);

                cv.draw_text(&row.label(), RectF::new(rx, y, (rw - pill_w - self.sc(10.0)).max(self.sc(60.0)), self.sc(24.0)), self.sc(13.2), true, INK, 0);
                let det_col = if row.status == Status::Failed { CRIMSON_PRS } else { MUTED };
                cv.draw_text(&row.detail, RectF::new(rx, y + self.sc(25.0), rw, self.sc(20.0)), self.sc(12.0), false, det_col, 0);

                if let Some(pct) = row.pct.filter(|_| row.status == Status::Downloading) {
                    let tr = RectF::new(rx, y + self.sc(50.0), rw, self.sc(5.0));
                    cv.fill_round(tr, self.sc(2.5), BORDER);
                    let fw = (tr.w * f32::from(pct) / 100.0).max(self.sc(6.0));
                    cv.fill_round(RectF::new(tr.x, tr.y, fw, tr.h), self.sc(2.5), CRIMSON);
                }
            }
            y += row_h;
        }
        cv.reset_clip();
    }
}

#[derive(Clone, Copy)]
enum BtnKind {
    Primary,
    Dark,
    Tinted,
    Confirmed,
    Secondary,
}
