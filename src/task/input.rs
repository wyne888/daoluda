use crate::site::{download_inputs, looks_like_supported_input};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteReceipt {
    Replaced,
    Pasted,
    Appended,
    Duplicate,
}

impl PasteReceipt {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Replaced => "已换新",
            Self::Pasted => "已粘贴",
            Self::Appended => "已追加",
            Self::Duplicate => "未变化",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteFlash {
    New,
    Duplicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteSource {
    Button,
    EditReplaceAll,
    EditCursor { at_end: bool },
    EditPartialSelection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteAction {
    SetText { text: String, scroll_end: bool },
    InsertAtSelection { text: String },
    KeepUnchanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteOutcome {
    pub action: PasteAction,
    pub notice: String,
    pub notice_is_err: bool,
    pub flash: Option<PasteFlash>,
    pub receipt: Option<PasteReceipt>,
}

#[derive(Debug, Default)]
pub struct InputTracker {
    from_previous_run: bool,
    running_from_input: bool,
    last_run_inputs: Vec<String>,
}

fn normalized_inputs(text: &str) -> Vec<String> {
    download_inputs(text)
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn same_input_set(a: &[String], b: &[String]) -> bool {
    !a.is_empty() && a.len() == b.len() && a.iter().all(|x| b.contains(x))
}

fn all_contained(needles: &[String], haystack: &[String]) -> bool {
    !needles.is_empty() && needles.iter().all(|x| haystack.contains(x))
}

fn pasted_notice(replaced: bool, count: usize) -> String {
    match (replaced, count) {
        (true, n) if n > 1 => format!("已替换为 {n} 条新链接"),
        (true, _) => "已替换为新链接".to_owned(),
        (false, n) if n > 1 => format!("已粘贴 {n} 条新链接"),
        (false, _) => "已粘贴新链接".to_owned(),
    }
}

impl InputTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub const fn is_previous_run(&self) -> bool {
        self.from_previous_run
    }

    pub fn on_startup_autofill(&mut self) {
        self.from_previous_run = false;
    }

    pub fn on_run_started(&mut self, raw_input: &str) {
        self.running_from_input = true;
        self.from_previous_run = false;
        self.last_run_inputs = normalized_inputs(raw_input);
    }

    pub fn on_external_run_started(&mut self) {
        self.running_from_input = false;
    }

    pub fn on_run_finished(&mut self, current_text: &str) {
        if !self.running_from_input {
            return;
        }
        self.running_from_input = false;
        self.from_previous_run = !current_text.trim().is_empty();
    }

    pub fn on_cleared(&mut self) {
        self.from_previous_run = false;
    }

    pub fn on_manual_edit(&mut self) {
        self.from_previous_run = false;
    }

    pub fn on_drop_files(&mut self, current_text: &str, files: &[String]) -> (String, bool) {
        let joined = files.join("\r\n");
        let replaced = self.from_previous_run && !current_text.trim().is_empty();
        let next = if current_text.trim().is_empty() || self.from_previous_run {
            joined
        } else {
            format!("{}\r\n{joined}", current_text.trim_end_matches(['\r', '\n']))
        };
        self.from_previous_run = false;
        (next, replaced)
    }

    pub fn apply_paste(&mut self, current_text: &str, clip_raw: &str, source: PasteSource) -> PasteOutcome {
        let clip = clip_raw.trim();
        if clip.is_empty() {
            return PasteOutcome {
                action: PasteAction::KeepUnchanged,
                notice: "剪贴板里没有文字，请先复制链接".to_owned(),
                notice_is_err: true,
                flash: None,
                receipt: None,
            };
        }

        let cur_trimmed = current_text.trim();
        let clip_items = normalized_inputs(clip);
        let cur_items = normalized_inputs(cur_trimmed);
        let matches_last_run = same_input_set(&clip_items, &self.last_run_inputs);

        if cur_trimmed.is_empty() {
            self.from_previous_run = matches_last_run;
            if matches_last_run {
                return PasteOutcome {
                    action: PasteAction::SetText { text: clip.to_owned(), scroll_end: false },
                    notice: "与上次下载的链接相同，若要下新内容请重新复制".to_owned(),
                    notice_is_err: true,
                    flash: Some(PasteFlash::Duplicate),
                    receipt: Some(PasteReceipt::Duplicate),
                };
            }
            let count = clip_items.len().max(1);
            return PasteOutcome {
                action: PasteAction::SetText { text: clip.to_owned(), scroll_end: false },
                notice: pasted_notice(false, count),
                notice_is_err: false,
                flash: Some(PasteFlash::New),
                receipt: Some(PasteReceipt::Pasted),
            };
        }

        if self.from_previous_run && source != PasteSource::EditPartialSelection {
            if clip == cur_trimmed || all_contained(&clip_items, &cur_items) || matches_last_run {
                return PasteOutcome {
                    action: PasteAction::KeepUnchanged,
                    notice: "剪贴板仍是上次的链接，请先复制新链接".to_owned(),
                    notice_is_err: true,
                    flash: Some(PasteFlash::Duplicate),
                    receipt: Some(PasteReceipt::Duplicate),
                };
            }
            let count = clip_items.len().max(1);
            self.from_previous_run = false;
            return PasteOutcome {
                action: PasteAction::SetText { text: clip.to_owned(), scroll_end: false },
                notice: pasted_notice(true, count),
                notice_is_err: false,
                flash: Some(PasteFlash::New),
                receipt: Some(PasteReceipt::Replaced),
            };
        }

        match source {
            PasteSource::Button => {
                if clip == cur_trimmed || all_contained(&clip_items, &cur_items) {
                    return PasteOutcome {
                        action: PasteAction::KeepUnchanged,
                        notice: "这条链接已在输入框里，请复制新链接".to_owned(),
                        notice_is_err: true,
                        flash: Some(PasteFlash::Duplicate),
                        receipt: Some(PasteReceipt::Duplicate),
                    };
                }
                let next = format!("{}\r\n{clip}", current_text.trim_end_matches(['\r', '\n']));
                let total = normalized_inputs(&next).len().max(1);
                PasteOutcome {
                    action: PasteAction::SetText { text: next, scroll_end: true },
                    notice: format!("已追加，共 {total} 条链接"),
                    notice_is_err: false,
                    flash: Some(PasteFlash::New),
                    receipt: Some(PasteReceipt::Appended),
                }
            }
            PasteSource::EditReplaceAll => {
                if clip == cur_trimmed || same_input_set(&clip_items, &cur_items) {
                    return PasteOutcome {
                        action: PasteAction::KeepUnchanged,
                        notice: "剪贴板与当前链接相同，请先复制新链接".to_owned(),
                        notice_is_err: true,
                        flash: Some(PasteFlash::Duplicate),
                        receipt: Some(PasteReceipt::Duplicate),
                    };
                }
                if matches_last_run {
                    self.from_previous_run = true;
                    return PasteOutcome {
                        action: PasteAction::SetText { text: clip.to_owned(), scroll_end: false },
                        notice: "与上次下载的链接相同，若要下新内容请重新复制".to_owned(),
                        notice_is_err: true,
                        flash: Some(PasteFlash::Duplicate),
                        receipt: Some(PasteReceipt::Duplicate),
                    };
                }
                let count = clip_items.len().max(1);
                PasteOutcome {
                    action: PasteAction::SetText { text: clip.to_owned(), scroll_end: false },
                    notice: pasted_notice(true, count),
                    notice_is_err: false,
                    flash: Some(PasteFlash::New),
                    receipt: Some(PasteReceipt::Replaced),
                }
            }
            PasteSource::EditCursor { at_end } => {
                if clip == cur_trimmed || all_contained(&clip_items, &cur_items) {
                    return PasteOutcome {
                        action: PasteAction::KeepUnchanged,
                        notice: "这条链接已在输入框里，请复制新链接".to_owned(),
                        notice_is_err: true,
                        flash: Some(PasteFlash::Duplicate),
                        receipt: Some(PasteReceipt::Duplicate),
                    };
                }
                if at_end && !current_text.ends_with('\n') && looks_like_supported_input(clip) {
                    let next = format!("{current_text}\r\n{clip}");
                    let total = normalized_inputs(&next).len().max(1);
                    return PasteOutcome {
                        action: PasteAction::SetText { text: next, scroll_end: true },
                        notice: format!("已追加，共 {total} 条链接"),
                        notice_is_err: false,
                        flash: Some(PasteFlash::New),
                        receipt: Some(PasteReceipt::Appended),
                    };
                }
                let total = cur_items.len() + clip_items.len().max(1);
                PasteOutcome {
                    action: PasteAction::InsertAtSelection { text: clip.to_owned() },
                    notice: format!("已追加，共 {total} 条链接"),
                    notice_is_err: false,
                    flash: Some(PasteFlash::New),
                    receipt: Some(PasteReceipt::Appended),
                }
            }
            PasteSource::EditPartialSelection => {
                self.from_previous_run = false;
                PasteOutcome {
                    action: PasteAction::InsertAtSelection { text: clip.to_owned() },
                    notice: String::new(),
                    notice_is_err: false,
                    flash: None,
                    receipt: None,
                }
            }
        }
    }
}
