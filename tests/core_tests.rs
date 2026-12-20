use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use daoluda::audio::demux_mp4_to_adts_aac;
use daoluda::bcut::{format_srt, format_srt_timestamp, parse_bcut_result_json};
use daoluda::board::{BoardEvent, ConfigStore, Status, TaskBoard};
use daoluda::cdp::CdpSigner;
use daoluda::douyin::{
    iter_detail_media, looks_like_douyin, parse_router_data_detail, pick_video_url, safe_name,
    DouyinSigner,
};
use daoluda::download::download_file;
use daoluda::json::{self, JsonVal};
use daoluda::pipeline::{run_batch, BatchOptions};
use daoluda::site::{
    download_inputs, extract_links, looks_like_supported_input, resolve_target, Platform,
    ResolveOutcome, SiteResolver, WinHttpResolver,
};
use daoluda::twitter::{extract_tweet_id, is_twitter_url, iter_tweet_media};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("daoluda_test_{tag}_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct FakeResolver {
    redirects: HashMap<String, String>,
    tweets: HashMap<String, JsonVal>,
}

impl FakeResolver {
    fn with_redirects(redirects: HashMap<String, String>) -> Self {
        Self { redirects, tweets: HashMap::new() }
    }
}

impl SiteResolver for FakeResolver {
    fn resolve_final_url(&self, url: &str) -> Result<String, String> {
        Ok(self.redirects.get(url).cloned().unwrap_or_else(|| url.to_owned()))
    }

    fn fetch_twitter_detail(&self, tweet_id: &str) -> Result<JsonVal, String> {
        self.tweets
            .get(tweet_id)
            .cloned()
            .ok_or_else(|| format!("tweet {tweet_id} not found"))
    }
}

struct FakeSigner {
    details: HashMap<String, JsonVal>,
    mix_pages: HashMap<String, JsonVal>,
}

impl DouyinSigner for FakeSigner {
    fn get_json(&mut self, base_url: &str, params: &[(&str, String)], _: &AtomicBool) -> Result<JsonVal, String> {
        if base_url.contains("mix/aweme") {
            let cursor = params.iter().find(|(k, _)| *k == "cursor").map(|(_, v)| v.as_str()).unwrap_or("0");
            return Ok(self.mix_pages.get(cursor).cloned().unwrap_or(JsonVal::Null));
        }
        let aid = params.iter().find(|(k, _)| *k == "aweme_id").map(|(_, v)| v.as_str()).unwrap_or("");
        let mut map = std::collections::BTreeMap::new();
        if let Some(d) = self.details.get(aid) {
            map.insert("aweme_detail".to_owned(), d.clone());
        }
        Ok(JsonVal::Obj(map))
    }
}

fn spawn_range_server(payload: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let data = payload.clone();
            thread::spawn(move || {
                let mut s = stream;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let range_line = req.lines().find(|l| l.to_ascii_lowercase().starts_with("range:"));
                if let Some(rl) = range_line {
                    if let Some(spec) = rl.split("bytes=").nth(1) {
                        let (lo_s, hi_s) = spec.trim().split_once('-').unwrap();
                        let lo: usize = lo_s.parse().unwrap();
                        let hi: usize = if hi_s.is_empty() {
                            data.len() - 1
                        } else {
                            hi_s.parse::<usize>().unwrap().min(data.len() - 1)
                        };
                        let chunk = &data[lo..=hi];
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nContent-Range: bytes {lo}-{hi}/{}\r\nConnection: close\r\n\r\n",
                            chunk.len(),
                            data.len()
                        );
                        let _ = s.write_all(hdr.as_bytes());
                        let _ = s.write_all(chunk);
                        return;
                    }
                }
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(&data);
            });
        }
    });
    format!("http://127.0.0.1:{port}/video.mp4")
}

#[test]
fn link_parsing_and_id_resolution() {
    let text = "看一下 https://v.douyin.com/iAbc12，超好看！https://www.douyin.com/video/7301234567890123456。";
    assert_eq!(
        extract_links(text),
        vec!["https://v.douyin.com/iAbc12", "https://www.douyin.com/video/7301234567890123456"]
    );
    assert_eq!(extract_links("(https://v.douyin.com/xYz123)"), vec!["https://v.douyin.com/xYz123"]);
    assert_eq!(
        download_inputs(r"4.84 分享文案 https\://v.douyin.com/1tutS0-Wi2Q/ 复制此链接，打开抖音"),
        vec!["https://v.douyin.com/1tutS0-Wi2Q/"]
    );
    assert!(looks_like_douyin("7.2 复制打开抖音 https://v.douyin.com/iAbc12/"));
    assert!(!looks_like_douyin("https://example.com/video/123"));
    assert!(looks_like_supported_input("https://x.com/NVIDIAAI/status/2134458337437864235?s=20"));
    assert!(!looks_like_supported_input("https://example.com/video/123"));

    let mut map = HashMap::new();
    map.insert(
        "https://v.douyin.com/iAbc12/".to_owned(),
        "https://www.douyin.com/video/7301234567890123456".to_owned(),
    );
    map.insert(
        "https://v.douyin.com/uAbc1/".to_owned(),
        "https://www.douyin.com/share/user/MS4w".to_owned(),
    );
    map.insert(
        "https://t.co/ff2GYvvuUv".to_owned(),
        "https://x.com/NVIDIAAI/status/2134458337437864235/video/1".to_owned(),
    );
    let resolver = FakeResolver::with_redirects(map);

    assert!(matches!(
        resolve_target("https://v.douyin.com/iAbc12/", &resolver).unwrap(),
        ResolveOutcome::Found(t) if t.platform == Platform::Douyin && t.id == "7301234567890123456"
    ));
    assert!(matches!(
        resolve_target("https://www.douyin.com/discover?modal_id=7309876543210987654", &resolver).unwrap(),
        ResolveOutcome::Found(t) if t.platform == Platform::Douyin && t.id == "7309876543210987654"
    ));
    assert!(matches!(
        resolve_target("https://v.douyin.com/uAbc1/", &resolver).unwrap(),
        ResolveOutcome::Unsupported(_)
    ));
    assert!(matches!(
        resolve_target("随手贴 731234567890123456", &resolver).unwrap(),
        ResolveOutcome::Found(t) if t.platform == Platform::Douyin && t.id == "731234567890123456" && t.canonical_url.is_none()
    ));
    assert!(matches!(
        resolve_target("https://douyin.com.example.org/video/7701024148134411962", &resolver).unwrap(),
        ResolveOutcome::Unrecognized
    ));

    assert!(is_twitter_url("https://x.com/NVIDIAAI/status/2134458337437864235?a=OmHzjrbtBTTw-SNHzYA&s=20"));
    assert!(is_twitter_url("https://mobile.twitter.com/user/status/1234567890"));
    assert!(!is_twitter_url("https://x.com.evil.org/user/status/1234567890"));
    assert_eq!(
        extract_tweet_id("https://x.com/NVIDIAAI/status/2134458337437864235?a=OmHzjrbtBTTw-SNHzYA&s=20"),
        Some("2134458337437864235".to_owned())
    );
    assert!(matches!(
        resolve_target("https://x.com/NVIDIAAI/status/2134458337437864235?a=OmHzjrbtBTTw-SNHzYA&s=20", &resolver).unwrap(),
        ResolveOutcome::Found(t) if t.platform == Platform::Twitter && t.id == "2134458337437864235"
    ));
    assert!(matches!(
        resolve_target("https://t.co/ff2GYvvuUv", &resolver).unwrap(),
        ResolveOutcome::Found(t) if t.platform == Platform::Twitter && t.id == "2134458337437864235"
    ));
    assert!(matches!(
        resolve_target("https://x.com/NVIDIAAI", &resolver).unwrap(),
        ResolveOutcome::Unsupported(_)
    ));
}

#[test]
fn twitter_media_extraction_handles_video_photos_and_quote() {
    let video_tweet = json::parse(r#"{
        "id": "2134458337437864235",
        "text": "Trying to restrict research confuses us.",
        "media": {
            "all": [{
                "type": "video",
                "url": "https://video.twimg.com/fallback.mp4",
                "variants": [
                    {"url": "https://video.twimg.com/playlist.m3u8", "bitrate": 0, "content_type": "application/x-mpegURL"},
                    {"url": "https://video.twimg.com/low.mp4", "bitrate": 256000, "content_type": "video/mp4"},
                    {"url": "https://video.twimg.com/high.mp4", "bitrate": 10368000, "content_type": "video/mp4"}
                ]
            }]
        }
    }"#).unwrap();
    let items = iter_tweet_media(&video_tweet);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].url, "https://video.twimg.com/high.mp4");
    assert_eq!(items[0].ext.as_deref(), Some(".mp4"));
    assert_eq!(items[0].tag, "video");
    assert_eq!(items[0].referer, None);

    let multi_photo = json::parse(r#"{
        "id": "9999999999",
        "text": "",
        "author": {"screen_name": "NVIDIAAI"},
        "media": {
            "all": [
                {"type": "photo", "url": "https://pbs.twimg.com/media/a.jpg", "format": "image/jpeg"},
                {"type": "photo", "url": "https://pbs.twimg.com/media/b.png", "format": "image/png"}
            ]
        }
    }"#).unwrap();
    let photos = iter_tweet_media(&multi_photo);
    assert_eq!(photos.len(), 2);
    assert_eq!(photos[0].tag, "img01");
    assert_eq!(photos[0].ext.as_deref(), Some(".jpg"));
    assert_eq!(photos[0].desc, "NVIDIAAI");
    assert_eq!(photos[1].tag, "img02");
    assert_eq!(photos[1].ext.as_deref(), Some(".png"));

    let quote_tweet = json::parse(r#"{
        "id": "8888888888",
        "text": "Check this out",
        "quote": {
            "text": "Original video",
            "media": {
                "all": [{"type": "gif", "url": "https://video.twimg.com/tweet_video/clip.mp4"}]
            }
        }
    }"#).unwrap();
    let quoted = iter_tweet_media(&quote_tweet);
    assert_eq!(quoted.len(), 1);
    assert_eq!(quoted[0].url, "https://video.twimg.com/tweet_video/clip.mp4");
    assert_eq!(quoted[0].desc, "Check this out");
}

#[test]
fn json_handles_unicode_and_surrogate_pairs() {
    let val = json::parse(r#"{"title":"民办\u2014\uD83D\uDE02Top10","ok":true,"n":42}"#).unwrap();
    assert_eq!(val.get("title").and_then(JsonVal::as_str), Some("民办—😂Top10"));
    assert_eq!(val.get("ok").and_then(JsonVal::as_bool), Some(true));
    assert_eq!(val.get("n").and_then(JsonVal::as_u64), Some(42));
}

#[test]
fn video_pick_live_photo_and_safe_name() {
    let detail = json::parse(r#"{
        "desc": "测试:作品/名?",
        "video": {
            "bit_rate_list": [
                {"bit_rate": 900000, "play_addr": {"url_list": ["https://x/low.mp4"]}},
                {"bit_rate": 2100000, "play_addr": {"url_list": ["https://x/high.mp4"]}}
            ]
        }
    }"#).unwrap();
    assert_eq!(pick_video_url(&detail), Some(("https://x/high.mp4".to_owned(), ".mp4")));
    assert_eq!(safe_name("测试:作品/名?", "7301234567890123456", "video", ".mp4", 0), "测试作品名_90123456.mp4");
    assert_eq!(safe_name("合集第二P", "2222222222222222222", "mix", ".mp4", 0), "合集第二P_22222222mix.mp4");

    let mixed = json::parse(r#"{"images": [
        {"url_list": ["cover.jpg"], "live_photo_type": 1, "video": {"play_addr_h264": {"url_list": ["wide.mp4"]}}},
        {"url_list": ["still.jpg"], "live_photo_type": 0}
    ]}"#).unwrap();
    let items = iter_detail_media(&mixed);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].tag, "live01");
    assert_eq!(items[0].url, "wide.mp4");
    let html = r#"<script>window._ROUTER_DATA = {"loaderData":{"video_(id)/page":{"videoInfoRes":{"item_list":[{"aweme_id":"123","desc":"hi","video":{"play_addr":{"url_list":["https://aweme.snssdk.com/aweme/v1/playwm/?video_id=abc"]}}}]}}}}</script>"#;
    let parsed_share = parse_router_data_detail(html).unwrap();
    assert_eq!(
        pick_video_url(&parsed_share),
        Some(("https://aweme.snssdk.com/aweme/v1/play/?video_id=abc".to_owned(), ".mp4"))
    );
}

#[test]
fn range_downloader_commits_and_skips_existing() {
    let payload: Vec<u8> = (0..128_000).map(|i| (i % 251) as u8).collect();
    let url = spawn_range_server(payload.clone());
    let dir = temp_dir("dl");
    let out = dir.join("clip.mp4");
    let cancel = AtomicBool::new(false);

    let (size, skipped) = download_file(&url, None, &out, 4, &cancel, |_, _| {}).unwrap();
    assert_eq!(size as usize, payload.len());
    assert!(!skipped);
    assert_eq!(fs::read(&out).unwrap(), payload);

    let (size2, skipped2) = download_file(&url, None, &out, 4, &cancel, |_, _| {}).unwrap();
    assert_eq!(size2 as usize, payload.len());
    assert!(skipped2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn config_store_and_task_board_behaviors() {
    let dir = temp_dir("cfg");
    let cfg_path = dir.join("config.json");
    let mut store = ConfigStore::new(cfg_path.clone());
    store.data.save_dir = r"E:\视频".to_owned();
    store.data.extract_subtitle = true;
    store.data.whole_mix = true;
    store.data.panel_expanded = true;
    store.save().unwrap();

    let mut again = ConfigStore::new(cfg_path.clone());
    again.load();
    assert_eq!(again.data.save_dir, r"E:\视频");
    assert!(again.data.extract_subtitle);
    assert!(again.data.whole_mix);
    assert!(!again.data.show_browser);
    assert!(again.data.panel_expanded);

    fs::write(&cfg_path, "{bad json").unwrap();
    let mut fallback = ConfigStore::new(cfg_path);
    assert!(!fallback.load().save_dir.is_empty());

    let mut board = TaskBoard::new(vec!["作品链接".to_owned(), "无效链接".to_owned()]);
    board.on_event(BoardEvent::Checking { index: 0 });
    board.on_event(BoardEvent::Recognized { index: 0 });
    board.on_event(BoardEvent::Checking { index: 1 });
    board.on_event(BoardEvent::Unrecognized { index: Some(1), note: "链接已过期".to_owned() });
    board.on_event(BoardEvent::Connecting { index: 0 });
    board.on_event(BoardEvent::Resolving { index: Some(0), aweme_id: "1".to_owned() });
    board.on_event(BoardEvent::FileStart { name: "a.mp4".to_owned(), index: 1, count: 1, title: String::new(), live_index: None });
    board.on_event(BoardEvent::Progress { done: 512, total: 1024 });
    assert_eq!(board.rows[0].pct, Some(50));
    board.on_event(BoardEvent::ItemDone { name: "a.mp4".to_owned(), size: 1024, live_index: None });
    board.on_event(BoardEvent::SubtitleStatus { detail: "必剪语音识别中".to_owned() });
    assert_eq!(board.rows[0].status, Status::Transcribing);
    board.on_event(BoardEvent::SubtitleDone { segments: 12 });
    board.on_event(BoardEvent::TargetDone);
    assert_eq!(board.rows[0].status, Status::Done);
    assert!(board.rows[0].detail.contains("字幕"));
    assert_eq!(board.rows[1].status, Status::Skipped);
    assert_eq!(board.summary(), "完成 1  失败 0  跳过 1");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bcut_srt_formatting_and_mixed_platform_batch() {
    assert_eq!(format_srt_timestamp(3_723_456), "01:02:03,456");
    let parsed = parse_bcut_result_json(r#"{"language":"zh","utterances":[
        {"start_time":500,"end_time":2100,"transcript":"第一句"},
        {"start_time":2200,"end_time":4800,"transcript":"第二句"}
    ]}"#).unwrap();
    assert_eq!(parsed.segments.len(), 2);
    assert_eq!(parsed.full_text, "第一句\n第二句");
    let srt = format_srt(&parsed);
    assert!(srt.contains("00:00:00,500 --> 00:00:02,100\n第一句"));

    let url = spawn_range_server(b"fake-mp4-bytes".to_vec());
    let dir = temp_dir("batch");
    let mut details = HashMap::new();
    details.insert(
        "1111111111111111111".to_owned(),
        json::parse(&format!(r#"{{
            "aweme_id":"1111111111111111111","desc":"合集第一P",
            "video":{{"download_addr":{{"url_list":[{}]}}}},
            "mix_info":{{"mix_id":"6900","mix_name":"测试合集"}}
        }}"#, json::quote(&url))).unwrap(),
    );
    details.insert(
        "2222222222222222222".to_owned(),
        json::parse(&format!(r#"{{
            "aweme_id":"2222222222222222222","desc":"合集第二P",
            "video":{{"download_addr":{{"url_list":[{}]}}}}
        }}"#, json::quote(&url))).unwrap(),
    );
    let mut mix_pages = HashMap::new();
    mix_pages.insert(
        "0".to_owned(),
        json::parse(r#"{"aweme_count":2,"cursor":2,"has_more":false,"aweme_list":[{"aweme_id":"1111111111111111111"},{"aweme_id":"2222222222222222222"}]}"#).unwrap(),
    );
    let mut tweets = HashMap::new();
    tweets.insert(
        "2134458337437864235".to_owned(),
        json::parse(&format!(r#"{{
            "id":"2134458337437864235",
            "text":"Trying to restrict research confuses us.",
            "media":{{"all":[{{"type":"video","url":{}}}]}}
        }}"#, json::quote(&url))).unwrap(),
    );
    let cancel = AtomicBool::new(false);
    let opts = BatchOptions {
        out_dir: dir.clone(),
        base_dir: dir.clone(),
        workers: 2,
        whole_mix: true,
        show_browser: false,
        extract_subtitle: false,
    };
    let events = Mutex::new(Vec::new());
    let resolver = FakeResolver { redirects: HashMap::new(), tweets };
    let summary = run_batch(
        &[
            "https://www.douyin.com/video/1111111111111111111".to_owned(),
            "https://x.com/NVIDIAAI/status/2134458337437864235?a=OmHzjrbtBTTw-SNHzYA&s=20".to_owned(),
        ],
        &opts,
        &resolver,
        || Ok(FakeSigner { details, mix_pages }),
        &cancel,
        |ev| events.lock().unwrap().push(ev),
    ).unwrap();
    assert_eq!(summary.targets, 2);
    assert_eq!(summary.ok, 3);
    assert!(dir.join("合集第一P_11111111.mp4").is_file());
    assert!(dir.join("合集第二P_22222222mix.mp4").is_file());
    assert!(dir.join("Trying to restrict research confuses us_37864235.mp4").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn twitter_only_batch_does_not_launch_douyin_signer() {
    let url = spawn_range_server(b"fake-x-video".to_vec());
    let dir = temp_dir("x_only");
    let mut tweets = HashMap::new();
    tweets.insert(
        "2134458337437864235".to_owned(),
        json::parse(&format!(r#"{{
            "id":"2134458337437864235",
            "text":"NVIDIA AI clip",
            "media":{{"all":[{{"type":"video","url":{}}}]}}
        }}"#, json::quote(&url))).unwrap(),
    );
    let cancel = AtomicBool::new(false);
    let opts = BatchOptions {
        out_dir: dir.clone(),
        base_dir: dir.clone(),
        workers: 2,
        whole_mix: true,
        show_browser: true,
        extract_subtitle: false,
    };
    let resolver = FakeResolver { redirects: HashMap::new(), tweets };
    let summary = run_batch(
        &["https://x.com/NVIDIAAI/status/2134458337437864235?s=20".to_owned()],
        &opts,
        &resolver,
        || -> Result<FakeSigner, String> { panic!("Douyin signer must not be launched for X links") },
        &cancel,
        |_| {},
    ).unwrap();
    assert_eq!(summary.ok, 1);
    assert!(dir.join("NVIDIA AI clip_37864235.mp4").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn local_media_resolution_and_subtitle_only_board_finish() {
    let dir = temp_dir("local_sub");
    let mp4 = dir.join("clip_37864235.mp4");
    let txt = dir.join("notes_12345678.txt");
    fs::write(&mp4, b"dummy").unwrap();
    fs::write(&txt, b"hello").unwrap();

    let quoted = format!("\"{}\"", mp4.display());
    assert_eq!(download_inputs(&quoted), vec![mp4.to_string_lossy().into_owned()]);
    assert!(looks_like_supported_input(&quoted));

    let resolver = FakeResolver::with_redirects(HashMap::new());
    assert!(matches!(
        resolve_target(&quoted, &resolver).unwrap(),
        ResolveOutcome::Found(t) if t.platform == Platform::LocalMedia && t.id == mp4.to_string_lossy()
    ));
    assert!(matches!(
        resolve_target(&txt.to_string_lossy(), &resolver).unwrap(),
        ResolveOutcome::Unsupported(_)
    ));
    assert!(matches!(
        resolve_target(r"D:\does_not_exist\video_37864235.mp4", &resolver).unwrap(),
        ResolveOutcome::Unsupported(_)
    ));

    let mut board = TaskBoard::new(vec![mp4.to_string_lossy().into_owned()]);
    board.on_event(BoardEvent::Checking { index: 0 });
    board.on_event(BoardEvent::Recognized { index: 0 });
    board.on_event(BoardEvent::Resolving { index: Some(0), aweme_id: mp4.to_string_lossy().into_owned() });
    board.on_event(BoardEvent::FileStart {
        name: "clip_37864235.mp4".to_owned(),
        index: 1,
        count: 1,
        title: String::new(),
        live_index: None,
    });
    board.on_event(BoardEvent::SubtitleStatus { detail: "必剪语音识别中 (1)".to_owned() });
    assert_eq!(board.rows[0].status, Status::Transcribing);
    board.on_event(BoardEvent::SubtitleDone { segments: 8 });
    board.on_event(BoardEvent::TargetDone);
    assert_eq!(board.rows[0].status, Status::Done);
    assert!(board.rows[0].detail.contains("已提取 1 份字幕"));
    assert_eq!(board.summary(), "完成 1  失败 0  跳过 0");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn live_local_subtitle_extraction() {
    let target = r"D:\下载\Trying to restrict research confuses us_37864235.mp4";
    assert!(PathBuf::from(target).is_file());
    let base_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cancel = AtomicBool::new(false);
    let opts = BatchOptions {
        out_dir: base_dir.clone(),
        base_dir: base_dir.clone(),
        workers: 1,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
    };
    let summary = run_batch(
        &[target.to_owned()],
        &opts,
        &WinHttpResolver,
        || -> Result<CdpSigner, String> { panic!("CDP must not run for local media") },
        &cancel,
        |ev| eprintln!("[LOCAL SUB] {ev:?}"),
    ).unwrap();
    assert_eq!(summary.targets, 1);
    assert_eq!(summary.fail, 0);
    assert_eq!(summary.subtitles, 1);
}

#[test]
fn mp4_aac_demuxer_rejects_invalid_and_extracts_real_sample_if_present() {
    assert!(demux_mp4_to_adts_aac(b"not an mp4").is_err());
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("downloads")
        .join("互联网十大民办风味函授特色Top10 内容仅供娱乐无不良引导#民办 #抽象 #搞笑 #吐槽_48756278.mp4");
    if sample.is_file() {
        let raw = fs::read(&sample).unwrap();
        let aac = demux_mp4_to_adts_aac(&raw).unwrap();
        assert!(aac.len() > 10_000);
        assert_eq!(&aac[..2], &[0xFF, 0xF1]);
    }
}

#[test]
#[ignore]
fn live_douyin_download_and_bcut_asr() {
    let share = "5.33 04/21 XMW:/ W@m.DH :4pm 互联网十大民办风味函授特色Top10 内容仅供娱乐无不良引导# 民办 # 抽象 # 搞笑 # 吐槽  https://v.douyin.com/J_sIFczECME/ 复制此链接，打开Dou音搜索，直接观看视频！";
    let inputs = download_inputs(share);
    assert_eq!(inputs, vec!["https://v.douyin.com/J_sIFczECME/"]);

    let base_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out_dir = base_dir.join("downloads");
    let cancel = AtomicBool::new(false);
    let opts = BatchOptions {
        out_dir: out_dir.clone(),
        base_dir: base_dir.clone(),
        workers: 4,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: true,
    };
    let summary = run_batch(
        &inputs,
        &opts,
        &WinHttpResolver,
        || CdpSigner::launch(&base_dir, false, &cancel),
        &cancel,
        |ev| {
            if !matches!(ev, BoardEvent::Progress { .. }) {
                eprintln!("[LIVE] {ev:?}");
            }
        },
    ).unwrap();
    eprintln!("[LIVE SUMMARY] {summary:?}");
    assert_eq!(summary.targets, 1);
    assert_eq!(summary.fail, 0);
    assert!(summary.ok + summary.skip >= 1);
    assert!(summary.subtitles >= 1);
}

#[test]
#[ignore]
fn live_twitter_download() {
    let url = "https://x.com/NVIDIAAI/status/2134458337437864235?a=OmHzjrbtBTTw-SNHzYA&s=20";
    let inputs = download_inputs(url);
    assert_eq!(inputs, vec![url]);

    let dir = temp_dir("live_x");
    let cancel = AtomicBool::new(false);
    let opts = BatchOptions {
        out_dir: dir.clone(),
        base_dir: dir.clone(),
        workers: 4,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
    };
    let summary = run_batch(
        &inputs,
        &opts,
        &WinHttpResolver,
        || -> Result<CdpSigner, String> { panic!("CDP should not be invoked for X") },
        &cancel,
        |ev| {
            if !matches!(ev, BoardEvent::Progress { .. }) {
                eprintln!("[LIVE X] {ev:?}");
            }
        },
    ).unwrap();
    eprintln!("[LIVE X SUMMARY] {summary:?}");
    assert_eq!(summary.targets, 1);
    assert_eq!(summary.fail, 0);
    assert_eq!(summary.ok, 1);
    let expected = dir.join("Trying to restrict research confuses us_37864235.mp4");
    assert!(expected.is_file());
    assert!(fs::metadata(&expected).unwrap().len() > 1_000_000);
    let _ = fs::remove_dir_all(&dir);
}
