use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::http;
use crate::json::{self, JsonVal};
use crate::site::{safe_name_for, MediaItem, Platform, ResolveOutcome, ResolvedTarget, SiteResolver, MOBILE_UA};

pub(crate) const HOME: &str = "https://www.xiaohongshu.com/";
const UNAVAILABLE: &str = "无法读取小红书笔记，请确认笔记公开可见，再重新复制完整分享链接。";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum XiaohongshuMode {
    #[default]
    Media,
    TextOnly,
    Both,
}

impl XiaohongshuMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Media => "media",
            Self::TextOnly => "text",
            Self::Both => "both",
        }
    }

    pub fn from_config_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "media" => Some(Self::Media),
            "text" => Some(Self::TextOnly),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub const fn wants_media(self) -> bool {
        matches!(self, Self::Media | Self::Both)
    }

    pub const fn wants_text(self) -> bool {
        matches!(self, Self::TextOnly | Self::Both)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteText {
    pub title: String,
    pub author: String,
    pub published: String,
    pub ip_location: String,
    pub body: String,
    pub tags: Vec<String>,
    pub source_url: String,
}

impl NoteText {
    pub fn file_stem(&self) -> &str {
        if !self.title.is_empty() {
            return &self.title;
        }
        self.body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("小红书笔记")
    }

    pub fn format_txt(&self) -> String {
        let mut out = String::new();
        if !self.title.is_empty() {
            out.push_str("标题：");
            out.push_str(&self.title);
            out.push('\n');
        }
        if !self.author.is_empty() {
            out.push_str("作者：");
            out.push_str(&self.author);
            if !self.ip_location.is_empty() {
                out.push_str("（");
                out.push_str(&self.ip_location);
                out.push('）');
            }
            out.push('\n');
        }
        if !self.published.is_empty() {
            out.push_str("时间：");
            out.push_str(&self.published);
            out.push('\n');
        }
        if !self.source_url.is_empty() {
            out.push_str("链接：");
            out.push_str(&self.source_url);
            out.push('\n');
        }
        if !out.is_empty() {
            out.push('\n');
        }
        if !self.body.is_empty() {
            out.push_str(&self.body);
            out.push('\n');
        }
        if !self.tags.is_empty() {
            let missing: Vec<String> = self
                .tags
                .iter()
                .filter(|t| !self.body.contains(t.as_str()))
                .map(|t| format!("#{t}"))
                .collect();
            if !missing.is_empty() {
                if !self.body.is_empty() {
                    out.push('\n');
                }
                out.push_str("话题：");
                out.push_str(&missing.join(" "));
                out.push('\n');
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteContent {
    pub items: Vec<MediaItem>,
    pub text: Option<NoteText>,
}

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
    let note = fetch_note(target)?;
    if note.items.is_empty() {
        return Err(UNAVAILABLE.to_owned());
    }
    Ok(note.items)
}

pub fn fetch_note(target: &ResolvedTarget) -> Result<NoteContent, String> {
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
    parse_note(&String::from_utf8_lossy(&resp.body), &target.id, Some(url))
}

pub fn parse_media(html: &str, id: &str) -> Result<Vec<MediaItem>, String> {
    let note = parse_note(html, id, None)?;
    if note.items.is_empty() {
        return Err(UNAVAILABLE.to_owned());
    }
    Ok(note.items)
}

pub fn parse_note(html: &str, id: &str, source_url: Option<&str>) -> Result<NoteContent, String> {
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
    let text = extract_note_text(note, source_url);
    let items = note_media(note).unwrap_or_default();
    if items.is_empty() && text.is_none() {
        return Err(UNAVAILABLE.to_owned());
    }
    Ok(NoteContent { items, text })
}

fn clean_xhs_body(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace("[话题]#", "")
        .trim()
        .to_owned()
}

pub(crate) fn format_unix_cn(secs: u64) -> String {
    let local = secs.saturating_add(8 * 3600);
    let days = (local / 86_400) as i64;
    let sod = local % 86_400;
    let hour = sod / 3600;
    let min = (sod % 3600) / 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}")
}

fn format_timestamp_val(val: &JsonVal) -> Option<String> {
    if let Some(n) = val.as_u64() {
        let secs = if n > 10_000_000_000 { n / 1000 } else { n };
        if secs > 946_684_800 {
            return Some(format_unix_cn(secs));
        }
    }
    if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(n) = s.parse::<u64>() {
            let secs = if n > 10_000_000_000 { n / 1000 } else { n };
            if secs > 946_684_800 {
                return Some(format_unix_cn(secs));
            }
        }
        return Some(s.to_owned());
    }
    None
}

fn extract_note_text(note: &JsonVal, source_url: Option<&str>) -> Option<NoteText> {
    let title = note
        .get("title")
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let body = clean_xhs_body(note.get("desc").and_then(JsonVal::as_str).unwrap_or(""));
    let author = note
        .get("user")
        .and_then(|u| u.get("nickname").or_else(|| u.get("nickName")))
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let ip_location = note
        .get("ipLocation")
        .or_else(|| note.get("ip_location"))
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let published = note
        .get("time")
        .and_then(format_timestamp_val)
        .or_else(|| note.get("lastUpdateTime").and_then(format_timestamp_val))
        .unwrap_or_default();
    let mut tags = Vec::new();
    if let Some(list) = note.get("tagList").and_then(JsonVal::as_arr) {
        for tag in list {
            if let Some(name) = tag.get("name").and_then(JsonVal::as_str).map(str::trim) {
                if !name.is_empty() && !tags.iter().any(|t| t == name) {
                    tags.push(name.to_owned());
                }
            }
        }
    }
    if title.is_empty() && body.is_empty() && tags.is_empty() {
        return None;
    }
    Some(NoteText {
        title,
        author,
        published,
        ip_location,
        body,
        tags,
        source_url: source_url.unwrap_or("").to_owned(),
    })
}

pub fn save_note_text(
    text: &NoteText,
    id: &str,
    out_dir: &Path,
    cancelled: &AtomicBool,
) -> Result<(String, u64, bool), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("cancelled".to_owned());
    }
    let name = safe_name_for(text.file_stem(), id, "", ".txt", 0, Platform::Xiaohongshu.default_stem());
    let path = out_dir.join(&name);
    let data = text.format_txt().into_bytes();
    if let Ok(existing) = fs::read(&path) {
        if existing == data {
            return Ok((name, existing.len() as u64, true));
        }
    }
    let part = Path::new(&format!("{}.part", path.display())).to_path_buf();
    let mut file = File::create(&part).map_err(|e| format!("无法创建正文文件: {e}"))?;
    file.write_all(&data).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("写入正文失败: {e}")
    })?;
    drop(file);
    if cancelled.load(Ordering::Relaxed) {
        let _ = fs::remove_file(&part);
        return Err("cancelled".to_owned());
    }
    let _ = fs::remove_file(&path);
    fs::rename(&part, &path).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("保存正文失败: {e}")
    })?;
    Ok((name, data.len() as u64, false))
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
