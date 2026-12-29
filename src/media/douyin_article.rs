use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::{engine::general_purpose::STANDARD, Engine};

use crate::douyin::HOME;
use crate::http;
use crate::json::{self, JsonVal};
use crate::site::{safe_name_for, Platform, UA};
use crate::xiaohongshu::format_unix_cn;

pub const ARTICLE_AWEME_TYPE: u64 = 163;
pub const SEARCH_TARGET_PREFIX: &str = "search:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DouyinArticle {
    pub aweme_id: String,
    pub title: String,
    pub author: String,
    pub published: String,
    pub markdown: String,
    pub image_map: HashMap<String, String>,
    pub source_url: String,
}

fn has_command_token(text: &str) -> bool {
    let mut rest = text;
    while let Some((_, after)) = rest.split_once("※※") {
        if let Some((tok, tail)) = after.split_once("※※") {
            let t = tok.trim();
            if (6..=32).contains(&t.len())
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return true;
            }
            rest = tail;
        } else {
            break;
        }
    }
    false
}

pub fn looks_like_douyin_command(text: &str) -> bool {
    has_command_token(text) || (text.contains("打开抖音") && text.contains('【') && text.contains('】'))
}

fn clean_command_title(raw: &str) -> String {
    let mut s = raw.replace(":/ ", "").replace(":/", "");
    s = s.replace('\r', " ").replace('\n', " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn extract_command_title(text: &str) -> Option<String> {
    if !looks_like_douyin_command(text) {
        return None;
    }
    let (_, after) = text.split_once('【')?;
    let (inside, _) = after.split_once('】')?;
    let cleaned = clean_command_title(inside);
    if cleaned.chars().count() < 2 {
        return None;
    }
    Some(cleaned)
}

fn normalize_match_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || ('\u{4E00}'..='\u{9FFF}').contains(c))
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn pick_best_search_match(search_json: &JsonVal, query_title: &str) -> Option<String> {
    let list = search_json.get("data").and_then(JsonVal::as_arr)?;
    let q_norm = normalize_match_key(query_title);
    let q_chars: HashSet<char> = q_norm.chars().collect();
    if q_chars.is_empty() {
        return None;
    }
    let mut best: Option<(i64, String)> = None;
    for entry in list {
        let Some(aw) = entry.get("aweme_info") else { continue };
        let Some(aid) = aw.get("aweme_id").and_then(JsonVal::as_id_string) else { continue };
        let is_art = is_article_detail(aw);
        let title = aw
            .get("article_info")
            .and_then(|a| a.get("article_title"))
            .and_then(JsonVal::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| aw.get("desc").and_then(JsonVal::as_str))
            .unwrap_or("");
        let t_norm = normalize_match_key(title);
        let overlap = q_chars.iter().filter(|&&c| t_norm.contains(c)).count();
        let ratio = (overlap * 100) / q_chars.len().max(1);
        let mut score = ratio as i64;
        if !q_norm.is_empty() && (t_norm.contains(&q_norm) || q_norm.contains(&t_norm) && t_norm.len() >= 6) {
            score += 200;
        }
        if is_art {
            score += 1000;
        }
        if overlap == 0 && !is_art {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, aid));
        }
    }
    best.map(|(_, id)| id)
}

pub fn is_article_detail(detail: &JsonVal) -> bool {
    if detail.get("aweme_type").and_then(JsonVal::as_u64) == Some(ARTICLE_AWEME_TYPE) {
        return true;
    }
    let Some(info) = detail.get("article_info") else {
        return false;
    };
    info.get("article_content")
        .and_then(JsonVal::as_str)
        .is_some_and(|s| !s.trim().is_empty())
}

pub fn parse_article(detail: &JsonVal) -> Option<DouyinArticle> {
    if !is_article_detail(detail) {
        return None;
    }
    let aweme_id = detail
        .get("aweme_id")
        .and_then(JsonVal::as_id_string)
        .unwrap_or_default();
    let info = detail.get("article_info");
    let raw_content = info
        .and_then(|a| a.get("article_content"))
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim();
    let markdown = if raw_content.starts_with('{') {
        json::parse(raw_content)
            .ok()
            .and_then(|v| v.get("markdown").and_then(JsonVal::as_str).map(str::to_owned))
            .unwrap_or_else(|| raw_content.to_owned())
    } else {
        raw_content.to_owned()
    };
    let title = info
        .and_then(|a| a.get("article_title"))
        .and_then(JsonVal::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            detail
                .get("desc")
                .and_then(JsonVal::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("抖音文章")
        .to_owned();
    let body = if markdown.trim().is_empty() {
        detail.get("desc").and_then(JsonVal::as_str).unwrap_or("").trim().to_owned()
    } else {
        markdown
    };
    if body.is_empty() {
        return None;
    }
    let mut image_map = HashMap::new();
    if let Some(fe_raw) = info.and_then(|a| a.get("fe_data")).and_then(JsonVal::as_str) {
        if let Ok(fe) = json::parse(fe_raw) {
            if let Some(list) = fe.get("image_list").and_then(JsonVal::as_arr) {
                for item in list {
                    if let (Some(md), Some(real)) = (
                        item.get("markdown_url").and_then(JsonVal::as_str).filter(|s| !s.is_empty()),
                        item.get("resize_url").and_then(JsonVal::as_str).filter(|s| !s.is_empty()),
                    ) {
                        image_map.insert(md.to_owned(), real.to_owned());
                    }
                }
            }
        }
    }
    let author = detail
        .get("author")
        .and_then(|a| a.get("nickname"))
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let published = detail
        .get("create_time")
        .and_then(JsonVal::as_u64)
        .filter(|&t| t > 946_684_800)
        .map(format_unix_cn)
        .unwrap_or_default();
    let source_url = if aweme_id.is_empty() {
        String::new()
    } else {
        format!("https://www.douyin.com/article/{aweme_id}")
    };
    Some(DouyinArticle {
        aweme_id,
        title,
        author,
        published,
        markdown: body,
        image_map,
        source_url,
    })
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn parse_md_image_tail(tail: &str) -> Option<(&str, String, usize)> {
    let close = tail.find(')')?;
    let inside = tail[..close].trim();
    if inside.is_empty() { return None; }
    let (url, rest) = inside.find(char::is_whitespace).map_or((inside, ""), |i| (&inside[..i], inside[i..].trim()));
    let mut caption = String::new();
    if let Some(qpos) = rest.find(['"', '\'']) {
        let quote = rest.as_bytes()[qpos] as char;
        let sub = &rest[qpos + 1..];
        if let Some(endq) = sub.rfind(quote) {
            caption = sub[..endq].replace("\\\"", "\"").replace("\\'", "'").trim().to_owned();
        }
    }
    Some((url, caption, close + 1))
}

fn render_inline(text: &str, image_map: &HashMap<String, String>, resolve_img: &mut impl FnMut(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("![") {
            if let Some((alt, tail)) = after.split_once("](") {
                if let Some((raw_url, caption, consumed)) = parse_md_image_tail(tail) {
                    let mapped = image_map.get(raw_url).map_or(raw_url, String::as_str);
                    let src = escape_html(&resolve_img(mapped));
                    let alt_e = escape_html(alt);
                    if caption.is_empty() {
                        out.push_str(&format!("<figure><img src=\"{src}\" alt=\"{alt_e}\"></figure>"));
                    } else {
                        out.push_str(&format!("<figure><img src=\"{src}\" alt=\"{alt_e}\"><figcaption>{}</figcaption></figure>", escape_html(&caption)));
                    }
                    rest = &tail[consumed..];
                    continue;
                }
            }
        }
        if let Some((inner, tail)) = rest.strip_prefix("**").and_then(|a| a.split_once("**")).filter(|(i, _)| !i.is_empty()) {
            out.push_str("<strong>");
            out.push_str(&render_inline(inner, image_map, resolve_img));
            out.push_str("</strong>");
            rest = tail;
            continue;
        }
        if let Some((inner, tail)) = rest.strip_prefix('`').and_then(|a| a.split_once('`')).filter(|(i, _)| !i.is_empty()) {
            out.push_str(&format!("<code>{}</code>", escape_html(inner)));
            rest = tail;
            continue;
        }
        if let Some((label, tail)) = rest.strip_prefix('[').and_then(|a| a.split_once("](")) {
            if let Some((href, tail2)) = tail.split_once(')') {
                let h = href.trim();
                if h.starts_with("https://") || h.starts_with("http://") {
                    out.push_str(&format!("<a href=\"{}\">{}</a>", escape_html(h), escape_html(label)));
                    rest = tail2;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
        rest = &rest[ch.len_utf8()..];
    }
    out
}

pub fn render_article_html(
    article: &DouyinArticle,
    resolve_img: &mut impl FnMut(&str) -> String,
) -> String {
    let mut body = String::new();
    let mut in_code = false;
    let mut in_ul = false;
    let mut in_ol = false;
    let close_lists = |body: &mut String, ul: &mut bool, ol: &mut bool| {
        if *ul {
            body.push_str("</ul>\n");
            *ul = false;
        }
        if *ol {
            body.push_str("</ol>\n");
            *ol = false;
        }
    };

    for raw_line in article.markdown.replace("\r\n", "\n").lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            close_lists(&mut body, &mut in_ul, &mut in_ol);
            if in_code {
                body.push_str("</code></pre>\n");
            } else {
                body.push_str("<pre><code>");
            }
            in_code = !in_code;
            continue;
        }
        if in_code {
            body.push_str(&escape_html(raw_line));
            body.push('\n');
            continue;
        }
        if trimmed.is_empty() {
            close_lists(&mut body, &mut in_ul, &mut in_ol);
            continue;
        }
        if trimmed == "---" || trimmed == "***" {
            close_lists(&mut body, &mut in_ul, &mut in_ol);
            body.push_str("<hr>\n");
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            close_lists(&mut body, &mut in_ul, &mut in_ol);
            let inner = render_inline(trimmed[hashes + 1..].trim(), &article.image_map, resolve_img);
            body.push_str(&format!("<h{hashes}>{inner}</h{hashes}>\n"));
            continue;
        }
        if let Some(q) = trimmed.strip_prefix("> ") {
            close_lists(&mut body, &mut in_ul, &mut in_ol);
            let inner = render_inline(q, &article.image_map, resolve_img);
            body.push_str(&format!("<blockquote><p>{inner}</p></blockquote>\n"));
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            if in_ol {
                body.push_str("</ol>\n");
                in_ol = false;
            }
            if !in_ul {
                body.push_str("<ul>\n");
                in_ul = true;
            }
            let inner = render_inline(item, &article.image_map, resolve_img);
            body.push_str(&format!("<li>{inner}</li>\n"));
            continue;
        }
        if let Some((num, item)) = trimmed.split_once(". ") {
            if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
                if in_ul {
                    body.push_str("</ul>\n");
                    in_ul = false;
                }
                if !in_ol {
                    body.push_str("<ol>\n");
                    in_ol = true;
                }
                let inner = render_inline(item, &article.image_map, resolve_img);
                body.push_str(&format!("<li>{inner}</li>\n"));
                continue;
            }
        }
        close_lists(&mut body, &mut in_ul, &mut in_ol);
        let inner = render_inline(trimmed, &article.image_map, resolve_img);
        if inner.starts_with("<figure>") && inner.ends_with("</figure>") {
            body.push_str(&inner);
            body.push('\n');
        } else {
            body.push_str(&format!("<p>{inner}</p>\n"));
        }
    }
    if in_code {
        body.push_str("</code></pre>\n");
    }
    close_lists(&mut body, &mut in_ul, &mut in_ol);

    let mut meta_parts = Vec::new();
    if !article.author.is_empty() {
        meta_parts.push(escape_html(&article.author));
    }
    if !article.published.is_empty() {
        meta_parts.push(escape_html(&article.published));
    }
    if !article.source_url.is_empty() {
        meta_parts.push(format!("<a href=\"{}\">查看原文</a>", escape_html(&article.source_url)));
    }
    let meta = meta_parts.join("　");
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data: https:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"referrer\" content=\"no-referrer\">\
         <title>{title}</title>\
         <style>*{{box-sizing:border-box}}body{{color:#202326;background:#fff;margin:0 auto;max-width:760px;padding:36px 22px 64px;font:16px/1.8 \"Microsoft YaHei\",\"PingFang SC\",sans-serif;overflow-wrap:anywhere}}header{{border-bottom:1px solid #e1e5e6;margin-bottom:24px;padding-bottom:18px}}header h1{{font-size:26px;line-height:1.4;margin:0 0 10px}}header div{{color:#606974;font-size:14px}}a{{color:#285e8e}}p{{margin:0 0 .9em}}figure{{margin:16px 0;text-align:center}}figure img{{max-width:100%;height:auto;border-radius:6px}}figcaption{{color:#606974;font-size:13px;margin-top:6px}}blockquote{{margin:12px 0;border-left:3px solid #ccc;padding-left:1em;color:#475569}}pre{{white-space:pre-wrap;background:#f5f6f7;padding:12px;border-radius:6px}}code{{background:#f1f5f9;padding:1px 5px;border-radius:4px}}</style>\
         </head><body><header><h1>{title}</h1><div>{meta}</div></header><article>{body}</article></body></html>",
        title = escape_html(&article.title),
    )
}

fn sniff_image_mime(bytes: &[u8], content_type: &str) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { return Some("image/jpeg"); }
    if bytes.starts_with(b"\x89PNG\r\n\x1A\n") { return Some("image/png"); }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") { return Some("image/gif"); }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" { return Some("image/webp"); }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" { return Some("image/avif"); }
    let ct = content_type.to_ascii_lowercase();
    if ct.starts_with("image/jpeg") { Some("image/jpeg") }
    else if ct.starts_with("image/png") { Some("image/png") }
    else if ct.starts_with("image/webp") { Some("image/webp") }
    else if ct.starts_with("image/gif") { Some("image/gif") }
    else { None }
}

fn fetch_image_data_uri(url: &str) -> Option<String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return None;
    }
    let headers = [("Referer", HOME), ("Accept-Encoding", "identity")];
    for _ in 0..2 {
        if let Ok(resp) = http::request("GET", url, UA, &headers, None, 20_000) {
            if resp.meta.status == 200 && !resp.body.is_empty() && resp.body.len() <= 20 * 1024 * 1024 {
                if let Some(mime) = sniff_image_mime(&resp.body, &resp.meta.content_type) {
                    return Some(format!("data:{mime};base64,{}", STANDARD.encode(&resp.body)));
                }
            }
        }
    }
    None
}

pub fn export_article(
    detail: &JsonVal,
    out_dir: &Path,
    cancelled: &AtomicBool,
    status: impl Fn(String),
) -> Result<(String, u64, bool), String> {
    let article = parse_article(detail).ok_or_else(|| "未能解析出抖音文章正文内容。".to_owned())?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("cancelled".to_owned());
    }
    let name = safe_name_for(&article.title, &article.aweme_id, "", ".html", 0, Platform::Douyin.default_stem());
    let path = out_dir.join(&name);
    if let Ok(existing) = fs::read(&path) {
        if existing.starts_with(b"<!doctype html>") && existing.ends_with(b"</html>") {
            return Ok((name, existing.len() as u64, true));
        }
    }

    let mut cache: HashMap<String, String> = HashMap::new();
    let mut img_count = 0usize;
    let html = render_article_html(&article, &mut |url| {
        if cancelled.load(Ordering::Relaxed) {
            return url.to_owned();
        }
        if let Some(hit) = cache.get(url) {
            return hit.clone();
        }
        img_count += 1;
        status(format!("正在保存抖音文章配图（第 {img_count} 张）"));
        let resolved = fetch_image_data_uri(url).unwrap_or_else(|| url.to_owned());
        cache.insert(url.to_owned(), resolved.clone());
        resolved
    });
    if cancelled.load(Ordering::Relaxed) {
        return Err("cancelled".to_owned());
    }
    status("正在生成离线抖音文章".to_owned());
    let bytes = html.into_bytes();
    let part = Path::new(&format!("{}.part", path.display())).to_path_buf();
    let mut file = File::create(&part).map_err(|e| format!("无法创建文章文件: {e}"))?;
    file.write_all(&bytes).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("写入文章失败: {e}")
    })?;
    drop(file);
    let _ = fs::remove_file(&path);
    fs::rename(&part, &path).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("保存文章失败: {e}")
    })?;
    Ok((name, bytes.len() as u64, false))
}
