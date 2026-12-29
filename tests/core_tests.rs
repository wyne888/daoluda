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
use daoluda::input::{InputTracker, PasteAction, PasteFlash, PasteReceipt, PasteSource};
use daoluda::douyin::{
    iter_detail_bgm, iter_detail_media, looks_like_douyin, parse_router_data_detail, pick_bgm_url,
    pick_video_url, safe_name, DouyinSigner,
};
use daoluda::douyin_article::{
    extract_command_title, parse_article, pick_best_search_match, render_article_html,
    SEARCH_TARGET_PREFIX,
};
use daoluda::download::download_file;
use daoluda::json::{self, JsonVal};
use daoluda::pipeline::{run_batch, BatchOptions};
use daoluda::site::{
    detect_input_platforms, download_inputs, extract_links, has_wechat_input,
    looks_like_supported_input, resolve_target, DetectedPlatforms, MediaItem, Platform,
    ResolveOutcome, ResolvedTarget, SiteResolver, WinHttpResolver,
};
use daoluda::twitter::{extract_tweet_id, is_twitter_url, iter_tweet_media};
use daoluda::wechat::WechatFormat;
use daoluda::xiaohongshu::{parse_media, parse_note, NoteContent, XiaohongshuMode};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("daoluda_test_{tag}_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct FakeResolver {
    redirects: HashMap<String, String>,
    shares: HashMap<String, JsonVal>,
    tweets: HashMap<String, JsonVal>,
}

impl FakeResolver {
    fn with_redirects(redirects: HashMap<String, String>) -> Self {
        Self { redirects, shares: HashMap::new(), tweets: HashMap::new() }
    }
}

impl SiteResolver for FakeResolver {
    fn resolve_final_url(&self, url: &str) -> Result<String, String> {
        Ok(self.redirects.get(url).cloned().unwrap_or_else(|| url.to_owned()))
    }

    fn fetch_douyin_share(&self, aweme_id: &str) -> Result<Option<JsonVal>, String> {
        Ok(self.shares.get(aweme_id).cloned())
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

fn spawn_range_server_typed(payload: Vec<u8>, content_type: &'static str, path_name: &'static str) -> String {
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
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nContent-Range: bytes {lo}-{hi}/{}\r\nConnection: close\r\n\r\n",
                            chunk.len(),
                            data.len()
                        );
                        let _ = s.write_all(hdr.as_bytes());
                        let _ = s.write_all(chunk);
                        return;
                    }
                }
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(&data);
            });
        }
    });
    format!("http://127.0.0.1:{port}/{path_name}")
}

fn spawn_range_server(payload: Vec<u8>) -> String {
    spawn_range_server_typed(payload, "video/mp4", "video.mp4")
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
fn wechat_article_links_are_canonical_and_keep_only_public_parameters() {
    let url = "https://mp.weixin.qq.com/s/nY-VJTISVxJn5fyXiuXWVg";
    let share = format!("转发 [{url}]({url})，https://x.com/user/status/123456");
    assert!(looks_like_supported_input(&share));
    assert_eq!(download_inputs(&share), [url, "https://x.com/user/status/123456"]);
    let resolver = FakeResolver::with_redirects(HashMap::new());
    let ResolveOutcome::Found(t) = resolve_target(&format!("{url}?scene=1#rd"), &resolver).unwrap()
        else { panic!() };
    assert_eq!(t.platform, Platform::Wechat);
    assert_eq!(t.id, "nY-VJTISVxJn5fyXiuXWVg");
    assert_eq!(t.canonical_url.as_deref(), Some(url));

    let long = "http://mp.weixin.qq.com/s?__biz=Aa12%3D%3D&amp;mid=31415&idx=1&sn=abcdef0123456789&pass_ticket=private#rd";
    let ResolveOutcome::Found(t) = resolve_target(long, &resolver).unwrap() else { panic!() };
    assert_eq!(t.canonical_url.as_deref(), Some("https://mp.weixin.qq.com/s?__biz=Aa12%3D%3D&mid=31415&idx=1&sn=abcdef0123456789"));
    assert!(!looks_like_supported_input("https://mp.weixin.qq.com.example.com/s/article"));
    assert!(has_wechat_input(&share));
    assert!(has_wechat_input(long));
    assert!(!has_wechat_input("https://x.com/user/status/123456"));
    assert!(!has_wechat_input("https://mp.weixin.qq.com.example.com/s/article"));
    assert_eq!(WechatFormat::default(), WechatFormat::Html);
    assert_eq!(WechatFormat::Html.extensions(), &[".html"]);
    assert_eq!(WechatFormat::Pdf.extensions(), &[".pdf"]);
    assert_eq!(WechatFormat::Both.extensions(), &[".html", ".pdf"]);
    assert_eq!(WechatFormat::from_config_str("pdf"), Some(WechatFormat::Pdf));
    assert_eq!(WechatFormat::from_config_str("both"), Some(WechatFormat::Both));
    assert_eq!(WechatFormat::from_config_str("html"), Some(WechatFormat::Html));
    assert_eq!(WechatFormat::from_config_str("unknown"), None);
    for invalid in ["s/abc/def", "s?__biz=a&idx=2", "mp/profile_ext", "s/../../test"] {
        assert!(matches!(
            resolve_target(&format!("https://mp.weixin.qq.com/{invalid}"), &resolver).unwrap(),
            ResolveOutcome::Unsupported(_)
        ));
    }
}

#[test]
fn wechat_export_status_shows_progress_and_partial_failure() {
    let mut board = TaskBoard::new(vec!["公众号".to_owned()]);
    board.on_event(BoardEvent::Resolving { index: Some(0), aweme_id: "article".to_owned() });
    board.on_event(BoardEvent::ArticleStatus { detail: "正在保存公众号配图 4/6".to_owned() });
    assert!(board.rows[0].detail.contains("4/6"));
    board.on_event(BoardEvent::ItemDone { name: "标题.html".to_owned(), size: 2048, live_index: None });
    board.on_event(BoardEvent::ArticleStatus { detail: "正在生成 PDF".to_owned() });
    board.on_event(BoardEvent::ItemFail { reason: "无法保存 PDF，请检查文件权限。".to_owned() });
    board.on_event(BoardEvent::TargetDone);
    assert_eq!(board.rows[0].status, Status::Failed);
    assert!(board.rows[0].detail.contains("已保存 1 个文件"));
    assert!(board.rows[0].detail.contains("无法保存 PDF"));
}

#[test]
fn xiaohongshu_share_text_preserves_tokens_and_checks_short_link_destination() {
    let share = r"30 【一条笔记】 😆 https\://www\.xiaohongshu.com/discovery/item/6b19778f000000000b007a0f?source=webshare&xsec_token=a%2Bb=&xsec_source=pc_share 这是一条视频";
    assert!(looks_like_supported_input(share));
    let short = "http://xhslink.com/a/abc";
    let expected = "https://www.xiaohongshu.com/discovery/item/6b19778f000000000b007a0f?source=webshare&xsec_token=a%2Bb=&xsec_source=pc_share";
    let inputs = download_inputs(&format!("{share} 90 【图集】 {short} https://x.com/test/status/123456"));
    assert_eq!(inputs, [expected, short, "https://x.com/test/status/123456"]);
    let resolver = FakeResolver::with_redirects(HashMap::from([
        (short.to_owned(), expected.replace("/discovery/item/", "/explore/")),
        (format!("{short}x"), expected.replace(".com/", ".com.example.org/")),
    ]));
    for input in &inputs[..2] {
        let ResolveOutcome::Found(t) = resolve_target(input, &resolver).unwrap() else { panic!() };
        assert_eq!(t.platform, Platform::Xiaohongshu);
        assert_eq!(t.id, "6b19778f000000000b007a0f");
        assert_eq!(t.canonical_url.as_deref(), Some(expected));
    }
    assert!(matches!(resolve_target(&format!("{short}x"), &resolver).unwrap(), ResolveOutcome::Unsupported(_)));
    assert!(!looks_like_supported_input("https://www.xiaohongshu.com.evil.org/explore/1234"));
    assert!(matches!(resolve_target("https://www.xiaohongshu.com/user/profile/123", &resolver).unwrap(), ResolveOutcome::Unsupported(_)));
}

fn xhs_html(fields: &str) -> String {
    r#"<script>window.__INITIAL_STATE__ = {"other":undefined,"noteData":{"data":{"noteData":{
        "noteId":"6b19778f000000000b007a0f", FIELDS
    }}}};</script>"#.replace("FIELDS", fields)
}

#[test]
fn xiaohongshu_video_wins_over_embedded_live_slides() {
    let html = xhs_html(r#"
        "type":"video","title":"test:undefined",
        "video":{"media":{"stream":{"h264":[
            {"format":"mp4","height":360,"width":240,"masterUrl":"https://v.xhscdn.com/small.mp4"},
            {"format":"mp4","height":960,"width":720,"masterUrl":"http:\u002F\u002Fv.xhscdn.com/full.mp4?key=1&sig=a"}
        ]}}},
        "imageList":[{"livePhoto":true,"stream":{"h264":[{"masterUrl":"https://v.xhscdn.com/clip.mp4"}]}}]
    "#);
    let items = parse_media(&html, "6b19778f000000000b007a0f").unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].tag, "video");
    assert_eq!(items[0].url, "https://v.xhscdn.com/full.mp4?key=1&sig=a");
    assert_eq!(items[0].desc, "test:undefined");
    assert_eq!(items[0].live_index, None);
    assert!(json::parse(r#"{"other":undefined}"#).is_err());
    assert!(parse_media(&html, "6b251c440000000026013ca6").is_err());
    assert!(parse_media(&html.replace("\"media\"", "\"missing\""), "6b19778f000000000b007a0f").is_err());
    let fallback = xhs_html(r#"
        "type":"video","video":{"mediaV2":"{\"stream\":{\"h264\":[{\"master_url\":\"https://v.xhscdn.com/full.mp4\"}]}}"}
    "#);
    assert_eq!(parse_media(&fallback, "6b19778f000000000b007a0f").unwrap()[0].url, "https://v.xhscdn.com/full.mp4");
}

#[test]
fn xiaohongshu_stills_and_live_clips_follow_original_order() {
    let html = xhs_html(r#"
        "type":"normal","title":"","desc":"雨景\n第二行",
        "imageList":[
            {"url":"https://p.xhscdn.com/preview","infoList":[
                {"imageScene":"H5_DTL","url":"http://p.xhscdn.com/photo!h5_1080jpg"}]},
            {"livePhoto":true,"stream":{"h264":[{"masterUrl":"http://v.xhscdn.com/2.mp4"}]}},
            {"livePhoto":true,"stream":{"h265":[{"backupUrls":["//v.xhscdn.com/3.mp4"]}]}},
            {"livePhoto":true,"url":"https://p.xhscdn.com/cover.jpg"},
            {"url":"https://p.xhscdn.com.evil.org/fake.jpg"}
        ]
    "#);
    let items = parse_media(&html, "6b19778f000000000b007a0f").unwrap();
    assert_eq!(items.len(), 5);
    assert!(items.iter().all(|m| m.count == 5 && m.desc == "雨景"));
    assert_eq!(items[0].url, "https://p.xhscdn.com/photo!h5_1080jpg");
    assert_eq!(items[0].ext.as_deref(), Some(".jpg"));
    assert_eq!(items[1].tag, "live02");
    assert_eq!(items[2].url, "https://v.xhscdn.com/3.mp4");
    assert_eq!(items[3].live_index, Some(4));
    assert!(items[3].url.is_empty() && items[4].url.is_empty());
}

#[test]
fn xiaohongshu_batch_saves_ordered_files_and_skips_existing_downloads() {
    struct Notes(HashMap<String, Vec<MediaItem>>);
    impl SiteResolver for Notes {
        fn resolve_final_url(&self, _: &str) -> Result<String, String> { panic!() }
        fn fetch_xiaohongshu_media(&self, target: &ResolvedTarget) -> Result<Vec<MediaItem>, String> {
            Ok(self.0[&target.id].clone())
        }
    }
    let html = xhs_html(r#""type":"normal","title":"雨景","imageList":[
        {"url":"https://p.xhscdn.com/1.jpg"},{"url":"https://p.xhscdn.com/2.jpg"},
        {"livePhoto":true,"stream":{"h264":[{"masterUrl":"https://v.xhscdn.com/3.mp4"}]}}
    ]"#);
    let mut items = parse_media(&html, "6b19778f000000000b007a0f").unwrap();
    items[0].url = spawn_range_server_typed(b"jpg1".to_vec(), "image/jpeg", "1.jpg");
    items[1].url = spawn_range_server_typed(b"jpg2".to_vec(), "image/jpeg", "2.jpg");
    items[2].url = spawn_range_server(b"live".to_vec());
    let video_html = xhs_html(r#""type":"video","title":"夜景",
        "video":{"media":{"stream":{"h264":[{"masterUrl":"https://v.xhscdn.com/video.mp4"}]}}}"#)
        .replace("6b19778f000000000b007a0f", "6b251c440000000026013ca6");
    let mut video = parse_media(&video_html, "6b251c440000000026013ca6").unwrap();
    video[0].url = spawn_range_server(b"full video".to_vec());
    let resolver = Notes(HashMap::from([
        ("6b19778f000000000b007a0f".to_owned(), items),
        ("6b251c440000000026013ca6".to_owned(), video),
    ]));
    let dir = temp_dir("xhs");
    let opts = BatchOptions {
        out_dir: dir.clone(), base_dir: dir.clone(), workers: 2, whole_mix: true,
        show_browser: true, extract_subtitle: false, bgm_only: false,
        wechat_format: WechatFormat::Html, xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let run = |opts: &BatchOptions| run_batch(
        &[
            "https://www.xiaohongshu.com/explore/6b19778f000000000b007a0f".to_owned(),
            "https://www.xiaohongshu.com/discovery/item/6b251c440000000026013ca6".to_owned(),
        ],
        opts, &resolver, || -> Result<FakeSigner, String> { panic!() }, &AtomicBool::new(false), |_| {},
    ).unwrap();
    assert_eq!(run(&opts).ok, 4);
    assert_eq!(fs::read(dir.join("夜景_26013ca6.mp4")).unwrap(), b"full video");
    assert_eq!(fs::read(dir.join("雨景_0b007a0fimg01.jpg")).unwrap(), b"jpg1");
    assert_eq!(fs::read(dir.join("雨景_0b007a0fimg02.jpg")).unwrap(), b"jpg2");
    assert_eq!(fs::read(dir.join("雨景_0b007a0flive03.mp4")).unwrap(), b"live");
    assert_eq!(run(&opts).skip, 4);
    let bgm_run = run(&BatchOptions { bgm_only: true, ..opts });
    assert_eq!(bgm_run.fail, 0);
    assert_eq!(bgm_run.skip, 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn detect_input_platforms_identifies_single_and_mixed_inputs() {
    assert_eq!(detect_input_platforms(""), DetectedPlatforms::default());
    assert_eq!(detect_input_platforms("随便打点文字"), DetectedPlatforms::default());

    let dy = detect_input_platforms("6.69 复制打开抖音 https://v.douyin.com/H1fvNdJhaNA/");
    assert!(dy.douyin && !dy.wechat && !dy.xiaohongshu && !dy.twitter && !dy.local_media);

    let dy_id = detect_input_platforms("7695650611135770105");
    assert!(dy_id.douyin && !dy_id.wechat);

    let wx = detect_input_platforms("https://mp.weixin.qq.com/s/nY-VJTISVxJn5fyXiuXWVg");
    assert!(wx.wechat && !wx.douyin && !wx.xiaohongshu && !wx.twitter);

    let fake_wx = detect_input_platforms("https://mp.weixin.qq.com.example.com/s/article");
    assert!(!fake_wx.any());

    let xhs = detect_input_platforms("http://xhslink.com/a/abc");
    assert!(xhs.xiaohongshu && !xhs.douyin && !xhs.wechat);

    let tw = detect_input_platforms("https://x.com/NVIDIAAI/status/2134458337437864235?s=20");
    assert!(tw.twitter && !tw.douyin && !tw.wechat);

    let local = detect_input_platforms(r#""D:\下载\demo.mp4""#);
    assert!(local.only_local_media());

    let mixed = detect_input_platforms(
        "https://v.douyin.com/H1fvNdJhaNA/\nhttps://mp.weixin.qq.com/s/nY-VJTISVxJn5fyXiuXWVg",
    );
    assert!(mixed.douyin && mixed.wechat && !mixed.only_local_media());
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
    assert_eq!(store.data.wechat_format, WechatFormat::Html);
    store.data.save_dir = r"E:\视频".to_owned();
    store.data.extract_subtitle = true;
    store.data.bgm_only = true;
    store.data.whole_mix = true;
    store.data.panel_expanded = true;
    store.data.wechat_format = WechatFormat::Both;
    store.data.xiaohongshu_mode = XiaohongshuMode::TextOnly;
    store.save().unwrap();

    let mut again = ConfigStore::new(cfg_path.clone());
    again.load();
    assert_eq!(again.data.save_dir, r"E:\视频");
    assert!(again.data.extract_subtitle);
    assert!(again.data.bgm_only);
    assert!(again.data.whole_mix);
    assert!(!again.data.show_browser);
    assert!(again.data.panel_expanded);
    assert_eq!(again.data.wechat_format, WechatFormat::Both);
    assert_eq!(again.data.xiaohongshu_mode, XiaohongshuMode::TextOnly);

    fs::write(&cfg_path, "{bad json").unwrap();
    let mut fallback = ConfigStore::new(cfg_path);
    assert!(!fallback.load().save_dir.is_empty());
    assert_eq!(fallback.data.wechat_format, WechatFormat::Html);
    assert_eq!(fallback.data.xiaohongshu_mode, XiaohongshuMode::Media);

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
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let events = Mutex::new(Vec::new());
    let resolver = FakeResolver { redirects: HashMap::new(), shares: HashMap::new(), tweets };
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
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let resolver = FakeResolver { redirects: HashMap::new(), shares: HashMap::new(), tweets };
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
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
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
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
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
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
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

#[test]
fn live_photo_unwraps_share_bgm_and_upgrades_to_api_video_and_bgm_only() {
    let share_note = json::parse(r#"{
        "aweme_id": "7695650611135770105",
        "desc": "好喜欢这个bgm#黄昏",
        "images": [{"url_list": ["https://p5.douyinpic.com/a.webp", "https://p5.douyinpic.com/a.jpeg"]}],
        "video": {
            "play_addr": {
                "uri": "https://sf11-cdn-tos.douyinstatic.com/obj/ies-music/7524740680271350578.mp3",
                "url_list": ["https://aweme.snssdk.com/aweme/v1/playwm/?video_id=https://sf11-cdn-tos.douyinstatic.com/obj/ies-music/7524740680271350578.mp3&ratio=720p&line=0"]
            }
        },
        "music": {"mid": "7524740705546292014", "title": "原声"}
    }"#).unwrap();
    assert_eq!(pick_video_url(&share_note), None);
    assert_eq!(
        pick_bgm_url(&share_note).as_deref(),
        Some("https://sf11-cdn-tos.douyinstatic.com/obj/ies-music/7524740680271350578.mp3")
    );
    let share_items = iter_detail_media(&share_note);
    assert_eq!(share_items.len(), 2);
    assert_eq!(share_items[0].tag, "img01");
    assert_eq!(share_items[1].tag, "bgm");
    assert_eq!(
        share_items[1].url,
        "https://sf11-cdn-tos.douyinstatic.com/obj/ies-music/7524740680271350578.mp3"
    );
    assert_eq!(share_items[1].ext, None);

    let bgm_only_items = iter_detail_bgm(&share_note);
    assert_eq!(bgm_only_items.len(), 1);
    assert_eq!(bgm_only_items[0].tag, "bgm");

    let live_mp4_url = spawn_range_server(b"fake-live-mp4-video".to_vec());
    let bgm_mp3_url = spawn_range_server_typed(b"ID3\x04\x00\x00\x00\x00\x00\x00fake-mp3-audio".to_vec(), "audio/mpeg", "bgm.mp3");
    let img_jpg_url = spawn_range_server_typed(b"\xFF\xD8\xFF\xE0fake-jpg".to_vec(), "image/jpeg", "still.jpg");

    let mut shares = HashMap::new();
    shares.insert(
        "7695650611135770105".to_owned(),
        json::parse(&format!(r#"{{
            "aweme_id": "7695650611135770105",
            "desc": "好喜欢这个bgm",
            "images": [{{"url_list": [{}]}}],
            "video": {{
                "play_addr": {{
                    "uri": {},
                    "url_list": ["https://aweme.snssdk.com/aweme/v1/playwm/?video_id={}&ratio=720p&line=0"]
                }}
            }}
        }}"#, json::quote(&img_jpg_url), json::quote(&bgm_mp3_url), bgm_mp3_url)).unwrap(),
    );

    let mut details = HashMap::new();
    details.insert(
        "7695650611135770105".to_owned(),
        json::parse(&format!(r#"{{
            "aweme_id": "7695650611135770105",
            "desc": "好喜欢这个bgm",
            "images": [{{
                "url_list": [{}],
                "live_photo_type": 1,
                "video": {{"play_addr_h264": {{"url_list": [{}]}}}}
            }}],
            "music": {{"play_url": {{"url_list": [{}]}}}}
        }}"#, json::quote(&img_jpg_url), json::quote(&live_mp4_url), json::quote(&bgm_mp3_url))).unwrap(),
    );

    let resolver = FakeResolver { redirects: HashMap::new(), shares, tweets: HashMap::new() };
    let cancel = AtomicBool::new(false);

    // 1. Default mode: upgrades share note to API detail -> downloads Live Photo MP4 + BGM MP3
    let dir_full = temp_dir("live_full");
    let opts_full = BatchOptions {
        out_dir: dir_full.clone(),
        base_dir: dir_full.clone(),
        workers: 2,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let summary_full = run_batch(
        &["https://www.douyin.com/note/7695650611135770105".to_owned()],
        &opts_full,
        &resolver,
        || Ok(FakeSigner { details: details.clone(), mix_pages: HashMap::new() }),
        &cancel,
        |_| {},
    ).unwrap();
    assert_eq!(summary_full.fail, 0);
    assert_eq!(summary_full.ok, 2);
    assert!(dir_full.join("好喜欢这个bgm_35770105live01.mp4").is_file());
    assert!(dir_full.join("好喜欢这个bgm_35770105bgm.mp3").is_file());
    let _ = fs::remove_dir_all(&dir_full);

    // 2. BGM-only mode: uses share BGM directly without even launching signer
    let dir_bgm = temp_dir("live_bgm_only");
    let opts_bgm = BatchOptions {
        out_dir: dir_bgm.clone(),
        base_dir: dir_bgm.clone(),
        workers: 2,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
        bgm_only: true,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let summary_bgm = run_batch(
        &["https://www.douyin.com/note/7695650611135770105".to_owned()],
        &opts_bgm,
        &resolver,
        || -> Result<FakeSigner, String> { panic!("signer must not launch when share page already has BGM") },
        &cancel,
        |_| {},
    ).unwrap();
    assert_eq!(summary_bgm.fail, 0);
    assert_eq!(summary_bgm.ok, 1);
    assert!(dir_bgm.join("好喜欢这个bgm_35770105bgm.mp3").is_file());
    assert!(!dir_bgm.join("好喜欢这个bgm_35770105live01.mp4").is_file());
    let _ = fs::remove_dir_all(&dir_bgm);

    // 3. TaskBoard status formatting for live + bgm
    let mut board = TaskBoard::new(vec!["live".to_owned()]);
    board.on_event(BoardEvent::Resolving { index: Some(0), aweme_id: "7695650611135770105".to_owned() });
    board.on_event(BoardEvent::FileStart {
        name: "好喜欢这个bgm_35770105live01.mp4".to_owned(),
        index: 1,
        count: 2,
        title: "好喜欢这个bgm".to_owned(),
        live_index: Some(1),
    });
    board.on_event(BoardEvent::ItemDone {
        name: "好喜欢这个bgm_35770105live01.mp4".to_owned(),
        size: 341_246,
        live_index: Some(1),
    });
    board.on_event(BoardEvent::FileStart {
        name: "好喜欢这个bgm_35770105bgm.mp3".to_owned(),
        index: 2,
        count: 2,
        title: "好喜欢这个bgm".to_owned(),
        live_index: None,
    });
    assert!(board.rows[0].detail.contains("背景音乐"));
    board.on_event(BoardEvent::ItemDone {
        name: "好喜欢这个bgm_35770105bgm.mp3".to_owned(),
        size: 382_580,
        live_index: None,
    });
    board.on_event(BoardEvent::TargetDone);
    assert_eq!(board.rows[0].status, Status::Done);
    assert!(board.rows[0].detail.contains("1 段实况视频"));
    assert!(board.rows[0].detail.contains("1 首背景音乐"));
}

#[test]
#[ignore]
fn live_douyin_live_photo_and_bgm_only() {
    let link = "https://v.douyin.com/H1fvNdJhaNA/";
    let base_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cancel = AtomicBool::new(false);

    // Full download: Live Photo MP4 + BGM MP3
    let dir_full = temp_dir("real_live_full");
    let opts_full = BatchOptions {
        out_dir: dir_full.clone(),
        base_dir: base_dir.clone(),
        workers: 4,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let s1 = run_batch(
        &[link.to_owned()],
        &opts_full,
        &WinHttpResolver,
        || CdpSigner::launch(&base_dir, false, &cancel),
        &cancel,
        |ev| {
            if !matches!(ev, BoardEvent::Progress { .. }) {
                eprintln!("[REAL LIVE FULL] {ev:?}");
            }
        },
    ).unwrap();
    eprintln!("[REAL LIVE FULL SUMMARY] {s1:?}");
    assert_eq!(s1.fail, 0);
    assert_eq!(s1.ok, 2);
    let files_full: Vec<String> = fs::read_dir(&dir_full)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    eprintln!("[REAL LIVE FULL FILES] {files_full:?}");
    assert!(files_full.iter().any(|f| f.ends_with("live01.mp4")));
    assert!(files_full.iter().any(|f| f.ends_with("bgm.mp3")));
    let _ = fs::remove_dir_all(&dir_full);

    // BGM-only download: instant via share page, no CDP launch
    let dir_bgm = temp_dir("real_live_bgm");
    let opts_bgm = BatchOptions {
        out_dir: dir_bgm.clone(),
        base_dir: base_dir.clone(),
        workers: 4,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
        bgm_only: true,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let s2 = run_batch(
        &[link.to_owned()],
        &opts_bgm,
        &WinHttpResolver,
        || -> Result<CdpSigner, String> { panic!("CDP should not launch for share-page BGM-only") },
        &cancel,
        |ev| {
            if !matches!(ev, BoardEvent::Progress { .. }) {
                eprintln!("[REAL LIVE BGM] {ev:?}");
            }
        },
    ).unwrap();
    eprintln!("[REAL LIVE BGM SUMMARY] {s2:?}");
    assert_eq!(s2.fail, 0);
    assert_eq!(s2.ok, 1);
    let files_bgm: Vec<String> = fs::read_dir(&dir_bgm)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    eprintln!("[REAL LIVE BGM FILES] {files_bgm:?}");
    assert_eq!(files_bgm.len(), 1);
    assert!(files_bgm[0].ends_with("bgm.mp3"));
    let _ = fs::remove_dir_all(&dir_bgm);
}

#[test]
fn xiaohongshu_text_extraction_supports_text_only_and_both_modes() {
    let html = xhs_html(r#"
        "type":"normal",
        "title":"秋日京都散步清单",
        "desc":"第一段正文\n#京都旅行[话题]# 一定要早起去清水寺",
        "user":{"nickname":"旅行记录官"},
        "time":1700000000000,
        "ipLocation":"日本",
        "tagList":[{"name":"京都旅行"},{"name":"赏枫"}],
        "imageList":[{"url":"https://p.xhscdn.com/1.jpg"}]
    "#);
    let url = "https://www.xiaohongshu.com/discovery/item/6b19778f000000000b007a0f";
    let mut note = parse_note(&html, "6b19778f000000000b007a0f", Some(url)).unwrap();
    let txt = note.text.as_ref().unwrap().format_txt();
    assert!(txt.contains("标题：秋日京都散步清单"));
    assert!(txt.contains("作者：旅行记录官（日本）"));
    assert!(txt.contains("时间：2023-11-15 06:13"));
    assert!(txt.contains("链接：https://www.xiaohongshu.com/discovery/item/6b19778f000000000b007a0f"));
    assert!(txt.contains("#京都旅行 一定要早起去清水寺"));
    assert!(!txt.contains("[话题]#"));
    assert!(txt.contains("话题：#赏枫"));

    let img_url = spawn_range_server_typed(b"\xFF\xD8\xFF\xE0jpg".to_vec(), "image/jpeg", "1.jpg");
    note.items[0].url = img_url;

    struct NoteResolver(NoteContent);
    impl SiteResolver for NoteResolver {
        fn resolve_final_url(&self, _: &str) -> Result<String, String> { panic!() }
        fn fetch_xiaohongshu_note(&self, _: &ResolvedTarget) -> Result<NoteContent, String> {
            Ok(self.0.clone())
        }
    }

    let resolver = NoteResolver(note);
    let cancel = AtomicBool::new(false);

    // 1. TextOnly: saves only .txt, skips image download
    let dir_txt = temp_dir("xhs_text_only");
    let opts_txt = BatchOptions {
        out_dir: dir_txt.clone(),
        base_dir: dir_txt.clone(),
        workers: 2,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::TextOnly,
    };
    let s1 = run_batch(&[url.to_owned()], &opts_txt, &resolver, || -> Result<FakeSigner, String> { panic!() }, &cancel, |_| {}).unwrap();
    assert_eq!(s1.fail, 0);
    assert_eq!(s1.ok, 1);
    let txt_path = dir_txt.join("秋日京都散步清单_0b007a0f.txt");
    assert!(txt_path.is_file());
    assert!(!dir_txt.join("秋日京都散步清单_0b007a0fimg01.jpg").exists());
    assert_eq!(fs::read_to_string(&txt_path).unwrap(), txt);
    // Re-running skips identical .txt
    let s1_again = run_batch(&[url.to_owned()], &opts_txt, &resolver, || -> Result<FakeSigner, String> { panic!() }, &cancel, |_| {}).unwrap();
    assert_eq!(s1_again.skip, 1);
    assert_eq!(s1_again.ok, 0);
    let _ = fs::remove_dir_all(&dir_txt);

    // 2. Both: saves both .txt and image
    let dir_both = temp_dir("xhs_both");
    let opts_both = BatchOptions {
        out_dir: dir_both.clone(),
        base_dir: dir_both.clone(),
        xiaohongshu_mode: XiaohongshuMode::Both,
        ..opts_txt
    };
    let s2 = run_batch(&[url.to_owned()], &opts_both, &resolver, || -> Result<FakeSigner, String> { panic!() }, &cancel, |_| {}).unwrap();
    assert_eq!(s2.fail, 0);
    assert_eq!(s2.ok, 2);
    assert!(dir_both.join("秋日京都散步清单_0b007a0f.txt").is_file());
    assert!(dir_both.join("秋日京都散步清单_0b007a0fimg01.jpg").is_file());
    let _ = fs::remove_dir_all(&dir_both);
}

#[test]
fn douyin_article_command_resolution_search_and_offline_html_export() {
    let cmd = "7- 06/12 o@q.re :9pm 【我们究竟需不需要万圣节？兼谈我们:/ 的节日主权】长按复制打开抖音，即可阅读文章 ※※GVebjq0H2bGwc9※※";
    assert!(looks_like_douyin(cmd));
    assert!(looks_like_supported_input(cmd));
    assert!(detect_input_platforms(cmd).douyin);
    assert_eq!(
        extract_command_title(cmd).as_deref(),
        Some("我们究竟需不需要万圣节？兼谈我们的节日主权")
    );
    assert_eq!(download_inputs(cmd), vec![cmd]);

    let resolver = FakeResolver::with_redirects(HashMap::new());
    let ResolveOutcome::Found(target) = resolve_target(cmd, &resolver).unwrap() else { panic!() };
    assert_eq!(target.platform, Platform::Douyin);
    assert_eq!(
        target.id,
        format!("{SEARCH_TARGET_PREFIX}我们究竟需不需要万圣节？兼谈我们的节日主权")
    );
    let ResolveOutcome::Found(direct) = resolve_target("https://www.douyin.com/article/7699999999999999163", &resolver).unwrap() else { panic!() };
    assert_eq!(direct.platform, Platform::Douyin);
    assert_eq!(direct.id, "7699999999999999163");

    let png_bytes = b"\x89PNG\r\n\x1A\nfake-png-payload".to_vec();
    let img_url = spawn_range_server_typed(png_bytes, "image/png", "photo.png");

    let fe_data = format!(r#"{{"image_list":[{{"markdown_url":"md://img1","resize_url":{}}}]}}"#, json::quote(&img_url));
    let article_content = r###"{"markdown":"## 引言\n\n这是**加粗**正文与 <script>alert(1)</script>。\n\n![插图](md://img1 width=800 height=600 \"现场配图\")\n\n> 独立思考"}"###;
    let article_detail = json::parse(&format!(r#"{{
        "aweme_id": "7699999999999999163",
        "aweme_type": 163,
        "create_time": 1700000000,
        "desc": "我们究竟需不需要万圣节？兼谈我们的节日主权",
        "author": {{"nickname": "深度观察"}},
        "article_info": {{
            "article_title": "我们究竟需不需要万圣节？兼谈我们的节日主权",
            "article_content": {},
            "fe_data": {}
        }}
    }}"#, json::quote(article_content), json::quote(&fe_data))).unwrap();

    let parsed = parse_article(&article_detail).unwrap();
    assert_eq!(parsed.title, "我们究竟需不需要万圣节？兼谈我们的节日主权");
    assert_eq!(parsed.image_map.get("md://img1").map(String::as_str), Some(img_url.as_str()));
    let preview_html = render_article_html(&parsed, &mut |u| u.to_owned());
    assert!(preview_html.contains("<h2>引言</h2>"));
    assert!(preview_html.contains("<strong>加粗</strong>"));
    assert!(preview_html.contains("<figcaption>现场配图</figcaption>"));
    assert!(preview_html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));

    let search_json = json::parse(r#"{"status_code":0,"data":[
        {"aweme_info":{"aweme_id":"1111111111111111111","aweme_type":0,"desc":"我们究竟需不需要万圣节 视频讨论"}},
        {"aweme_info":{"aweme_id":"7699999999999999163","aweme_type":163,"article_info":{"article_title":"我们究竟需不需要万圣节？兼谈我们的节日主权","article_content":"{\"markdown\":\"ok\"}"}}}
    ]}"#).unwrap();
    assert_eq!(
        pick_best_search_match(&search_json, "我们究竟需不需要万圣节？兼谈我们的节日主权").as_deref(),
        Some("7699999999999999163")
    );

    struct SearchSigner {
        search_json: JsonVal,
        detail: JsonVal,
    }
    impl DouyinSigner for SearchSigner {
        fn get_json(&mut self, base_url: &str, _: &[(&str, String)], _: &AtomicBool) -> Result<JsonVal, String> {
            if base_url.contains("search/single") {
                return Ok(self.search_json.clone());
            }
            let mut map = std::collections::BTreeMap::new();
            map.insert("aweme_detail".to_owned(), self.detail.clone());
            Ok(JsonVal::Obj(map))
        }
    }

    let dir = temp_dir("dy_article");
    let cancel = AtomicBool::new(false);
    let opts = BatchOptions {
        out_dir: dir.clone(),
        base_dir: dir.clone(),
        workers: 2,
        whole_mix: false,
        show_browser: false,
        extract_subtitle: false,
        bgm_only: false,
        wechat_format: WechatFormat::Html,
        xiaohongshu_mode: XiaohongshuMode::Media,
    };
    let s = run_batch(
        &[cmd.to_owned()],
        &opts,
        &resolver,
        || Ok(SearchSigner { search_json: search_json.clone(), detail: article_detail.clone() }),
        &cancel,
        |_| {},
    ).unwrap();
    assert_eq!(s.fail, 0);
    assert_eq!(s.ok, 1);
    let out_html = dir.join("我们究竟需不需要万圣节？兼谈我们的节日主权_99999163.html");
    assert!(out_html.is_file());
    let saved = fs::read_to_string(&out_html).unwrap();
    assert!(saved.contains("data:image/png;base64,"));
    assert!(saved.contains("深度观察"));
    // Second run skips existing offline article
    let s2 = run_batch(
        &[cmd.to_owned()],
        &opts,
        &resolver,
        || Ok(SearchSigner { search_json, detail: article_detail }),
        &cancel,
        |_| {},
    ).unwrap();
    assert_eq!(s2.skip, 1);
    assert_eq!(s2.ok, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn input_tracker_replaces_previous_run_and_detects_duplicates() {
    let mut tracker = InputTracker::new();
    let link_a = "https://v.douyin.com/aaa111/";
    let link_b = "https://v.douyin.com/bbb222/";
    let link_c = "https://mp.weixin.qq.com/s/ccc333";

    let out1 = tracker.apply_paste("", link_a, PasteSource::Button);
    assert_eq!(out1.action, PasteAction::SetText { text: link_a.to_owned(), scroll_end: false });
    assert!(!out1.notice_is_err);
    assert_eq!(out1.flash, Some(PasteFlash::New));
    assert_eq!(out1.receipt, Some(PasteReceipt::Pasted));

    tracker.on_run_started(link_a);
    assert!(!tracker.is_previous_run());
    tracker.on_run_finished(link_a);
    assert!(tracker.is_previous_run());

    let wrapped_a = "8.46 复制打开抖音 https://v.douyin.com/aaa111/ 看看";
    let dup = tracker.apply_paste(link_a, wrapped_a, PasteSource::Button);
    assert_eq!(dup.action, PasteAction::KeepUnchanged);
    assert!(dup.notice_is_err);
    assert_eq!(dup.flash, Some(PasteFlash::Duplicate));
    assert_eq!(dup.receipt, Some(PasteReceipt::Duplicate));
    assert!(tracker.is_previous_run());

    let rep = tracker.apply_paste(link_a, link_b, PasteSource::EditCursor { at_end: true });
    assert_eq!(rep.action, PasteAction::SetText { text: link_b.to_owned(), scroll_end: false });
    assert!(!rep.notice_is_err);
    assert_eq!(rep.flash, Some(PasteFlash::New));
    assert_eq!(rep.receipt, Some(PasteReceipt::Replaced));
    assert!(!tracker.is_previous_run());

    let app = tracker.apply_paste(link_b, link_c, PasteSource::Button);
    assert_eq!(
        app.action,
        PasteAction::SetText { text: format!("{link_b}\r\n{link_c}"), scroll_end: true }
    );
    assert!(!app.notice_is_err);
    assert_eq!(app.receipt, Some(PasteReceipt::Appended));

    let cur_batch = format!("{link_b}\r\n{link_c}");
    let dup_cur = tracker.apply_paste(&cur_batch, link_c, PasteSource::Button);
    assert_eq!(dup_cur.action, PasteAction::KeepUnchanged);
    assert!(dup_cur.notice_is_err);
    assert_eq!(dup_cur.receipt, Some(PasteReceipt::Duplicate));

    tracker.on_cleared();
    let re_a = tracker.apply_paste("", link_a, PasteSource::Button);
    assert_eq!(re_a.action, PasteAction::SetText { text: link_a.to_owned(), scroll_end: false });
    assert!(re_a.notice_is_err);
    assert!(tracker.is_previous_run());
    assert_eq!(re_a.receipt, Some(PasteReceipt::Duplicate));
}

#[test]
fn input_tracker_external_run_and_manual_edit_keep_expected_state() {
    let mut tracker = InputTracker::new();
    let link_a = "https://x.com/user/status/1234567890";
    let link_b = "https://x.com/user/status/9876543210";

    tracker.apply_paste("", link_a, PasteSource::Button);
    tracker.on_external_run_started();
    tracker.on_run_finished(link_a);
    assert!(!tracker.is_previous_run());

    tracker.on_run_started(link_a);
    tracker.on_run_finished(link_a);
    assert!(tracker.is_previous_run());
    tracker.on_manual_edit();
    assert!(!tracker.is_previous_run());
    let cur = format!("{link_a}\r\n");
    let ins = tracker.apply_paste(&cur, link_b, PasteSource::EditCursor { at_end: true });
    assert_eq!(ins.action, PasteAction::InsertAtSelection { text: link_b.to_owned() });
    assert!(!ins.notice_is_err);
}
