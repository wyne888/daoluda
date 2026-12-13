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
