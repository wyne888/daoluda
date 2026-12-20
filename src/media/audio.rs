use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct ExtractedAudio {
    pub bytes: Vec<u8>,
    pub file_type: &'static str,
}

pub fn extract_audio_for_bcut(media_path: &Path, base_dir: &Path) -> Result<ExtractedAudio, String> {
    let ext = media_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "mp3" => {
            return Ok(ExtractedAudio {
                bytes: fs::read(media_path).map_err(|e| format!("读取音频失败: {e}"))?,
                file_type: "mp3",
            });
        }
        "aac" => {
            return Ok(ExtractedAudio {
                bytes: fs::read(media_path).map_err(|e| format!("读取音频失败: {e}"))?,
                file_type: "aac",
            });
        }
        "m4a" => {
            let raw = fs::read(media_path).map_err(|e| format!("读取音频失败: {e}"))?;
            if let Ok(aac) = demux_mp4_to_adts_aac(&raw) {
                return Ok(ExtractedAudio { bytes: aac, file_type: "aac" });
            }
            return Ok(ExtractedAudio { bytes: raw, file_type: "m4a" });
        }
        _ => {}
    }

    let raw = fs::read(media_path).map_err(|e| format!("读取视频失败: {e}"))?;
    if let Ok(aac) = demux_mp4_to_adts_aac(&raw) {
        return Ok(ExtractedAudio { bytes: aac, file_type: "aac" });
    }

    extract_via_ffmpeg(media_path, base_dir)
}

fn find_ffmpeg(base_dir: &Path) -> Option<PathBuf> {
    let local = base_dir.join("ffmpeg.exe");
    if local.is_file() {
        return Some(local);
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let p = dir.join("ffmpeg.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn extract_via_ffmpeg(media_path: &Path, base_dir: &Path) -> Result<ExtractedAudio, String> {
    let ffmpeg = find_ffmpeg(base_dir).ok_or_else(|| {
        "视频不含可直接提取的 AAC 音轨，且未找到 ffmpeg.exe 用于转码。".to_owned()
    })?;
    let tmp = std::env::temp_dir().join(format!(
        "daoluda_asr_{}.mp3",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let status = Command::new(&ffmpeg)
        .args(["-y", "-i"])
        .arg(media_path)
        .args(["-vn", "-ar", "16000", "-ac", "1", "-b:a", "64k"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("ffmpeg 启动失败: {e}"))?;
    if !status.success() {
        let _ = fs::remove_file(&tmp);
        return Err("ffmpeg 提取音频失败。".to_owned());
    }
    let bytes = fs::read(&tmp).map_err(|e| format!("读取提取音频失败: {e}"))?;
    let _ = fs::remove_file(&tmp);
    Ok(ExtractedAudio { bytes, file_type: "mp3" })
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

fn read_u64(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

fn iter_boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 8 <= data.len() {
        let size32 = u32::from_be_bytes(data[off..off + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[off + 4..off + 8].try_into().unwrap();
        let (hdr, size) = if size32 == 1 {
            let Some(s64) = read_u64(data, off + 8) else { break };
            (16usize, s64 as usize)
        } else if size32 == 0 {
            (8usize, data.len() - off)
        } else {
            (8usize, size32)
        };
        if size < hdr || off + size > data.len() {
            break;
        }
        out.push((kind, &data[off + hdr..off + size]));
        off += size;
    }
    out
}

fn find_box<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    iter_boxes(data).into_iter().find(|(k, _)| k == tag).map(|(_, b)| b)
}

fn parse_aac_config(stsd: &[u8]) -> Option<(u8, u8, u8)> {
    let entries = stsd.get(8..)?;
    let mp4a = find_box(entries, b"mp4a")?;
    let sub = mp4a.get(28..)?;
    let esds = find_box(sub, b"esds")?;
    let body = esds.get(4..)?;
    let mut i = 0usize;
    while i < body.len() {
        let tag = body[i];
        i += 1;
        let mut len = 0usize;
        for _ in 0..4 {
            let b = *body.get(i)?;
            i += 1;
            len = (len << 7) | ((b & 0x7F) as usize);
            if (b & 0x80) == 0 {
                break;
            }
        }
        match tag {
            0x03 => {
                let flags = *body.get(i + 2)?;
                i += 3;
                if (flags & 0x80) != 0 {
                    i += 2;
                }
                if (flags & 0x40) != 0 {
                    let url_len = *body.get(i)? as usize;
                    i += 1 + url_len;
                }
                if (flags & 0x20) != 0 {
                    i += 2;
                }
            }
            0x04 => i += 13,
            0x05 => {
                let b0 = *body.get(i)?;
                let b1 = *body.get(i + 1)?;
                let obj_type = (b0 >> 3) & 0x1F;
                let freq_idx = ((b0 & 0x07) << 1) | (b1 >> 7);
                let chan_cfg = (b1 >> 3) & 0x0F;
                if obj_type == 0 || freq_idx >= 13 || chan_cfg == 0 {
                    return None;
                }
                let profile = if obj_type <= 4 { obj_type - 1 } else { 1 };
                return Some((profile, freq_idx, chan_cfg));
            }
            _ => i += len,
        }
    }
    None
}

pub fn demux_mp4_to_adts_aac(data: &[u8]) -> Result<Vec<u8>, String> {
    let moov = find_box(data, b"moov").ok_or_else(|| "no moov box".to_owned())?;
    for (kind, trak) in iter_boxes(moov) {
        if &kind != b"trak" {
            continue;
        }
        let Some(mdia) = find_box(trak, b"mdia") else { continue };
        let Some(hdlr) = find_box(mdia, b"hdlr") else { continue };
        if hdlr.get(8..12) != Some(b"soun") {
            continue;
        }
        let Some(minf) = find_box(mdia, b"minf") else { continue };
        let Some(stbl) = find_box(minf, b"stbl") else { continue };
        let Some(stsd) = find_box(stbl, b"stsd") else { continue };
        let Some((profile, freq_idx, chan_cfg)) = parse_aac_config(stsd) else { continue };

        let stsz = find_box(stbl, b"stsz").ok_or_else(|| "missing stsz".to_owned())?;
        let uniform_size = read_u32(stsz, 4).ok_or_else(|| "bad stsz".to_owned())? as usize;
        let sample_count = read_u32(stsz, 8).ok_or_else(|| "bad stsz count".to_owned())? as usize;
        let mut sizes = Vec::with_capacity(sample_count);
        if uniform_size > 0 {
            sizes.resize(sample_count, uniform_size);
        } else {
            for s in 0..sample_count {
                sizes.push(read_u32(stsz, 12 + s * 4).ok_or_else(|| "truncated stsz".to_owned())? as usize);
            }
        }

        let chunk_offsets: Vec<usize> = if let Some(stco) = find_box(stbl, b"stco") {
            let count = read_u32(stco, 4).ok_or_else(|| "bad stco".to_owned())? as usize;
            (0..count)
                .map(|c| read_u32(stco, 8 + c * 4).map(|v| v as usize))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| "truncated stco".to_owned())?
        } else if let Some(co64) = find_box(stbl, b"co64") {
            let count = read_u32(co64, 4).ok_or_else(|| "bad co64".to_owned())? as usize;
            (0..count)
                .map(|c| read_u64(co64, 8 + c * 8).map(|v| v as usize))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| "truncated co64".to_owned())?
        } else {
            return Err("missing stco/co64".to_owned());
        };

        let stsc = find_box(stbl, b"stsc").ok_or_else(|| "missing stsc".to_owned())?;
        let stsc_count = read_u32(stsc, 4).ok_or_else(|| "bad stsc".to_owned())? as usize;
        let mut runs = Vec::with_capacity(stsc_count);
        for r in 0..stsc_count {
            let first = read_u32(stsc, 8 + r * 12).ok_or_else(|| "truncated stsc".to_owned())? as usize;
            let spc = read_u32(stsc, 12 + r * 12).ok_or_else(|| "truncated stsc".to_owned())? as usize;
            runs.push((first, spc));
        }

        let total_payload: usize = sizes.iter().sum();
        let mut out = Vec::with_capacity(total_payload + sample_count * 7);
        let mut sample_idx = 0usize;
        let mut run_idx = 0usize;

        for (chunk_zero, &chunk_off) in chunk_offsets.iter().enumerate() {
            let chunk_num = chunk_zero + 1;
            while run_idx + 1 < runs.len() && runs[run_idx + 1].0 <= chunk_num {
                run_idx += 1;
            }
            let spc = runs.get(run_idx).map_or(0, |r| r.1);
            let mut cur = chunk_off;
            for _ in 0..spc {
                if sample_idx >= sizes.len() {
                    break;
                }
                let sz = sizes[sample_idx];
                sample_idx += 1;
                let frame = data.get(cur..cur + sz).ok_or_else(|| "sample out of bounds".to_owned())?;
                cur += sz;
                let adts_len = sz + 7;
                out.push(0xFF);
                out.push(0xF1);
                out.push(((profile & 0x03) << 6) | ((freq_idx & 0x0F) << 2) | ((chan_cfg >> 2) & 0x01));
                out.push(((chan_cfg & 0x03) << 6) | (((adts_len >> 11) & 0x03) as u8));
                out.push(((adts_len >> 3) & 0xFF) as u8);
                out.push((((adts_len & 0x07) << 5) as u8) | 0x1F);
                out.push(0xFC);
                out.extend_from_slice(frame);
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }
    Err("no AAC audio track found".to_owned())
}
