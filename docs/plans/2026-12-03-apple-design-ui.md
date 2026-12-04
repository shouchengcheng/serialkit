# 基于 Apple Design 规范重构 UI 界面

- 日期：2026-12-03
- 对应需求：DESIGN.md R10

## 目标
参照 Apple Design（层次材质、克制字阶、分组映射、分段控件、浅色/深色自适应、语义反馈）重新设计 `serialkit` 的 `egui` 桌面界面，在保持纯 Rust、零新增依赖与空闲零 CPU 占用的前提下，显著提升视觉精致度与操作效率。

## 方案（改动模块 / 接口 / 依赖）
- 新增 `src/ui/theme.rs`：
  - 定义 `ThemeMode`（`Dark` / `Light`）与 `Palette`（分层底色：窗口栏、侧边栏、终端画布、交互卡片；Apple 系统语义色：蓝/绿/红/琥珀；主/次/弱文本对比度）。
  - 统一配置 `egui::Style`（圆角、留白、字阶 `Heading/Body/Button/Monospace/Small`、140ms 顺滑交互过渡）。
  - 提供复用组件：`segmented`（分段控件，替代二选一下拉框）、`primary_button` / `danger_button` / `status_pill`。
- `src/ui/app.rs`：
  - 启动时应用 Apple 主题，顶部标签栏提供浅色/深色模式切换与右侧快捷栏显隐按钮。
  - 会话标签采用胶囊高亮样式 + 着色状态点；侧边栏使用独立分层材质；底部状态栏按语义着色并展示右侧等宽会话摘要。
- `src/ui/session_tab.rs`：
  - 顶部高频连接栏突出打开/关闭主按钮，以「参数与日志」摘要胶囊控制可折叠分组卡片。
  - `文本 | HEX`、`匹配 | 正则`、发送格式 `文本 | HEX` 改用分段控件，减少点击步数。
  - 接收区使用深/浅高对比圆角画布，保留左键选择冻结与右键自动复制逻辑，冻结提示升级为醒目着色提示条。
  - 发送区升级为圆角卡片式输入面板，输入框自适应满宽配系统蓝主发送按钮。
- `src/ui/quickbar.rs`、`src/ui/script.rs`、`src/ui/transfer.rs`：
  - 侧边栏采用 macOS Inspector 视觉层次；各弹窗统一圆角、留白、主/次/危险按钮层次与空态引导。
- 不新增依赖，不改动 core 层与配置文件格式。

## 风险与取舍
- `egui` 原生无操作系统级毛玻璃模糊（`backdrop-filter`），采用同源的分层明暗表面 + 细描边（hairline border）+ 圆角层次来表达材质纵深，兼顾跨平台一致性与极低内存/CPU 占用。
- 浅色/深色切换目前为会话内即时切换，不改变既有 TOML 配置结构。

## 验证方式
`cargo fmt --check`、`cargo test`、`cargo clippy -- -D warnings -A deprecated`、`cargo build`。

## 实施结果
- 改动文件：`src/ui/theme.rs`、`src/ui/mod.rs`、`src/ui/app.rs`、`src/ui/session_tab.rs`、`src/ui/quickbar.rs`、`src/ui/script.rs`、`src/ui/transfer.rs`、`docs/DESIGN.md`、`README.md`、`docs/plans/README.md`、本文件
- 验证命令与结果：`cargo fmt --check` 通过；`cargo clippy -- -D warnings -A deprecated` 通过；`cargo test` 22/22 通过；`cargo build` 通过
- 遗留问题：浅/深色切换视觉效果需在桌面端实际运行核对
