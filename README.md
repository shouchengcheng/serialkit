# serialkit

轻量、跨平台的串口助手，目标是替代 SecureCRT 的串口调试功能。

## 技术栈

| 层 | 选型 | 理由 |
|---|---|---|
| 语言 | Rust | 原生二进制、无 GC、内存占用低、单文件分发 |
| 串口 | `serialport` crate | Windows / Linux / macOS 统一 API |
| GUI | `egui` / `eframe` | 即时模式、纯 Rust、无 WebView |
| 终端渲染（计划） | `vte` 解析 ANSI | 兼容彩色日志、光标控制 |

不选 Electron/Tauri：前者内存数百 MB，后者依赖系统 WebView，均不符合“不占内存”目标。

## 功能路线图

- [x] 项目初始化、串口枚举
- [x] 串口打开/参数配置（波特率、数据位、校验、停止位、流控）
- [x] 收发终端：文本 / HEX 显示、清屏、自动滚动
- [x] 按会话追加日志，按行或空闲间隔添加时间戳
- [x] 多会话标签页、会话配置保存（TOML）
- [x] 快捷发送按钮，可绑定目标串口
- [x] Xmodem-1K 文件上传（PC → 设备）
- [ ] 终端时间戳、ANSI 颜色
- [ ] 日志按大小滚动
- [ ] 脚本发送、定时发送
- [ ] 断线自动重连
- [ ] YMODEM 文件传输

## 构建

```powershell
cargo build --release
./target/release/serialkit
```

Linux 需要 `libudev-dev`（`sudo apt install libudev-dev pkg-config`），并把用户加入 `dialout` 组。

## 许可证

MIT，见 [LICENSE](LICENSE)。
