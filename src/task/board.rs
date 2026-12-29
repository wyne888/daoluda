use std::fs;
use std::path::PathBuf;

use crate::json::{self, JsonVal};
use crate::wechat::WechatFormat;
use crate::xiaohongshu::XiaohongshuMode;

pub const DEFAULT_SAVE_DIR: &str = r"D:\下载";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Queued,
    Resolving,
    Downloading,
    Transcribing,
    Done,
    Failed,
    Skipped,
    Cancelled,
}

impl Status {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Queued => "排队中",
            Self::Resolving => "解析中",
            Self::Downloading => "下载中",
            Self::Transcribing => "识别字幕",
            Self::Done => "已完成",
            Self::Failed => "失败",
            Self::Skipped => "已跳过",
            Self::Cancelled => "已取消",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub save_dir: String,
    pub extract_subtitle: bool,
    pub bgm_only: bool,
    pub whole_mix: bool,
    pub show_browser: bool,
    pub panel_expanded: bool,
    pub wechat_format: WechatFormat,
    pub xiaohongshu_mode: XiaohongshuMode,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            save_dir: DEFAULT_SAVE_DIR.to_owned(),
            extract_subtitle: false,
            bgm_only: false,
            whole_mix: false,
            show_browser: false,
            panel_expanded: false,
            wechat_format: WechatFormat::Html,
            xiaohongshu_mode: XiaohongshuMode::Media,
        }
    }
}

pub struct ConfigStore {
    pub path: PathBuf,
    pub data: AppConfig,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path, data: AppConfig::default() }
    }

    pub fn load(&mut self) -> &AppConfig {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return &self.data;
        };
        let Ok(val) = json::parse(&raw) else {
            return &self.data;
        };
        if let Some(dir) = val.get("save_dir").and_then(JsonVal::as_str).filter(|d| !d.trim().is_empty()) {
            self.data.save_dir = dir.to_owned();
        }
        if let Some(v) = val.get("extract_subtitle").and_then(JsonVal::as_bool) {
            self.data.extract_subtitle = v;
        }
        if let Some(v) = val.get("bgm_only").and_then(JsonVal::as_bool) {
            self.data.bgm_only = v;
        }
        if let Some(v) = val.get("whole_mix").and_then(JsonVal::as_bool) {
            self.data.whole_mix = v;
        }
        if let Some(v) = val.get("show_browser").and_then(JsonVal::as_bool) {
            self.data.show_browser = v;
        }
        if let Some(v) = val.get("panel_expanded").and_then(JsonVal::as_bool) {
            self.data.panel_expanded = v;
        }
        if let Some(fmt) = val
            .get("wechat_format")
            .and_then(JsonVal::as_str)
            .and_then(WechatFormat::from_config_str)
        {
            self.data.wechat_format = fmt;
        }
        if let Some(mode) = val
            .get("xiaohongshu_mode")
            .and_then(JsonVal::as_str)
            .and_then(XiaohongshuMode::from_config_str)
        {
            self.data.xiaohongshu_mode = mode;
        }
        &self.data
    }

    pub fn save(&self) -> Result<(), String> {
        let content = format!(
            "{{\n  \"save_dir\": {},\n  \"extract_subtitle\": {},\n  \"bgm_only\": {},\n  \"whole_mix\": {},\n  \"show_browser\": {},\n  \"panel_expanded\": {},\n  \"wechat_format\": {},\n  \"xiaohongshu_mode\": {}\n}}\n",
            json::quote(&self.data.save_dir),
            self.data.extract_subtitle,
            self.data.bgm_only,
            self.data.whole_mix,
            self.data.show_browser,
            self.data.panel_expanded,
            json::quote(self.data.wechat_format.as_str()),
            json::quote(self.data.xiaohongshu_mode.as_str())
        );
        let tmp = PathBuf::from(format!("{}.tmp", self.path.display()));
        fs::write(&tmp, content.as_bytes()).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&self.path);
        fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

pub fn friendly_error(error: &str) -> String {
    let reason = error.trim();
    let lowered = reason.to_ascii_lowercase();
    if lowered.contains("executable doesn't exist") || lowered.contains("未找到 chrome") {
        return "缺少可用浏览器（Chrome / Edge），请安装或检查浏览器路径。".to_owned();
    }
    if lowered.contains("secsdk") || lowered.contains("timeout") || lowered.contains("timed out") {
        return "连接超时，请检查网络，或在选项中开启「显示浏览器」后重试。".to_owned();
    }
    if reason.contains("403") || reason.contains("404") {
        return "无法访问媒体文件，请确认作品可正常播放，再重新复制链接。".to_owned();
    }
    if lowered.contains("permission denied") || reason.contains("拒绝访问") {
        return "无法写入文件，请关闭已打开的文件或更换保存位置。".to_owned();
    }
    if lowered.contains("http") || lowered.contains("net::") || lowered.contains("connection") {
        return "网络访问失败，请检查网络连接后重试。".to_owned();
    }
    if lowered.contains("browser") || lowered.contains("cdp") {
        return "浏览器无法启动或已关闭，请关闭其他下载窗口后重试。".to_owned();
    }
    if reason.is_empty() {
        return "任务中断，请重新尝试。".to_owned();
    }
    reason.lines().next().unwrap_or(reason).chars().take(180).collect()
}

pub fn file_size(size: u64) -> String {
    if size < 1_048_576 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MB", size as f64 / 1_048_576.0)
    }
}

#[derive(Debug, Clone)]
pub enum BoardEvent {
    Checking { index: usize },
    Connecting { index: usize },
    Resolving { index: Option<usize>, aweme_id: String },
    Recognized { index: usize },
    Unrecognized { index: Option<usize>, note: String },
    NoTargets { reason: String },
    MixInfo { label: String, count: u64 },
    FileStart { name: String, index: usize, count: usize, title: String, live_index: Option<usize> },
    Progress { done: u64, total: u64 },
    ArticleStatus { detail: String },
    ItemDone { name: String, size: u64, live_index: Option<usize> },
    ItemSkip { name: String, size: u64 },
    SubtitleStatus { detail: String },
    SubtitleDone { segments: usize },
    ItemFail { reason: String },
    TargetDone,
    BatchDone,
    EngineFail { reason: String },
    WorkerExit,
}

fn is_audio_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".mp3", ".m4a", ".aac", ".ogg", ".flac", ".wav"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

#[derive(Debug, Clone)]
pub struct Row {
    pub text: String,
    pub status: Status,
    pub detail: String,
    pub files_done: usize,
    pub files_skip: usize,
    pub files_fail: usize,
    pub subtitles_done: usize,
    pub error: String,
    pub size: u64,
    pub skipped_size: u64,
    pub pct: Option<u8>,
    pub name: String,
    pub title: String,
    pub file_index: usize,
    pub file_count: usize,
    pub live_index: Option<usize>,
    pub live_done: usize,
    pub audio_done: usize,
}

impl Row {
    pub fn new(text: String) -> Self {
        Self {
            text,
            status: Status::Queued,
            detail: "等待处理".to_owned(),
            files_done: 0,
            files_skip: 0,
            files_fail: 0,
            subtitles_done: 0,
            error: String::new(),
            size: 0,
            skipped_size: 0,
            pct: None,
            name: String::new(),
            title: String::new(),
            file_index: 1,
            file_count: 1,
            live_index: None,
            live_done: 0,
            audio_done: 0,
        }
    }

    pub fn label(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let s: String = self.text.trim().split('?').next().unwrap_or("").chars().take(100).collect();
        if s.is_empty() { "作品链接".to_owned() } else { s }
    }

    fn set_progress(&mut self, mut detail: String, fraction: Option<f64>) {
        if self.file_count > 1 {
            detail = format!("第 {}/{} 个文件 · {detail}", self.file_index, self.file_count);
        }
        if let Some(li) = self.live_index {
            detail = format!("实况视频 {li:02} · {detail}");
        } else if is_audio_file_name(&self.name) {
            detail = format!("背景音乐 · {detail}");
        }
        self.detail = detail;
        self.pct = if fraction.is_some() || self.file_count > 1 {
            let f = (self.file_index.saturating_sub(1) as f64 + fraction.unwrap_or(0.0)) / self.file_count.max(1) as f64;
            Some((100.0 * f).min(99.0) as u8)
        } else {
            None
        };
    }

    pub fn finish(&mut self) {
        if self.files_fail > 0 || (self.files_done == 0 && self.files_skip == 0 && self.subtitles_done == 0) {
            self.status = Status::Failed;
            let base = if self.error.is_empty() {
                "没有获取到文件，请检查作品是否可见。".to_owned()
            } else {
                self.error.clone()
            };
            self.detail = if self.files_done > 0 {
                format!("已保存 {} 个文件。{base}", self.files_done)
            } else {
                base
            };
        } else if self.files_done == 0 && self.subtitles_done == 0 {
            self.status = Status::Skipped;
            self.detail = format!("{} 个文件已存在 · {}", self.files_skip, file_size(self.skipped_size));
        } else {
            self.status = Status::Done;
            let mut parts = Vec::new();
            if self.files_done > 0 {
                let mut saved_parts = Vec::new();
                if self.live_done > 0 {
                    saved_parts.push(format!("{} 段实况视频", self.live_done));
                }
                let other = self.files_done.saturating_sub(self.live_done + self.audio_done);
                if other > 0 && (self.live_done > 0 || self.audio_done > 0) {
                    saved_parts.push(format!("{other} 个其他文件"));
                }
                if self.audio_done > 0 {
                    saved_parts.push(format!("{} 首背景音乐", self.audio_done));
                }
                let saved = if saved_parts.is_empty() {
                    format!("{} 个文件", self.files_done)
                } else {
                    saved_parts.join("、")
                };
                parts.push(format!("已保存 {saved} · {}", file_size(self.size)));
            } else if self.files_skip > 0 {
                parts.push(format!("视频已存在 ({})", file_size(self.skipped_size)));
            }
            if self.subtitles_done > 0 {
                parts.push(format!("已提取 {} 份字幕 (.srt/.txt)", self.subtitles_done));
            }
            if self.files_done > 0 && self.files_skip > 0 {
                parts.push(format!("已有 {} 个", self.files_skip));
            }
            self.detail = parts.join(" · ");
        }
        self.pct = None;
    }
}

pub struct TaskBoard {
    pub rows: Vec<Row>,
    pub current: Option<usize>,
}

impl TaskBoard {
    pub fn new(texts: Vec<String>) -> Self {
        Self { rows: texts.into_iter().map(Row::new).collect(), current: None }
    }

    fn select(&self, idx: Option<usize>) -> Option<usize> {
        if let Some(i) = idx {
            return (i < self.rows.len()).then_some(i);
        }
        self.rows.iter().position(|r| r.status == Status::Queued)
    }

    fn finish_current(&mut self) {
        if let Some(i) = self.current.take() {
            self.rows[i].finish();
        }
    }

    pub fn on_event(&mut self, event: BoardEvent) {
        match event {
            BoardEvent::Checking { index } => self.enter_resolving(Some(index), "正在识别作品链接"),
            BoardEvent::Connecting { index } => self.enter_resolving(Some(index), "正在连接抖音"),
            BoardEvent::Resolving { index, .. } => self.enter_resolving(index, "正在读取作品信息"),
            BoardEvent::Recognized { index } => {
                if let Some(row) = self.rows.get_mut(index) {
                    row.status = Status::Queued;
                    row.detail = "链接已识别，等待下载".to_owned();
                }
                if self.current == Some(index) {
                    self.current = None;
                }
            }
            BoardEvent::Unrecognized { index, note } => {
                if let Some(i) = self.select(index) {
                    self.rows[i].status = Status::Skipped;
                    self.rows[i].detail = if note.is_empty() {
                        "未识别到支持的链接或本地音视频文件。".to_owned()
                    } else {
                        note
                    };
                    if self.current == Some(i) {
                        self.current = None;
                    }
                }
            }
            BoardEvent::NoTargets { reason } => {
                for row in &mut self.rows {
                    if row.status == Status::Queued {
                        row.status = Status::Skipped;
                        row.detail = reason.clone();
                    }
                }
            }
            BoardEvent::TargetDone | BoardEvent::BatchDone => self.finish_current(),
            BoardEvent::EngineFail { reason } => self.fail_pending(&reason),
            BoardEvent::WorkerExit => {}
            other => {
                let Some(ci) = self.current else { return };
                let row = &mut self.rows[ci];
                match other {
                    BoardEvent::MixInfo { label, count } => {
                        row.detail = format!("合集《{label}》共 {count} 集");
                    }
                    BoardEvent::FileStart { name, index, count, title, live_index } => {
                        row.name = name;
                        row.live_index = live_index;
                        row.file_index = index.max(1);
                        row.file_count = count.max(1);
                        row.title = if row.file_count > 1 {
                            title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect()
                        } else {
                            String::new()
                        };
                        row.status = Status::Downloading;
                        row.set_progress("正在获取文件".to_owned(), None);
                    }
                    BoardEvent::ArticleStatus { detail } => {
                        row.status = Status::Resolving;
                        row.detail = detail;
                        row.pct = None;
                    }
                    BoardEvent::Progress { done, total } => {
                        row.status = Status::Downloading;
                        let detail = if total > 0 {
                            format!("{} / {}", file_size(done), file_size(total))
                        } else {
                            file_size(done)
                        };
                        row.set_progress(detail, (total > 0).then(|| done as f64 / total as f64));
                    }
                    BoardEvent::ItemDone { name, size, live_index } => {
                        row.files_done += 1;
                        if live_index.is_some() {
                            row.live_done += 1;
                        } else if is_audio_file_name(&name) {
                            row.audio_done += 1;
                        }
                        row.size += size;
                        row.name = name;
                        row.set_progress("文件已保存".to_owned(), Some(1.0));
                    }
                    BoardEvent::ItemSkip { name, size } => {
                        row.files_skip += 1;
                        row.skipped_size += size;
                        row.name = name;
                        row.set_progress("文件已存在".to_owned(), Some(1.0));
                    }
                    BoardEvent::SubtitleStatus { detail } => {
                        row.status = Status::Transcribing;
                        row.detail = detail;
                        row.pct = None;
                    }
                    BoardEvent::SubtitleDone { segments } => {
                        row.subtitles_done += 1;
                        row.detail = format!("字幕已保存（{segments} 句）");
                    }
                    BoardEvent::ItemFail { reason } => {
                        row.files_fail += 1;
                        let msg = friendly_error(&reason);
                        row.error = msg.clone();
                        row.detail = msg;
                    }
                    _ => {}
                }
            }
        }
    }

    fn enter_resolving(&mut self, idx: Option<usize>, detail: &str) {
        let target = self.select(idx);
        if self.current != target {
            self.finish_current();
        }
        self.current = target;
        if let Some(i) = target {
            self.rows[i].status = Status::Resolving;
            self.rows[i].detail = detail.to_owned();
        }
    }

    pub fn fail_pending(&mut self, error: &str) {
        let msg = friendly_error(error);
        for row in &mut self.rows {
            if matches!(row.status, Status::Queued | Status::Resolving | Status::Downloading | Status::Transcribing) {
                row.status = Status::Failed;
                row.detail = msg.clone();
                row.pct = None;
            }
        }
        self.current = None;
    }

    pub fn cancel_pending(&mut self) {
        if let Some(i) = self.current.take() {
            self.rows[i].status = Status::Cancelled;
            self.rows[i].detail = "已取消下载".to_owned();
            self.rows[i].pct = None;
        }
        for row in &mut self.rows {
            if row.status == Status::Queued {
                row.status = Status::Skipped;
                row.detail = "已取消".to_owned();
            }
        }
    }

    pub fn summary(&self) -> String {
        let ok = self.rows.iter().filter(|r| r.status == Status::Done).count();
        let bad = self.rows.iter().filter(|r| r.status == Status::Failed).count();
        let skp = self.rows.iter().filter(|r| matches!(r.status, Status::Skipped | Status::Cancelled)).count();
        format!("完成 {ok}  失败 {bad}  跳过 {skp}")
    }
}
