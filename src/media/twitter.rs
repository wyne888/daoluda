use crate::http;
use crate::json::{self, JsonVal};
use crate::site::{MediaItem, Platform, ResolveOutcome, ResolvedTarget, SiteResolver, UA};

const FX_API: &str = "https://api.fxtwitter.com/status";

fn matches_host(host: &str, domain: &str) -> bool {
    host == domain
        || (host.len() > domain.len()
            && host.ends_with(domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

pub fn looks_like_twitter(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("x.com/")
        || lower.contains("twitter.com/")
        || lower.contains("fxtwitter.com/")
        || lower.contains("vxtwitter.com/")
        || lower.contains("fixupx.com/")
        || lower.contains("fixvx.com/")
        || lower.contains("t.co/")
}

pub fn is_twitter_url(url: &str) -> bool {
    let Ok(parsed) = http::parse_url(url) else {
        return false;
    };
    let host = parsed.host.to_ascii_lowercase();
    matches_host(&host, "x.com")
        || matches_host(&host, "twitter.com")
        || matches_host(&host, "fxtwitter.com")
        || matches_host(&host, "vxtwitter.com")
        || matches_host(&host, "fixupx.com")
        || matches_host(&host, "fixvx.com")
        || host == "t.co"
}

fn is_short_link(url: &str) -> bool {
    http::parse_url(url)
        .map(|p| p.host.eq_ignore_ascii_case("t.co"))
        .unwrap_or(false)
}

pub fn extract_tweet_id(url: &str) -> Option<String> {
    let parsed = http::parse_url(url).ok()?;
    let path = parsed.path.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for pair in segments.windows(2) {
        if matches!(pair[0], "status" | "statuses") {
            let digits: String = pair[1]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .map(char::from)
                .collect();
            if (5..=25).contains(&digits.len()) && digits.len() == pair[1].len() {
                return Some(digits);
            }
        }
    }
    None
}

fn is_profile_url(url: &str) -> bool {
    let Ok(parsed) = http::parse_url(url) else {
        return false;
    };
    let path = parsed.path.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return false;
    }
    !matches!(
        segments[0].to_ascii_lowercase().as_str(),
        "i" | "home" | "explore" | "search" | "settings" | "messages" | "notifications" | "hashtag"
    )
}

pub fn resolve_url<R: SiteResolver>(url: &str, resolver: &R) -> Result<ResolveOutcome, String> {
    if let Some(id) = extract_tweet_id(url) {
        return Ok(ResolveOutcome::Found(ResolvedTarget {
            platform: Platform::Twitter,
            id,
            canonical_url: Some(url.to_owned()),
        }));
    }
    if is_short_link(url) {
        let final_url = resolver.resolve_final_url(url)?;
        if !is_twitter_url(&final_url) {
            return Ok(ResolveOutcome::Unrecognized);
        }
        if let Some(id) = extract_tweet_id(&final_url) {
            return Ok(ResolveOutcome::Found(ResolvedTarget {
                platform: Platform::Twitter,
                id,
                canonical_url: Some(final_url),
            }));
        }
        if is_profile_url(&final_url) {
            return Ok(ResolveOutcome::Unsupported(
                "这是 X 用户主页，请复制具体推文的链接。".to_owned(),
            ));
        }
        return Ok(ResolveOutcome::Unrecognized);
    }
    if is_profile_url(url) {
        return Ok(ResolveOutcome::Unsupported(
            "这是 X 用户主页，请复制具体推文的链接。".to_owned(),
        ));
    }
    Ok(ResolveOutcome::Unrecognized)
}

pub fn fetch_tweet_detail(tweet_id: &str) -> Result<JsonVal, String> {
    let url = format!("{FX_API}/{tweet_id}");
    let resp = http::request(
        "GET",
        &url,
        UA,
        &[("Accept", "application/json")],
        None,
        15_000,
    )?;
    match resp.meta.status {
        404 => return Err("未找到该推文，可能已删除或链接有误。".to_owned()),
        401 | 403 => return Err("该推文受保护或需要登录，无法公开下载。".to_owned()),
        s if s >= 400 => return Err(format!("获取推文信息失败 (HTTP {s})")),
        _ => {}
    }
    let body = String::from_utf8_lossy(&resp.body);
    let root = json::parse(&body).map_err(|_| "推文数据解析失败，请稍后重试。".to_owned())?;
    if let Some(code) = root.get("code").and_then(JsonVal::as_u64) {
        if code == 404 {
            return Err("未找到该推文，可能已删除或链接有误。".to_owned());
        }
        if code == 401 || code == 403 {
            return Err("该推文受保护或需要登录，无法公开下载。".to_owned());
        }
        if code >= 400 {
            return Err(format!("获取推文信息失败 (HTTP {code})"));
        }
    }
    root.get("tweet")
        .cloned()
        .ok_or_else(|| "未获取到推文内容，请确认推文公开可见。".to_owned())
}

fn pick_best_mp4(item: &JsonVal) -> Option<String> {
    fn consider(best: &mut Option<(u64, String)>, rate: u64, url: &str) {
        if url.is_empty() {
            return;
        }
        match best {
            Some((cur, _)) if *cur > rate => {}
            _ => *best = Some((rate, url.to_owned())),
        }
    }

    let mut best: Option<(u64, String)> = None;
    if let Some(variants) = item.get("variants").and_then(JsonVal::as_arr) {
        for v in variants {
            let ct = v.get("content_type").and_then(JsonVal::as_str).unwrap_or("");
            let url = v.get("url").and_then(JsonVal::as_str).unwrap_or("");
            if ct.eq_ignore_ascii_case("video/mp4") || url.contains(".mp4") {
                let rate = v.get("bitrate").and_then(JsonVal::as_u64).unwrap_or(0);
                consider(&mut best, rate, url);
            }
        }
    }
    if best.is_none() {
        if let Some(formats) = item.get("formats").and_then(JsonVal::as_arr) {
            for f in formats {
                let container = f.get("container").and_then(JsonVal::as_str).unwrap_or("");
                let url = f.get("url").and_then(JsonVal::as_str).unwrap_or("");
                if container.eq_ignore_ascii_case("mp4") || url.contains(".mp4") {
                    let rate = f.get("bitrate").and_then(JsonVal::as_u64).unwrap_or(0);
                    consider(&mut best, rate, url);
                }
            }
        }
    }
    if let Some((_, url)) = best {
        return Some(url);
    }
    item.get("url")
        .and_then(JsonVal::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn photo_ext(url: &str, format: &str) -> &'static str {
    let lower_fmt = format.to_ascii_lowercase();
    if lower_fmt.contains("png") {
        return ".png";
    }
    if lower_fmt.contains("webp") {
        return ".webp";
    }
    let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    if path.ends_with(".png") {
        ".png"
    } else if path.ends_with(".webp") {
        ".webp"
    } else {
        ".jpg"
    }
}

fn tweet_desc(tweet: &JsonVal) -> String {
    let text = tweet
        .get("text")
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim();
    if !text.is_empty() {
        return text.to_owned();
    }
    if let Some(author) = tweet.get("author") {
        for key in ["name", "screen_name"] {
            if let Some(v) = author.get(key).and_then(JsonVal::as_str).map(str::trim) {
                if !v.is_empty() {
                    return v.to_owned();
                }
            }
        }
    }
    "推文".to_owned()
}

fn collect_node_media(node: &JsonVal, desc: &str) -> Vec<MediaItem> {
    let Some(media_obj) = node.get("media") else {
        return Vec::new();
    };
    let mut entries: Vec<&JsonVal> = Vec::new();
    if let Some(all) = media_obj.get("all").and_then(JsonVal::as_arr) {
        entries.extend(all.iter());
    } else {
        if let Some(videos) = media_obj.get("videos").and_then(JsonVal::as_arr) {
            entries.extend(videos.iter());
        }
        if let Some(photos) = media_obj.get("photos").and_then(JsonVal::as_arr) {
            entries.extend(photos.iter());
        }
    }

    let total_entries = entries.len();
    let video_count = entries
        .iter()
        .filter(|e| matches!(e.get("type").and_then(JsonVal::as_str), Some("video" | "gif")))
        .count();

    let mut items = Vec::new();
    let mut vid_seq = 0usize;
    let mut img_seq = 0usize;

    for entry in entries {
        let kind = entry.get("type").and_then(JsonVal::as_str).unwrap_or("");
        match kind {
            "video" | "gif" => {
                if let Some(url) = pick_best_mp4(entry) {
                    vid_seq += 1;
                    let tag = if video_count == 1 && total_entries == 1 {
                        "video".to_owned()
                    } else {
                        format!("vid{vid_seq:02}")
                    };
                    items.push(MediaItem {
                        url,
                        ext: Some(".mp4".to_owned()),
                        tag,
                        desc: desc.to_owned(),
                        live_index: None,
                        count: 0,
                        referer: None,
                    });
                }
            }
            "photo" => {
                if let Some(url) = entry.get("url").and_then(JsonVal::as_str).filter(|s| !s.is_empty()) {
                    img_seq += 1;
                    let fmt = entry.get("format").and_then(JsonVal::as_str).unwrap_or("");
                    items.push(MediaItem {
                        url: url.to_owned(),
                        ext: Some(photo_ext(url, fmt).to_owned()),
                        tag: format!("img{img_seq:02}"),
                        desc: desc.to_owned(),
                        live_index: None,
                        count: 0,
                        referer: None,
                    });
                }
            }
            _ => {}
        }
    }

    let total = items.len();
    for item in &mut items {
        item.count = total;
    }
    items
}

pub fn iter_tweet_media(tweet: &JsonVal) -> Vec<MediaItem> {
    let desc = tweet_desc(tweet);
    let primary = collect_node_media(tweet, &desc);
    if !primary.is_empty() {
        return primary;
    }
    if let Some(quote) = tweet.get("quote") {
        let q_desc = if desc == "推文" { tweet_desc(quote) } else { desc };
        return collect_node_media(quote, &q_desc);
    }
    Vec::new()
}
