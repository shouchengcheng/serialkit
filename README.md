# serialkit

轻量、跨平台的串口助手，目标是替代 SecureCRT 的串口调试功能。

## 技术栈

| 层 | 选型 | 理由 |
|---|---|---|
| 语言 | Rust | 原生二进制、无 GC、内存占用低、单文件分发 |
| 串口 | `serialport` crate | Windows / Linux / macOS 统一 API |
| GUI | `egui` / `eframe` | 即时模式、纯 Rust、无 WebView |
| 终端渲染 | 内置 ANSI SGR 前景色解析 | 文本模式显示颜色，忽略其他 CSI 指令 |

不选 Electron/Tauri：前者内存数百 MB，后者依赖系统 WebView，均不符合“不占内存”目标。

## 功能路线图

- [x] 项目初始化、串口枚举
- [x] 同时打开多个串口，每个串口独立配置波特率、数据位、校验、停止位、流控
- [x] 收发终端：文本 / HEX 显示、左对齐、清屏、自动滚动
- [x] 发送支持转义：`\r` `\n` `\t` `\\` `\"` `\'` `\xHH`（如 `AT\r\n`、`\x55\xAA`）
- [x] 每个串口独立日志：接收行带时间戳、追加写入；路径可直接编辑，目录不存在时开始记录会自动创建
- [x] 多会话标签页、会话配置保存（TOML）
- [x] 右侧常驻快捷按钮栏，按钮绑定预设命令和目标串口
- [x] Xmodem-1K 固件上传（PC → 设备），传输期间仍可用快捷按钮下发命令
- [x] 终端时间戳、ANSI 颜色
- [x] 日志按大小滚动
- [x] 脚本发送、定时发送
- [x] 断线自动重连
- [x] 接收区搜索栏：下拉切换普通匹配 / 正则

## 使用说明

- **自动重连**默认开启，可在打开串口前按会话关闭。断线时标签显示 `⟳`，约每秒重试原串口；点「关闭串口」停止重试。重连沿用日志；中断的 Xmodem 和脚本不会自动重跑。
- **显示时间戳**为接收区文本或 HEX 每行加上 `[HH:MM:SS.mmm]`。文本模式显示 ANSI 普通和高亮前景色，日志不写入这些控制序列。
- **定时发送**使用发送框内容及当前发送格式，间隔最短 10 ms。**脚本发送**窗口可编辑、运行和停止脚本：每行一条文本负载，支持转义（例如 `AT\r\n`）、`delay 500` 和 `#` 注释。脚本随会话保存；Xmodem 期间两类发送均暂停。
- **滚动 MB** 设置单份日志的大小阈值（`0` 为不滚动）。超过阈值后写入新日志，并保留最近 5 份归档（例如 `serialkit.1.log` 到 `serialkit.5.log`）。
- **搜索栏**位于接收区上方，下拉选择「匹配」或「正则」，只搜索当前显示缓冲中的内容；正则写错会在搜索栏里提示。

## 文档与开发规则

设计见 [docs/DESIGN.md](docs/DESIGN.md)，各功能的实施计划保存在 [docs/plans/](docs/plans/)。新增功能时必须同步更新设计文档和本 README，并先在 `docs/plans/` 写 plan，详见 [AGENTS.md](AGENTS.md)。

## 构建

```powershell
cargo build --release
./target/release/serialkit
```

Linux 需要 `libudev-dev`（`sudo apt install libudev-dev pkg-config`），并把用户加入 `dialout` 组。

## 许可证

MIT，见 [LICENSE](LICENSE)。
