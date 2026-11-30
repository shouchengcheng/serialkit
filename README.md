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
- [x] 同时打开多个串口，每个串口独立配置波特率、数据位、校验、停止位、流控
- [x] 收发终端：文本 / HEX 显示、左对齐、清屏、自动滚动
- [x] 发送支持转义：`\r` `\n` `\t` `\\` `\"` `\'` `\xHH`（如 `AT\r\n`、`\x55\xAA`）
- [x] 每个串口独立日志：接收行带时间戳、追加写入；路径可直接编辑，目录不存在时开始记录会自动创建
- [x] 多会话标签页、会话配置保存（TOML）
- [x] 右侧常驻快捷按钮栏，按钮绑定预设命令和目标串口
- [x] Xmodem-1K 固件上传（PC → 设备），传输期间仍可用快捷按钮下发命令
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
