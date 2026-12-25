<div align="center">

<img src="assets/daoluda.svg" width="84" height="84" alt="导录达图标" />

<h1>导录达（Daoluda）</h1>

<p>
  粘贴链接就能导出微信公众号文章，下载抖音、小红书或 X (Twitter) 的视频和图片，也能把在线或本地音视频转成字幕和文字稿。
</p>

<p>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-2563EB?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-%E5%8D%95%E6%96%87%E4%BB%B6%E5%8F%AF%E6%89%A7%E8%A1%8C%E7%A8%8B%E5%BA%8F-E11D48?style=flat-square" alt="Rust 单文件" />
  <img src="https://img.shields.io/github/actions/workflow/status/wyne888/daoluda/ci.yml?branch=main&style=flat-square&label=CI" alt="构建状态" />
</p>

</div>

---

## 能做什么

- **导出微信公众号文章**：每篇公开图文生成一份 PDF 和一个单文件 HTML，包含标题、公众号名称、可获取的发布时间、正文、表格、配图和原文链接。转发时选一个文件即可，PDF 方便预览和打印，HTML 适合在浏览器里离线看动图。
- **多平台批量下载**：公众号文章链接、抖音和小红书分享文案、X (Twitter) 推文链接可以一次粘贴多条，也可以混贴。
- **下载小红书笔记**：视频笔记保存为一个 `.mp4`。图文笔记按原顺序编号，普通图片逐张保存，Live 图（实况照片）每张单独保存为一段 `.mp4`。清晰度以分享页提供的版本为准。
- **在线与本地音视频字幕提取**：既可以在下载时勾选「提取字幕（必剪）」同步识别，也可以随时点右上角「提取本地字幕」（或直接把本地视频/音频文件拖进窗口）单独生成 `.srt` 字幕和 `.txt` 纯文本，不用重新下载。
- **下载整个抖音合集**：勾选「整个合集」，可以把同一合集里的视频一次下完。
- **单文件直接用**：双击即可打开，不用装 Python。导出公众号文章需要电脑上有 Chrome 或 Edge。

<div align="center">
  <img src="assets/preview-compact.png" width="720" alt="导录达主界面" />
</div>

<details>
<summary>查看展开下载进度列表的效果</summary>
<br />
<div align="center">
  <img src="assets/preview-expanded.png" width="720" alt="展开后的任务进度列表" />
</div>
</details>

---

## 怎么用

1. 在微信里打开文章，点右上角「…」并选择「复制链接」。也可以复制抖音、小红书分享文案或 X (Twitter) 推文链接。
2. 打开导录达，点「粘贴链接」，有需要的话勾上顶部的「提取字幕（必剪）」或「整个合集」。
3. 点「开始下载」，文件会保存到下方显示的目录，点「打开目录」就能直接看到。

小技巧：
- 打开软件时，如果剪贴板里已经是支持的链接，会自动帮你填进输入框。
- 给本地视频或音频提取字幕时，直接拖进窗口或点右上角「提取本地字幕」即可。
- 输入框里按 `Ctrl + Enter` 可以直接开始或取消任务。
- 点底部的「下载过程」可以随时展开或收起每条任务的进度。

---

## 常见问题

**公众号文章能离线看哪些内容？**
程序在后台用 Chrome 或 Edge 排版，将公开正文和配图嵌入文件。HTML 保留动图，PDF 显示静态画面。音视频、互动内容和外部链接需要联网打开原文查看。遇到登录、付费或验证提示时，只能读取公开页面提供的内容。若配图下载失败，请检查网络后重试。重复导出时会跳过已有的完整文件，需要更新文章时可以换一个保存目录。

**为什么小红书笔记无法读取？**
请确认笔记公开可见，再从笔记的分享菜单重新复制链接。保留问号后面的分享参数，也可以直接粘贴整段分享文案。下载小红书时请取消「仅下载BGM」。

**为什么下载抖音合集时会短暂用到浏览器？**
平时下普通单条视频不会打开浏览器。只有在勾选「整个合集」或少数作品触发抖音验证时，软件会临时借用你电脑里装好的 Chrome 或 Edge 拿一下视频列表，拿完就自动关掉。如果碰到需要手动滑块验证或登录的情况，勾一下顶部的「显示浏览器」，点完验证就能继续。

**提取字幕需要自己装其他工具吗？**
常见 MP4 和音频文件不用装任何额外工具，导录达会直接把视频里的声音提取出来送去必剪识别。只有在极少数特殊编码的视频上，才会需要电脑里有 `ffmpeg.exe`。

---

## 从源码编译（开发者）

环境要求：Windows 10 / 11，已安装 Rust（`cargo`）。

```powershell
git clone https://github.com/wyne888/daoluda.git
cd daoluda
cargo build --release
```

编译好的程序在 `target\release\daoluda.exe`，运行测试用 `cargo test`。

<details>
<summary>查看代码目录结构</summary>

```text
src/
├── main.rs          # 程序入口与窗口消息循环
├── lib.rs           # 核心模块导出
├── core/            # 网络请求（http）、JSON 解析（json）、浏览器桥接（cdp）
├── media/           # 平台统一抽象（site）、公众号（wechat）、抖音（douyin）、小红书（xiaohongshu）、X/Twitter（twitter）、下载（download）、抽音轨（audio）、必剪字幕（bcut）
├── task/            # 任务状态与配置（board）、批量调度（pipeline）
└── ui/              # Windows 界面封装（win32）、画布（canvas）、绘制（paint）、交互状态（app）
```

</details>
