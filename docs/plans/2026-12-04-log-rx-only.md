# 2026-12-04 日志只记接收内容、去掉 RX: 标签

## 需求
日志不记录 TX，只保留时间戳和接收内容；行内不再出现 `RX:`。

## 改动
- `src/log/mod.rs`：`feed` 忽略非 RX 方向；RX 行前缀改为 `[时间] `；EVENT 行保持 `EVENT:`。
- `src/ui/session_tab.rs`：移除「记录 TX」勾选框。
- `README.md`、`docs/DESIGN.md` 同步日志格式说明。

## 验证
`cargo clippy --all-targets -- -D warnings`、`cargo test`、`cargo build --release`。
