# serialkit

轻量、跨平台的串口助手，目标是替代 SecureCRT 的串口调试功能。

## 技术栈

| 层 | 选型 | 理由 |
|---|---|---|
| 语言 | Rust | 原生二进制、无 GC、内存占用低、单文件分发 |
| 串口 | `serialport` crate | Windows / Linux / macOS 统一 API |
| GUI（计划） | `egui` / `eframe` | 即时模式、纯 Rust、无 WebView，空闲内存约 20–40 MB |
| 终端渲染（计划） | `vte` 解析 ANSI | 兼容彩色日志、光标控制 |

不选 Electron/Tauri：前者内存数百 MB，后者依赖系统 WebView，均不符合“不占内存”目标。

## 功能路线图

- [x] 项目初始化、串口枚举
- [ ] 串口打开/参数配置（波特率、数据位、校验、停止位、流控）
- [ ] 收发终端：ASCII / HEX 显示、时间戳、ANSI 颜色
- [ ] 日志落盘（按会话/按大小滚动）
- [ ] 多会话标签页、会话配置保存（TOML）
- [ ] 快捷发送按钮 / 脚本发送、定时发送
- [ ] 断线自动重连
- [ ] XMODEM/YMODEM 文件传输

## 构建

```powershell
cargo build --release
./target/release/serialkit
```

Linux 需要 `libudev-dev`（`sudo apt install libudev-dev pkg-config`），并把用户加入 `dialout` 组。

## 许可证

MIT，见 [LICENSE](LICENSE)。
