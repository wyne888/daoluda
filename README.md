<div align="center">

<img src="assets/daoluda.svg" width="84" height="84" alt="导录达图标" />

<h1>导录达（Daoluda）</h1>

<p>
  粘贴抖音或 X (Twitter) 链接，把无水印原视频与原图存到电脑本地；也能一键把在线或本地音视频转成字幕和文字稿。
</p>

<p>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-2563EB?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/%E4%BD%93%E7%A7%AF-~470%20KB-059669?style=flat-square" alt="体积约 470 KB" />
  <img src="https://img.shields.io/badge/Rust-%E5%8D%95%E6%96%87%E4%BB%B6%E5%8F%AF%E6%89%A7%E8%A1%8C%E7%A8%8B%E5%BA%8F-E11D48?style=flat-square" alt="Rust 单文件" />
  <img src="https://img.shields.io/github/actions/workflow/status/wyne888/daoluda/ci.yml?branch=main&style=flat-square&label=CI" alt="构建状态" />
</p>

</div>

---

## 能做什么

- **多平台无水印原片与原图下载**：直接粘贴抖音分享文案/链接或 X (Twitter) 推文链接，一次贴多条或混贴也可以，自动保存高清无水印 `.mp4` 或原图。
- **在线与本地音视频字幕提取**：既可以在下载时勾选「提取字幕（必剪）」同步识别，也可以随时点右上角「提取本地字幕」（或直接把本地视频/音频文件拖进窗口）单独生成 `.srt` 字幕和 `.txt` 纯文本，不用重新下载。
- **下载整个抖音合集**：勾选「整个合集」，可以把同一合集里的视频一次下完。
- **单文件直接用**：体积不到 500 KB，不用装 Python 或其他运行环境，双击就能打开。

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

1. 复制抖音作品分享链接/文案，或 X (Twitter) 推文链接（如果要给本地视频/音频提取字幕，直接拖进窗口或点右上角「提取本地字幕」即可）。
2. 打开导录达，点「粘贴链接」，有需要的话勾上顶部的「提取字幕（必剪）」或「整个合集」。
3. 点「开始下载」，文件会保存到下方显示的目录，点「打开目录」就能直接看到。

小技巧：
- 打开软件时，如果剪贴板里已经是抖音或 X 链接，会自动帮你填进输入框。
- 输入框里按 `Ctrl + Enter` 可以直接开始或取消任务。
- 点底部的「下载过程」可以随时展开或收起每条任务的进度。

---

## 常见问题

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
├── media/           # 平台统一抽象（site）、抖音（douyin）、X/Twitter（twitter）、下载（download）、抽音轨（audio）、必剪字幕（bcut）
├── task/            # 任务状态与配置（board）、批量调度（pipeline）
└── ui/              # Windows 界面封装（win32）、画布（canvas）、绘制（paint）、交互状态（app）
```

</details>
