import dydown

# 注意：plan 原文的三处夹具修正（引擎算法不许动，只能改测试）——
# 1) detail_main 补 mix_info：真实 detail 返回体含 mix_info（iter_media 文档字符串也是这么写的），
#    没有它 iter_media 永远进不了合集分支，ok==2 / mix_info 事件无法成立；
# 2) 期望文件名是 "合集第二P_22222222mix.mp4"：safe_name 未改动，tag 只有 "video" 被省略，
#    "mix" 标记会出现在文件名里（与 baseline test_naming 的 img01 规则一致）；
# 3) FakeSession 不能写 "class R: url = url"——类体里的赋值使右侧名字指向类体局部，
#    必然 NameError；改用与 baseline test_parsing 相同的 __init__ 写法。
from test_download import range_server, server_url


class FakeResponse:
    def __init__(self, url):
        self.url = url


class FakeSession:
    def get(self, url, allow_redirects=False, timeout=None):
        return FakeResponse(url)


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
        "mix_info": {"mix_id": "6900000000000000000", "mix_name": "测试合集"},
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
    assert names == ["合集第一P_11111111.mp4", "合集第二P_22222222mix.mp4"]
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


def test_run_batch_cancelled_during_resolve_reports_no_no_targets(tmp_path):
    rep = RecordingReporter()
    summary = dydown.run_batch(["一句话里没有链接"], out=str(tmp_path),
                               bootstrap=FakeSession(), report=rep,
                               cancelled=lambda: True)
    assert summary["targets"] == 0
    events = [name for name, _ in rep.events]
    assert "no_targets" not in events
