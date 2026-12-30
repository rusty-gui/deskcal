# DeskCal — 桌面日历待办

透明月历贴在 Windows 桌面上（像日历清单 CalendarTask 那样），待办直接显示在日期格里；
关键是**能和 AI 助手联动**：你在聊天里定待办，助手写入同步源，电脑自动同步显示。

参考开源项目的方法（KinetikCalendar 的桌面层放置、Rainmeter Todo 的本地 JSON + 同步），
代码为原创实现，MIT。

## 功能
- 透明无边框月历，置底贴桌面 / 置顶 / 普通窗口可选（`layer`），今日高亮
- 待办条目显示在日期格，点击待办勾选完成，双击日期输入新待办
- 未完成自动顺延到今天；提醒弹窗（`remind` 分钟前）
- 滚轮换月、拖动移动、右键切换深/浅皮肤、托盘图标、开机自启可选
- 苹果风动效 token（spring `cubic-bezier(.34,1.56,.64,1)`、120/250/450ms 分级），
  `motion: full|reduced|off`，入场淡入
- 同步：本地文件 / GitHub Gist / WebDAV，冲突按 `updated_at` 合并，详见 [docs/sync.md](docs/sync.md)
- 农历/节假日：配置开关占位（`lunar`），待技术细节确认后实现

## 使用
下载 Release 便携包解压运行 `deskcal.exe`。首次运行在同目录生成 `deskcal.json` 和 `tasks.json`。
按 docs/sync.md 填 Gist 配置即可开启联动同步。Token 只存本地配置，不要提交到任何仓库。

CLI（任意平台）：`deskcal add "标题" 2026-12-30 15:00` / `list [日期]` / `done <id>` / `sync`

## 构建
Rust 单 exe，逻辑层跨平台测试，Windows 原生窗口（windows-sys），同步用系统 curl。
`cargo test` / `cargo build --release`

## 状态 v0.1.0
逻辑+同步已实测（Gist 拉取合并）；Windows 窗口交叉编译通过，真机手感待实测：
透明度、置底行为、双击输入、提醒弹窗。
