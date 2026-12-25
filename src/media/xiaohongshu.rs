use crate::http;
use crate::json::{self, JsonVal};
use crate::site::{MediaItem, Platform, ResolveOutcome, ResolvedTarget, SiteResolver, MOBILE_UA};

pub(crate) const HOME: &str = "https://www.xiaohongshu.com/";
const UNAVAILABLE: &str = "无法读取小红书笔记，请确认笔记公开可见，再重新复制完整分享链接。";

fn host_is(url: &str, hosts: &[&str]) -> bool {
    http::parse_url(url).is_ok_and(|p| {
        let default_port = if p.https { 443 } else { 80 };
        p.port == default_port && hosts.iter().any(|h| p.host.eq_ignore_ascii_case(h))
    })
}

pub fn is_short_link(url: &str) -> bool {
    host_is(url, &["xhslink.com", "www.xhslink.com"])
}

fn is_note_host(url: &str) -> bool {
    host_is(
        url,
        &["xiaohongshu.com", "www.xiaohongshu.com", "m.xiaohongshu.com"],
    )
}

pub fn is_xiaohongshu_url(url: &str) -> bool {
    is_note_host(url) || is_short_link(url)
}

fn note_target(url: &str) -> Option<ResolvedTarget> {
    if !is_note_host(url) {
        return None;
    }
    let path = http::parse_url(url).ok()?.path.split('#').next()?;
    let (path, query) = path.split_at(path.find('?').unwrap_or(path.len()));
    let path = path.trim_end_matches('/');
    let id = path.strip_prefix("/discovery/item/").or_else(|| path.strip_prefix("/explore/"))?;
    if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let id = id.to_ascii_lowercase();
    Some(ResolvedTarget {
        platform: Platform::Xiaohongshu,
        canonical_url: Some(format!("{HOME}discovery/item/{id}{query}")),
        id,
    })
}

pub fn resolve_url<R: SiteResolver>(url: &str, resolver: &R) -> Result<ResolveOutcome, String> {
    let target = if is_short_link(url) {
        note_target(&resolver.resolve_final_url(url)?)
    } else {
        note_target(url)
    };
    Ok(match target {
        Some(t) => ResolveOutcome::Found(t),
        None => ResolveOutcome::Unsupported("未找到小红书笔记，请从笔记分享菜单复制完整链接。".to_owned()),
    })
}

pub fn fetch_media(target: &ResolvedTarget) -> Result<Vec<MediaItem>, String> {
    let url = target
        .canonical_url
        .as_deref()
        .filter(|u| is_note_host(u))
        .ok_or(UNAVAILABLE)?;
    let resp = http::request(
        "GET",
        url,
        MOBILE_UA,
        &[("Accept-Encoding", "identity")],
        None,
        15_000,
    )
    .map_err(|_| "连接小红书失败，请检查网络后重试。")?;
    if resp.meta.status != 200 || !is_note_host(&resp.meta.final_url) {
        return Err(UNAVAILABLE.to_owned());
    }
    parse_media(&String::from_utf8_lossy(&resp.body), &target.id)
}

pub fn parse_media(html: &str, id: &str) -> Result<Vec<MediaItem>, String> {
    let state = html
        .split_once("window.__INITIAL_STATE__")
        .and_then(|(_, tail)| tail.trim_start().strip_prefix('='))
        .and_then(|tail| tail.split_once("</script>"))
        .map(|(state, _)| state.trim().trim_end_matches(';'))
        .ok_or(UNAVAILABLE)?;
    let root = json::parse_with_undefined(state).map_err(|_| UNAVAILABLE)?;
    let note = root
        .get("noteData")
        .and_then(|v| v.get("data"))
        .and_then(|v| v.get("noteData"))
        .or_else(|| root.get("note")?.get("noteDetailMap")?.get(id)?.get("note"))
        .filter(|n| n.get("noteId").and_then(JsonVal::as_str) == Some(id))
        .ok_or(UNAVAILABLE)?;
    note_media(note)
}

fn media_url(value: &JsonVal) -> Option<String> {
    let raw = value.as_str()?;
    let url = match raw.strip_prefix("http://").or_else(|| raw.strip_prefix("//")) {
        Some(rest) => format!("https://{rest}"),
        None => raw.to_owned(),
    };
    let parsed = http::parse_url(&url).ok()?;
    if parsed.https
        && parsed.port == 443
        && parsed.host.ends_with(".xhscdn.com")
        && parsed
            .host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
    {
        Some(url)
    } else {
        None
    }
}

fn stream_url(media: &JsonVal) -> Option<String> {
    let stream = media.get("stream")?;
    ["h264", "h265", "av1", "h266"].into_iter().find_map(|codec| {
        stream
            .get(codec)?
            .as_arr()?
            .iter()
            .filter_map(|track| {
                if track
                    .get("format")
                    .and_then(JsonVal::as_str)
                    .is_some_and(|f| f != "mp4")
                {
                    return None;
                }
                let url = track
                    .get("masterUrl")
                    .or_else(|| track.get("master_url"))
                    .and_then(media_url)
                    .or_else(|| {
                        track
                            .get("backupUrls")
                            .or_else(|| track.get("backup_urls"))?
                            .as_arr()?
                            .iter()
                            .find_map(media_url)
                    })?;
                let number = |key| track.get(key).and_then(JsonVal::as_u64).unwrap_or(0);
                Some((
                    (number("width").saturating_mul(number("height")), number("size")),
                    url,
                ))
            })
            .max_by_key(|(quality, _)| *quality)
            .map(|(_, url)| url)
    })
}

fn video_url(video: &JsonVal) -> Option<String> {
    video.get("media").and_then(stream_url).or_else(|| {
        let media = json::parse(video.get("mediaV2")?.as_str()?).ok()?;
        stream_url(&media)
    })
}

fn image_url(image: &JsonVal) -> Option<String> {
    let detail = image.get("infoList").and_then(JsonVal::as_arr).unwrap_or(&[]);
    detail
        .iter()
        .filter(|entry| {
            matches!(
                entry.get("imageScene").and_then(JsonVal::as_str),
                Some("H5_DTL" | "WB_DFT")
            )
        })
        .find_map(|entry| media_url(entry.get("url")?))
        .or_else(|| {
            ["urlDefault", "url", "urlPre"]
                .into_iter()
                .find_map(|k| media_url(image.get(k)?))
        })
}

fn note_media(note: &JsonVal) -> Result<Vec<MediaItem>, String> {
    let title = ["title", "desc"]
        .into_iter()
        .filter_map(|key| note.get(key)?.as_str()?.trim().lines().next())
        .find(|s| !s.is_empty())
        .unwrap_or("小红书笔记");
    let item = |url, ext: &str, tag, live_index, count| MediaItem {
        url,
        ext: Some(ext.to_owned()),
        tag,
        desc: title.to_owned(),
        live_index,
        count,
        referer: Some(HOME),
    };
    if note.get("type").and_then(JsonVal::as_str) == Some("video") {
        let url = note
            .get("video")
            .and_then(video_url)
            .ok_or("没有找到完整视频，请确认笔记能播放后重新复制分享链接。")?;
        return Ok(vec![item(url, ".mp4", "video".to_owned(), None, 1)]);
    }
    let images = note
        .get("imageList")
        .and_then(JsonVal::as_arr)
        .filter(|images| !images.is_empty())
        .ok_or(UNAVAILABLE)?;
    let mut items = Vec::with_capacity(images.len());
    for (index, image) in images.iter().enumerate() {
        let i = index + 1;
        let clip = stream_url(image);
        if clip.is_some() || image.get("livePhoto").and_then(JsonVal::as_bool) == Some(true) {
            items.push(item(
                clip.unwrap_or_default(),
                ".mp4",
                format!("live{i:02}"),
                Some(i),
                images.len(),
            ));
        } else {
            let url = image_url(image).unwrap_or_default();
            let path = url.split('?').next().unwrap_or_default().to_ascii_lowercase();
            let ext = if path.ends_with("webp") {
                ".webp"
            } else if path.ends_with("png") {
                ".png"
            } else {
                ".jpg"
            };
            items.push(item(url, ext, format!("img{i:02}"), None, images.len()));
        }
    }
    Ok(items)
}
