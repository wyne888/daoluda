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
