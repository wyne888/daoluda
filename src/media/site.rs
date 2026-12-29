use std::path::Path;

use crate::douyin;
use crate::http;
use crate::json::JsonVal;
use crate::twitter;
use crate::wechat;
use crate::xiaohongshu;

pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const MOBILE_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Douyin,
    Twitter,
    Xiaohongshu,
    Wechat,
    LocalMedia,
}

impl Platform {
    pub const fn default_stem(self) -> &'static str {
        match self {
            Self::Douyin => "douyin",
            Self::Twitter => "twitter",
            Self::Xiaohongshu => "xiaohongshu",
            Self::Wechat => "公众号文章",
            Self::LocalMedia => "local",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaItem {
    pub url: String,
    pub ext: Option<String>,
    pub tag: String,
    pub desc: String,
    pub live_index: Option<usize>,
    pub count: usize,
    pub referer: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub platform: Platform,
    pub id: String,
    pub canonical_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveOutcome {
    Found(ResolvedTarget),
    Unsupported(String),
    Unrecognized,
}

pub trait SiteResolver {
    fn resolve_final_url(&self, url: &str) -> Result<String, String>;

    fn fetch_douyin_share(&self, aweme_id: &str) -> Result<Option<JsonVal>, String> {
        let _ = aweme_id;
        Ok(None)
    }

    fn fetch_twitter_detail(&self, tweet_id: &str) -> Result<JsonVal, String> {
        let _ = tweet_id;
        Err("未提供 X 推文解析器".to_owned())
    }

    fn fetch_xiaohongshu_media(&self, _target: &ResolvedTarget) -> Result<Vec<MediaItem>, String> {
        Err("未提供小红书笔记解析器".to_owned())
    }

    fn fetch_xiaohongshu_note(&self, target: &ResolvedTarget) -> Result<xiaohongshu::NoteContent, String> {
        Ok(xiaohongshu::NoteContent {
            items: self.fetch_xiaohongshu_media(target)?,
            text: None,
        })
    }
}

pub struct WinHttpResolver;

impl SiteResolver for WinHttpResolver {
    fn resolve_final_url(&self, url: &str) -> Result<String, String> {
        let ua = if xiaohongshu::is_short_link(url) { MOBILE_UA } else { UA };
        let resp = http::request("GET", url, ua, &[], None, 15_000)?;
        Ok(resp.meta.final_url)
    }

    fn fetch_douyin_share(&self, aweme_id: &str) -> Result<Option<JsonVal>, String> {
        let url = format!("https://www.iesdouyin.com/share/video/{aweme_id}/");
        let resp = http::request("GET", &url, MOBILE_UA, &[], None, 15_000)?;
        if resp.meta.status >= 400 {
            return Ok(None);
        }
        let html = String::from_utf8_lossy(&resp.body);
        Ok(douyin::parse_router_data_detail(&html))
    }

    fn fetch_twitter_detail(&self, tweet_id: &str) -> Result<JsonVal, String> {
        twitter::fetch_tweet_detail(tweet_id)
    }

    fn fetch_xiaohongshu_media(&self, target: &ResolvedTarget) -> Result<Vec<MediaItem>, String> {
        xiaohongshu::fetch_media(target)
    }

    fn fetch_xiaohongshu_note(&self, target: &ResolvedTarget) -> Result<xiaohongshu::NoteContent, String> {
        xiaohongshu::fetch_note(target)
    }
}

pub fn strip_local_path(text: &str) -> &str {
    let trimmed = text.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    }
}

pub fn is_supported_media_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "m4a" | "mp3" | "aac" | "mkv" | "mov" | "webm" | "wav" | "flac" | "ogg"
    )
}

pub fn looks_like_local_path(text: &str) -> bool {
    let cleaned = strip_local_path(text);
    if cleaned.len() < 3 {
        return false;
    }
    let bytes = cleaned.as_bytes();
    let has_drive = bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let has_unc = cleaned.starts_with(r"\\");
    has_drive || has_unc || ((cleaned.contains('\\') || cleaned.contains('/')) && is_supported_media_ext(Path::new(cleaned)))
}

fn is_existing_local_media(text: &str) -> bool {
    let cleaned = strip_local_path(text);
    !cleaned.is_empty() && Path::new(cleaned).is_file() && is_supported_media_ext(Path::new(cleaned))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DetectedPlatforms {
    pub douyin: bool,
    pub wechat: bool,
    pub xiaohongshu: bool,
    pub twitter: bool,
    pub local_media: bool,
}

impl DetectedPlatforms {
    pub const fn any(self) -> bool {
        self.douyin || self.wechat || self.xiaohongshu || self.twitter || self.local_media
    }

    pub const fn only_local_media(self) -> bool {
        self.local_media && !self.douyin && !self.wechat && !self.xiaohongshu && !self.twitter
    }
}

pub fn detect_input_platforms(text: &str) -> DetectedPlatforms {
    let mut out = DetectedPlatforms::default();
    for item in download_inputs(text) {
        if wechat::is_article_host(&item) {
            out.wechat = true;
        } else if xiaohongshu::is_xiaohongshu_url(&item) {
            out.xiaohongshu = true;
        } else if douyin::is_douyin_url(&item) {
            out.douyin = true;
        } else if twitter::is_twitter_url(&item) {
            out.twitter = true;
        } else if looks_like_local_path(&item) {
            out.local_media = true;
        } else if crate::douyin_article::looks_like_douyin_command(&item)
            || ((6..=20).contains(&item.len()) && item.bytes().all(|b| b.is_ascii_digit()))
        {
            out.douyin = true;
        }
    }
    out
}

pub fn has_wechat_input(text: &str) -> bool {
    detect_input_platforms(text).wechat
}

pub fn looks_like_supported_input(text: &str) -> bool {
    douyin::looks_like_douyin(text)
        || twitter::looks_like_twitter(text)
        || extract_links(text).iter().any(|url| xiaohongshu::is_xiaohongshu_url(url) || wechat::is_article_host(url))
        || text.lines().any(is_existing_local_media)
}

pub fn extract_links(text: &str) -> Vec<String> {
    let normalized = text
        .replace("https\\://", "https://")
        .replace("http\\://", "http://")
        .replace("HTTPS\\://", "https://")
        .replace("HTTP\\://", "http://");
    let mut links = Vec::new();
    let lower = normalized.to_ascii_lowercase();
    let mut pos = 0;
    while pos < lower.len() {
        let next = match (lower[pos..].find("https://"), lower[pos..].find("http://")) {
            (Some(a), Some(b)) => pos + a.min(b),
            (Some(a), None) => pos + a,
            (None, Some(b)) => pos + b,
            (None, None) => break,
        };
        let end = normalized[next..]
            .find(|c: char| {
                c.is_whitespace()
                    || matches!(c, '<' | '>' | '"' | '\'' | '，' | '。' | '；' | '、' | '！' | '？' | '【' | '】')
            })
            .map_or(normalized.len(), |e| next + e);
        let candidate = &normalized[next..end];
        let cleaned = candidate.split_once("](")
            .filter(|(label, href)| href.trim_end_matches(')') == *label)
            .map_or(candidate, |(label, _)| label)
            .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | ')' | ']' | '}' | '\u{200b}' | '）' | '】'));
        if !cleaned.is_empty() {
            links.push(cleaned.replace("\\.", "."));
        }
        pos = end.max(next + 7);
    }
    links
}

pub fn download_inputs(text: &str) -> Vec<String> {
    let mut items = Vec::new();
    for line in text.lines() {
        let line_links = extract_links(line);
        if !line_links.is_empty() {
            items.extend(line_links);
            continue;
        }
        let cleaned = strip_local_path(line);
        if (6..=20).contains(&cleaned.len()) && cleaned.bytes().all(|b| b.is_ascii_digit()) {
            items.push(cleaned.to_owned());
        } else if looks_like_local_path(cleaned) {
            items.push(cleaned.to_owned());
        } else if crate::douyin_article::looks_like_douyin_command(cleaned) {
            items.push(cleaned.to_owned());
        }
    }
    if !items.is_empty() {
        return items;
    }
    text.lines()
        .map(strip_local_path)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn resolve_target<R: SiteResolver>(text: &str, resolver: &R) -> Result<ResolveOutcome, String> {
    let links = extract_links(text);
    for url in &links {
        if wechat::is_article_host(url) {
            return Ok(wechat::resolve_url(url));
        }
        if xiaohongshu::is_xiaohongshu_url(url) {
            return xiaohongshu::resolve_url(url, resolver);
        }
        if douyin::is_douyin_url(url) {
            let outcome = douyin::resolve_url(url, resolver)?;
            if !matches!(outcome, ResolveOutcome::Unrecognized) {
                return Ok(outcome);
            }
            continue;
        }
        if twitter::is_twitter_url(url) {
            let outcome = twitter::resolve_url(url, resolver)?;
            if !matches!(outcome, ResolveOutcome::Unrecognized) {
                return Ok(outcome);
            }
            continue;
        }
    }
    if links.is_empty() {
        let cleaned = strip_local_path(text);
        if !cleaned.is_empty() {
            let path = Path::new(cleaned);
            if path.is_file() {
                if is_supported_media_ext(path) {
                    return Ok(ResolveOutcome::Found(ResolvedTarget {
                        platform: Platform::LocalMedia,
                        id: cleaned.to_owned(),
                        canonical_url: None,
                    }));
                }
                return Ok(ResolveOutcome::Unsupported(
                    "仅支持音视频文件提取字幕（如 mp4、mp3、m4a、aac、mkv、mov）。".to_owned(),
                ));
            }
            if looks_like_local_path(cleaned) {
                return Ok(ResolveOutcome::Unsupported(
                    "找不到该本地文件，请确认文件路径是否存在。".to_owned(),
                ));
            }
        }
        if let Some(title) = crate::douyin_article::extract_command_title(text) {
            return Ok(ResolveOutcome::Found(ResolvedTarget {
                platform: Platform::Douyin,
                id: format!("{}{title}", crate::douyin_article::SEARCH_TARGET_PREFIX),
                canonical_url: None,
            }));
        }
        if crate::douyin_article::looks_like_douyin_command(text) {
            return Ok(ResolveOutcome::Unsupported(
                "未在抖音口令中识别到文章标题，请粘贴完整的分享口令。".to_owned(),
            ));
        }
        if let Some(id) = douyin::extract_bare_id(text) {
            return Ok(ResolveOutcome::Found(ResolvedTarget {
                platform: Platform::Douyin,
                id,
                canonical_url: None,
            }));
        }
    }
    Ok(ResolveOutcome::Unrecognized)
}

pub fn safe_name_for(
    text: &str,
    item_id: &str,
    tag: &str,
    ext: &str,
    index: usize,
    fallback_stem: &str,
) -> String {
    let cleaned: String = text
        .chars()
        .filter(|&c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                && !((c as u32) <= 0x1F
                    || (0x2000..=0x206F).contains(&(c as u32))
                    || matches!(c, '\u{2028}' | '\u{2029}'))
        })
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    let capped: String = trimmed.chars().take(60).collect();
    let stem = capped.trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() { fallback_stem } else { stem };
    let suffix = if index > 0 { format!("-{index}") } else { String::new() };
    let id_tail = if item_id.len() > 8 { &item_id[item_id.len() - 8..] } else { item_id };
    let tag_part = if tag == "video" { "" } else { tag };
    format!("{stem}{suffix}_{id_tail}{tag_part}{ext}")
}
