use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::bcut;
use crate::board::BoardEvent;
use crate::douyin::{
    base_params, collect_mix_ids, iter_detail_media, DouyinSigner, DETAIL_API,
};
use crate::download::{detect_audio_extension, download_file};
use crate::json::JsonVal;
use crate::site::{
    resolve_target, safe_name_for, MediaItem, Platform, ResolveOutcome, SiteResolver,
};
use crate::twitter::iter_tweet_media;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct BatchSummary {
    pub targets: usize,
    pub ok: usize,
    pub skip: usize,
    pub fail: usize,
    pub subtitles: usize,
}

pub struct BatchOptions {
    pub out_dir: PathBuf,
    pub base_dir: PathBuf,
    pub workers: usize,
    pub whole_mix: bool,
    pub show_browser: bool,
    pub extract_subtitle: bool,
}

pub fn run_batch<R, S, F, E>(
    items: &[String],
    opts: &BatchOptions,
    resolver: &R,
    make_signer: F,
    cancelled: &AtomicBool,
    emit: E,
) -> Result<BatchSummary, String>
where
    R: SiteResolver,
    S: DouyinSigner,
    F: FnOnce() -> Result<S, String>,
    E: Fn(BoardEvent) + Sync,
{
    let mut targets = Vec::new();

    for (index, text) in items.iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(BatchSummary { targets: targets.len(), ..BatchSummary::default() });
        }
        emit(BoardEvent::Checking { index });
        match resolve_target(text, resolver) {
            Ok(ResolveOutcome::Found(target)) => {
                targets.push((target, index));
                emit(BoardEvent::Recognized { index });
            }
            Ok(ResolveOutcome::Unsupported(note)) => {
                emit(BoardEvent::Unrecognized { index: Some(index), note });
            }
            Ok(ResolveOutcome::Unrecognized) => {
                emit(BoardEvent::Unrecognized {
                    index: Some(index),
                    note: "未识别到支持的链接或本地音视频文件，请重新粘贴或选择文件。".to_owned(),
                });
            }
            Err(_) => {
                emit(BoardEvent::Unrecognized {
                    index: Some(index),
                    note: "短链接访问失败，请检查网络或粘贴完整作品链接。".to_owned(),
                });
            }
        }
    }

    if cancelled.load(Ordering::Relaxed) {
        return Ok(BatchSummary { targets: targets.len(), ..BatchSummary::default() });
    }
    if targets.is_empty() {
        emit(BoardEvent::NoTargets { reason: "输入的都不是可识别的链接或本地音视频文件".to_owned() });
        return Ok(BatchSummary::default());
    }
    if targets.iter().any(|(t, _)| t.platform != Platform::LocalMedia) {
        fs::create_dir_all(&opts.out_dir).map_err(|e| format!("无法创建保存目录: {e}"))?;
    }

    let mut summary = BatchSummary { targets: targets.len(), ..BatchSummary::default() };
    let mut signer_slot: Option<S> = None;
    let mut make_signer = Some(make_signer);

    for (target, index) in &targets {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        emit(BoardEvent::Resolving { index: Some(*index), aweme_id: target.id.clone() });
        let mut seen_idx: HashMap<String, usize> = HashMap::new();

        let res = match target.platform {
            Platform::Douyin => process_douyin_target(
                &target.id,
                *index,
                opts,
                resolver,
                &mut signer_slot,
                &mut make_signer,
                &mut seen_idx,
                &mut summary,
                cancelled,
                &emit,
            ),
            Platform::Twitter => process_twitter_target(
                &target.id,
                opts,
                resolver,
                &mut seen_idx,
                &mut summary,
                cancelled,
                &emit,
            ),
            Platform::LocalMedia => process_local_media_target(
                &target.id,
                opts,
                &mut summary,
                cancelled,
                &emit,
            ),
        };

        match res {
            Ok(()) => {}
            Err(e) if e == "cancelled" => return Err(e),
            Err(e) => {
                summary.fail += 1;
                emit(BoardEvent::ItemFail { reason: e });
            }
        }
        emit(BoardEvent::TargetDone);
    }

    emit(BoardEvent::BatchDone);
    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
fn process_douyin_target<R, S, F, E>(
    aid: &str,
    index: usize,
    opts: &BatchOptions,
    resolver: &R,
    signer_slot: &mut Option<S>,
    make_signer: &mut Option<F>,
    seen_idx: &mut HashMap<String, usize>,
    summary: &mut BatchSummary,
    cancelled: &AtomicBool,
    emit: &E,
) -> Result<(), String>
where
    R: SiteResolver,
    S: DouyinSigner,
    F: FnOnce() -> Result<S, String>,
    E: Fn(BoardEvent) + Sync,
{
    let mut detail_opt = if !opts.show_browser {
        resolver.fetch_douyin_share(aid).ok().flatten()
    } else {
        None
    };

    let need_signer = detail_opt.is_none() || opts.whole_mix;
    if need_signer && signer_slot.is_none() {
        emit(BoardEvent::Connecting { index });
        let factory = make_signer.take().ok_or_else(|| "signer unavailable".to_owned())?;
        *signer_slot = Some(factory()?);
        emit(BoardEvent::Resolving { index: Some(index), aweme_id: aid.to_owned() });
    }

    if detail_opt.is_none() {
        let signer = signer_slot.as_mut().ok_or_else(|| "signer unavailable".to_owned())?;
        let mut p = base_params();
        p.push(("aweme_id", aid.to_owned()));
        p.push(("request_source", "600".to_owned()));
        p.push(("origin_type", "video_page".to_owned()));
        let j = signer.get_json(DETAIL_API, &p, cancelled)?;
        detail_opt = j.get("aweme_detail").cloned();
    }

    let detail = detail_opt.ok_or_else(|| {
        "未获取到作品，请确认作品公开可见，或在选项中开启「显示浏览器」重试。".to_owned()
    })?;
    let primary = iter_detail_media(&detail);
    if primary.is_empty() {
        if detail.get("room_data").is_some_and(JsonVal::is_truthy)
            || detail.get("live_room").is_some_and(JsonVal::is_truthy)
            || detail.get("prediction_start_time").is_some_and(JsonVal::is_truthy)
        {
            return Err("这是直播/回放，没有静态文件可下".to_owned());
        }
        return Err("这条没有可下载文件（可能已删除或仅好友可见）".to_owned());
    }

    let primary_id = detail
        .get("aweme_id")
        .and_then(JsonVal::as_id_string)
        .unwrap_or_else(|| aid.to_owned());
    process_media_items(
        &primary,
        &primary_id,
        Platform::Douyin,
        opts,
        seen_idx,
        summary,
        cancelled,
        emit,
    )?;

    if opts.whole_mix {
        if let Some(mix_id) = detail
            .get("mix_info")
            .and_then(|m| m.get("mix_id"))
            .and_then(JsonVal::as_id_string)
        {
            let signer = signer_slot.as_mut().ok_or_else(|| "signer unavailable".to_owned())?;
            let label = detail
                .get("mix_info")
                .and_then(|m| m.get("mix_name"))
                .and_then(JsonVal::as_str)
                .unwrap_or("合集")
                .to_owned();
            let mix_ids = collect_mix_ids(signer, &mix_id, &primary_id, &label, cancelled, |lbl, cnt| {
                emit(BoardEvent::MixInfo { label: lbl.to_owned(), count: cnt });
            })?;
            for mid in mix_ids {
                if cancelled.load(Ordering::Relaxed) {
                    return Err("cancelled".to_owned());
                }
                let mut mp = base_params();
                mp.push(("aweme_id", mid.clone()));
                mp.push(("request_source", "600".to_owned()));
                mp.push(("origin_type", "video_page".to_owned()));
                match signer.get_json(DETAIL_API, &mp, cancelled) {
                    Ok(mj) => {
                        if let Some(md) = mj.get("aweme_detail") {
                            let mut items = iter_detail_media(md);
                            for it in &mut items {
                                if it.tag == "video" {
                                    it.tag = "mix".to_owned();
                                }
                                let d = if it.desc.is_empty() { label.clone() } else { it.desc.clone() };
                                it.desc = d.chars().take(40).collect();
                            }
                            process_media_items(
                                &items,
                                &mid,
                                Platform::Douyin,
                                opts,
                                seen_idx,
                                summary,
                                cancelled,
                                emit,
                            )?;
                        }
                    }
                    Err(e) if e == "cancelled" => return Err(e),
                    Err(e) => {
                        summary.fail += 1;
                        emit(BoardEvent::ItemFail { reason: e });
                    }
                }
            }
        }
    }
    Ok(())
}

fn process_twitter_target<R, E>(
    tweet_id: &str,
    opts: &BatchOptions,
    resolver: &R,
    seen_idx: &mut HashMap<String, usize>,
    summary: &mut BatchSummary,
    cancelled: &AtomicBool,
    emit: &E,
) -> Result<(), String>
where
    R: SiteResolver,
    E: Fn(BoardEvent) + Sync,
{
    let tweet = resolver.fetch_twitter_detail(tweet_id)?;
    let items = iter_tweet_media(&tweet);
    if items.is_empty() {
        return Err("这条推文没有可下载的视频或图片。".to_owned());
    }
    let resolved_id = tweet
        .get("id")
        .and_then(JsonVal::as_id_string)
        .unwrap_or_else(|| tweet_id.to_owned());
    process_media_items(
        &items,
        &resolved_id,
        Platform::Twitter,
        opts,
        seen_idx,
        summary,
        cancelled,
        emit,
    )
}

fn process_local_media_target<E>(
    path_str: &str,
    opts: &BatchOptions,
    summary: &mut BatchSummary,
    cancelled: &AtomicBool,
    emit: &E,
) -> Result<(), String>
where
    E: Fn(BoardEvent) + Sync,
{
    let path = PathBuf::from(path_str);
    if !path.is_file() {
        return Err("找不到该本地文件，请确认文件未被移动或删除。".to_owned());
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path_str)
        .to_owned();
    emit(BoardEvent::FileStart {
        name: file_name,
        index: 1,
        count: 1,
        title: String::new(),
        live_index: None,
    });
    let (_, _, tr) = bcut::transcribe_media_file(&path, &opts.base_dir, cancelled, |st| {
        emit(BoardEvent::SubtitleStatus { detail: st.to_owned() });
    })?;
    summary.subtitles += 1;
    emit(BoardEvent::SubtitleDone { segments: tr.segments.len() });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn process_media_items<E: Fn(BoardEvent) + Sync>(
    items: &[MediaItem],
    src_id: &str,
    platform: Platform,
    opts: &BatchOptions,
    seen_idx: &mut HashMap<String, usize>,
    summary: &mut BatchSummary,
    cancelled: &AtomicBool,
    emit: &E,
) -> Result<(), String> {
    for m in items {
        if cancelled.load(Ordering::Relaxed) {
            return Err("cancelled".to_owned());
        }
        let idx = {
            let entry = seen_idx.entry(src_id.to_owned()).or_insert(0);
            *entry += 1;
            *entry
        };
        let item_res: Result<(), String> = (|| {
            if let Some(li) = m.live_index {
                if m.url.is_empty() {
                    return Err(format!("第 {li} 张实况照片缺少视频地址，请重新复制作品链接后重试。"));
                }
            }
            let ext = match &m.ext {
                Some(e) => e.clone(),
                None => detect_audio_extension(&m.url, m.referer)?.to_owned(),
            };
            let suffix = if idx > 1 && m.live_index.is_none() { idx } else { 0 };
            let name = safe_name_for(&m.desc, src_id, &m.tag, &ext, suffix, platform.default_stem());
            let path = opts.out_dir.join(&name);
            emit(BoardEvent::FileStart {
                name: name.clone(),
                index: idx,
                count: m.count,
                title: m.desc.clone(),
                live_index: m.live_index,
            });
            let (size, already) =
                download_file(&m.url, m.referer, &path, opts.workers, cancelled, |done, total| {
                    emit(BoardEvent::Progress { done, total });
                })?;
            if already {
                summary.skip += 1;
                emit(BoardEvent::ItemSkip { name: name.clone(), size });
            } else {
                summary.ok += 1;
                emit(BoardEvent::ItemDone { name: name.clone(), size, live_index: m.live_index });
            }
            let can_transcribe = matches!(ext.as_str(), ".mp4" | ".m4a" | ".mp3" | ".aac");
            if opts.extract_subtitle && can_transcribe {
                let srt_path = path.with_extension("srt");
                if !srt_path.is_file() {
                    let (_, _, tr) = bcut::transcribe_media_file(&path, &opts.base_dir, cancelled, |st| {
                        emit(BoardEvent::SubtitleStatus { detail: st.to_owned() });
                    })?;
                    summary.subtitles += 1;
                    emit(BoardEvent::SubtitleDone { segments: tr.segments.len() });
                }
            }
            Ok(())
        })();
        match item_res {
            Ok(()) => {}
            Err(e) if e == "cancelled" => return Err(e),
            Err(e) => {
                summary.fail += 1;
                emit(BoardEvent::ItemFail { reason: e });
            }
        }
    }
    Ok(())
}
