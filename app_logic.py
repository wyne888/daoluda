import json
import os
import re

DEFAULT_SAVE_DIR = r"D:\下载"

DOUYIN_HINT_RE = re.compile(r"douyin\.com|iesdouyin\.com", re.IGNORECASE)

QUEUED = "排队中"
RESOLVING = "解析中"
DOWNLOADING = "下载中"
DONE = "已完成"
FAILED = "失败"
SKIPPED = "已跳过"
CANCELLED = "已取消"


def looks_like_douyin(text):
    return bool(text and DOUYIN_HINT_RE.search(text))


def read_clipboard_safe(root):
    try:
        return root.clipboard_get()
    except Exception:
        return ""


class ConfigStore:
    _FIELDS = {"save_dir": str, "whole_mix": bool, "show_browser": bool}

    def __init__(self, path, defaults=None):
        self.path = path
        self.data = dict(defaults or {
            "save_dir": DEFAULT_SAVE_DIR,
            "whole_mix": False,
            "show_browser": False,
        })

    def load(self):
        try:
            with open(self.path, encoding="utf-8") as f:
                stored = json.load(f)
        except (OSError, ValueError):
            return self.data
        if isinstance(stored, dict):
            for key, kind in self._FIELDS.items():
                if isinstance(stored.get(key), kind):
                    self.data[key] = stored[key]
        return self.data

    def save(self):
        tmp = self.path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(self.data, f, ensure_ascii=False, indent=2)
        os.replace(tmp, self.path)
        return self.data


class Row:
    def __init__(self, text):
        self.text = text
        self.status = QUEUED
        self.detail = ""
        self.files_done = 0
        self.files_fail = 0
        self.size = 0
        self.pct = None

    @property
    def label(self):
        first = self.text.strip().splitlines()
        return (first[0][:60] if first else "(空)")


class TaskBoard:
    """把引擎的 report 事件按顺序绑定到输入行：resolving 锁定下一行，该行的
    文件事件全部归属它，直到下一个 resolving 或批次结束。"""

    def __init__(self, texts):
        self.rows = [Row(t) for t in texts]
        self.current = None

    def _next_queued(self):
        for row in self.rows:
            if row.status == QUEUED:
                return row
        return None

    def _finish_current(self):
        row = self.current
        if row and row.status in (RESOLVING, DOWNLOADING):
            if row.files_fail == 0:
                row.status = DONE
                row.detail = "共 %d 个文件 %.1f MB" % (row.files_done, row.size / 1048576.0)
            else:
                row.status = FAILED
        self.current = None

    def on_event(self, event, **f):
        if event == "resolving":
            self._finish_current()
            row = self._next_queued()
            if row:
                row.status = RESOLVING
                row.detail = "aweme %s" % f.get("aweme_id", "")
                self.current = row
        elif event == "unrecognized":
            row = self._next_queued()
            if row:
                row.status = SKIPPED
                row.detail = f.get("note") or "识别不到作品 ID"
        elif event == "no_targets":
            for row in self.rows:
                if row.status == QUEUED:
                    row.status = SKIPPED
                    row.detail = f.get("reason", "")
        elif event == "mix_info":
            if self.current:
                self.current.detail = "合集《%s》共 %s P" % (f.get("label", ""), f.get("count", "?"))
        elif event == "progress":
            if self.current:
                self.current.status = DOWNLOADING
                total = f.get("total") or 0
                if total:
                    self.current.pct = round(100.0 * f.get("done", 0) / total)
        elif event in ("item_done", "item_skip"):
            if self.current:
                self.current.files_done += 1
                self.current.size += f.get("size", 0)
                self.current.detail = "已取回 %d 个文件" % self.current.files_done
        elif event == "item_fail":
            if self.current:
                self.current.files_fail += 1
                self.current.detail = f.get("reason", "下载失败")
        elif event == "batch_done":
            self._finish_current()

    def cancel_pending(self):
        row = self.current
        if row and row.status in (RESOLVING, DOWNLOADING):
            row.status = CANCELLED
            row.detail = "已取消下载"
        self.current = None
        for r in self.rows:
            if r.status == QUEUED:
                r.status = SKIPPED
                if not r.detail:
                    r.detail = "已取消"

    def summary(self):
        ok = sum(1 for r in self.rows if r.status == DONE)
        bad = sum(1 for r in self.rows if r.status == FAILED)
        skp = sum(1 for r in self.rows if r.status in (SKIPPED, CANCELLED))
        return "完成 %d  失败 %d  跳过 %d" % (ok, bad, skp)
