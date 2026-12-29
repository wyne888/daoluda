use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::http;
use crate::json::{self, JsonVal};
pub use crate::site::{
    download_inputs, extract_links, MediaItem, Platform, ResolveOutcome, ResolvedTarget,
    SiteResolver, WinHttpResolver, MOBILE_UA, UA,
};

pub const HOME: &str = "https://www.douyin.com/";
pub const DETAIL_API: &str = "https://www.douyin.com/aweme/v1/web/aweme/detail/";
pub const MIX_API: &str = "https://www.douyin.com/aweme/v1/web/mix/aweme/";
pub const SEARCH_API: &str = "https://www.douyin.com/aweme/v1/web/general/search/single/";

pub trait DouyinSigner {
    fn get_json(
        &mut self,
        base_url: &str,
        params: &[(&str, String)],
        cancelled: &AtomicBool,
    ) -> Result<JsonVal, String>;

    fn reopen_visible(&mut self, _cancelled: &AtomicBool) -> Result<(), String> {
        Err("抖音纯口令需要登录搜索，请勾选「显示浏览器」扫码登录抖音后重试。".to_owned())
    }
}

pub fn parse_router_data_detail(html: &str) -> Option<JsonVal> {
    let marker = "window._ROUTER_DATA";
    let start = html.find(marker)?;
    let after_eq = html[start + marker.len()..].split_once('=')?.1.trim_start();
    let end = after_eq.find("</script>")?;
    let json_text = after_eq[..end].trim().trim_end_matches(';').trim();
    let root = json::parse(json_text).ok()?;
    let JsonVal::Obj(loader) = root.get("loaderData")? else {
        return None;
    };
    for val in loader.values() {
        if let Some(items) = val
            .get("videoInfoRes")
            .and_then(|v| v.get("item_list"))
            .and_then(JsonVal::as_arr)
        {
            if let Some(first) = items.first() {
                return Some(first.clone());
            }
        }
    }
    None
}

pub fn base_params() -> Vec<(&'static str, String)> {
    vec![
        ("device_platform", "webapp".to_owned()),
        ("aid", "6383".to_owned()),
        ("channel", "channel_pc_web".to_owned()),
        ("pc_client_type", "2".to_owned()),
        ("version_code", "170400".to_owned()),
        ("version_name", "17.4.0".to_owned()),
        ("update_version_code", "170400".to_owned()),
        ("cookie_enabled", "true".to_owned()),
        ("platform", "PC".to_owned()),
    ]
}

pub fn looks_like_douyin(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("douyin.com")
        || lower.contains("iesdouyin.com")
        || crate::douyin_article::looks_like_douyin_command(text)
}

pub fn is_douyin_url(url: &str) -> bool {
    let Ok(parsed) = http::parse_url(url) else {
        return false;
    };
    let host = parsed.host.to_ascii_lowercase();
    host == "douyin.com"
        || host == "iesdouyin.com"
        || host.ends_with(".douyin.com")
        || host.ends_with(".iesdouyin.com")
}

fn extract_id_from_url(url: &str) -> Option<String> {
    for pfx in [
        "/share/video/",
        "/share/note/",
        "/share/slides/",
        "/share/article/",
        "/video/",
        "/note/",
        "/article/",
    ] {
        if let Some(idx) = url.find(pfx) {
            let digits: String = url[idx + pfx.len()..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .map(char::from)
                .collect();
            if (6..=20).contains(&digits.len()) {
                return Some(digits);
            }
        }
    }
    if let Some((_, query)) = url.split_once('?') {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if matches!(k, "modal_id" | "item_id" | "aweme_id" | "gid") {
                    let digits: String = v
                        .bytes()
                        .take_while(u8::is_ascii_digit)
                        .map(char::from)
                        .collect();
                    if (6..=20).contains(&digits.len()) {
                        return Some(digits);
                    }
                }
            }
        }
    }
    None
}

pub fn extract_bare_id(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if (6..=20).contains(&(i - start)) {
                return Some(text[start..i].to_owned());
            }
        } else {
            i += 1;
        }
    }
    None
}

pub fn resolve_url<R: SiteResolver>(url: &str, resolver: &R) -> Result<ResolveOutcome, String> {
    if let Some(id) = extract_id_from_url(url) {
        return Ok(ResolveOutcome::Found(ResolvedTarget {
            platform: Platform::Douyin,
            id,
            canonical_url: Some(url.to_owned()),
        }));
    }
    let final_url = resolver.resolve_final_url(url)?;
    if !is_douyin_url(&final_url) {
        return Ok(ResolveOutcome::Unrecognized);
    }
    if let Some(id) = extract_id_from_url(&final_url) {
        return Ok(ResolveOutcome::Found(ResolvedTarget {
            platform: Platform::Douyin,
            id,
            canonical_url: Some(final_url),
        }));
    }
    if final_url.contains("/user/") || final_url.contains("/share/user/") {
        return Ok(ResolveOutcome::Unsupported(
            "这是用户主页，请复制具体作品的分享链接。".to_owned(),
        ));
    }
    Ok(ResolveOutcome::Unrecognized)
}

pub fn has_images(detail: &JsonVal) -> bool {
    detail
        .get("images")
        .and_then(JsonVal::as_arr)
        .is_some_and(|a| !a.is_empty())
        || detail
            .get("original_images")
            .and_then(JsonVal::as_arr)
            .is_some_and(|a| !a.is_empty())
}

fn is_http_url(s: &str) -> bool {
    s.starts_with("https://") || s.starts_with("http://")
}

fn unwrap_nested_media_url(url: &str) -> Option<String> {
    for marker in ["video_id=https://", "video_id=http://"] {
        if let Some(pos) = url.find(marker) {
            let start = pos + "video_id=".len();
            let rest = &url[start..];
            let end = rest.find('&').unwrap_or(rest.len());
            let inner = &rest[..end];
            if is_http_url(inner) {
                return Some(inner.to_owned());
            }
        }
    }
    None
}

fn first_url(obj: Option<&JsonVal>) -> Option<String> {
    let urls = obj?.get("url_list")?.as_arr()?;
    for u in urls {
        if let Some(s) = u.as_str().filter(|s| !s.is_empty()) {
            if unwrap_nested_media_url(s).is_some() {
                continue;
            }
            return Some(s.replace("/playwm/", "/play/"));
        }
    }
    None
}

pub fn pick_bgm_url(detail: &JsonVal) -> Option<String> {
    if let Some(play_url) = detail.get("music").and_then(|m| m.get("play_url")) {
        if let Some(urls) = play_url.get("url_list").and_then(JsonVal::as_arr) {
            for u in urls {
                if let Some(s) = u.as_str().filter(|s| is_http_url(s)) {
                    return Some(s.to_owned());
                }
            }
        }
        if let Some(uri) = play_url
            .get("uri")
            .and_then(JsonVal::as_str)
            .filter(|s| is_http_url(s))
        {
            return Some(uri.to_owned());
        }
    }
    if has_images(detail) {
        if let Some(play_addr) = detail.get("video").and_then(|v| v.get("play_addr")) {
            if let Some(uri) = play_addr
                .get("uri")
                .and_then(JsonVal::as_str)
                .filter(|s| is_http_url(s))
            {
                return Some(uri.to_owned());
            }
            if let Some(urls) = play_addr.get("url_list").and_then(JsonVal::as_arr) {
                for u in urls {
                    if let Some(s) = u.as_str() {
                        if let Some(inner) = unwrap_nested_media_url(s) {
                            return Some(inner);
                        }
                    }
                }
            }
        }
    }
    None
}

fn bgm_desc(detail: &JsonVal) -> String {
    let desc = detail.get("desc").and_then(JsonVal::as_str).unwrap_or("").trim();
    if !desc.is_empty() {
        return desc.to_owned();
    }
    let title = detail
        .get("music")
        .and_then(|m| m.get("title"))
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim();
    if !title.is_empty() {
        return title.to_owned();
    }
    "背景音乐".to_owned()
}

pub fn iter_detail_bgm(detail: &JsonVal) -> Vec<MediaItem> {
    let Some(url) = pick_bgm_url(detail) else {
        return Vec::new();
    };
    vec![MediaItem {
        url,
        ext: None,
        tag: "bgm".to_owned(),
        desc: bgm_desc(detail),
        live_index: None,
        count: 1,
        referer: Some(HOME),
    }]
}

pub fn pick_video_url(detail: &JsonVal) -> Option<(String, &'static str)> {
    let v = detail.get("video")?;
    let mut cands: Vec<(u64, String)> = Vec::new();
    for list_key in ["bit_rate_list", "bit_rate"] {
        if let Some(list) = v.get(list_key).and_then(JsonVal::as_arr) {
            for br in list {
                if let Some(u) = first_url(br.get("play_addr")) {
                    let rate = br.get("bit_rate").and_then(JsonVal::as_u64).unwrap_or(0);
                    cands.push((rate, u));
                }
            }
        }
    }
    for key in ["download_addr", "play_addr"] {
        if let Some(u) = first_url(v.get(key)) {
            cands.push((0, u));
        }
    }
    if cands.is_empty() {
        return None;
    }
    cands.sort_by(|a, b| b.0.cmp(&a.0));
    Some((cands[0].1.clone(), ".mp4"))
}

fn live_video_url(image: &JsonVal) -> Option<String> {
    if let Some(v) = image.get("video") {
        for key in ["play_addr_h264", "play_addr"] {
            if let Some(u) = first_url(v.get(key)) {
                return Some(u);
            }
        }
    }
    pick_video_url(image).map(|(u, _)| u)
}

pub fn iter_detail_media(detail: &JsonVal) -> Vec<MediaItem> {
    let desc = detail
        .get("desc")
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let mut media = Vec::new();
    let originals = detail
        .get("original_images")
        .and_then(JsonVal::as_arr)
        .unwrap_or(&[]);
    let images = detail
        .get("images")
        .and_then(JsonVal::as_arr)
        .filter(|a| !a.is_empty())
        .unwrap_or(originals);
    let has_distinct_orig = !std::ptr::eq(originals, images) && originals.len() == images.len();

    for (idx, im) in images.iter().enumerate() {
        let i = idx + 1;
        let orig = if has_distinct_orig { Some(&originals[idx]) } else { None };
        let clip = live_video_url(im).or_else(|| orig.and_then(live_video_url));
        let is_live = clip.is_some()
            || im.get("live_photo_type").is_some_and(JsonVal::is_truthy)
            || orig
                .and_then(|o| o.get("live_photo_type"))
                .is_some_and(JsonVal::is_truthy);
        if is_live {
            media.push(MediaItem {
                url: clip.unwrap_or_default(),
                ext: Some(".mp4".to_owned()),
                tag: format!("live{i:02}"),
                desc: if desc.is_empty() { "实况照片".to_owned() } else { desc.clone() },
                live_index: Some(i),
                count: 0,
                referer: Some(HOME),
            });
            continue;
        }
        if let Some(ul) = im.get("url_list").and_then(JsonVal::as_arr) {
            if let Some(last) = ul.last().and_then(JsonVal::as_str).filter(|s| !s.is_empty()) {
                media.push(MediaItem {
                    url: last.to_owned(),
                    ext: Some(".jpg".to_owned()),
                    tag: format!("img{i:02}"),
                    desc: if desc.is_empty() { "图文".to_owned() } else { desc.clone() },
                    live_index: None,
                    count: 0,
                    referer: Some(HOME),
                });
            }
        }
    }

    let bgm_url = if !media.is_empty() { pick_bgm_url(detail) } else { None };
    if let Some(ref bgm) = bgm_url {
        media.push(MediaItem {
            url: bgm.clone(),
            ext: None,
            tag: "bgm".to_owned(),
            desc: bgm_desc(detail),
            live_index: None,
            count: 0,
            referer: Some(HOME),
        });
    }

    if let Some((vid_url, vid_ext)) = pick_video_url(detail) {
        let is_duplicate_bgm = bgm_url.as_deref() == Some(vid_url.as_str())
            || (!media.is_empty()
                && detail
                    .get("music")
                    .and_then(|m| m.get("play_url"))
                    .and_then(|p| p.get("url_list"))
                    .and_then(JsonVal::as_arr)
                    .is_some_and(|urls| urls.iter().any(|u| u.as_str() == Some(vid_url.as_str()))));
        if !is_duplicate_bgm {
            media.push(MediaItem {
                url: vid_url,
                ext: Some(vid_ext.to_owned()),
                tag: "video".to_owned(),
                desc: if desc.is_empty() { "视频".to_owned() } else { desc },
                live_index: None,
                count: 0,
                referer: Some(HOME),
            });
        }
    }

    let total = media.len();
    for item in &mut media {
        item.count = total;
    }
    media
}

pub fn collect_mix_ids<S: DouyinSigner, F: FnMut(&str, u64)>(
    signer: &mut S,
    mix_id: &str,
    primary_id: &str,
    label: &str,
    cancelled: &AtomicBool,
    mut on_mix_info: F,
) -> Result<Vec<String>, String> {
    let mut cursor = 0u64;
    let mut seen: HashSet<String> = HashSet::from([primary_id.to_owned()]);
    let mut ids = Vec::new();
    let mut announced = false;

    for _ in 0..40 {
        if cancelled.load(Ordering::Relaxed) {
            return Err("cancelled".to_owned());
        }
        let mut params = base_params();
        params.push(("mix_id", mix_id.to_owned()));
        params.push(("cursor", cursor.to_string()));
        params.push(("count", "20".to_owned()));
        let j = signer.get_json(MIX_API, &params, cancelled)?;
        if !announced {
            if let Some(cnt) = j.get("aweme_count").and_then(JsonVal::as_u64).filter(|&c| c > 0) {
                on_mix_info(label, cnt);
                announced = true;
            }
        }
        let list = j.get("aweme_list").and_then(JsonVal::as_arr).unwrap_or(&[]);
        for aw in list {
            if let Some(mid) = aw.get("aweme_id").and_then(JsonVal::as_id_string) {
                if seen.insert(mid.clone()) {
                    ids.push(mid);
                }
            }
        }
        if !j.get("has_more").is_some_and(JsonVal::is_truthy) || list.is_empty() {
            break;
        }
        cursor = j
            .get("cursor")
            .and_then(JsonVal::as_u64)
            .unwrap_or(cursor + list.len() as u64);
    }
    Ok(ids)
}

pub fn safe_name(text: &str, aweme_id: &str, tag: &str, ext: &str, index: usize) -> String {
    crate::site::safe_name_for(text, aweme_id, tag, ext, index, Platform::Douyin.default_stem())
}

pub fn search_article_id<S: DouyinSigner, F: Fn(String)>(
    signer: &mut S,
    query_title: &str,
    cancelled: &AtomicBool,
    on_status: F,
) -> Result<String, String> {
    let make_params = || {
        let mut p = base_params();
        p.push(("keyword", query_title.to_owned()));
        p.push(("search_channel", "aweme_general".to_owned()));
        p.push(("count", "10".to_owned()));
        p.push(("offset", "0".to_owned()));
        p.push(("enable_history", "1".to_owned()));
        p.push(("search_source", "normal_search".to_owned()));
        p.push(("query_correct_type", "1".to_owned()));
        p.push(("is_filter_search", "0".to_owned()));
        p
    };
    on_status(format!("正在抖音中检索文章「{}」", query_title.chars().take(24).collect::<String>()));
    let mut res = signer.get_json(SEARCH_API, &make_params(), cancelled)?;
    if res.get("status_code").and_then(JsonVal::as_u64) == Some(2483) {
        signer.reopen_visible(cancelled)?;
        on_status("请在弹出的浏览器中扫码登录抖音（登录完成后将自动继续）".to_owned());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err("cancelled".to_owned());
            }
            if std::time::Instant::now() > deadline {
                return Err("等待抖音扫码登录超时，请重新点击下载并完成登录。".to_owned());
            }
            std::thread::sleep(std::time::Duration::from_millis(1500));
            res = signer.get_json(SEARCH_API, &make_params(), cancelled)?;
            if res.get("status_code").and_then(JsonVal::as_u64) != Some(2483) {
                break;
            }
        }
    }
    crate::douyin_article::pick_best_search_match(&res, query_title).ok_or_else(|| {
        "未在抖音中检索到对应文章，请确认文章未被删除或尝试复制完整文章链接。".to_owned()
    })
}
