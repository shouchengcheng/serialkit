# UI 界面布局审查与优化

- 日期：2026-12-01
- 对应需求：DESIGN.md R9

## 目标
修复接收区固定扣除高度导致的发送栏裁切/留白问题，收敛顶部多行工具栏以增大终端可视面积，完善快捷栏折叠、状态栏摘要以及各弹窗表单对齐。

## 方案（改动模块 / 接口 / 依赖）
- `src/main.rs`：默认窗口尺寸调整为 `1120×700`，补充最小尺寸 `720×480`。
- `src/ui/app.rs`：
  - 标签栏区分会话标签与操作按钮，状态点着色，右侧增加快捷栏显隐切换按钮。
  - 快捷栏限制最大宽度 `360px`。
  - 底部状态栏左侧增加通知清除按钮，右侧展示当前会话摘要（串口、参数、连接状态、缓冲行数）。
- `src/ui/session_tab.rs`：
  - 使用 `TopBottomPanel::top/bottom(...).show_inside` + `CentralPanel::default().show_inside` 取代 `available_height() - 62.0` 硬编码高度，彻底消除发送栏换行裁切或底部死区。
  - 重排顶部工具栏：第一行保留高频连接控制（串口、波特率、醒目打开/关闭主按钮、Xmodem、参数与日志折叠开关）；第二行为可折叠的「参数与日志」分组面板；合并显示选项与搜索栏为同一可换行工具栏。
  - 接收区使用深色/高对比底色容器，空缓冲或无匹配时显示弱提示文案，保留跨行选中右键自动复制。
  - 发送区拆分为自适应宽度的输入主行与下方选项行（格式、CRLF、定时发送、脚本发送）。
- `src/ui/quickbar.rs`、`src/ui/script.rs`、`src/ui/transfer.rs`：
  - 紧凑化快捷栏头部并增加空态提示；所有弹窗设为不可折叠并统一默认宽度、满宽输入框、完整字段标签与未打开串口提示。
- 不新增依赖。

## 风险与取舍
- 默认展开「参数与日志」面板，保持老用户开箱可见，同时支持一键折叠释放终端高度。
- 纯 UI 层布局重构，不改变任何串口参数默认值、协议逻辑或配置文件格式。

## 验证方式
`cargo fmt --check`、`cargo test`、`cargo clippy`、`cargo build --release`；审查各面板嵌套与窗口缩放行为。

## 实施结果
- 改动文件：`src/main.rs`、`src/ui/app.rs`、`src/ui/session_tab.rs`、`src/ui/quickbar.rs`、`src/ui/script.rs`、`src/ui/transfer.rs`、`docs/DESIGN.md`、`README.md`、`docs/plans/README.md`、本文件
- 验证命令与结果：`cargo fmt --check` 通过；`cargo test` 22/22 通过；`cargo clippy -- -D warnings -A deprecated` 通过；`cargo build` 通过（注：Rust 1.100.0 对既有 `src/session/worker.rs:66` 的 `AtomicUsize::fetch_update` 有 deprecated 提示，本次未改动 core 线程逻辑）
- 遗留问题：GUI 视觉效果与窄屏缩放需在桌面环境人工核对
