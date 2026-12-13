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
