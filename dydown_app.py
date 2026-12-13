import os
import queue
import socket
import struct
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

import dydown
from app_logic import (ConfigStore, TaskBoard, CANCELLED, DONE, DOWNLOADING,
                       FAILED, QUEUED, RESOLVING, SKIPPED, looks_like_douyin,
                       read_clipboard_safe)

APP_DIR = os.path.dirname(os.path.abspath(__file__))
CONFIG_PATH = os.path.join(APP_DIR, "config.json")
ICON_PATH = os.path.join(APP_DIR, "icon.ico")
INSTANCE_PORT = 47615

STATUS_COLORS = {
    QUEUED: "#8a8f98",
    RESOLVING: "#2965cc",
    DOWNLOADING: "#2965cc",
    DONE: "#1a7f37",
    FAILED: "#d1242f",
    SKIPPED: "#8a8f98",
    CANCELLED: "#8a8f98",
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
    with open(png_path, "rb") as f:
        data = f.read()
    icon = struct.pack("<HHH", 0, 1, 1)
    icon += struct.pack("<BBBBHHII", 64, 64, 0, 0, 1, 32, len(data), 22)
    with open(ico_path, "wb") as f:
        f.write(icon + data)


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
        self._engine_failed = False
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
        self._engine_failed = False
        self.board = TaskBoard(texts)
        self._refresh_board()
        self.action.config(text="取消下载")
        self.summary_var.set("正在准备…")
        self._start_worker(texts, self.dir_var.get(),
                           bool(self.mix_var.get()), bool(self.browser_var.get()))

    def _start_worker(self, texts, out, whole_mix, show_browser):
        def work():
            try:
                dydown.run_batch(texts, out=out,
                                 whole_mix=whole_mix,
                                 show_browser=show_browser,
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
                if self.board:
                    self.board.cancel_pending()
                self.summary_var.set("已取消")
            elif self._engine_failed:
                pass
            elif self.board:
                self.summary_var.set(self.board.summary() + "　保存于 " + self.dir_var.get())
            self.action.config(text="开始下载", state="normal")
        elif event == "cancelled":
            if self.board:
                self.board.cancel_pending()
            self.summary_var.set("已取消")
        elif event == "engine_fail":
            self._engine_failed = True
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

    def _raise_to_front(self):
        self.root.lift()
        self.root.focus_force()
        self.root.attributes("-topmost", True)
        self.root.after(200, lambda: self.root.attributes("-topmost", False))


def _acquire_single_instance():
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        sock.bind(("127.0.0.1", INSTANCE_PORT))
        sock.listen(1)
        return sock
    except OSError:
        sock.close()
        return None


def _report_already_running():
    root = tk.Tk()
    root.withdraw()
    messagebox.showinfo("抖音下载器", "下载器已经在运行了。请看任务栏，窗口图标会闪。")
    root.destroy()


def main():
    guard = _acquire_single_instance()
    if guard is None:
        _report_already_running()
        return
    try:
        root = tk.Tk()
        app = DownloaderApp(root)
        app._raise_to_front()
        root.mainloop()
    finally:
        guard.close()


if __name__ == "__main__":
    main()
