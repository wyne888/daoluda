use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use crate::http::{self, ResponseMeta};
use crate::site::{MOBILE_UA, UA};
use crate::xiaohongshu;

fn ua_for(url: &str) -> &'static str {
    if url.contains("snssdk.com") { MOBILE_UA } else { UA }
}

fn build_headers<'a>(referer: Option<&'a str>, range: Option<&'a str>) -> Vec<(&'static str, &'a str)> {
    let mut headers = Vec::with_capacity(3);
    if let Some(r) = referer {
        headers.push(("Referer", r));
    }
    headers.push(("Accept-Encoding", "identity"));
    if let Some(rng) = range {
        headers.push(("Range", rng));
    }
    headers
}

fn check_media_response(meta: &ResponseMeta) -> Result<(), String> {
    if meta.status >= 400 {
        return Err(format!("HTTP {}", meta.status));
    }
    let kind = meta.content_type.to_ascii_lowercase();
    if kind.starts_with("text/") || kind.starts_with("application/json") {
        return Err("服务器没有返回媒体文件，请重新复制作品链接后重试。".to_owned());
    }
    Ok(())
}

fn audio_ext_from_url(url: &str) -> Option<&'static str> {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    for ext in [".mp3", ".m4a", ".aac", ".ogg", ".flac", ".wav"] {
        if path.ends_with(ext) {
            return Some(ext);
        }
    }
    None
}

pub fn detect_audio_extension(url: &str, referer: Option<&str>) -> Result<&'static str, String> {
    let headers = build_headers(referer, Some("bytes=0-15"));
    let resp = http::request("GET", url, ua_for(url), &headers, None, 15_000)?;
    check_media_response(&resp.meta)?;
    if resp.body.len() >= 8 && &resp.body[4..8] == b"ftyp" {
        return Ok(".m4a");
    }
    if resp.body.starts_with(b"ID3") {
        return Ok(".mp3");
    }
    if resp.body.len() >= 2 && resp.body[0] == 0xFF {
        if (resp.body[1] & 0xF6) == 0xF0 {
            return Ok(".aac");
        }
        if (resp.body[1] & 0xE0) == 0xE0 && (resp.body[1] & 0x06) != 0 {
            return Ok(".mp3");
        }
    }
    if resp.body.starts_with(b"OggS") {
        return Ok(".ogg");
    }
    if resp.body.starts_with(b"fLaC") {
        return Ok(".flac");
    }
    if resp.body.len() >= 12 && &resp.body[0..4] == b"RIFF" && &resp.body[8..12] == b"WAVE" {
        return Ok(".wav");
    }
    let ct = resp.meta.content_type.to_ascii_lowercase();
    if ct.starts_with("audio/mpeg") {
        return Ok(".mp3");
    }
    if ct.starts_with("audio/mp4") || ct.starts_with("audio/x-m4a") {
        return Ok(".m4a");
    }
    if ct.starts_with("audio/aac") {
        return Ok(".aac");
    }
    if let Some(ext) = audio_ext_from_url(&resp.meta.final_url).or_else(|| audio_ext_from_url(url)) {
        return Ok(ext);
    }
    Err("无法识别背景音乐格式，请重新复制作品链接后重试。".to_owned())
}

fn probe_total_size(url: &str, referer: Option<&str>) -> Result<u64, String> {
    let headers = build_headers(referer, Some("bytes=0-0"));
    let resp = http::request("GET", url, ua_for(url), &headers, None, 25_000)?;
    check_media_response(&resp.meta)?;
    if resp.meta.status == 206 {
        if let Some(total) = resp
            .meta
            .content_range
            .rsplit('/')
            .next()
            .and_then(|s| s.trim().parse::<u64>().ok())
        {
            return Ok(total);
        }
    }
    Ok(0)
}

pub fn download_file<F>(
    url: &str,
    referer: Option<&str>,
    path: &Path,
    workers: usize,
    cancelled: &AtomicBool,
    on_bytes: F,
) -> Result<(u64, bool), String>
where
    F: Fn(u64, u64) + Sync,
{
    let single_image = referer == Some(xiaohongshu::HOME)
        && matches!(path.extension().and_then(|e| e.to_str()), Some("jpg" | "png" | "webp"));
    let total = if single_image { 0 } else { probe_total_size(url, referer)? };
    if total > 0 && fs::metadata(path).map(|m| m.len()).unwrap_or(0) == total {
        return Ok((total, true));
    }

    let tmp = Path::new(&format!("{}.part", path.display())).to_path_buf();
    let res = if total == 0 {
        download_single(url, referer, path, &tmp, cancelled, &on_bytes)
    } else {
        download_ranged(url, referer, &tmp, total, workers.max(1), cancelled, &on_bytes)
            .map(|n| (n, false))
    };

    match res {
        Ok((size, true)) => {
            let _ = fs::remove_file(&tmp);
            Ok((size, true))
        }
        Ok((size, false)) => {
            if size == 0 || (total > 0 && size != total) {
                let _ = fs::remove_file(&tmp);
                return Err("文件不完整，请重试。".to_owned());
            }
            if cancelled.load(Ordering::Relaxed) {
                let _ = fs::remove_file(&tmp);
                return Err("cancelled".to_owned());
            }
            let _ = fs::remove_file(path);
            fs::rename(&tmp, path).map_err(|e| {
                let _ = fs::remove_file(&tmp);
                format!("保存文件失败: {e}")
            })?;
            Ok((size, false))
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn download_single<F: Fn(u64, u64)>(
    url: &str,
    referer: Option<&str>,
    final_path: &Path,
    tmp: &Path,
    cancelled: &AtomicBool,
    on_bytes: &F,
) -> Result<(u64, bool), String> {
    let mut file: Option<File> = None;
    let mut done = 0u64;
    let mut already_size = 0u64;
    let headers = build_headers(referer, None);

    let meta = http::request_stream(
        "GET",
        url,
        ua_for(url),
        &headers,
        None,
        60_000,
        |meta, chunk| {
            check_media_response(meta)?;
            if file.is_none() {
                if let Some(cl) = meta.content_length.filter(|&c| c > 0) {
                    if fs::metadata(final_path).map(|m| m.len()).unwrap_or(0) == cl {
                        already_size = cl;
                        return Err("__ALREADY__".to_owned());
                    }
                }
                file = Some(File::create(tmp).map_err(|e| e.to_string())?);
            }
            if cancelled.load(Ordering::Relaxed) {
                return Err("cancelled".to_owned());
            }
            file.as_mut().unwrap().write_all(chunk).map_err(|e| e.to_string())?;
            done += chunk.len() as u64;
            on_bytes(done, meta.content_length.unwrap_or(0));
            Ok(())
        },
    );

    match meta {
        Err(e) if e == "__ALREADY__" => Ok((already_size, true)),
        Err(e) => Err(e),
        Ok(m) => {
            check_media_response(&m)?;
            if m.status != 200 || m.content_length.is_some_and(|len| len != done) {
                return Err("文件不完整，请重试。".to_owned());
            }
            Ok((done, false))
        }
    }
}

fn download_ranged<F: Fn(u64, u64) + Sync>(
    url: &str,
    referer: Option<&str>,
    tmp: &Path,
    total: u64,
    workers: usize,
    cancelled: &AtomicBool,
    on_bytes: &F,
) -> Result<u64, String> {
    {
        let f = File::create(tmp).map_err(|e| e.to_string())?;
        f.set_len(total).map_err(|e| e.to_string())?;
    }
    let n = if total > 8 * 1024 * 1024 { workers } else { 1 };
    let step = total.div_ceil(n as u64);
    let part_done: Vec<AtomicU64> = (0..n).map(|_| AtomicU64::new(0)).collect();

    thread::scope(|s| {
        let mut handles = Vec::with_capacity(n);
        for i in 0..n {
            let lo = i as u64 * step;
            let hi = (total - 1).min((i as u64 + 1) * step - 1);
            let done_ref = &part_done;
            handles.push(s.spawn(move || {
                fetch_slice(url, referer, tmp, lo, hi, total, i, done_ref, cancelled, on_bytes)
            }));
        }
        let mut sum = 0u64;
        for h in handles {
            sum += h.join().map_err(|_| "download worker panicked".to_owned())??;
        }
        Ok(sum)
    })
}

fn fetch_slice<F: Fn(u64, u64)>(
    url: &str,
    referer: Option<&str>,
    tmp: &Path,
    lo: u64,
    hi: u64,
    total: u64,
    slot: usize,
    part_done: &[AtomicU64],
    cancelled: &AtomicBool,
    on_bytes: &F,
) -> Result<u64, String> {
    let want = hi - lo + 1;
    let range_hdr = format!("bytes={lo}-{hi}");
    let headers = build_headers(referer, Some(&range_hdr));
    let mut last_err = String::new();

    for _ in 0..3 {
        part_done[slot].store(0, Ordering::Relaxed);
        let mut got = 0u64;
        let mut file = OpenOptions::new().write(true).open(tmp).map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(lo)).map_err(|e| e.to_string())?;

        let attempt = http::request_stream(
            "GET",
            url,
            ua_for(url),
            &headers,
            None,
            60_000,
            |meta, chunk| {
                check_media_response(meta)?;
                if meta.status != 200 && meta.status != 206 {
                    return Err(format!("HTTP {}", meta.status));
                }
                if lo != 0 && meta.status != 206 {
                    return Err("服务端未按 Range 返回".to_owned());
                }
                if cancelled.load(Ordering::Relaxed) {
                    return Err("cancelled".to_owned());
                }
                file.write_all(chunk).map_err(|e| e.to_string())?;
                got += chunk.len() as u64;
                part_done[slot].store(got, Ordering::Relaxed);
                let sum: u64 = part_done.iter().map(|a| a.load(Ordering::Relaxed)).sum();
                on_bytes(sum, total);
                Ok(())
            },
        );
        match attempt {
            Ok(_) if got == want => return Ok(got),
            Ok(_) => last_err = format!("分片 {lo}-{hi} 只拿到 {got} 字节"),
            Err(e) if e == "cancelled" => return Err(e),
            Err(e) => last_err = e,
        }
        thread::sleep(Duration::from_secs(1));
    }
    Err(format!("分片 {lo}-{hi} 失败: {last_err}"))
}
