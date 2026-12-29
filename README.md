<div align="center">

<img src="assets/daoluda.svg" width="84" height="84" alt="导录达图标" />

<h1>导录达（Daoluda）</h1>

<p>
  轻量级 Windows 多平台内容保存与字幕提取工具。粘贴链接就能导出微信公众号文章，下载抖音视频/图文、小红书媒体/正文或 X (Twitter) 媒体，也能把在线或本地音视频转成字幕和文字稿。
</p>

<p>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-2563EB?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-%E5%8D%95%E6%96%87%E4%BB%B6%20~560%20KB-E11D48?style=flat-square" alt="Rust 单文件约 560 KB" />
  <img src="https://img.shields.io/github/v/release/wyne888/daoluda?style=flat-square&label=Release" alt="最新版本" />
  <img src="https://img.shields.io/github/actions/workflow/status/wyne888/daoluda/ci.yml?branch=main&style=flat-square&label=CI" alt="构建状态" />
</p>

</div>

---

## 下载使用

直接前往 [Releases 页面](https://github.com/wyne888/daoluda/releases/latest) 下载 `导录达.exe`（约 **560 KB**），双击即可运行，无需安装 Python 或其他运行库。

> 导出微信公众号文章、下载抖音合集或处理抖音图文口令时，会临时调用本机已安装的 Chrome 或 Edge。

---

## 能做什么

- **导出微信公众号文章**：支持在顶部按需选择 `HTML`、`PDF` 或 `HTML+PDF`。包含标题、公众号名称、发布时间、正文、表格、配图与原文链接；HTML 可离线看动图，PDF 方便转发和打印。
- **下载抖音视频、图集、合集与文章**：支持切换 `视频` / `仅 BGM`，支持勾选 `整个合集` 批量下载，也支持抖音长图文分享口令导出为离线 HTML。
- **下载小红书笔记（媒体 / 仅正文 / 媒体+正文）**：视频保存为 `.mp4`，图文按原顺序编号保存图片与实况视频（Live Photo），也可单独或一并导出正文 `.txt`。
- **下载 X (Twitter) 媒体**：支持推文中的视频与图片，并可同步提取字幕。
- **在线与本地音视频字幕提取**：既可以在下载视频时勾选「提取字幕」同步调用必剪语音识别，也可以随时点右上角「提取本地字幕」（或直接把本地音视频拖进窗口）导出 `.srt` 字幕和 `.txt` 纯文本。
- **按平台动态显示选项**：粘贴链接后，顶部自动切换为对应平台的专属选项；混贴多平台时自动分两行展示。
- **新旧链接清晰区分**：下载完成后保留原链接并以浅灰底色 +「重新下载」按钮区分，方便换选项重下；下次粘贴新链接时自动替换旧内容（支持 `Ctrl + Z` 撤回），剪贴板与上次相同时会主动提醒，避免误以为换成功了。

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

1. 复制公众号文章链接、抖音分享文案/图文口令、小红书分享文案或 X (Twitter) 推文链接。
2. 打开导录达，点「粘贴链接」（或直接按 `Ctrl + V`），顶部会自动出现对应平台选项（如公众号格式、小红书模式、是否提取字幕等）。
3. 点「开始下载」，文件会保存到下方显示的目录，点「打开目录」即可查看。

小技巧：
- 打开软件时，如果剪贴板里已经是支持的链接，会自动填入输入框。
- 下载完成后原链接会保留并变灰，若想换选项再下一次，直接点「重新下载」即可；若要下下一条，直接点「粘贴链接」或按 `Ctrl + V` 会自动替换。
- 误覆盖链接时，在输入框内按 `Ctrl + Z` 可以撤回。
- 给本地音视频提取字幕时，直接拖进窗口或点右上角「提取本地字幕」即可。
- 输入框里按 `Ctrl + Enter` 可以直接开始或取消任务。
- 点底部的「下载过程」可以展开或收起每条任务的详细进度。

---

## 常见问题

**公众号文章能离线看哪些内容？**
程序在后台用 Chrome 或 Edge 排版，将公开正文和配图嵌入文件。HTML 保留动图，PDF 显示静态画面。音视频、互动内容和外部链接需要联网打开原文查看。遇到登录、付费或验证提示时，只能读取公开页面提供的内容。重复导出时会跳过已有的完整文件，需要更新文章时可以换一个保存目录。

**为什么小红书笔记无法读取？**
请确认笔记公开可见，再从笔记的分享菜单重新复制链接。保留问号后面的分享参数，也可以直接粘贴整段分享文案。

**为什么下载抖音合集或图文口令时会短暂用到浏览器？**
平时下普通单条视频不会打开浏览器。只有在勾选「整个合集」、解析抖音纯口令文章，或少数作品触发验证时，软件会临时调用本机 Chrome / Edge 获取数据，完成后自动关闭。碰到滑块验证或需要登录时，勾选顶部的「显示浏览器」完成验证即可继续。

**提取字幕需要自己装其他工具吗？**
常见 MP4 和音频文件不用装任何额外工具，导录达会直接提取音轨送去必剪识别。只有在极少数特殊编码的视频上，才会需要本机有 `ffmpeg.exe`。

---

## 从源码编译（开发者）

环境要求：Windows 10 / 11，已安装 Rust（`cargo`）。

```powershell
git clone https://github.com/wyne888/daoluda.git
cd daoluda
cargo build --release
```

编译好的程序在 `target\release\daoluda.exe`（约 560 KB），运行测试用 `cargo test`。

<details>
<summary>查看代码目录结构</summary>

```text
src/
├── main.rs          # 程序入口与窗口消息循环
├── lib.rs           # 核心模块导出
├── core/            # 网络请求（http）、JSON 解析（json）、浏览器桥接（cdp）
├── media/           # 平台统一抽象（site）、公众号（wechat）、抖音（douyin / douyin_article）、小红书（xiaohongshu）、X/Twitter（twitter）、下载（download）、抽音轨（audio）、必剪字幕（bcut）
├── task/            # 任务状态与配置（board）、输入状态与智能粘贴（input）、批量调度（pipeline）
└── ui/              # Windows 界面封装（win32）、画布（canvas）、顶部动态布局（layout）、绘制（paint）、交互状态（app / input_ops）
```

</details>
