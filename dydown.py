import argparse
import concurrent.futures
import json
import os
import re
import sys
import time
import urllib.parse

import requests
from playwright.sync_api import sync_playwright

os.environ.setdefault(
    "PLAYWRIGHT_BROWSERS_PATH",
    os.path.join(os.path.dirname(os.path.abspath(__file__)), ".pw-browsers"),
)

UA = ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
      "(KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
HOME = "https://www.douyin.com/"
DETAIL_API = "https://www.douyin.com/aweme/v1/web/aweme/detail/"
MIX_API = "https://www.douyin.com/aweme/v1/web/mix/aweme/"

URL_RE = re.compile(r"https?://[^\s<>\"'，。；、！？\u3000\uff01\uff1f]+")
ID_PATTERNS = [
    re.compile(r"/share/(?:video|note|slides)/(\d{6,20})"),
    re.compile(r"/(?:video|note)/(\d{6,20})"),
    re.compile(r"[?&](?:modal_id|item_id|aweme_id|gid)=(\d{6,20})"),
]
BARE_ID_RE = re.compile(r"(?<!\d)(\d{6,20})(?!\d)")

BAD_NAME = re.compile(r'[<>:"/\\|?*\x00-\x1f\u2000-\u206f\u2028\u2029]')


def _utf8_stdout():
    # Windows 控制台默认 GBK，作品描述里的生僻字符会直接抛 UnicodeEncodeError 打断下载；
    # 强制行缓冲是为了重定向到文件时也能看到实时进度，而不是等进程结束才一次性刷出来。
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
        except Exception:
            pass


def clean_url(raw):
    return raw.rstrip(".,;:)]}\u200b\uff09\u3011")


def extract_links(text):
    return [clean_url(m.group(0)) for m in URL_RE.finditer(text)]


def resolve_id(text, sess):
    """抖音分享文案里可能混着中文和多个链接；短链要靠 302 跳板才能拿到 aweme_id。"""
    for url in extract_links(text):
        p = urllib.parse.urlsplit(url)
        if "douyin.com" not in p.netloc and "iesdouyin.com" not in p.netloc:
            continue
        final = url
        try:
            r = sess.get(url, allow_redirects=True, timeout=20)
            final = r.url
        except requests.RequestException:
            pass
        for cand in (final, url):
            for pat in ID_PATTERNS:
                m = pat.search(cand)
                if m:
                    return m.group(1), cand
        m = re.search(r"/share/user/([^/?&#]+)", final)
        if m:
            raise SystemExit("这是主页链接（%s），不是单条作品链接，本工具只收作品链接。" % m.group(1)[:20])
    m = BARE_ID_RE.search(text)
    if m:
        return m.group(1), None
    return None, None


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


class Signer:
    """取数据这一跳必须发生在活的浏览器页面里：secsdk 劫持 fetch 并给每次请求签一个一次性 nonce，
    签名离开该会话后服务端只回空 body 或反爬 HTML（已实测）。"""

    def __init__(self, headless=True, profile=".pw-profile"):
        self.pw = None
        self.ctx = None
        self.page = None
        self.headless = headless
        self.profile = os.path.abspath(profile)

    def __enter__(self):
        self.pw = sync_playwright().start()
        self.ctx = self.pw.chromium.launch_persistent_context(
            self.profile,
            headless=self.headless,
            user_agent=UA,
            viewport={"width": 1707, "height": 1067},
            args=["--disable-blink-features=AutomationControlled", "--no-first-run"],
        )
        self.page = self.ctx.pages[0] if self.ctx.pages else self.ctx.new_page()
        self.page.goto(HOME, wait_until="domcontentloaded", timeout=60000)
        try:
            self.page.wait_for_function("() => typeof window.use === 'function'", timeout=45000)
        except Exception:
            raise RuntimeError("secsdk 未在当前浏览器会话中初始化，多半是被风控拦了；试试 --show-browser")
        return self

    def __exit__(self, *exc):
        try:
            if self.ctx:
                self.ctx.close()
        finally:
            if self.pw:
                self.pw.stop()

    def get_json(self, base_url, params):
        qs = "&".join("%s=%s" % (k, urllib.parse.quote(str(v))) for k, v in params.items())
        url = base_url + "?" + qs
        for attempt in (1, 2):
            txt = self.page.evaluate(
                """async (u) => { try { const r = await fetch(u, {credentials: 'include'});
                return (r.status === 200) ? await r.text() : ('HTTP' + r.status); } catch (e) { return 'ERR' + e; } }""",
                url,
            )
            try:
                return json.loads(txt)
            except Exception:
                if attempt == 1:
                    self.page.goto(HOME, wait_until="domcontentloaded", timeout=60000)
                    self.page.wait_for_function("() => typeof window.use === 'function'", timeout=45000)
                    continue
                raise RuntimeError("接口没有返回 JSON（风控或链接失效）: %s" % str(txt)[:80])


BASE_PARAMS = {
    "device_platform": "webapp",
    "aid": "6383",
    "channel": "channel_pc_web",
    "pc_client_type": "2",
    "version_code": "170400",
    "version_name": "17.4.0",
    "update_version_code": "170400",
    "cookie_enabled": "true",
    "platform": "PC",
}


def pick_video_url(detail):
    v = detail.get("video") or {}
    cands = []
    for br in (v.get("bit_rate_list") or []):
        u = (br.get("play_addr") or {}).get("url_list") or []
        if u:
            cands.append((br.get("bit_rate", 0), u[0], ".mp4"))
    for key in ("download_addr", "play_addr"):
        u = (v.get(key) or {}).get("url_list") or []
        if u:
            cands.append((0, u[0], ".mp4"))
    if not cands:
        return None
    cands.sort(key=lambda x: -x[0])
    return cands[0][1], cands[0][2]


def iter_detail_media(detail):
    desc = (detail.get("desc") or "").strip()
    for i, im in enumerate(detail.get("images") or detail.get("original_images") or [], 1):
        ul = im.get("url_list") or []
        if ul:
            yield {"url": ul[-1], "ext": ".jpg", "tag": "img%02d" % i, "desc": desc or "图文"}
    vid = pick_video_url(detail)
    if vid:
        yield {"url": vid[0], "ext": vid[1], "tag": "video", "desc": desc or "视频"}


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
            # mix 列表里的直链是另一档签发（实测带 a=1128 的一律 403），只取 id 再逐条走 detail。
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


class Downloader:
    def __init__(self, workers=4):
        self.s = requests.Session()
        self.s.headers.update({
            "User-Agent": UA,
            # 直链缺 Referer 一律 403（实测）；Cookie 反而不需要。
            "Referer": HOME,
            "Accept-Encoding": "identity",
        })
        self.workers = workers

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.s.close()

    def _total(self, url):
        r = self.s.get(url, headers={"Range": "bytes=0-0"}, stream=True, timeout=25)
        r.raise_for_status()
        cr = r.headers.get("Content-Range")
        r.close()
        if cr and "/" in cr:
            return int(cr.rsplit("/", 1)[1])
        return int(r.headers.get("Content-Length") or 0)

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


def safe_name(text, aweme_id, tag, ext, index=0):
    stem = BAD_NAME.sub("", text or "").replace("\n", " ").strip()[:60].rstrip(". ") or "douyin"
    suffix = ("-" + str(index)) if index else ""
    return "%s%s_%s%s%s" % (stem, suffix, str(aweme_id)[-8:], tag if tag != "video" else "", ext)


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
    if is_cancelled():
        return {"targets": len(targets), "ok": 0, "skip": 0, "fail": 0}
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


if __name__ == "__main__":
    sys.exit(main())
