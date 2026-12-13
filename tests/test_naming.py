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
