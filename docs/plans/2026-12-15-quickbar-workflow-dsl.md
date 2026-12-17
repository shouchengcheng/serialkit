# 快捷按钮工作流 DSL

- 日期：2026-12-15
- 对应需求：DESIGN.md R11

## 目标

将快捷栏从「单次发送」扩展为可编排的串口自动化：支持周期发送、正则等待应答、启动 Xmodem。首个场景「校准进入 → UpdateFW → Xmodem」以默认快捷按钮交付，且可编辑/删除。

## 方案（改动模块 / 接口 / 依赖）

- 入口：快捷按钮 `Once | Workflow`
- 引擎：session worker 内步骤机；DSL 解析在 `session/workflow.rs`
- 固件路径：含 `xmodem` 时点击后弹文件选择框
- `expect`：可选 `timeout`；省略则无限等到手动停止；`interval` 重发上一条 `send`
- `xmodem`：不单独等 `'C'`，直接走现有 `StartTransfer`
- 默认按钮：仅当 `quick_buttons` 为空时种子化「校准升级」
- 本期不升级会话脚本 UI；解析器抽共用模块

### DSL v1

```text
send "AT#ATECAL -S\r\n"
expect /Enter into Calibration Mode[\s\S]*?PRODUCT\s+\d+[\s\S]*?VERSION\s+\d+/ interval=300
send "AT#UpdateFW\r\n"
xmodem block=1024
send "AT#Reboot\r\n"
```

### 主要改动文件

- `src/session/workflow.rs`（新建）
- `src/session/script.rs`、`mod.rs`、`worker.rs`、`manager.rs`
- `src/config/mod.rs`
- `src/ui/quickbar.rs`、`src/ui/app.rs`
- `docs/DESIGN.md`、`README.md`

## 风险与取舍

- `expect` 滑动窗口有上限，超长噪声可能挤掉匹配前缀；默认 64 KiB
- 传输期间 RX 仍归协议独占；工作流在 `xmodem` 步骤挂起至传输结束
- 旧配置无 `mode`/`workflow` 字段时默认为 `Once`，行为不变

## 验证方式

- 单元测试：DSL 解析、种子化、MockTransport 下 expect/interval/timeout
- `cargo test` / `clippy -D warnings` / `fmt`
- 手工：虚拟串口跑默认「校准升级」按钮

## 实施结果（完成后补）

- 改动文件：
  - `src/session/workflow.rs`（新建）、`script.rs`（未改语义）、`mod.rs`、`worker.rs`、`manager.rs`
  - `src/config/mod.rs`（`QuickMode` / `workflow` 字段、`load` 返回 first_run）
  - `src/ui/quickbar.rs`、`src/ui/app.rs`、`src/ui/session_tab.rs`
  - `docs/DESIGN.md`（R11）、`README.md`、`docs/plans/README.md`
- 验证命令与结果：
  - `cargo test`：37 passed
  - `cargo clippy -- -D warnings`：通过
  - `cargo fmt`：已执行
- 遗留问题：
  - 会话脚本对话框仍为 Send/Delay，未升级到完整 DSL
  - 手工虚拟串口跑「校准升级」端到端未在本机执行
