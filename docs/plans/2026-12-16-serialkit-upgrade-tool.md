# 串口升级小工具 serialkit-upgrade

- 日期：2026-12-16
- 对应需求：DESIGN.md R12

## 目标

在同仓库新增独立二进制 `serialkit-upgrade`：仅选择 COM、配置波特率、打开串口、一键运行默认校准升级工作流；无接收区，专供快速自动串口升级。

## 方案（改动模块 / 接口 / 依赖）

- `src/bin/serialkit_upgrade/`：精简 egui 界面，复用 lib 的 `SessionManager` + `workflow`
- 配置：`%APPDATA%/serialkit/upgrade.toml`（端口、波特率）
- 固件：每次点击弹 `rfd` 选择
- 工作流：`DEFAULT_CALIBRATION_UPGRADE_DSL`（interval=300，末尾 Reboot）
- 无新依赖

## 风险与取舍

- UI 不复用主程序 `ui/`（未进 lib），样式保持极简
- 已有主程序配置中的快捷按钮不受影响

## 验证方式

- `cargo build --release --bin serialkit-upgrade`
- `cargo test` / `clippy -D warnings`

## 实施结果（完成后补）

- 改动文件：
  - `Cargo.toml`（`[[bin]] serialkit-upgrade`）
  - `src/bin/serialkit_upgrade/main.rs`、`app.rs`
  - `docs/DESIGN.md`（R12）、`README.md`、`docs/plans/README.md`
- 验证命令与结果：
  - `cargo build --bin serialkit-upgrade`：通过
  - `cargo clippy --bin serialkit-upgrade -- -D warnings`：通过
  - `cargo test --lib`：37 passed
- 遗留问题：无；手工串口升级需实机验证
