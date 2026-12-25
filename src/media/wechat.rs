use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine};

use crate::cdp::CdpSigner;
use crate::http;
use crate::json::{self, JsonVal};
use crate::site::{safe_name_for, Platform, ResolveOutcome, ResolvedTarget, UA};

const HOME: &str = "https://mp.weixin.qq.com";
const UNAVAILABLE: &str = "未读到公众号文章，请在微信中确认文章公开可读，再复制链接重试。";
const RENDER_ERROR: &str = "文章排版失败，请更新 Chrome 或 Edge 后重试。";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WechatFormat {
    #[default]
    Html,
    Pdf,
    Both,
}

impl WechatFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Pdf => "pdf",
            Self::Both => "both",
        }
    }

    pub fn from_config_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "html" => Some(Self::Html),
            "pdf" => Some(Self::Pdf),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Html => &[".html"],
            Self::Pdf => &[".pdf"],
            Self::Both => &[".html", ".pdf"],
        }
    }
}

pub fn is_article_host(url: &str) -> bool {
    http::parse_url(url).is_ok_and(|p| {
        let default_port = if p.https { 443 } else { 80 };
        p.host.eq_ignore_ascii_case("mp.weixin.qq.com") && p.port == default_port
    })
}

fn article_target(url: &str) -> Option<ResolvedTarget> {
    if !is_article_host(url) {
        return None;
    }
    let path = http::parse_url(url).ok()?.path.split('#').next()?;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let path = path.trim_end_matches('/');
    let (id, canonical) = if let Some(slug) = path.strip_prefix("/s/") {
        if !(6..=128).contains(&slug.len())
            || !slug
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        (slug.to_owned(), format!("{HOME}/s/{slug}"))
    } else if path == "/s" {
        let query = query.replace("&amp;", "&");
        let param = |name| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value)
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 256
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"+/=%_-".contains(&b))
                })
        };
        let (biz, mid, idx, sn) = (param("__biz")?, param("mid")?, param("idx")?, param("sn")?);
        if !sn.bytes().all(|b| b.is_ascii_hexdigit())
            || sn.len() < 8
            || !mid.bytes().chain(idx.bytes()).all(|b| b.is_ascii_digit())
        {
            return None;
        }
        (
            sn.to_owned(),
            format!("{HOME}/s?__biz={biz}&mid={mid}&idx={idx}&sn={sn}"),
        )
    } else {
        return None;
    };
    Some(ResolvedTarget {
        platform: Platform::Wechat,
        id,
        canonical_url: Some(canonical),
    })
}

pub fn resolve_url(url: &str) -> ResolveOutcome {
    match article_target(url) {
        Some(target) => ResolveOutcome::Found(target),
        None => ResolveOutcome::Unsupported("请打开具体的公众号文章，再从分享菜单复制完整链接。".to_owned()),
    }
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("cancelled".to_owned())
    } else {
        Ok(())
    }
}

fn fetch_article(url: &str, cancelled: &AtomicBool) -> Result<String, String> {
    let mut bytes = Vec::new();
    let meta = http::request_stream(
        "GET",
        url,
        UA,
        &[("Accept-Encoding", "identity")],
        None,
        25_000,
        |meta, chunk| {
            check_cancel(cancelled)?;
            if meta.status != 200 || !is_article_host(&meta.final_url) {
                return Err(UNAVAILABLE.to_owned());
            }
            if bytes.len() + chunk.len() > 32 * 1024 * 1024 {
                return Err("文章页面过大，请在微信中打开原文。".to_owned());
            }
            bytes.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    if meta.content_length.is_some_and(|n| n != bytes.len() as u64) {
        return Err(UNAVAILABLE.to_owned());
    }
    let source = String::from_utf8(bytes).map_err(|_| UNAVAILABLE)?;
    if !source.contains("js_content") {
        return Err(UNAVAILABLE.to_owned());
    }
    Ok(source)
}

fn evaluate(browser: &mut CdpSigner, expr: &str, cancel: &AtomicBool) -> Result<JsonVal, String> {
    check_cancel(cancel)?;
    let params = format!(r#"{{"expression":{},"returnByValue":true}}"#, json::quote(expr));
    let result = browser.call("Runtime.evaluate", &params, Duration::from_secs(60), cancel)?;
    let value = result
        .get("result")
        .and_then(|r| r.get("value"))
        .ok_or(RENDER_ERROR)?;
    if let Some(reason) = value.get("error").and_then(JsonVal::as_str) {
        return Err(reason.to_owned());
    }
    Ok(value.clone())
}

fn prepare(browser: &mut CdpSigner, source: &str, url: &str, cancel: &AtomicBool) -> Result<String, String> {
    let expr = format!(
        "({})({},{})",
        include_str!("wechat.js"),
        json::quote(source),
        json::quote(url)
    );
    evaluate(browser, &expr, cancel)?
        .get("title")
        .and_then(JsonVal::as_str)
        .map(str::to_owned)
        .ok_or_else(|| UNAVAILABLE.to_owned())
}

fn embed_images(
    browser: &mut CdpSigner,
    cancel: &AtomicBool,
    status: &impl Fn(String),
) -> Result<(), String> {
    let mut state = evaluate(
        browser,
        "window.embedArticleImages(); window.articleProgress",
        cancel,
    )?;
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut last = None;
    while state.get("ready").and_then(JsonVal::as_bool) != Some(true) {
        if Instant::now() > deadline {
            return Err("公众号配图下载超时，请检查网络后重试。".to_owned());
        }
        let done = state.get("done").and_then(JsonVal::as_u64).ok_or(RENDER_ERROR)?;
        if last != Some(done) {
            let total = state.get("total").and_then(JsonVal::as_u64).ok_or(RENDER_ERROR)?;
            status(format!("正在保存公众号配图 {done}/{total}"));
            last = Some(done);
        }
        std::thread::sleep(Duration::from_millis(180));
        state = evaluate(browser, "window.articleProgress", cancel)?;
    }
    Ok(())
}

fn existing_export(path: &Path, html: bool) -> Result<Option<u64>, String> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("无法读取同名文件，请检查权限或更换保存目录。".to_owned()),
    };
    let (start, end): (&[u8], &[u8]) = if html {
        (b"<!doctype html>", b"</html>")
    } else {
        (b"%PDF-", b"%%EOF")
    };
    let mut head = [0; 16];
    let mut tail = [0; 16];
    if file.read_exact(&mut head).is_ok()
        && head.starts_with(start)
        && file.seek(SeekFrom::End(-16)).is_ok()
        && file.read_exact(&mut tail).is_ok()
        && tail.trim_ascii_end().ends_with(end)
    {
        return file.stream_position().map(Some).map_err(|e| e.to_string());
    }
    Err("同名文件格式不符或不完整，请先移走该文件再重试。".to_owned())
}

fn save(path: &Path, data: &[u8], cancel: &AtomicBool) -> Result<(), String> {
    check_cancel(cancel)?;
    let part = path.with_extension(format!(
        "{}.part",
        path.extension().unwrap_or_default().to_string_lossy()
    ));
    let mut file = File::create_new(&part)
        .map_err(|_| "无法创建临时文件，请检查下载目录权限或是否有同名 .part 文件。")?;
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    let result = result
        .map_err(|e| format!("写入文章失败，请检查剩余空间。{e}"))
        .and_then(|_| check_cancel(cancel))
        .and_then(|_| {
            if path.exists() {
                return Err("已有同名文件，请更换保存目录后重试。".to_owned());
            }
            fs::rename(&part, path).map_err(|e| format!("无法保存文章，请检查目录权限。{e}"))
        });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

pub(crate) fn export(
    target: &ResolvedTarget,
    format: WechatFormat,
    base_dir: &Path,
    out_dir: &Path,
    cancel: &AtomicBool,
    status: impl Fn(String),
    mut saved: impl FnMut(String, u64, bool),
) -> Result<(), String> {
    let url = target.canonical_url.as_deref().ok_or(UNAVAILABLE)?;
    status("正在读取公众号文章".to_owned());
    let source = fetch_article(url, cancel)?;
    check_cancel(cancel)?;
    status("正在排版公众号文章".to_owned());
    let mut browser = CdpSigner::launch_blank(base_dir, ".pw-profile/wechat", false, cancel)?;
    let title = prepare(&mut browser, &source, url, cancel)?;
    drop(source);
    let mut ready = false;
    for &ext in format.extensions() {
        check_cancel(cancel)?;
        let name = safe_name_for(&title, &target.id, "", ext, 0, target.platform.default_stem());
        let path = out_dir.join(&name);
        if let Some(size) = existing_export(&path, ext == ".html")? {
            saved(name, size, true);
            continue;
        }
        if !ready {
            embed_images(&mut browser, cancel, &status)?;
            ready = true;
        }
        let data = if ext == ".html" {
            status("正在生成离线网页".to_owned());
            let html = evaluate(
                &mut browser,
                "'<!doctype html>'+document.documentElement.outerHTML",
                cancel,
            )?;
            let JsonVal::Str(html) = html else {
                return Err(RENDER_ERROR.to_owned());
            };
            html.into_bytes()
        } else {
            status("正在生成 PDF".to_owned());
            let pdf = browser.call(
                "Page.printToPDF",
                r#"{"printBackground":true,"preferCSSPageSize":true}"#,
                Duration::from_secs(90),
                cancel,
            )?;
            let raw = pdf.get("data").and_then(JsonVal::as_str).ok_or(RENDER_ERROR)?;
            let bytes = STANDARD.decode(raw).map_err(|_| RENDER_ERROR)?;
            if !bytes.starts_with(b"%PDF-") {
                return Err(RENDER_ERROR.to_owned());
            }
            bytes
        };
        save(&path, &data, cancel)?;
        saved(name, data.len() as u64, false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn article_save_checks_completion_and_preserves_existing_files() {
        let dir = std::env::temp_dir().join(format!("daoluda_wechat_{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("article.pdf");
        let complete = b"%PDF-1.7\nsample\n%%EOF\n";
        let cancel = AtomicBool::new(true);
        assert!(save(&path, complete, &cancel).is_err());
        assert!(!path.exists());
        cancel.store(false, Ordering::Relaxed);
        save(&path, complete, &cancel).unwrap();
        assert_eq!(
            existing_export(&path, false).unwrap(),
            Some(complete.len() as u64)
        );
        assert!(save(&path, b"incomplete", &cancel).is_err());
        assert_eq!(fs::read(&path).unwrap(), complete);
        fs::write(&path, b"%PDF-1.7\ntruncated").unwrap();
        assert!(existing_export(&path, false).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "requires Chrome or Edge"]
    fn wechat_offline_render_keeps_content_and_rejects_active_markup() {
        let cancel = AtomicBool::new(false);
        let mut browser = CdpSigner::launch_blank(
            Path::new(env!("CARGO_MANIFEST_DIR")),
            ".pw-profile/wechat-test",
            false,
            &cancel,
        )
        .unwrap();
        let url = "https://mp.weixin.qq.com/s/example";
        assert!(prepare(&mut browser, "<p>需要验证</p>", url, &cancel).is_err());
        let html = r#"<h1 id="activity-name">文章标题</h1><a id="js_name">公众号</a>
            <div id="js_content" style="visibility:hidden"><p onclick="alert(0)">文字 &amp; 标点</p>
            <table><tr><td colspan="2">表格</td></tr></table><a href="javascript:alert(1)">链接</a>
            <script>window.untrusted=1</script><iframe src="https://example.org/"></iframe></div>"#;
        assert_eq!(prepare(&mut browser, html, url, &cancel).unwrap(), "文章标题");
        embed_images(&mut browser, &cancel, &|_| {}).unwrap();
        let result = evaluate(&mut browser, "document.documentElement.outerHTML", &cancel).unwrap();
        let output = result.as_str().unwrap();
        assert!(output.contains("文字 &amp; 标点") && output.contains("表格") && output.contains("公众号"));
        assert!(output.contains("Content-Security-Policy") && output.contains("在原文中播放音视频"));
        for fragment in ["javascript:", "onclick", "<script", "<iframe", "window.untrusted"] {
            assert!(!output.contains(fragment));
        }
    }
}
