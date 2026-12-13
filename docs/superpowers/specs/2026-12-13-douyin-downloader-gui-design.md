# 抖音下载器桌面版 — 设计文档

日期：2026-12-13
状态：已获用户确认（桌面窗口程序 / 默认存 D:\下载 可换 / 方案一：引擎不动外壳新做 / 专属图标）

## 目标

把已实战验证的命令行下载器 `dydown.py` 升级为方便日常使用的桌面窗口程序：

- 双击桌面图标打开，粘贴链接，点一个按钮完成下载
- 下载默认保存到 `D:\下载`，可随时更改并记住
- 必须通过 `D:\X_WorkSpace\skill&plugin` 的 guard 检测（`python guard/ci_gate.py <项目>` 退出码 0），并以 `--install-hooks` 安装守护；skill&plugin 仓库自身的 check.ps1 也保持退出码 0

## 非目标（YAGNI）

- 不打包独立 exe（Windows 本机使用，venv + 启动器即可）
- 不做浏览器网页界面、不做开机自启、不做托盘常驻
- 不改下载核心算法（分片、续传、签名会话）

## 架构（方案一）

```
dydown.py        引擎：链接解析 / 签名会话 / 合集枚举 / 分片下载
                 小改：所有 print 汇报点改为可选 report 回调，默认仍打印（CLI 行为不变）
dydown_app.py    外壳：tkinter 窗口 + 后台工作线程 + 任务队列
tests/           真实逻辑测试（本地 HTTP 假服务器 / 数据夹具，不做糊弄式 mock）
```

- 引擎在单一工作线程里运行（Playwright sync API 只在该线程使用）
- tkinter 只由主线程刷新；工作线程通过 `queue.Queue` 汇报，主线程 `after` 轮询
- 回调协议：`report(event, **fields)`，事件：`task_status / progress / log / batch_done`

## 界面

- 大输入框：打开时若剪贴板内容含 douyin 链接则自动填入；支持整段分享文案、多条链接
- 主按钮"开始下载"（运行中变为"取消下载"）；勾选框"整个合集"默认不勾
- 保存位置行：当前目录 + "更改…"；配置持久化到 `config.json`
- 任务列表：每条显示 排队中 / 解析中 / 下载中 N% / 已完成 N MB / 失败（原因+下一步建议）
- 底部："打开文件夹"按钮、批次总览（如 正在下载 2/5）
- 关闭窗口时若有任务在跑，先弹确认
- 设置抽屉（低频项收纳）：☐ 显示浏览器窗口（风控兜底，默认关）
- 首次运行生成 `icon.ico`（Tk PhotoImage 绘制 → PNG → ICO 容器），窗口与桌面快捷方式共用

## 引擎最小改造点

1. `iter_mix` / `main` 内的 print 改为经 report 回调（默认实现仍 print）
2. `Downloader.fetch` / `_slice` 增加可选 `on_bytes(done, total)` 与协作式取消标志（分片循环间检查，秒级生效；.part 清理逻辑已有）
3. 其余逻辑不动

## 配置

`config.json`（程序目录）：保存目录、整个合集开关、显示浏览器开关。损坏时按默认值重建。

## 错误处理（对用户的话术）

- 每条任务独立成败；失败行显示"原因 + 下一步"（如"链接失效或已删除，换一条试试"）
- 识别不到 ID：标记跳过并说明，不中断整批
- 风控拦截（拿不到 JSON）：提示勾选"显示浏览器窗口"重试

## 测试计划（真实逻辑，禁止糊弄式 mock）

- `test_parsing.py`：URL 提取/清洗（中文标点断句）、短链 302 解析（本地 http.server 重定向）、裸 ID 提取
- `test_naming.py`：`safe_name` 非法字符、截断、去重后缀
- `test_video_pick.py`：`pick_video_url` 按 bit_rate 择优、无视频返回 None
- `test_download.py`：本地 Range 服务器实测 fetch：整文件正确性、已存在跳过、分片失败报错
- `test_app_logic.py`：GUI 纯逻辑单元（剪贴板识别、ConfigStore 读写、任务状态流转）
- 引擎回调改造后，CLI 冒烟：`python dydown.py --help` 正常退出

## 守护与验收（硬性门槛）

1. `pip install pytest`（venv），guard 自动发现并运行 tests/
2. `.guardignore`：`.pw-browsers`、`.pw-profile`、`downloads`、`docs`
3. `.gitignore`：`.venv`、`.pw-browsers`、`.pw-profile`、`downloads`、`config.json`、`icon.ico`、`__pycache__` 等
4. `git init` + `python guard/ci_gate.py --install-hooks <项目>`（pre-commit 钩子 + check.ps1 + AGENTS.md 模板）
5. 验收：新项目 `ci_gate.py .` 退出码 0；`D:\X_WorkSpace\skill&plugin\check.ps1` 退出码 0
6. 桌面快捷方式：PowerShell WScript.Shell 指向启动器 `抖音下载器.vbs`（pythonw 无黑窗启动）

## 残留风险

- 风控行为随抖音策略变化，只能在真实使用中暴露；兜底开关是既定出路
- GUI 视觉与手感需真机人工确认（窗口缩放、DPI、高分屏字体）
