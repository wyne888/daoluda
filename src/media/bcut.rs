use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crate::audio::extract_audio_for_bcut;
use crate::http;
use crate::json::{self, JsonVal};

const API_REQ_UPLOAD: &str = "https://member.bilibili.com/x/bcut/rubick-interface/resource/create";
const API_COMMIT_UPLOAD: &str = "https://member.bilibili.com/x/bcut/rubick-interface/resource/create/complete";
const API_CREATE_TASK: &str = "https://member.bilibili.com/x/bcut/rubick-interface/task";
const API_QUERY_RESULT: &str = "https://member.bilibili.com/x/bcut/rubick-interface/task/result";

const BCUT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptResult {
    pub language: String,
    pub full_text: String,
    pub segments: Vec<TranscriptSegment>,
}

pub fn format_srt_timestamp(ms: u64) -> String {
    let millis = ms % 1000;
    let total_secs = ms / 1000;
    let secs = total_secs % 60;
    let total_mins = total_secs / 60;
    let mins = total_mins % 60;
    let hours = total_mins / 60;
    format!("{hours:02}:{mins:02}:{secs:02},{millis:03}")
}

pub fn format_srt(result: &TranscriptResult) -> String {
    let mut out = String::new();
    for (i, seg) in result.segments.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            format_srt_timestamp(seg.start_ms),
            format_srt_timestamp(seg.end_ms),
            seg.text
        ));
    }
    out
}

pub fn parse_bcut_result_json(raw_result: &str) -> Result<TranscriptResult, String> {
    let root = json::parse(raw_result)?;
    let language = root
        .get("language")
        .and_then(JsonVal::as_str)
        .unwrap_or("zh")
        .to_owned();
    let utterances = root.get("utterances").and_then(JsonVal::as_arr).unwrap_or(&[]);
    let mut segments = Vec::with_capacity(utterances.len());
    let mut parts = Vec::with_capacity(utterances.len());
    for u in utterances {
        let text = u.get("transcript").and_then(JsonVal::as_str).unwrap_or("").trim().to_owned();
        if text.is_empty() {
            continue;
        }
        let start_ms = u.get("start_time").and_then(JsonVal::as_u64).unwrap_or(0);
        let end_ms = u.get("end_time").and_then(JsonVal::as_u64).unwrap_or(start_ms);
        parts.push(text.clone());
        segments.push(TranscriptSegment { start_ms, end_ms, text });
    }
    Ok(TranscriptResult { language, full_text: parts.join("\n"), segments })
}

fn sleep_cancellable(total: Duration, cancelled: &AtomicBool) -> Result<(), String> {
    let mut elapsed = Duration::ZERO;
    let step = Duration::from_millis(200);
    while elapsed < total {
        if cancelled.load(Ordering::Relaxed) {
            return Err("cancelled".to_owned());
        }
        let wait = step.min(total - elapsed);
        thread::sleep(wait);
        elapsed += wait;
    }
    Ok(())
}

fn post_json(url: &str, payload: &str) -> Result<JsonVal, String> {
    let resp = http::request(
        "POST",
        url,
        BCUT_UA,
        &[("Content-Type", "application/json")],
        Some(payload.as_bytes()),
        30_000,
    )?;
    if resp.meta.status >= 400 {
        return Err(format!("必剪接口返回 HTTP {}", resp.meta.status));
    }
    let text = String::from_utf8(resp.body).map_err(|e| e.to_string())?;
    let val = json::parse(&text)?;
    if val.get("code").and_then(JsonVal::as_i64) != Some(0) {
        let msg = val.get("message").and_then(JsonVal::as_str).unwrap_or("未知错误");
        return Err(format!("必剪接口错误: {msg}"));
    }
    Ok(val)
}

pub fn transcribe_bytes<F: FnMut(&str)>(
    audio_bytes: &[u8],
    file_type: &str,
    cancelled: &AtomicBool,
    mut on_status: F,
) -> Result<TranscriptResult, String> {
    if audio_bytes.is_empty() {
        return Err("音频内容为空，无法识别字幕。".to_owned());
    }
    on_status("正在申请必剪上传");
    let create_body = format!(
        r#"{{"type":2,"name":{},"size":{},"ResourceFileType":{},"model_id":"8"}}"#,
        json::quote(&format!("audio.{file_type}")),
        audio_bytes.len(),
        json::quote(file_type),
    );
    let req_resp = post_json(API_REQ_UPLOAD, &create_body)?;
    let data = req_resp.get("data").ok_or_else(|| "必剪上传响应缺少 data".to_owned())?;
    let in_boss_key = data.get("in_boss_key").and_then(JsonVal::as_str).ok_or("missing in_boss_key")?;
    let resource_id = data.get("resource_id").and_then(JsonVal::as_str).ok_or("missing resource_id")?;
    let upload_id = data.get("upload_id").and_then(JsonVal::as_str).ok_or("missing upload_id")?;
    let per_size = data.get("per_size").and_then(JsonVal::as_u64).ok_or("missing per_size")? as usize;
    let urls: Vec<&str> = data
        .get("upload_urls")
        .and_then(JsonVal::as_arr)
        .ok_or("missing upload_urls")?
        .iter()
        .filter_map(JsonVal::as_str)
        .collect();
    if urls.is_empty() || per_size == 0 {
        return Err("必剪未返回有效分片地址。".to_owned());
    }

    on_status("正在上传音频到必剪");
    let etags: Vec<String> = thread::scope(|s| {
        let mut handles = Vec::with_capacity(urls.len());
        for (clip, &url) in urls.iter().enumerate() {
            let start = clip * per_size;
            let end = ((clip + 1) * per_size).min(audio_bytes.len());
            let slice = &audio_bytes[start..end];
            handles.push(s.spawn(move || -> Result<String, String> {
                if cancelled.load(Ordering::Relaxed) {
                    return Err("cancelled".to_owned());
                }
                let r = http::request(
                    "PUT",
                    url,
                    BCUT_UA,
                    &[("Content-Type", "application/octet-stream")],
                    Some(slice),
                    60_000,
                )?;
                if r.meta.status >= 400 {
                    return Err(format!("上传分片失败 HTTP {}", r.meta.status));
                }
                Ok(r.meta.etag.trim().trim_matches('"').to_owned())
            }));
        }
        let mut collected = Vec::with_capacity(handles.len());
        for h in handles {
            collected.push(h.join().map_err(|_| "upload thread panicked".to_owned())??);
        }
        Ok::<Vec<String>, String>(collected)
    })?;

    on_status("正在提交必剪识别任务");
    let commit_body = format!(
        r#"{{"InBossKey":{},"ResourceId":{},"Etags":{},"UploadId":{},"model_id":"8"}}"#,
        json::quote(in_boss_key),
        json::quote(resource_id),
        json::quote(&etags.join(",")),
        json::quote(upload_id),
    );
    let commit_resp = post_json(API_COMMIT_UPLOAD, &commit_body)?;
    let download_url = commit_resp
        .get("data")
        .and_then(|d| d.get("download_url"))
        .and_then(JsonVal::as_str)
        .ok_or("missing download_url")?;

    let task_body = format!(r#"{{"resource":{},"model_id":"8"}}"#, json::quote(download_url));
    let task_resp = post_json(API_CREATE_TASK, &task_body)?;
    let task_id = task_resp
        .get("data")
        .and_then(|d| d.get("task_id"))
        .and_then(JsonVal::as_str)
        .ok_or("missing task_id")?;

    let query_url = format!("{API_QUERY_RESULT}?model_id=7&task_id={task_id}");
    let mut poll_secs = 4u64;
    let mut streak_412 = 0u32;
    for attempt in 1..=200 {
        sleep_cancellable(Duration::from_secs(poll_secs), cancelled)?;
        on_status(&format!("必剪语音识别中 ({attempt})"));
        let resp = http::request("GET", &query_url, BCUT_UA, &[], None, 20_000)?;
        if resp.meta.status == 412 {
            streak_412 += 1;
            if streak_412 >= 8 {
                return Err("必剪接口持续限流（HTTP 412），请几分钟后重试。".to_owned());
            }
            poll_secs = (poll_secs + 6).min(30);
            on_status(&format!("必剪接口限流，{poll_secs}秒后重试"));
            continue;
        }
        streak_412 = 0;
        if resp.meta.status >= 400 {
            return Err(format!("查询必剪结果失败 HTTP {}", resp.meta.status));
        }
        let text = String::from_utf8(resp.body).map_err(|e| e.to_string())?;
        let val = json::parse(&text)?;
        if val.get("code").and_then(JsonVal::as_i64) != Some(0) {
            continue;
        }
        let Some(qdata) = val.get("data") else { continue };
        match qdata.get("state").and_then(JsonVal::as_i64) {
            Some(4) => {
                let raw_result = qdata.get("result").and_then(JsonVal::as_str).unwrap_or("{}");
                return parse_bcut_result_json(raw_result);
            }
            Some(3) => return Err("必剪语音识别任务失败。".to_owned()),
            _ => {}
        }
    }
    Err("必剪语音识别超时。".to_owned())
}

pub fn transcribe_media_file<F: FnMut(&str)>(
    media_path: &Path,
    base_dir: &Path,
    cancelled: &AtomicBool,
    mut on_status: F,
) -> Result<(PathBuf, PathBuf, TranscriptResult), String> {
    on_status("正在提取音频");
    let extracted = extract_audio_for_bcut(media_path, base_dir)?;
    let result = transcribe_bytes(&extracted.bytes, extracted.file_type, cancelled, on_status)?;
    let (srt_path, txt_path) = write_subtitles(media_path, &result)?;
    Ok((srt_path, txt_path, result))
}

pub fn write_subtitles(media_path: &Path, result: &TranscriptResult) -> Result<(PathBuf, PathBuf), String> {
    let srt_path = media_path.with_extension("srt");
    let txt_path = media_path.with_extension("txt");
    write_atomic(&srt_path, format_srt(result).as_bytes())?;
    write_atomic(&txt_path, result.full_text.as_bytes())?;
    Ok((srt_path, txt_path))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    fs::write(&tmp, bytes).map_err(|e| format!("写入字幕失败: {e}"))?;
    let _ = fs::remove_file(path);
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("保存字幕失败: {e}")
    })
}
