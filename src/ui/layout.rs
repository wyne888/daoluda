use daoluda::site::DetectedPlatforms;

use super::canvas::RectF;
use super::win32::Rect;

pub const COLLAPSED_CLIENT_H: i32 = 306;
pub const EXPANDED_CLIENT_H: i32 = 566;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitId {
    ModeDouyinVideo,
    ModeDouyinBgm,
    ModeXhsMedia,
    ModeXhsText,
    ModeXhsBoth,
    ChkSub,
    ChkMix,
    ChkBrowser,
    FmtWechatHtml,
    FmtWechatPdf,
    FmtWechatBoth,
    BtnLocalSub,
    BtnClear,
    BtnPaste,
    BtnDir,
    BtnOpen,
    BtnAction,
    TogglePanel,
}

#[derive(Clone, Copy)]
pub struct HitRegion {
    pub id: HitId,
    pub rect: RectF,
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextKind {
    Empty,
    Douyin,
    Wechat,
    Xiaohongshu { show_sub: bool },
    Twitter,
    LocalMedia,
}

#[derive(Clone, Copy)]
pub struct ContextRow {
    pub kind: ContextKind,
    pub rect: RectF,
}

pub struct UiLayout {
    pub edit_well: RectF,
    pub edit_rect: Rect,
    pub card_rect: RectF,
    pub context_rows: Vec<ContextRow>,
    pub douyin_mode_group: Option<RectF>,
    pub xhs_mode_group: Option<RectF>,
    pub wechat_fmt_group: Option<RectF>,
    pub drawer_bar: RectF,
    pub list_panel: Option<RectF>,
    pub hits: Vec<HitRegion>,
}

fn build_context_kinds(detected: DetectedPlatforms) -> Vec<ContextKind> {
    let mut kinds = Vec::with_capacity(3);
    if detected.douyin {
        kinds.push(ContextKind::Douyin);
    }
    if detected.xiaohongshu {
        kinds.push(ContextKind::Xiaohongshu { show_sub: !detected.douyin });
    }
    if detected.wechat {
        kinds.push(ContextKind::Wechat);
    }
    if detected.twitter && !detected.douyin && !detected.xiaohongshu {
        kinds.push(ContextKind::Twitter);
    }
    if detected.only_local_media() {
        kinds.push(ContextKind::LocalMedia);
    }
    if kinds.is_empty() {
        kinds.push(ContextKind::Empty);
    }
    kinds
}

impl UiLayout {
    pub fn compute(
        w: i32,
        h: i32,
        dpi: i32,
        expanded: bool,
        busy: bool,
        has_input: bool,
        detected: DetectedPlatforms,
    ) -> Self {
        let sc = |px: f32| px * (dpi as f32) / 96.0;
        let m = sc(20.0);
        let fw = w as f32;
        let fh = h as f32;
        let gap = sc(7.0);
        let pill_h = sc(28.0);

        let kinds = build_context_kinds(detected);
        let top_rows = kinds.len().min(2);
        let multi_top = top_rows > 1;

        let card_w = (fw - m * 2.0).max(sc(280.0));
        let top_y = sc(12.0);
        let top_step = sc(33.0);
        let w_local = sc(102.0);
        let r_local = RectF::new(m + card_w - w_local, top_y, w_local, pill_h);

        let card_y = if multi_top { sc(82.0) } else { sc(50.0) };
        let card_h = if multi_top { sc(152.0) } else { sc(184.0) };
        let card = RectF::new(m, card_y, card_w, card_h);
        let pad = sc(16.0);
        let inner_x = card.x + pad;
        let inner_r = card.x + card.w - pad;

        let tool_y = card.y + if multi_top { sc(10.0) } else { sc(13.0) };
        let r_paste = RectF::new(inner_r - sc(84.0), tool_y, sc(84.0), pill_h);
        let r_clear = RectF::new(r_paste.x - gap - sc(54.0), tool_y, sc(54.0), pill_h);

        let well_y = card.y + if multi_top { sc(44.0) } else { sc(49.0) };
        let well_h = if multi_top { sc(54.0) } else { sc(78.0) };
        let well = RectF::new(inner_x, well_y, (inner_r - inner_x).max(sc(100.0)), well_h);
        let inset = sc(7.0).round() as i32;
        let edit_rect = Rect {
            left: well.x.round() as i32 + inset,
            top: well.y.round() as i32 + inset,
            right: (well.x + well.w).round() as i32 - inset,
            bottom: (well.y + well.h).round() as i32 - inset,
        };

        let bar_y = card.y + if multi_top { sc(108.0) } else { sc(138.0) };
        let act_h = sc(34.0);
        let r_action = RectF::new(inner_r - sc(104.0), bar_y, sc(104.0), act_h);
        let r_open = RectF::new(r_action.x - gap - sc(76.0), bar_y + sc(3.0), sc(76.0), pill_h);
        let r_dir = RectF::new(r_open.x - gap - sc(76.0), bar_y + sc(3.0), sc(76.0), pill_h);

        let drawer = RectF::new(m, card.y + card.h + sc(12.0), card.w, sc(44.0));
        let list_top = drawer.y + drawer.h + sc(10.0);
        let list_panel = if expanded && fh - m - list_top >= sc(60.0) {
            Some(RectF::new(m, list_top, card.w, fh - m - list_top))
        } else {
            None
        };

        let mut hits = vec![
            HitRegion { id: HitId::BtnLocalSub, rect: r_local, disabled: busy },
            HitRegion { id: HitId::BtnClear, rect: r_clear, disabled: busy || !has_input },
            HitRegion { id: HitId::BtnPaste, rect: r_paste, disabled: busy },
            HitRegion { id: HitId::BtnDir, rect: r_dir, disabled: busy },
            HitRegion { id: HitId::BtnOpen, rect: r_open, disabled: false },
            HitRegion { id: HitId::BtnAction, rect: r_action, disabled: false },
            HitRegion { id: HitId::TogglePanel, rect: drawer, disabled: false },
        ];

        let mut context_rows = Vec::with_capacity(top_rows);
        let mut douyin_mode_group = None;
        let mut xhs_mode_group = None;
        let mut wechat_fmt_group = None;
        let seg_pad = sc(2.0);

        for (i, kind) in kinds.into_iter().take(2).enumerate() {
            let row_w = if i == 0 {
                (r_local.x - m - sc(8.0)).max(sc(120.0))
            } else {
                card_w
            };
            let row_rect = RectF::new(m, top_y + i as f32 * top_step, row_w, pill_h);
            context_rows.push(ContextRow { kind, rect: row_rect });
            match kind {
                ContextKind::Douyin => {
                    let badge_w = sc(40.0);
                    let gx = row_rect.x + badge_w + sc(8.0);
                    let w_vid = sc(44.0);
                    let w_bgm = sc(58.0);
                    let grp = RectF::new(gx, row_rect.y, w_vid + w_bgm + seg_pad * 2.0, pill_h);
                    douyin_mode_group = Some(grp);
                    let sy = grp.y + seg_pad;
                    let sh = grp.h - seg_pad * 2.0;
                    hits.push(HitRegion {
                        id: HitId::ModeDouyinVideo,
                        rect: RectF::new(grp.x + seg_pad, sy, w_vid, sh),
                        disabled: busy,
                    });
                    hits.push(HitRegion {
                        id: HitId::ModeDouyinBgm,
                        rect: RectF::new(grp.x + seg_pad + w_vid, sy, w_bgm, sh),
                        disabled: busy,
                    });

                    let mut cx = grp.x + grp.w + sc(6.0);
                    let w_mix = sc(76.0);
                    let w_sub = sc(76.0);
                    let w_brw = sc(88.0);
                    hits.push(HitRegion {
                        id: HitId::ChkMix,
                        rect: RectF::new(cx, row_rect.y, w_mix, pill_h),
                        disabled: busy,
                    });
                    cx += w_mix + sc(6.0);
                    hits.push(HitRegion {
                        id: HitId::ChkSub,
                        rect: RectF::new(cx, row_rect.y, w_sub, pill_h),
                        disabled: busy,
                    });
                    cx += w_sub + sc(6.0);
                    hits.push(HitRegion {
                        id: HitId::ChkBrowser,
                        rect: RectF::new(cx, row_rect.y, w_brw, pill_h),
                        disabled: busy,
                    });
                }
                ContextKind::Wechat => {
                    let badge_w = sc(50.0);
                    let gx = row_rect.x + badge_w + sc(8.0);
                    let w_html = sc(48.0);
                    let w_pdf = sc(42.0);
                    let w_both = sc(74.0);
                    let grp = RectF::new(gx, row_rect.y, w_html + w_pdf + w_both + seg_pad * 2.0, pill_h);
                    wechat_fmt_group = Some(grp);
                    let sy = grp.y + seg_pad;
                    let sh = grp.h - seg_pad * 2.0;
                    let x0 = grp.x + seg_pad;
                    let x1 = x0 + w_html;
                    let x2 = x1 + w_pdf;
                    hits.push(HitRegion {
                        id: HitId::FmtWechatHtml,
                        rect: RectF::new(x0, sy, w_html, sh),
                        disabled: busy,
                    });
                    hits.push(HitRegion {
                        id: HitId::FmtWechatPdf,
                        rect: RectF::new(x1, sy, w_pdf, sh),
                        disabled: busy,
                    });
                    hits.push(HitRegion {
                        id: HitId::FmtWechatBoth,
                        rect: RectF::new(x2, sy, w_both, sh),
                        disabled: busy,
                    });
                }
                ContextKind::Xiaohongshu { show_sub } => {
                    let badge_w = sc(50.0);
                    let gx = row_rect.x + badge_w + sc(8.0);
                    let w_media = sc(44.0);
                    let w_text = sc(54.0);
                    let w_both = sc(74.0);
                    let grp = RectF::new(gx, row_rect.y, w_media + w_text + w_both + seg_pad * 2.0, pill_h);
                    xhs_mode_group = Some(grp);
                    let sy = grp.y + seg_pad;
                    let sh = grp.h - seg_pad * 2.0;
                    let x0 = grp.x + seg_pad;
                    let x1 = x0 + w_media;
                    let x2 = x1 + w_text;
                    hits.push(HitRegion {
                        id: HitId::ModeXhsMedia,
                        rect: RectF::new(x0, sy, w_media, sh),
                        disabled: busy,
                    });
                    hits.push(HitRegion {
                        id: HitId::ModeXhsText,
                        rect: RectF::new(x1, sy, w_text, sh),
                        disabled: busy,
                    });
                    hits.push(HitRegion {
                        id: HitId::ModeXhsBoth,
                        rect: RectF::new(x2, sy, w_both, sh),
                        disabled: busy,
                    });
                    if show_sub {
                        hits.push(HitRegion {
                            id: HitId::ChkSub,
                            rect: RectF::new(grp.x + grp.w + sc(8.0), row_rect.y, sc(76.0), pill_h),
                            disabled: busy,
                        });
                    }
                }
                ContextKind::Twitter => {
                    let badge_w = sc(62.0);
                    let cx = row_rect.x + badge_w + sc(8.0);
                    hits.push(HitRegion {
                        id: HitId::ChkSub,
                        rect: RectF::new(cx, row_rect.y, sc(76.0), pill_h),
                        disabled: busy,
                    });
                }
                ContextKind::Empty | ContextKind::LocalMedia => {}
            }
        }

        Self {
            edit_well: well,
            edit_rect,
            card_rect: card,
            context_rows,
            douyin_mode_group,
            xhs_mode_group,
            wechat_fmt_group,
            drawer_bar: drawer,
            list_panel,
            hits,
        }
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitRegion> {
        self.hits.iter().copied().find(|r| r.rect.contains(x, y))
    }

    pub fn rect_of(&self, id: HitId) -> RectF {
        self.hits.iter().find(|r| r.id == id).map_or(RectF::new(0.0, 0.0, 0.0, 0.0), |r| r.rect)
    }

    pub fn has_hit(&self, id: HitId) -> bool {
        self.hits.iter().any(|r| r.id == id)
    }
}
