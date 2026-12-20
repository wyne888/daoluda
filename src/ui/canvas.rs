use std::ffi::c_void;
use std::ptr;

use super::win32::{
    wide, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, Hbitmap, Hdc,
    SelectObject, SRCCOPY,
};

type GpGraphics = *mut c_void;
type GpPath = *mut c_void;
type GpBrush = *mut c_void;
type GpPen = *mut c_void;
type GpFontFamily = *mut c_void;
type GpFont = *mut c_void;
type GpStringFormat = *mut c_void;

#[repr(C)]
struct GdiplusStartupInput {
    version: u32,
    debug_cb: *const c_void,
    suppress_bg: i32,
    suppress_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        let (fx, fy) = (px as f32, py as f32);
        fx >= self.x && fx <= self.x + self.w && fy >= self.y && fy <= self.y + self.h
    }
}

pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GdiplusStartupInput, output: *mut c_void) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(hdc: Hdc, graphics: *mut GpGraphics) -> i32;
    fn GdipDeleteGraphics(graphics: GpGraphics) -> i32;
    fn GdipFlush(graphics: GpGraphics, intention: i32) -> i32;
    fn GdipSetSmoothingMode(graphics: GpGraphics, mode: i32) -> i32;
    fn GdipSetTextRenderingHint(graphics: GpGraphics, hint: i32) -> i32;
    fn GdipSetPixelOffsetMode(graphics: GpGraphics, mode: i32) -> i32;
    fn GdipSetClipRect(graphics: GpGraphics, x: f32, y: f32, w: f32, h: f32, mode: i32) -> i32;
    fn GdipResetClip(graphics: GpGraphics) -> i32;
    fn GdipCreatePath(fill_mode: i32, path: *mut GpPath) -> i32;
    fn GdipDeletePath(path: GpPath) -> i32;
    fn GdipAddPathArc(path: GpPath, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> i32;
    fn GdipClosePathFigure(path: GpPath) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut GpBrush) -> i32;
    fn GdipDeleteBrush(brush: GpBrush) -> i32;
    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut GpPen) -> i32;
    fn GdipDeletePen(pen: GpPen) -> i32;
    fn GdipFillPath(graphics: GpGraphics, brush: GpBrush, path: GpPath) -> i32;
    fn GdipDrawPath(graphics: GpGraphics, pen: GpPen, path: GpPath) -> i32;
    fn GdipFillRectangle(graphics: GpGraphics, brush: GpBrush, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipFillEllipse(graphics: GpGraphics, brush: GpBrush, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipDrawLine(graphics: GpGraphics, pen: GpPen, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipCreateFontFamilyFromName(name: *const u16, collection: *mut c_void, family: *mut GpFontFamily) -> i32;
    fn GdipDeleteFontFamily(family: GpFontFamily) -> i32;
    fn GdipCreateFont(family: GpFontFamily, size: f32, style: i32, unit: i32, font: *mut GpFont) -> i32;
    fn GdipDeleteFont(font: GpFont) -> i32;
    fn GdipCreateStringFormat(flags: i32, lang: u16, fmt: *mut GpStringFormat) -> i32;
    fn GdipDeleteStringFormat(fmt: GpStringFormat) -> i32;
    fn GdipSetStringFormatAlign(fmt: GpStringFormat, align: i32) -> i32;
    fn GdipSetStringFormatLineAlign(fmt: GpStringFormat, align: i32) -> i32;
    fn GdipSetStringFormatTrimming(fmt: GpStringFormat, trim: i32) -> i32;
    fn GdipDrawString(graphics: GpGraphics, text: *const u16, len: i32, font: GpFont, rect: *const RectF, fmt: GpStringFormat, brush: GpBrush) -> i32;
}

pub struct GdiplusGuard(usize);

impl GdiplusGuard {
    pub fn init() -> Self {
        let mut token = 0usize;
        let input = GdiplusStartupInput { version: 1, debug_cb: ptr::null(), suppress_bg: 0, suppress_codecs: 0 };
        unsafe { GdiplusStartup(&mut token, &input, ptr::null_mut()); }
        Self(token)
    }
}

impl Drop for GdiplusGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { GdiplusShutdown(self.0); }
        }
    }
}

pub struct Canvas {
    dst: Hdc,
    mem: Hdc,
    bmp: Hbitmap,
    old_bmp: *mut c_void,
    w: i32,
    h: i32,
    g: GpGraphics,
    family: GpFontFamily,
}

impl Canvas {
    pub fn new(dst: Hdc, w: i32, h: i32) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let mem = CreateCompatibleDC(dst);
            let bmp = CreateCompatibleBitmap(dst, w, h);
            let old_bmp = SelectObject(mem, bmp);
            let mut g: GpGraphics = ptr::null_mut();
            GdipCreateFromHDC(mem, &mut g);
            GdipSetSmoothingMode(g, 4);
            GdipSetTextRenderingHint(g, 5);
            GdipSetPixelOffsetMode(g, 4);
            let mut family: GpFontFamily = ptr::null_mut();
            let face = wide("Microsoft YaHei UI");
            GdipCreateFontFamilyFromName(face.as_ptr(), ptr::null_mut(), &mut family);
            if family.is_null() {
                let fallback = wide("Segoe UI");
                GdipCreateFontFamilyFromName(fallback.as_ptr(), ptr::null_mut(), &mut family);
            }
            Self { dst, mem, bmp, old_bmp, w, h, g, family }
        }
    }

    pub fn clear(&self, color: u32) {
        unsafe {
            let mut br: GpBrush = ptr::null_mut();
            GdipCreateSolidFill(color, &mut br);
            GdipFillRectangle(self.g, br, 0.0, 0.0, self.w as f32, self.h as f32);
            GdipDeleteBrush(br);
        }
    }

    pub fn fill_round(&self, r: RectF, radius: f32, color: u32) {
        unsafe {
            let path = make_round_path(r, radius);
            let mut br: GpBrush = ptr::null_mut();
            GdipCreateSolidFill(color, &mut br);
            GdipFillPath(self.g, br, path);
            GdipDeleteBrush(br);
            GdipDeletePath(path);
        }
    }

    pub fn stroke_round(&self, r: RectF, radius: f32, color: u32, width: f32) {
        unsafe {
            let path = make_round_path(r, radius);
            let mut pen: GpPen = ptr::null_mut();
            GdipCreatePen1(color, width, 2, &mut pen);
            GdipDrawPath(self.g, pen, path);
            GdipDeletePen(pen);
            GdipDeletePath(path);
        }
    }

    pub fn fill_ellipse(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        unsafe {
            let mut br: GpBrush = ptr::null_mut();
            GdipCreateSolidFill(color, &mut br);
            GdipFillEllipse(self.g, br, x, y, w, h);
            GdipDeleteBrush(br);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        unsafe {
            let mut pen: GpPen = ptr::null_mut();
            GdipCreatePen1(color, width, 2, &mut pen);
            GdipDrawLine(self.g, pen, x1, y1, x2, y2);
            GdipDeletePen(pen);
        }
    }

    pub fn set_clip(&self, r: RectF) {
        unsafe { GdipSetClipRect(self.g, r.x, r.y, r.w, r.h, 0); }
    }

    pub fn reset_clip(&self) {
        unsafe { GdipResetClip(self.g); }
    }

    pub fn draw_text(&self, text: &str, r: RectF, size: f32, bold: bool, color: u32, align: i32) {
        if text.is_empty() || self.family.is_null() {
            return;
        }
        unsafe {
            let mut font: GpFont = ptr::null_mut();
            GdipCreateFont(self.family, size, i32::from(bold), 2, &mut font);
            let mut fmt: GpStringFormat = ptr::null_mut();
            GdipCreateStringFormat(0x1000, 0, &mut fmt);
            GdipSetStringFormatAlign(fmt, align);
            GdipSetStringFormatLineAlign(fmt, 1);
            GdipSetStringFormatTrimming(fmt, 3);
            let mut br: GpBrush = ptr::null_mut();
            GdipCreateSolidFill(color, &mut br);
            let w = wide(text);
            GdipDrawString(self.g, w.as_ptr(), (w.len() - 1) as i32, font, &r, fmt, br);
            GdipDeleteBrush(br);
            GdipDeleteStringFormat(fmt);
            GdipDeleteFont(font);
        }
    }

    pub fn flush(self) {
        unsafe {
            GdipFlush(self.g, 1);
            BitBlt(self.dst, 0, 0, self.w, self.h, self.mem, 0, 0, SRCCOPY);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.family.is_null() {
                GdipDeleteFontFamily(self.family);
            }
            if !self.g.is_null() {
                GdipDeleteGraphics(self.g);
            }
            SelectObject(self.mem, self.old_bmp);
            DeleteObject(self.bmp);
            DeleteDC(self.mem);
        }
    }
}

unsafe fn make_round_path(r: RectF, radius: f32) -> GpPath {
    let mut path: GpPath = ptr::null_mut();
    GdipCreatePath(0, &mut path);
    let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.5);
    let d = rad * 2.0;
    GdipAddPathArc(path, r.x, r.y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, r.x + r.w - d, r.y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, r.x + r.w - d, r.y + r.h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, r.x, r.y + r.h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}
