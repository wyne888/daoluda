<div align="center">

<img src="assets/dydown.svg" width="84" height="84" alt="抖音无水印视频下载器图标" />

<h1>抖音无水印视频下载器</h1>

<p>
  粘贴抖音链接，把无水印原视频存到电脑本地，也能顺手把视频里的声音转成字幕和文字稿。
</p>

<p>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-2563EB?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/%E4%BD%93%E7%A7%AF-~450%20KB-059669?style=flat-square" alt="体积约 450 KB" />
  <img src="https://img.shields.io/badge/Rust-%E5%8D%95%E6%96%87%E4%BB%B6%E5%8F%AF%E6%89%A7%E8%A1%8C%E7%A8%8B%E5%BA%8F-E11D48?style=flat-square" alt="Rust 单文件" />
  <img src="https://img.shields.io/github/actions/workflow/status/wyne888/dydown-rs/ci.yml?branch=main&style=flat-square&label=CI" alt="构建状态" />
</p>

</div>

---

## 能做什么

- **下载抖音无水印视频**：直接粘贴抖音分享文案或链接，一次贴多条也可以，自动保存高清无水印 `.mp4`。
- **提取视频字幕和文字稿**：勾选「提取字幕（必剪）」，下载视频的同时自动识别人声，导出带时间轴的 `.srt` 字幕和 `.txt` 纯文本。
- **下载整个合集**：勾选「整个合集」，可以把同一合集里的视频一次下完。
- **单文件直接用**：体积不到 500 KB，不用装 Python 或其他运行环境，双击就能打开。

<div align="center">
  <img src="assets/preview-compact.png" width="720" alt="抖音无水印视频下载器主界面" />
</div>

<details>
<summary>查看展开下载进度列表的效果</summary>
<br />
<div align="center">
  <img src="assets/preview-expanded.png" width="720" alt="展开后的下载过程列表" />
</div>
</details>

---

## 怎么用

1. 在抖音复制作品分享链接（整段带文字的分享文案也可以）。
2. 打开软件，点「粘贴链接」，有需要的话勾上顶部的「提取字幕（必剪）」或「整个合集」。
3. 点「开始下载」，文件会保存到下方显示的目录，点「打开目录」就能直接看到。

小技巧：
- 打开软件时，如果剪贴板里已经是抖音链接，会自动帮你填进输入框。
- 输入框里按 `Ctrl + Enter` 可以直接开始或取消下载。
- 点底部的「下载过程」可以随时展开或收起每条任务的进度。

---

## 常见问题

**为什么下载合集时会短暂用到浏览器？**
平时下普通单条视频不会打开浏览器。只有在勾选「整个合集」或少数视频触发抖音验证时，软件会临时借用你电脑里装好的 Chrome 或 Edge 拿一下视频列表，拿完就自动关掉。如果碰到需要手动滑块验证或登录的情况，勾一下顶部的「显示浏览器」，点完验证就能继续。

**提取字幕需要自己装其他工具吗？**
普通抖音视频不用装任何额外工具，软件会直接把视频里的声音提取出来送去必剪识别。只有在极少数特殊编码的视频上，才会需要电脑里有 `ffmpeg.exe`。

---

## 从源码编译（开发者）

环境要求：Windows 10 / 11，已安装 Rust（`cargo`）。

```powershell
git clone https://github.com/wyne888/dydown-rs.git
cd dydown-rs
cargo build --release
```

编译好的程序在 `target\release\dydown.exe`，运行测试用 `cargo test`。

<details>
<summary>查看代码目录结构</summary>

```text
src/
├── main.rs          # 程序入口与窗口消息循环
├── lib.rs           # 核心模块导出
├── core/            # 网络请求（http）、JSON 解析（json）、浏览器桥接（cdp）
├── media/           # 抖音解析（douyin）、下载（download）、抽音轨（audio）、必剪字幕（bcut）
├── task/            # 任务状态与配置（board）、批量调度（pipeline）
└── ui/              # Windows 界面封装（win32）、画布（canvas）、绘制（paint）、交互状态（app）
```

</details>
