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

pub trait DouyinSigner {
    fn get_json(
        &mut self,
        base_url: &str,
        params: &[(&str, String)],
        cancelled: &AtomicBool,
    ) -> Result<JsonVal, String>;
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
    lower.contains("douyin.com") || lower.contains("iesdouyin.com")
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
    for pfx in ["/share/video/", "/share/note/", "/share/slides/", "/video/", "/note/"] {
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

fn first_url(obj: Option<&JsonVal>) -> Option<String> {
    obj?.get("url_list")?
        .as_arr()?
        .first()?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.replace("/playwm/", "/play/"))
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

    if let Some((vid_url, vid_ext)) = pick_video_url(detail) {
        let music_urls = detail
            .get("music")
            .and_then(|m| m.get("play_url"))
            .and_then(|p| p.get("url_list"))
            .and_then(JsonVal::as_arr);
        let is_music = !media.is_empty()
            && music_urls
                .is_some_and(|urls| urls.iter().any(|u| u.as_str() == Some(vid_url.as_str())));
        media.push(MediaItem {
            url: vid_url,
            ext: if is_music { None } else { Some(vid_ext.to_owned()) },
            tag: if is_music { "audio".to_owned() } else { "video".to_owned() },
            desc: if desc.is_empty() { "视频".to_owned() } else { desc },
            live_index: None,
            count: 0,
            referer: Some(HOME),
        });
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
