# 日志文件夹与自动命名

- 日期：2026-12-04
- 对应需求：DESIGN.md R10（日志）

## 目标

每个会话只指定日志文件夹，不再手填文件名或设置文件大小阈值。

## 方案（改动模块 / 接口 / 依赖）

- `config` 保留 `path` 字段名、改为目录含义，读取旧 TOML 时忽略 `max_size_mb`。
- 会话 worker 将串口名传给 `LogSink::open`。日志目录按需创建；文件以清理后的串口名及本地时间命名，同名文件追加写入。
- 跨本地日期时先结束旧行并刷新旧文件，再为新日期的首条记录打开新文件；保留 RX、事件行、空闲切行、ANSI 清理及定时刷新。不新增依赖。
- 会话页使用文件夹选择器，移除大小滚动设置；同步使用说明与设计文档。

## 风险与取舍

旧配置中的 `path` 不会自动转换，原先指向文件的用户需要重新选择文件夹。移除大小滚动后，文件不会自动归档或清理。

## 验证方式

以固定本地时间测试文件名、同名追加和跨日，保留日志格式、空闲分行、ANSI 过滤和重连测试；执行 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 和 `cargo test`。

## 实施结果

- `src/config/mod.rs`：改用目录语义，覆盖旧 TOML 与新配置往返测试。
- `src/log/mod.rs`：自动命名、同名追加、跨日换文件，并覆盖 RX/事件、空闲切行、ANSI 清理及刷新行为。
- `src/session/manager.rs`、`src/session/worker.rs`：传递会话串口名，适配模拟串口重连测试。
- `src/ui/session_tab.rs`：改为选择文件夹，移除大小滚动设置。
- `README.md`、`docs/DESIGN.md`、`docs/plans/README.md`：同步使用说明、设计和计划索引。设计中已有 R10（Apple Design），本次按任务要求以「R10（日志）」区分。
- 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 通过（29 个测试，0 失败）。
- 遗留：旧配置若指向日志文件，需重新选择目录；未进行 GUI 和真实串口手工验证。
