# 抖音下载器桌面版 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把命令行抖音下载器 `dydown.py` 升级为双击即用的 tkinter 桌面程序，并通过 `D:\X_WorkSpace\skill&plugin` 的 guard CI（退出码 0）。

**Architecture:** 引擎（解析/签名/下载算法）保持实战验证的原样，只把"打印汇报"改成 `report(event, **fields)` 回调并加协作式取消；新增 `app_logic.py`（可测的纯逻辑：剪贴板识别、配置存取、任务板事件映射）与 `dydown_app.py`（tkinter 窗口：主线程刷 UI + 后台工作线程跑引擎）。引擎在单工作线程运行，Playwright sync API 只在该线程使用；UI 通过 `queue.Queue` + `after(100)` 轮询刷新。

**Tech Stack:** Python 3.14 venv（已有 requests/playwright/tkinter）、unittest 语义的 pytest 测试、本地 `http.server` 假服务器实测下载、tkinter PhotoImage→PNG→ICO 生成图标、WScript 启动器。

**Spec:** `docs/superpowers/specs/2026-12-13-douyin-downloader-gui-design.md`

**Guard 约束（写代码时必须遵守）:**
- 每个代码文件非空行 ≤ 500（PONY002）
- 测试文件禁止 `time.sleep(数字)`（TEST001）、禁止 skip（TEST003）、禁止 "TBD"（HYG004）
- 注释禁止 ASCII 横幅（CMT003）、禁止"千万别删/不要删除/IMPORTANT:"等借口式注释（CMT004）；实测类注释保留原样
- 运行 pytest 一律用 venv 解释器：`d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe`

---

### Task 1: 项目基建（git、忽略清单、pytest）

**Files:**
- Create: `d:\X_WorkSpace\抖音视频下载\.gitignore`
- Create: `d:\X_WorkSpace\抖音视频下载\.guardignore`

- [ ] **Step 1: git init**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" init
```

Expected: `Initialized empty Git repository in d:/X_WorkSpace/抖音视频下载/.git/`

- [ ] **Step 2: 写 .gitignore**

```gitignore
.venv/
.pw-browsers/
.pw-profile/
downloads/
config.json
icon.ico
icon.ico.png
__pycache__/
*.pyc
.pytest_cache/
```

- [ ] **Step 3: 写 .guardignore**（浏览器内核几千个文件和用户视频不能进 guard 扫描）

```
.pw-browsers
.pw-profile
downloads
```

- [ ] **Step 4: venv 安装 pytest**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pip install pytest
```

Expected: `Successfully installed pytest-x.y.z`

- [ ] **Step 5: 提交**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" add .gitignore .guardignore docs
git -C "d:\X_WorkSpace\抖音视频下载" commit -m "chore: project scaffolding with ignore lists and design docs"
```

---

### Task 2: 引擎既有行为的测试基线

对现有纯函数写"定性测试"（refactor 前先变绿，refactor 后必须仍然绿）。

**Files:**
- Create: `d:\X_WorkSpace\抖音视频下载\conftest.py`
- Create: `d:\X_WorkSpace\抖音视频下载\tests\test_parsing.py`
- Create: `d:\X_WorkSpace\抖音视频下载\tests\test_naming.py`
- Create: `d:\X_WorkSpace\抖音视频下载\tests\test_video_pick.py`

- [ ] **Step 1: 写 conftest.py**（保证 tests 能 import 项目根的 dydown）

```python
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
```

- [ ] **Step 2: 写 tests/test_parsing.py**

```python
import pytest

import dydown


def test_extract_links_cuts_chinese_punctuation():
    text = "看一下 https://v.douyin.com/iAbc12，超好看！https://www.douyin.com/video/7301234567890123456。"
    assert dydown.extract_links(text) == [
        "https://v.douyin.com/iAbc12",
        "https://www.douyin.com/video/7301234567890123456",
    ]


def test_extract_links_strips_trailing_brackets():
    assert dydown.extract_links("(https://v.douyin.com/xYz123)") == ["https://v.douyin.com/xYz123"]


class FakeResponse:
    def __init__(self, url):
        self.url = url


class FakeSession:
    def __init__(self, final_urls=None):
        self.final_urls = final_urls or {}
        self.requested = []

    def get(self, url, allow_redirects=False, timeout=None):
        self.requested.append(url)
        return FakeResponse(self.final_urls.get(url, url))


def test_resolve_id_follows_short_link():
    sess = FakeSession({"https://v.douyin.com/iAbc12/": "https://www.douyin.com/video/7301234567890123456"})
    assert dydown.resolve_id("https://v.douyin.com/iAbc12/", sess) == (
        "7301234567890123456", "https://www.douyin.com/video/7301234567890123456")


def test_resolve_id_matches_modal_id_query():
    url = "https://www.douyin.com/discover?modal_id=7309876543210987654"
    assert dydown.resolve_id(url, FakeSession())[0] == "7309876543210987654"


def test_resolve_id_user_page_raises():
    sess = FakeSession({"https://v.douyin.com/uAbc1/": "https://www.douyin.com/share/user/MS4wLjABaaaa"})
    with pytest.raises(SystemExit):
        dydown.resolve_id("https://v.douyin.com/uAbc1/", sess)


def test_resolve_id_bare_number_fallback():
    assert dydown.resolve_id("随手贴 731234567890123456", FakeSession())[0] == "731234567890123456"


def test_resolve_id_ignores_non_douyin_links():
    assert dydown.resolve_id("https://example.com/not-douyin", FakeSession()) == (None, None)
```

- [ ] **Step 3: 写 tests/test_naming.py**（注意：文件名后缀取 aweme_id **末 8 位**，"7301234567890123456" 的末 8 位是 "90123456"）

```python
import dydown


def test_safe_name_strips_windows_forbidden_chars():
    name = dydown.safe_name('a<b>c:d"e/f\\g|h?i*j', "7301234567890123456", "video", ".mp4")
    assert name == "abcdefghij_90123456.mp4"


def test_safe_name_truncates_desc_to_60_chars():
    desc = "很" * 80
    name = dydown.safe_name(desc, "7301234567890123456", "video", ".mp4")
    assert name.startswith("很" * 60 + "_90123456.mp4")


def test_safe_name_adds_index_for_duplicates():
    assert dydown.safe_name("图文", "7301234567890123456", "img01", ".jpg", 2) == "图文-2_90123456img01.jpg"


def test_safe_name_empty_desc_fallback():
    assert dydown.safe_name("", "7301234567890123456", "video", ".mp4") == "douyin_90123456.mp4"
```

- [ ] **Step 4: 写 tests/test_video_pick.py**

```python
import dydown


def test_pick_video_url_prefers_highest_bitrate():
    d = {"video": {"bit_rate_list": [
        {"bit_rate": 900000, "play_addr": {"url_list": ["https://x/low.mp4"]}},
        {"bit_rate": 2100000, "play_addr": {"url_list": ["https://x/high.mp4"]}},
    ]}}
    assert dydown.pick_video_url(d) == ("https://x/high.mp4", ".mp4")


def test_pick_video_url_falls_back_to_download_addr():
    d = {"video": {"download_addr": {"url_list": ["https://x/dl.mp4"]}}}
    assert dydown.pick_video_url(d) == ("https://x/dl.mp4", ".mp4")


def test_pick_video_url_none_when_empty():
    assert dydown.pick_video_url({"video": {}}) is None
    assert dydown.pick_video_url({}) is None
```

- [ ] **Step 5: 跑测试，全部通过**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pytest tests -q
```

Expected: `11 passed`（若失败，先修测试对现状的理解错误，不改引擎——这是定性基线）

- [ ] **Step 6: 提交**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" add conftest.py tests
git -C "d:\X_WorkSpace\抖音视频下载" commit -m "test: baseline coverage for link parsing, file naming, quality pick"
```

---

### Task 3: 引擎回调改造（report + 协作取消）

**Files:**
- Modify: `d:\X_WorkSpace\抖音视频下载\dydown.py`
- Create: `d:\X_WorkSpace\抖音视频下载\tests\test_download.py`
- Create: `d:\X_WorkSpace\抖音视频下载\tests\test_batch.py`

改造原则：算法不动；`main()` 的编排逻辑提取为 `run_batch()`，CLI 变薄壳；print 点全部改走 `report` 回调（默认回调打印原文本，CLI 输出不变）。

- [ ] **Step 1: 写 tests/test_download.py**（本地 Range 假服务器，真实走 HTTP）

```python
import os
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest

import dydown
from dydown import Cancelled, Downloader

PAYLOAD = b"0123456789abcdef" * (9 * 1024 * 1024 // 16)


class RangeServerHandler(BaseHTTPRequestHandler):
    short_body = False

    def do_GET(self):
        data = self.server.payload
        rng = self.headers.get("Range")
        if rng and rng.startswith("bytes="):
            lo_s, _, hi_s = rng[6:].partition("-")
            lo = int(lo_s)
            hi = int(hi_s) if hi_s else len(data) - 1
            if self.short_body:
                hi = lo + max(0, (hi - lo) // 2)
            chunk = data[lo:hi + 1]
            self.send_response(206)
            self.send_header("Content-Range", "bytes %d-%d/%d" % (lo, hi, len(data)))
            self.send_header("Content-Length", str(len(chunk)))
            self.end_headers()
            self.wfile.write(chunk)
        else:
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    def log_message(self, *args):
        pass


@pytest.fixture()
def range_server():
    handler = type("PerTestHandler", (RangeServerHandler,), {"short_body": False})
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    server.payload = PAYLOAD
    threading.Thread(target=server.serve_forever, daemon=True).start()
    yield server
    server.shutdown()
    server.server_close()


def server_url(server):
    return "http://127.0.0.1:%d/file" % server.server_address[1]


def test_fetch_writes_exact_bytes(range_server, tmp_path):
    target = tmp_path / "out.mp4"
    seen = []
    size, already = Downloader(workers=4).fetch(
        server_url(range_server), str(target),
        on_bytes=lambda done, total: seen.append((done, total)))
    assert already is False
    assert size == len(PAYLOAD)
    assert target.read_bytes() == PAYLOAD
    assert seen[-1] == (len(PAYLOAD), len(PAYLOAD))


def test_fetch_skips_existing_file_with_same_size(range_server, tmp_path):
    target = tmp_path / "out.mp4"
    target.write_bytes(b"Z" * len(PAYLOAD))
    size, already = Downloader(workers=1).fetch(server_url(range_server), str(target))
    assert already is True
    assert size == len(PAYLOAD)
    assert target.read_bytes() == b"Z" * len(PAYLOAD)


def test_fetch_raises_when_server_truncates(range_server, tmp_path):
    range_server.RequestHandlerClass.short_body = True
    target = tmp_path / "out.mp4"
    with pytest.raises(RuntimeError):
        Downloader(workers=1).fetch(server_url(range_server), str(target))
    assert not target.exists()
    assert not os.path.exists(str(target) + ".part")


def test_fetch_cancel_stops_and_cleans_part(range_server, tmp_path):
    calls = {"n": 0}

    def cancel():
        calls["n"] += 1
        return calls["n"] > 2

    target = tmp_path / "out.mp4"
    with pytest.raises(Cancelled):
        Downloader(workers=1).fetch(server_url(range_server), str(target), cancelled=cancel)
    assert not target.exists()
    assert not os.path.exists(str(target) + ".part")
```

- [ ] **Step 2: 写 tests/test_batch.py**

```python
import dydown


class FakeSession:
    def get(self, url, allow_redirects=False, timeout=None):
        class R:
            url = url
        return R()


class RecordingReporter:
    def __init__(self):
        self.events = []

    def __call__(self, event, **fields):
        self.events.append((event, fields))


class FakeSigner:
    def __init__(self, mix_pages, details):
        self.mix_pages = mix_pages
        self.details = details

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def get_json(self, base_url, params):
        if "mix/aweme" in base_url:
            return self.mix_pages[params["cursor"]]
        return {"aweme_detail": self.details[params["aweme_id"]]}


def test_run_batch_reports_no_targets_for_garbage(tmp_path):
    rep = RecordingReporter()
    summary = dydown.run_batch(["一句话里没有链接"], out=str(tmp_path),
                               bootstrap=FakeSession(), report=rep)
    assert summary == {"targets": 0, "ok": 0, "skip": 0, "fail": 0}
    events = [name for name, _ in rep.events]
    assert "no_targets" in events


def test_run_batch_skips_non_douyin_links_with_event(tmp_path):
    rep = RecordingReporter()
    dydown.run_batch(["https://example.com/not-douyin"], out=str(tmp_path),
                     bootstrap=FakeSession(), report=rep)
    events = [name for name, _ in rep.events]
    assert "unrecognized" in events
    assert "no_targets" in events


def make_mix_fixtures(url):
    detail_main = {
        "aweme_id": "1111111111111111111",
        "desc": "合集第一P",
        "video": {"download_addr": {"url_list": [url]}},
    }
    detail_second = {
        "aweme_id": "2222222222222222222",
        "desc": "合集第二P",
        "video": {"download_addr": {"url_list": [url]}},
    }
    mix_pages = {
        0: {"aweme_count": 2, "cursor": 0, "has_more": True,
            "aweme_list": [{"aweme_id": "1111111111111111111"},
                           {"aweme_id": "2222222222222222222"}]},
        2: {"aweme_count": 2, "cursor": 2, "has_more": False,
            "aweme_list": [{"aweme_id": "2222222222222222222"}]},
    }
    details = {
        "7301234567890123456": detail_main,
        "2222222222222222222": detail_second,
    }
    return mix_pages, details


def test_run_batch_downloads_whole_mix_once(tmp_path, range_server):
    mix_pages, details = make_mix_fixtures(server_url(range_server))
    rep = RecordingReporter()
    summary = dydown.run_batch(
        ["https://www.douyin.com/video/7301234567890123456"],
        out=str(tmp_path), whole_mix=True, report=rep,
        bootstrap=FakeSession(), signer_factory=lambda **kw: FakeSigner(mix_pages, details))
    assert summary["ok"] == 2
    assert summary["fail"] == 0
    names = sorted(p.name for p in tmp_path.iterdir())
    assert names == ["合集第一P_11111111.mp4", "合集第二P_22222222.mp4"]
    events = [name for name, _ in rep.events]
    assert events.count("mix_info") == 1


def test_run_batch_cancelled_before_first_download(tmp_path, range_server):
    mix_pages, details = make_mix_fixtures(server_url(range_server))
    state = {"n": 0}

    def cancelled():
        state["n"] += 1
        return state["n"] > 1

    rep = RecordingReporter()
    summary = dydown.run_batch(
        ["https://www.douyin.com/video/7301234567890123456"],
        out=str(tmp_path), report=rep, cancelled=cancelled,
        bootstrap=FakeSession(), signer_factory=lambda **kw: FakeSigner(mix_pages, details))
    assert summary["targets"] == 1
    assert summary["ok"] == 0
    assert list(tmp_path.iterdir()) == []
```

- [ ] **Step 3: 跑测试确认新行为失败**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pytest tests/test_download.py tests/test_batch.py -q
```

Expected: FAIL（`Cancelled` / `run_batch` 不存在，`fetch` 不接受 `on_bytes`）

- [ ] **Step 4: 引擎改造 —— 在 `resolve_id` 之后、`Signer` 之前插入取消异常与回调**

```python
class Cancelled(Exception):
    pass


def _silent(event, **fields):
    return None


def _default_report(event, **fields):
    if event == "unrecognized":
        print("跳过：%s -> %s" % (fields.get("note") or "识别不到作品 ID", fields["text"][:70]))
    elif event == "no_targets":
        print(fields["reason"])
    elif event == "resolving":
        print("解析 %s ..." % fields["aweme_id"])
    elif event == "mix_info":
        print("  合集《%s》共 %s P" % ((fields["label"] or "")[:24], fields["count"]))
    elif event == "mix_skip":
        print("  跳过 %s: %s" % (fields["aweme_id"], fields["reason"]))
    elif event == "item_skip":
        print("  已存在 %.1f MB  %s" % (fields["size"] / 1048576.0, fields["name"]))
    elif event == "item_done":
        print("  完成 %.1f MB  %s" % (fields["size"] / 1048576.0, fields["name"]))
    elif event == "item_fail":
        print("  下载失败 %s: %s" % (fields["name"], fields["reason"]))
    elif event == "batch_done":
        print("\n新增 %d，已存在跳过 %d，失败 %d，输出目录：%s"
              % (fields["ok"], fields["skip"], fields["fail"], os.path.abspath(fields["out"])))
```

- [ ] **Step 5: 引擎改造 —— `iter_media` / `iter_mix` 加 report 参数**

`iter_media` 与 `iter_mix` 整体替换为（签名变化，函数体仅 print→report）：

```python
def iter_media(signer, detail, want_mix, report=_silent):
    """一个 detail 接口就够覆盖视频/图文/合集三种形态（实测返回体含 images/original_images/mix_info）。
    生成器是刻意的：直链带过期时间，必须临取临下，不能整串枚举完再下载。"""
    aweme_id = str(detail.get("aweme_id"))
    got = list(iter_detail_media(detail))
    if not got:
        if detail.get("room_data") or detail.get("live_room") or detail.get("prediction_start_time"):
            raise RuntimeError("这是直播/回放，没有静态文件可下")
        raise RuntimeError("这条没有可下载文件（aweme_type=%s，可能已删除或仅好友可见）" % detail.get("aweme_type"))
    for m in got:
        yield m, aweme_id
    mix = detail.get("mix_info") or {}
    if want_mix and mix.get("mix_id"):
        yield from iter_mix(signer, mix["mix_id"], aweme_id, mix.get("mix_name") or "合集", report)


def iter_mix(signer, mix_id, primary_id, label, report=_silent):
    cursor, seen, announced = 0, {primary_id}, False
    for _ in range(40):
        p = dict(BASE_PARAMS)
        p.update({"mix_id": mix_id, "cursor": cursor, "count": 20})
        j = signer.get_json(MIX_API, p)
        if not announced and j.get("aweme_count"):
            report("mix_info", label=label, count=j["aweme_count"])
            announced = True
        lst = j.get("aweme_list") or []
        for aw in lst:
            mid = str(aw.get("aweme_id") or "")
            if not mid or mid in seen:
                continue
            seen.add(mid)
            mp = dict(BASE_PARAMS)
            mp.update({"aweme_id": mid, "request_source": "600", "origin_type": "video_page"})
            try:
                d = (signer.get_json(DETAIL_API, mp) or {}).get("aweme_detail") or {}
            except Exception as e:
                report("mix_skip", aweme_id=mid, reason=str(e))
                continue
            for m in iter_detail_media(d):
                if m["ext"] == ".mp4":
                    m["tag"] = "mix"
                m["desc"] = (m["desc"] or label)[:40]
                yield m, mid
        if not j.get("has_more") or not lst:
            break
        cursor = j.get("cursor", cursor + len(lst))
```

- [ ] **Step 6: 引擎改造 —— `Downloader._slice` / `Downloader.fetch` 加 tick 与取消**

`_slice` 与 `fetch` 整体替换为（`except Cancelled: raise` 必须在 `except Exception` 之前）：

```python
    def _slice(self, url, path, lo, hi, base, tick=None, cancelled=None):
        want = hi - lo + 1
        hdr = {"Range": "bytes=%d-%d" % (lo, hi)}
        got, err = 0, None
        for _ in range(3):
            try:
                with self.s.get(url, headers=hdr, stream=True, timeout=60) as r:
                    if r.status_code not in (200, 206):
                        raise requests.HTTPError("HTTP %s" % r.status_code)
                    if base + lo != 0 and r.status_code != 206:
                        raise RuntimeError("服务端未按 Range 返回")
                    with open(path, "rb+") as f:
                        f.seek(base + lo)
                        for chunk in r.iter_content(1024 * 512):
                            if cancelled is not None and cancelled():
                                raise Cancelled()
                            f.write(chunk)
                            got += len(chunk)
                            if tick is not None:
                                tick(got)
                err = None
                break
            except Cancelled:
                raise
            except Exception as e:
                err = e
                got = 0
                time.sleep(1.0)
        if err:
            raise RuntimeError("分片 %d-%d 失败: %s" % (lo, hi, err))
        if got != want:
            raise RuntimeError("分片 %d-%d 只拿到 %d 字节" % (lo, hi, got))
        return got

    def fetch(self, url, path, on_bytes=None, cancelled=None):
        """先写 .part，字节数校验通过才改名成正式文件：预分配会让中断的半成品
        看起来和成品一样大，靠大小判断续跑会把坏文件当成已下完。"""
        total = self._total(url)
        if not total:
            got = 0
            with self.s.get(url, stream=True, timeout=120) as r:
                r.raise_for_status()
                total = int(r.headers.get("Content-Length") or 0)
                with open(path, "wb") as f:
                    for c in r.iter_content(1024 * 1024):
                        if cancelled is not None and cancelled():
                            raise Cancelled()
                        f.write(c)
                        got += len(c)
                        if on_bytes is not None:
                            on_bytes(got, total)
            return os.path.getsize(path), False
        if os.path.exists(path) and os.path.getsize(path) == total:
            return total, True
        tmp = path + ".part"
        with open(tmp, "wb") as f:
            f.truncate(total)
        n = self.workers if total > 8 * 1024 * 1024 else 1
        step = (total + n - 1) // n
        bounds = [(i * step, min(total - 1, (i + 1) * step - 1)) for i in range(n)]
        parts = {}

        def tick(i):
            def update(got_i):
                parts[i] = got_i
                if on_bytes is not None:
                    on_bytes(sum(parts.values()), total)
            return update

        try:
            with concurrent.futures.ThreadPoolExecutor(max_workers=n) as ex:
                futs = [ex.submit(self._slice, url, tmp, b[0], b[1], 0, tick(i), cancelled)
                        for i, b in enumerate(bounds)]
                done = 0
                for fu in futs:
                    done += fu.result()
            if done != total:
                raise RuntimeError("字节数不符：%d/%d" % (done, total))
            os.replace(tmp, path)
        except Exception:
            if os.path.exists(tmp):
                os.remove(tmp)
            raise
        return total, False
```

- [ ] **Step 7: 引擎改造 —— 新增 `run_batch`，`main` 变薄壳（整个 `main()` 替换）**

```python
def run_batch(items, out="downloads", workers=4, whole_mix=False, show_browser=False,
              report=None, cancelled=None, bootstrap=None, signer_factory=None):
    """逐条解析并下载；report 汇报进度事件，cancelled() 返回 True 时尽快停止。
    返回 {'targets', 'ok', 'skip', 'fail'}。"""
    rep = report or _default_report
    is_cancelled = cancelled or (lambda: False)
    os.makedirs(out, exist_ok=True)
    if bootstrap is None:
        bootstrap = requests.Session()
        bootstrap.headers.update({"User-Agent": UA})

    targets = []
    for text in items:
        if is_cancelled():
            break
        aid, note = None, None
        try:
            aid, _via = resolve_id(text, bootstrap)
        except SystemExit as e:
            aid, note = None, str(e)
        if not aid:
            rep("unrecognized", text=text, note=note)
            continue
        targets.append((aid, text))
    if not targets:
        rep("no_targets", reason="输入的都不是可识别的抖音作品链接")
        return {"targets": 0, "ok": 0, "skip": 0, "fail": 0}

    ok = skip = fail = 0
    factory = signer_factory or Signer
    with factory(headless=not show_browser) as signer, Downloader(workers) as dl:
        for aid, text in targets:
            if is_cancelled():
                break
            p = dict(BASE_PARAMS)
            p.update({"aweme_id": aid, "request_source": "600", "origin_type": "video_page"})
            rep("resolving", aweme_id=aid)
            seen_idx = {}
            try:
                j = signer.get_json(DETAIL_API, p)
                detail = j.get("aweme_detail")
                if not detail:
                    raise RuntimeError("接口无数据 status_code=%s（私密/已删除/仅好友可见？）" % j.get("status_code"))
                for m, src_id in iter_media(signer, detail, whole_mix, rep):
                    if is_cancelled():
                        raise Cancelled()
                    seen_idx[src_id] = seen_idx.get(src_id, 0) + 1
                    idx = seen_idx[src_id]
                    name = safe_name(m["desc"], src_id, m["tag"], m["ext"], idx if idx > 1 else 0)
                    path = os.path.join(out, name)
                    try:
                        size, already = dl.fetch(
                            m["url"], path,
                            on_bytes=lambda d, t, _n=name: rep("progress", name=_n, done=d, total=t),
                            cancelled=is_cancelled)
                        if already:
                            skip += 1
                            rep("item_skip", name=name, size=size)
                        else:
                            ok += 1
                            rep("item_done", name=name, size=size)
                    except Cancelled:
                        raise
                    except Exception as e:
                        fail += 1
                        rep("item_fail", name=name, reason=str(e))
            except Cancelled:
                raise
            except Exception as e:
                fail += 1
                rep("item_fail", name=str(aid), reason=str(e))

    rep("batch_done", ok=ok, skip=skip, fail=fail, out=os.path.abspath(out))
    return {"targets": len(targets), "ok": ok, "skip": skip, "fail": fail}


def main():
    _utf8_stdout()
    ap = argparse.ArgumentParser(description="抖音链接下载器（视频 / 图文 / 合集）")
    ap.add_argument("links", nargs="*", help="抖音链接或整段分享文案；也可用 --file / stdin")
    ap.add_argument("--file", help="每行一条链接的文本文件")
    ap.add_argument("--out", default="downloads", help="输出目录，默认 ./downloads")
    ap.add_argument("--workers", type=int, default=4, help="单文件并发分片数，默认 4")
    ap.add_argument("--show-browser", action="store_true", help="显示浏览器窗口（无头被风控时再用）")
    ap.add_argument("--whole-mix", action="store_true",
                    help="链接属于合集时把整串每一 P 都下；默认只下你点的这一条")
    args = ap.parse_args()

    items = list(args.links)
    if args.file:
        with open(args.file, encoding="utf-8") as f:
            items += [ln.strip() for ln in f if ln.strip()]
    if not items and not sys.stdin.isatty():
        items += [ln.strip() for ln in sys.stdin if ln.strip()]
    if not items:
        ap.error("没有输入链接")

    summary = run_batch(items, out=args.out, workers=args.workers,
                        whole_mix=args.whole_mix, show_browser=args.show_browser)
    if summary["targets"] == 0:
        return 1
    return 0 if not summary["fail"] else 1
```

- [ ] **Step 8: 全量测试 + CLI 冒烟**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pytest tests -q
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" dydown.py --help
```

Expected: 全部 PASS；`--help` 打印参数表并退出码 0

- [ ] **Step 9: 提交**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" add dydown.py tests
git -C "d:\X_WorkSpace\抖音视频下载" commit -m "feat: engine batch runner with progress report and cooperative cancel"
```

---

### Task 4: GUI 纯逻辑模块 app_logic.py（TDD）

**Files:**
- Create: `d:\X_WorkSpace\抖音视频下载\tests\test_app_logic.py`
- Create: `d:\X_WorkSpace\抖音视频下载\app_logic.py`

- [ ] **Step 1: 写 tests/test_app_logic.py**

```python
from app_logic import (DONE, FAILED, QUEUED, RESOLVING, SKIPPED,
                       ConfigStore, TaskBoard, looks_like_douyin)


def test_looks_like_douyin():
    assert looks_like_douyin("7.2 复制打开抖音 https://v.douyin.com/iAbc12/")
    assert looks_like_douyin("看看这个 https://www.iesdouyin.com/share/video/730123/?x=1")
    assert not looks_like_douyin("https://example.com/video/123")
    assert not looks_like_douyin("")


def test_config_store_roundtrip(tmp_path):
    path = str(tmp_path / "config.json")
    cfg = ConfigStore(path)
    cfg.load()
    cfg.data["save_dir"] = "E:\\视频"
    cfg.data["whole_mix"] = True
    cfg.save()
    again = ConfigStore(path).load()
    assert again["save_dir"] == "E:\\视频"
    assert again["whole_mix"] is True
    assert again["show_browser"] is False


def test_config_store_defaults_on_corrupt_file(tmp_path):
    p = tmp_path / "config.json"
    p.write_text("{not json", encoding="utf-8")
    data = ConfigStore(str(p)).load()
    assert data["save_dir"]
    assert isinstance(data["whole_mix"], bool)


def test_board_follows_rows_in_order():
    board = TaskBoard(["链接一", "链接二"])
    board.on_event("resolving", aweme_id="1111111111111111111")
    board.on_event("progress", name="a.mp4", done=50, total=100)
    board.on_event("item_done", name="a.mp4", size=100)
    board.on_event("resolving", aweme_id="2222222222222222222")
    assert board.rows[0].status == DONE
    assert board.rows[0].files_done == 1
    assert board.rows[1].status == RESOLVING


def test_board_marks_unrecognized_skipped():
    board = TaskBoard(["垃圾输入", "https://www.douyin.com/video/7301234567890123456"])
    board.on_event("unrecognized", text="垃圾输入", note="")
    board.on_event("resolving", aweme_id="7301234567890123456")
    assert board.rows[0].status == SKIPPED
    assert board.rows[1].status == RESOLVING


def test_board_failed_row_keeps_reason():
    board = TaskBoard(["https://www.douyin.com/video/7301234567890123456"])
    board.on_event("resolving", aweme_id="7301234567890123456")
    board.on_event("item_fail", name="7301234567890123456", reason="接口无数据（私密/已删除/仅好友可见？）")
    board.on_event("batch_done", ok=0, skip=0, fail=1, out="x")
    assert board.rows[0].status == FAILED
    assert "已删除" in board.rows[0].detail


def test_board_summary_counts_rows():
    board = TaskBoard(["垃圾", "https://www.douyin.com/video/7301234567890123456"])
    board.on_event("unrecognized", text="垃圾", note="")
    board.on_event("resolving", aweme_id="7301234567890123456")
    board.on_event("item_done", name="a.mp4", size=2048)
    board.on_event("batch_done", ok=1, skip=0, fail=0, out="x")
    assert board.summary() == "完成 1  失败 0  跳过 1"
```

- [ ] **Step 2: 跑测试确认失败**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pytest tests/test_app_logic.py -q
```

Expected: FAIL（`app_logic` 不存在）

- [ ] **Step 3: 写 app_logic.py**

```python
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

    def summary(self):
        ok = sum(1 for r in self.rows if r.status == DONE)
        bad = sum(1 for r in self.rows if r.status == FAILED)
        skp = sum(1 for r in self.rows if r.status == SKIPPED)
        return "完成 %d  失败 %d  跳过 %d" % (ok, bad, skp)
```

- [ ] **Step 4: 跑测试确认通过**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pytest tests/test_app_logic.py -q
```

Expected: `8 passed`

- [ ] **Step 5: 提交**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" add app_logic.py tests/test_app_logic.py
git -C "d:\X_WorkSpace\抖音视频下载" commit -m "feat: testable app logic for clipboard detect, config store, task board"
```

---

### Task 5: tkinter 窗口 dydown_app.py

**Files:**
- Create: `d:\X_WorkSpace\抖音视频下载\dydown_app.py`

- [ ] **Step 1: 写 dydown_app.py**（完整文件）

```python
import os
import queue
import struct
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

import dydown
from app_logic import (ConfigStore, TaskBoard, DONE, DOWNLOADING, FAILED,
                       QUEUED, RESOLVING, SKIPPED, looks_like_douyin,
                       read_clipboard_safe)

APP_DIR = os.path.dirname(os.path.abspath(__file__))
CONFIG_PATH = os.path.join(APP_DIR, "config.json")
ICON_PATH = os.path.join(APP_DIR, "icon.ico")

STATUS_COLORS = {
    QUEUED: "#8a8f98",
    RESOLVING: "#2965cc",
    DOWNLOADING: "#2965cc",
    DONE: "#1a7f37",
    FAILED: "#d1242f",
    SKIPPED: "#8a8f98",
}


def draw_icon_png(root, path):
    img = tk.PhotoImage(width=64, height=64)
    img.put("#111111", to=(0, 0, 64, 64))
    for y in range(8, 36):
        img.put("#fe2c55", to=(26, y, 38, y + 1))
    for y in range(36, 58):
        w = min(30, (y - 34) * 2)
        img.put("#fe2c55", to=(32 - w, y, 32 + w, y + 1))
    img.write(path, format="png")
    return img


def png_to_ico(png_path, ico_path):
    data = png_path.read_bytes()
    icon = struct.pack("<HHH", 0, 1, 1)
    icon += struct.pack("<BBBBHHII", 64, 64, 0, 0, 1, 32, len(data), 22)
    ico_path.write_bytes(icon + data)


class DownloaderApp:
    def __init__(self, root):
        self.root = root
        root.title("抖音下载器")
        root.geometry("680x540")
        self.icon_img = self._load_icon()
        self.config = ConfigStore(CONFIG_PATH).load()
        self.events = queue.Queue()
        self.worker = None
        self.cancel_event = threading.Event()
        self.board = None
        self._build()
        self._fill_from_clipboard()
        root.protocol("WM_DELETE_WINDOW", self._on_close)
        root.after(100, self._poll)

    def _load_icon(self):
        img = None
        try:
            png_path = ICON_PATH + ".png"
            img = draw_icon_png(self.root, png_path)
            if not os.path.exists(ICON_PATH):
                png_to_ico(png_path, ICON_PATH)
            os.remove(png_path)
            self.root.iconbitmap(ICON_PATH)
        except Exception:
            pass
        return img

    def _build(self):
        pad = {"padx": 10, "pady": 6}
        self.input = tk.Text(self.root, height=7, wrap="char", font=("Microsoft YaHei UI", 11),
                             undo=True)
        self.input.pack(fill="both", expand=True, **pad)

        opt = ttk.Frame(self.root)
        opt.pack(fill="x", **pad)
        self.mix_var = tk.BooleanVar(value=self.config["whole_mix"])
        self.browser_var = tk.BooleanVar(value=self.config["show_browser"])
        ttk.Checkbutton(opt, text="整个合集", variable=self.mix_var).pack(side="left")
        ttk.Checkbutton(opt, text="显示浏览器窗口（被拦时用）",
                        variable=self.browser_var).pack(side="left", padx=12)

        dir_row = ttk.Frame(self.root)
        dir_row.pack(fill="x", **pad)
        ttk.Label(dir_row, text="保存到：").pack(side="left")
        self.dir_var = tk.StringVar(value=self.config["save_dir"])
        ttk.Entry(dir_row, textvariable=self.dir_var, state="readonly").pack(
            side="left", fill="x", expand=True, padx=6)
        ttk.Button(dir_row, text="更改…", command=self._choose_dir).pack(side="left")

        self.action = tk.Button(self.root, text="开始下载",
                                font=("Microsoft YaHei UI", 12, "bold"),
                                bg="#fe2c55", fg="white",
                                activebackground="#e5254d", activeforeground="white",
                                relief="flat", padx=20, pady=6, command=self._toggle)
        self.action.pack(fill="x", **pad)

        self.tree = ttk.Treeview(self.root, columns=("status", "detail"),
                                 show="tree headings", height=9)
        self.tree.heading("#0", text="链接")
        self.tree.column("#0", width=280)
        self.tree.heading("status", text="状态")
        self.tree.column("status", width=100, anchor="center")
        self.tree.heading("detail", text="详情")
        self.tree.column("detail", width=260)
        for status, color in STATUS_COLORS.items():
            self.tree.tag_configure(status, foreground=color)
        self.tree.pack(fill="both", expand=True, **pad)

        bottom = ttk.Frame(self.root)
        bottom.pack(fill="x", **pad)
        ttk.Button(bottom, text="打开文件夹", command=self._open_dir).pack(side="left")
        self.summary_var = tk.StringVar(value="粘贴链接，点开始下载")
        ttk.Label(bottom, textvariable=self.summary_var).pack(side="right", padx=6)

    def _fill_from_clipboard(self):
        text = read_clipboard_safe(self.root)
        if looks_like_douyin(text):
            self.input.insert("1.0", text.strip())

    def _persist_options(self):
        self.config["save_dir"] = self.dir_var.get()
        self.config["whole_mix"] = bool(self.mix_var.get())
        self.config["show_browser"] = bool(self.browser_var.get())
        try:
            self.config.save()
        except OSError as e:
            messagebox.showerror("保存设置失败", "设置没存上：%s" % e)

    def _choose_dir(self):
        picked = filedialog.askdirectory(initialdir=self.dir_var.get() or "/")
        if picked:
            self.dir_var.set(os.path.normpath(picked))
            self._persist_options()

    def _open_dir(self):
        path = self.dir_var.get()
        try:
            os.startfile(path)
        except OSError:
            messagebox.showerror("打不开文件夹", "文件夹不存在：%s\n\n请先在保存位置里换一个存在的目录。" % path)

    def _toggle(self):
        if self.worker and self.worker.is_alive():
            self.cancel_event.set()
            self.action.config(text="正在取消…", state="disabled")
            return
        texts = [ln.strip() for ln in self.input.get("1.0", "end").splitlines() if ln.strip()]
        if not texts:
            messagebox.showinfo("先粘贴链接", "输入框是空的：把抖音的分享文案或链接粘贴进来再开始。")
            return
        self._persist_options()
        self.cancel_event.clear()
        self.board = TaskBoard(texts)
        self._refresh_board()
        self.action.config(text="取消下载")
        self.summary_var.set("正在准备…")
        self._start_worker(texts, self.dir_var.get())

    def _start_worker(self, texts, out):
        def work():
            try:
                dydown.run_batch(texts, out=out,
                                 whole_mix=bool(self.mix_var.get()),
                                 show_browser=bool(self.browser_var.get()),
                                 report=self._emit, cancelled=self.cancel_event.is_set)
            except dydown.Cancelled:
                self._emit("cancelled")
            except Exception as e:
                self._emit("engine_fail", reason=str(e))
            finally:
                self._emit("worker_exit")
        self.worker = threading.Thread(target=work, daemon=True)
        self.worker.start()

    def _emit(self, event, **fields):
        self.events.put((event, fields))

    def _poll(self):
        dirty = False
        try:
            while True:
                event, fields = self.events.get_nowait()
                dirty = True
                self._handle(event, **fields)
        except queue.Empty:
            pass
        if dirty:
            self._refresh_board()
        self.root.after(100, self._poll)

    def _handle(self, event, **fields):
        if event == "worker_exit":
            if self.cancel_event.is_set():
                self.summary_var.set("已取消")
            elif self.board:
                self.summary_var.set(self.board.summary() + "　保存于 " + self.dir_var.get())
            self.action.config(text="开始下载", state="normal")
        elif event == "cancelled":
            self.summary_var.set("已取消")
        elif event == "engine_fail":
            reason = fields.get("reason", "")
            hint = "勾选「显示浏览器窗口」再试一次" if "secsdk" in reason else "稍后再试"
            self.summary_var.set("出错了：%s" % reason[:80])
            messagebox.showerror("下载器出错了", "%s\n\n建议：%s" % (reason[:200], hint))
        elif self.board:
            self.board.on_event(event, **fields)

    def _refresh_board(self):
        if not self.board:
            return
        self.tree.delete(*self.tree.get_children())
        for i, row in enumerate(self.board.rows):
            pct = ""
            if row.status == DOWNLOADING and row.pct is not None:
                pct = " %d%%" % row.pct
            self.tree.insert("", "end", iid=str(i), text=row.label,
                             values=(row.status + pct, row.detail), tags=(row.status,))

    def _on_close(self):
        if self.worker and self.worker.is_alive():
            if not messagebox.askyesno("退出确认", "还有任务在下载。退出会取消它们，确定退出吗？"):
                return
            self.cancel_event.set()
        self.root.destroy()


def main():
    root = tk.Tk()
    DownloaderApp(root)
    root.mainloop()


if __name__ == "__main__":
    main()
```

- [ ] **Step 2: 全量测试确认无回归**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pytest tests -q
```

Expected: 全部 PASS

- [ ] **Step 3: 窗口启动冒烟（后台起进程，5 秒后确认还活着再关闭）**

```powershell
$py = "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\pythonw.exe"
$proc = Start-Process $py -ArgumentList "d:\X_WorkSpace\抖音视频下载\dydown_app.py" -PassThru
Start-Sleep -Seconds 5
if ($proc.HasExited) { Write-Output "SMOKE-FAIL: exited early" } else { Write-Output "SMOKE-OK"; Stop-Process -Id $proc.Id }
```

Expected: `SMOKE-OK`，且项目根出现 `icon.ico`

（`Start-Sleep` 在验证命令里、不在测试文件里，不触发 TEST001）

- [ ] **Step 4: 提交**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" add dydown_app.py
git -C "d:\X_WorkSpace\抖音视频下载" commit -m "feat: tkinter desktop app with background worker and task board"
```

---

### Task 6: 启动器 + 桌面快捷方式

**Files:**
- Create: `d:\X_WorkSpace\抖音视频下载\抖音下载器.vbs`

- [ ] **Step 1: 写 抖音下载器.vbs**

```vbs
Option Explicit
Dim fso, shell, dir, py, app
Set fso = CreateObject("Scripting.FileSystemObject")
Set shell = CreateObject("WScript.Shell")
dir = fso.GetParentFolderName(WScript.ScriptFullName)
py = fso.BuildPath(dir, ".venv\Scripts\pythonw.exe")
app = fso.BuildPath(dir, "dydown_app.py")
If Not fso.FileExists(py) Then
    MsgBox "没找到 " & py & "，请确认程序文件夹完整。", vbExclamation, "抖音下载器"
    WScript.Quit 1
End If
shell.CurrentDirectory = dir
shell.Run """" & py & """ """ & app & """", 0, False
```

- [ ] **Step 2: 双击冒烟（用 wscript 调起，验证无黑窗启动）**

```powershell
Start-Process wscript.exe -ArgumentList '"d:\X_WorkSpace\抖音视频下载\抖音下载器.vbs"'
Start-Sleep -Seconds 6
$alive = Get-Process pythonw -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq "" }
if ($alive) { Write-Output "VBS-SMOKE-OK"; $alive | Stop-Process } else { Write-Output "VBS-SMOKE-FAIL" }
```

Expected: `VBS-SMOKE-OK`

- [ ] **Step 3: 创建桌面快捷方式（用上一步生成的 icon.ico）**

```powershell
$ws = New-Object -ComObject WScript.Shell
$desktop = [Environment]::GetFolderPath("Desktop")
$lnk = $ws.CreateShortcut((Join-Path $desktop "抖音下载器.lnk"))
$lnk.TargetPath = "D:\X_WorkSpace\抖音视频下载\抖音下载器.vbs"
$lnk.WorkingDirectory = "D:\X_WorkSpace\抖音视频下载"
$lnk.IconLocation = "D:\X_WorkSpace\抖音视频下载\icon.ico"
$lnk.Save()
Test-Path (Join-Path $desktop "抖音下载器.lnk")
```

Expected: `True`

- [ ] **Step 4: 提交**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" add "抖音下载器.vbs"
git -C "d:\X_WorkSpace\抖音视频下载" commit -m "feat: double-click launcher and desktop shortcut"
```

---

### Task 7: guard 验收（硬门槛）

**Files:**
- Create（由 install-hooks 生成）: `check.ps1`, `AGENTS.md`, `.claude\guard-stop-hook.json`, `.codex\hooks.json`, `.git\hooks\pre-commit`

- [ ] **Step 1: 全量测试**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" -m pytest tests -q
```

Expected: 全部 PASS

- [ ] **Step 2: 安装守护钩子**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" "D:\X_WorkSpace\skill&plugin\guard\ci_gate.py" --install-hooks "d:\X_WorkSpace\抖音视频下载"
```

Expected: 列出 Installed local CI gate hooks（pre-commit / check.ps1 / 两个 hook 配置 / AGENTS.md）

- [ ] **Step 3: 跑新项目的 gate，修到退出码 0**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" "D:\X_WorkSpace\skill&plugin\guard\ci_gate.py" "d:\X_WorkSpace\抖音视频下载"
$LASTEXITCODE
```

Expected: `Verdict: PASS`，退出码 `0`。若报 ERROR：逐条按 Fix 修（预期热点：dydown_app.py 行数、注释规则）；修复后重跑。

- [ ] **Step 4: skill&plugin 仓库自身 CI 确认**

```powershell
powershell -ExecutionPolicy Bypass -File "D:\X_WorkSpace\skill&plugin\check.ps1"
$LASTEXITCODE
```

Expected: `Verdict: PASS`，退出码 `0`（该仓库有他人未提交的修改；如因既有修改失败，只修 ERROR 不动无关内容）

- [ ] **Step 5: UX rubric 自查**

```powershell
& "d:\X_WorkSpace\抖音视频下载\.venv\Scripts\python.exe" "D:\X_WorkSpace\skill&plugin\guard\ci_gate.py" --ux-rubric
```

对照 8 条自查窗口实现（7 状态、持久化、控件尺度），记录结论 ≤1 处不满足。

- [ ] **Step 6: 提交守护文件**

```powershell
git -C "d:\X_WorkSpace\抖音视频下载" add check.ps1 AGENTS.md .claude .codex
git -C "d:\X_WorkSpace\抖音视频下载" commit -m "chore: install guard ci hooks; gate green"
```

（pre-commit 钩子自此生效：之后每次提交都会自动跑 gate）

---

### Task 8: 人工验收清单（交付给用户执行）

- [ ] 双击桌面"抖音下载器"图标 → 窗口打开，输入框自动带上剪贴板里的抖音链接
- [ ] 粘贴一条真实视频链接 → 开始下载 → 列表出现"下载中 x%" → "已完成"
- [ ] 打开文件夹 → 文件在 `D:\下载`
- [ ] 勾"整个合集"重下一条合集链接 → 列表显示"合集《xxx》共 N P"
- [ ] 下载中点"取消下载" → 秒级停止，显示"已取消"
- [ ] 关闭窗口（下载中）→ 弹退出确认
- [ ] 更改保存目录 → 重开程序 → 记住了新目录

交付时按 AGENTS.md 要求附残留风险说明（风控策略随抖音变化；高分屏 DPI 手感待真机确认）。

---

## Self-Review 记录

- Spec coverage：界面（Task 5）、配置（Task 4/5）、引擎最小改造（Task 3）、测试计划（Task 2/3/4）、守护与验收（Task 1/7）、图标与快捷方式（Task 5/6）全覆盖 ✓
- 占位符扫描：无 TBD/TODO，所有代码步骤均给出完整代码 ✓
- 类型一致性：`report(event, **fields)` 事件名（unrecognized/no_targets/resolving/mix_info/mix_skip/progress/item_skip/item_done/item_fail/batch_done）在引擎与 TaskBoard 两侧一致；`run_batch` 返回键 `targets/ok/skip/fail` 两侧一致 ✓
- 已知风险：本地 Range 服务器未覆盖 fetch 的"无 Content-Length"分支（YAGNI，主路径已覆盖）
