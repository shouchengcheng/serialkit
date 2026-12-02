# 2026-12-02 Xmodem 上传期间快捷按钮直接下发

## 需求
点击「Xmodem 上传…」弹窗后（含传输进行中），点击快捷按钮也要能把命令下发到串口。

## 改动
- `src/ui/app.rs` `quick_send`：会话处于 `Transferring` 时直接 `route(Command::Send)`，由 worker 在 Xmodem 块间插入发送；状态栏提示已插入。
- `src/ui/quickbar.rs`：删除“传输中发送确认”弹窗及 `Action::Confirm`，避免被上传弹窗遮挡/多一步确认导致命令发不出去。
- `docs/DESIGN.md`、`README.md` 同步说明。

## 验证
- `cargo clippy --all-targets -- -D warnings`、`cargo test`、`cargo build --release`。
- 真机：传输中点快捷按钮，日志出现 `TX(传输中)` 记录。
