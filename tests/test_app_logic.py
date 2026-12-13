from app_logic import (CANCELLED, DONE, FAILED, QUEUED, RESOLVING, SKIPPED,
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


def test_board_mix_info_updates_detail():
    board = TaskBoard(["https://www.douyin.com/video/7301234567890123456"])
    board.on_event("resolving", aweme_id="7301234567890123456")
    board.on_event("mix_info", label="我的合集", count=12)
    assert "我的合集" in board.rows[0].detail


def test_board_cancel_pending_marks_inflight_and_queued():
    board = TaskBoard(["https://www.douyin.com/video/7301234567890123456", "第二行"])
    board.on_event("resolving", aweme_id="7301234567890123456")
    board.on_event("progress", name="a.mp4", done=42, total=100)
    board.cancel_pending()
    assert board.rows[0].status == CANCELLED
    assert board.rows[1].status == SKIPPED
    assert board.summary() == "完成 0  失败 0  跳过 2"


def test_board_cancel_pending_twice_is_stable():
    board = TaskBoard(["https://www.douyin.com/video/7301234567890123456"])
    board.on_event("resolving", aweme_id="7301234567890123456")
    board.cancel_pending()
    board.cancel_pending()
    assert board.rows[0].status == CANCELLED


def test_single_instance_lock_is_exclusive():
    from dydown_app import _acquire_single_instance

    first = _acquire_single_instance()
    assert first is not None
    try:
        assert _acquire_single_instance() is None
    finally:
        first.close()
