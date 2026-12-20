<div align="center">

<img src="assets/dydown.svg" width="96" height="96" alt="dydown logo" />

<h1>dydown-rs · 抖音无水印下载与字幕提取</h1>

<p>
  <strong>纯 Rust 零外部依赖 · 单文件 ~450 KB · 原生 Windows 桌面端 · 集成必剪 ASR 语音转字幕</strong>
</p>

<p>
  <img src="https://img.shields.io/badge/Rust-2021-E11D48?style=flat-square&logo=rust&logoColor=white" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/Dependencies-0_crates-0F172A?style=flat-square" alt="Zero Dependencies" />
  <img src="https://img.shields.io/badge/Binary-~450_KB-059669?style=flat-square" alt="Binary Size" />
  <img src="https://img.shields.io/badge/Platform-Windows_10%2F11-2563EB?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11" />
  <img src="https://img.shields.io/github/actions/workflow/status/wyne888/dydown-rs/ci.yml?branch=main&style=flat-square&label=CI" alt="CI Status" />
</p>

<p>
  <a href="#界面预览">界面预览</a> ·
  <a href="#核心特性">核心特性</a> ·
  <a href="#工作原理">工作原理</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#项目结构">项目结构</a> ·
  <a href="#常见问题">常见问题</a>
</p>

</div>

---

## 界面预览

默认以紧凑最小尺寸启动，下载过程支持一键展开或收起；勾选「提取字幕 (必剪)」即可在下载无水印视频的同时自动导出 `.srt` 字幕与 `.txt` 纯文本。

<div align="center">
  <img src="assets/preview-compact.png" width="760" alt="紧凑默认界面" />
</div>

<details>
<summary>点击查看：展开下载过程队列面板</summary>
<br />
<div align="center">
  <img src="assets/preview-expanded.png" width="760" alt="展开任务列表界面" />
</div>
</details>

---

## 核心特性

| 维度 | 说明 |
| :--- | :--- |
| **极致轻量 · 秒开** | 零外部 Rust crate 依赖，直接调用 Windows 原生 `WinHTTP` / `Win32` / `GDI+`，编译产物仅约 **450 KB**，双击秒开、待机零占用。 |
| **直连无水印解析** | 常规单条抖音分享文案或短链无需启动浏览器，直接解析无水印高清 MP4 地址；仅在「整个合集」或特殊风控场景按需借用本机 Chrome/Edge。 |
| **纯 Rust 毫秒级抽音轨** | 内置零依赖 MP4 → ADTS AAC 无损解封装器，百兆视频抽取音轨耗时 **< 10 ms**，无需额外安装大体积转码工具。 |
| **必剪 ASR 自动出字幕** | 一键开启「提取字幕 (必剪)」，自动上传音轨识别并同时输出带时间轴的 `.srt` 与纯文本 `.txt`，内置限流自适应退避。 |
| **多线程分段下载** | 支持批量粘贴多条分享文案、HTTP Range 多线程并发下载、自动防重名与中途随时安全取消。 |
| **清爽原生交互** | 剪贴板自动识别抖音链接、每次以最省空间的最小尺寸打开、可折叠下载过程栏与底部细进度条、支持 `Ctrl+A` / `Ctrl+Enter` 快捷操作。 |

---

## 工作原理

```mermaid
flowchart LR
    A["粘贴抖音链接 / 分享文案"] --> B{"单条视频 or 合集?"}
    B -- "单条直连" --> C["WinHTTP 移动端分享页直连解析"]
    B -- "整个合集 / 兜底" --> D["按需调用本机 Chrome/Edge (CDP)"]
    C --> E["多线程 Range 无水印下载 (.mp4)"]
    D --> E
    E --> F{"勾选「提取字幕」?"}
    F -- "否" --> G["保存 .mp4 完成"]
    F -- "是" --> H["纯 Rust MP4→AAC 无损抽音轨 (<10ms)"]
    H --> I["必剪 ASR 云端识别"]
    I --> J["同步输出 .mp4 + .srt + .txt"]
```

---

## 快速开始

### 环境要求
- Windows 10 / Windows 11（x64）
- Rust 工具链（`rustc` / `cargo`，建议 MSVC 工具链）

### 从源码编译

```powershell
git clone https://github.com/wyne888/dydown-rs.git
cd dydown-rs
cargo build --release
```

编译完成后，可执行文件位于 `target\release\dydown.exe`（可按需重命名为 `抖音下载器.exe` 放在任意目录双击使用，无需配置任何运行环境）。

### 运行测试

```powershell
cargo test
```

---

## 项目结构

源码按职责清晰分为 4 层，零外部 crate 依赖，方便定位与后续扩展：

```text
dydown-rs/
├── assets/
│   ├── dydown.svg             # 纯手写矢量应用图标
│   ├── dydown.ico             # 7 档分辨率透明图标（16–256px）
│   └── preview-*.png          # 界面预览截图
├── src/
│   ├── main.rs                # 桌面程序入口与 Win32 消息循环
│   ├── lib.rs                 # 核心库统一导出入口
│   ├── core/                  # 基础底层（无业务耦合）
│   │   ├── http.rs            # WinHTTP 请求与流式分段下载
│   │   ├── json.rs            # 零依赖轻量 JSON 解析器
│   │   └── cdp.rs             # 纯 Rust WebSocket / CDP 浏览器签名桥接
│   ├── media/                 # 媒体业务层（扩展新平台 / 字幕引擎放这里）
│   │   ├── douyin.rs          # 抖音文案清洗、直连解析与合集结构
│   │   ├── download.rs        # 多线程 Range 并发下载与文件命名
│   │   ├── audio.rs           # 纯 Rust MP4→ADTS AAC 音轨抽取
│   │   └── bcut.rs            # 必剪 ASR 语音识别与 SRT/TXT 生成
│   ├── task/                  # 任务编排与状态层
│   │   ├── board.rs           # 任务状态模型、进度汇总与 config.json 读写
│   │   └── pipeline.rs        # 批量下载与字幕提取流水线调度
│   └── ui/                    # Windows 原生桌面界面层
│       ├── win32.rs           # Win32 / DWM 系统 API 封装
│       ├── canvas.rs          # GDI+ 双缓冲矢量绘制画布
│       ├── paint.rs           # 界面布局、控件绘制与可折叠进度栏
│       └── app.rs             # 界面状态、按钮响应与后台线程通信
├── tests/
│   └── core_tests.rs          # 链接提取、JSON、抽音轨、配置与流水线行为测试
├── build.rs                   # 构建期通过 rc.exe 自动内嵌图标资源
└── Cargo.toml                 # 零依赖 Release 极致体积优化配置
```

### 扩展指引
- **接入新视频平台**：在 `src/media/` 下新增解析模块并在 `src/media/mod.rs` 导出，再接入 `src/task/pipeline.rs` 的任务分派即可。
- **接入其他字幕/ASR 引擎**：对照 `src/media/bcut.rs` 新增转写模块，可直接复用 `src/media/audio.rs` 的极速音轨抽取能力。
- **新增界面选项**：在 `src/task/board.rs` 增加配置字段，并在 `src/ui/paint.rs` 与 `src/ui/app.rs` 挂载开关即可。

---

## 常见问题

<details>
<summary><strong>为什么有时需要用到本机浏览器？「显示浏览器」开关是干什么的？</strong></summary>

平时下载普通单条抖音视频**不会启动浏览器**。仅在勾选「整个合集」拉取合集列表，或极少数视频触发平台风控需要实时签名时，程序才会临时借用本机已安装的 Chrome 或 Edge 完成解析后自动关闭。若遇到滑块验证/登录拦截，可勾选「显示浏览器」手动完成一次验证即可继续。
</details>

<details>
<summary><strong>提取字幕需要单独安装 ffmpeg 吗？</strong></summary>

常规抖音 MP4 视频均为 AAC 音轨，程序内置的纯 Rust 解封装器可直接毫秒级无损抽取，**无需安装 ffmpeg**。仅当遇到极少数非 AAC 编码的特殊视频时，才会尝试回退调用本机 `PATH` 或程序同目录下的 `ffmpeg.exe`。
</details>

<details>
<summary><strong>快捷键支持</strong></summary>

- `Ctrl + A`：全选链接输入框内容
- `Ctrl + Enter`：直接开始 / 取消下载
</details>
