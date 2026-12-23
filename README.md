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

- [x] 项目初始化、串口枚举（点开 COM 下拉框自动刷新可用串口）
- [x] 同时打开多个串口，每个串口独立配置波特率、数据位、校验、停止位、流控
- [x] 收发终端：文本 / HEX 显示、左对齐、清屏、自动滚动、选中右键自动复制
- [x] 发送支持转义：`\r` `\n` `\t` `\0` `\\` `\"` `\'` `\xHH`（如 `AT\r\n`、`\x55\xAA`）
- [x] 每个串口独立日志：只指定文件夹，按串口名与日期自动命名（`串口-YYYYMMDD.log`），支持开关随时启停；接收行带时间戳，同名追加，跨日换文件
- [x] 多会话标签页、会话配置保存（TOML）
- [x] 右侧常驻快捷按钮栏，按钮绑定预设命令和目标串口；支持工作流 DSL（周期发送、正则等待、Xmodem）
- [x] 首次运行无配置时预置「校准升级」工作流按钮（可编辑/删除）
- [x] Xmodem 固件上传（PC → 设备，可选 128 / 1024 字节块，不自动回退，弹窗展示步骤日志），上传弹窗打开及传输期间点快捷按钮直接下发命令（块间插入，无需确认）
- [x] 终端时间戳、ANSI 颜色
- [x] 脚本发送、定时发送
- [x] 断线自动重连（任意运行时 I/O 异常均触发重试并记录原因）
- [x] 接收区搜索栏：下拉切换普通匹配 / 正则
- [x] 浅色 / 深色外观即时切换、可折叠参数栏与快捷栏显隐
- [x] 独立精简串口升级小工具 `serialkit-upgrade`
- [x] Windows 7（SP1）单文件兼容构建（静态 CRT + YY-Thunks，免装 VC 运行库）

## 使用说明

- **串口选择**：点开 COM 下拉框会自动枚举并刷新当前可用串口，热插拔设备无需手动刷新。
- **自动重连**：默认开启，可在打开串口前按会话关闭。遇到拔线或 USB 转串口运行时 I/O 异常时，日志会记录断开原因，标签显示 `⟳` 并约每秒重试原串口；点「关闭串口」停止重试。重连后沿用日志；中断的 Xmodem、脚本与工作流不会自动重跑。
- **显示时间戳**：为接收区文本或 HEX 每行加上 `[HH:MM:SS.mmm]`。文本模式显示 ANSI 普通和高亮前景色，日志不写入这些控制序列。
- **定时发送与脚本发送**：定时发送使用发送框内容及当前发送格式，间隔最短 10 ms。**脚本发送**窗口可编辑、运行和停止脚本：每行一条文本负载，支持转义（例如 `AT\r\n`）、`delay 500` 和 `#` 注释。脚本随会话保存；Xmodem 期间两类发送均暂停。
- **Xmodem 固件上传**：点击「Xmodem 上传…」选择固件并设置块大小（`128 字节` SOH / `1024 字节` STX，默认 1024，全程不自动回退）。点击开始后持续等待设备发 `'C'` 握手，握手及发包/EOT 重试均不设次数上限，单包连续 3 次 NAK 自动尝试回退重发上一包；弹窗实时显示每一步传输日志（最多保留 200 条），底部状态栏同步显示百分比与已传/总字节。弹窗打开及传输期间点击快捷按钮会在块间（收到 ACK 后）直接插入下发，无需确认。
- **日志文件夹**：展开「参数与日志」，点击「选择日志文件夹…」或直接输入目录路径即可自动保存日志，路径旁提供「开始记录 / 暂停记录」开关按钮可随时启停（清空路径即停止记录）。不存在的目录会自动创建，无需填写文件名。文件按天自动命名为 `串口-YYYYMMDD.log`（例如 `COM3-20261204.log`），采用本地日期；串口路径只取末段（例如 `/dev/ttyUSB0` → `ttyUSB0`），文件名非法字符和空白替换为 `_`。同一天多次打开或启停都会追加到当天文件；跨日后的首条记录自动写入新日期文件，不再按大小滚动。旧配置若指向具体日志文件，请重新选择文件夹。
- **日志格式**：每行 `[YYYY-MM-DD HH:MM:SS.mmm] 接收内容`（自动剥离 `\r` 并跳过空行，不会出现仅有时间戳的空行或内容单独换行）；事件写成 `[YYYY-MM-DD HH:MM:SS.mmm] EVENT: 消息`，不记录发送（TX）。
- **快捷工作流**：编辑按钮时可选「单次发送」或「工作流」。工作流为文本 DSL，每行一条：`send "AT\r\n"`、`delay 500`、`expect /正则/ interval=1000 timeout=60000`、`xmodem block=1024`，`#` 开头为注释。`expect` 在接收数据上做正则匹配；写了 `interval`（毫秒）会按间隔重发上一条 `send`；`timeout` 可选，省略则一直等到点停止。含 `xmodem` 时点击按钮先选固件文件，再启动传输（由协议等待设备 `'C'`）；传输过程中底部状态栏会显示百分比与已传/总字节。左键运行、运行中可停止；右键编辑或删除。首次无配置文件时自动加入「校准升级」示例按钮（可编辑/删除；清空并保存后不会再自动加回）。默认示例如下：

```text
# 校准进入 + 固件升级
send "AT#ATECAL -S\r\n"
expect /Enter into Calibration Mode[\s\S]*?PRODUCT\s+\d+[\s\S]*?VERSION\s+\d+/ interval=300
send "AT#UpdateFW\r\n"
xmodem block=1024
send "AT#Reboot\r\n"
```

  含义：每 300 ms 重发校准探测直到正则匹配（版本号可变）；再发升级命令并启动 Xmodem（协议内部等待设备 `'C'`）；传输完成后发送重启。
- **搜索栏**：位于接收区上方，下拉选择「匹配」或「正则」，只搜索当前显示缓冲中的内容；正则写错会在搜索栏里提示。
- **选中右键复制**：在接收区用鼠标拖选文本（可跨多行），在接收区内点右键即复制到剪贴板，状态栏提示“已复制选中内容”；`Ctrl+C` 同样可用。拖选期间显示会暂停刷新（数据照常接收和写日志）；松开后仍可滚动查看其它页，右键复制或按 Esc 后恢复自动滚动。
- **界面布局与外观**：默认启动为浅色外观，顶部标签栏右侧支持浅色 / 深色外观即时切换与快捷栏显隐；连接栏默认收起「参数与日志」卡片（显示如 `8N1` 摘要）以留出更大终端区域；`文本 / HEX`、`匹配 / 正则` 与发送格式均采用分段控件一键切换；底部状态栏按语义着色并实时显示串口参数、连接状态与缓冲行数。
- **配置文件位置**：主程序会话与快捷按钮保存在 `%APPDATA%/serialkit/config.toml`（Windows）、`~/Library/Application Support/serialkit/config.toml`（macOS）或 `~/.config/serialkit/config.toml`（Linux）。

## 文档与开发规则

设计见 [docs/DESIGN.md](docs/DESIGN.md)，各功能的实施计划保存在 [docs/plans/](docs/plans/)。新增功能时必须同步更新设计文档和本 README，并先在 `docs/plans/` 写 plan，详见 [AGENTS.md](AGENTS.md)。

## 串口升级小工具

同仓库另有精简工具 **serialkit-upgrade**，只做快速自动升级：

- 选择 COM、配置波特率、打开串口（点开 COM 下拉时会自动刷新可用串口列表）
- 一个「校准升级」按钮（内置默认工作流：探测校准 → UpdateFW → Xmodem → Reboot）
- 每次升级弹出固件文件选择；底部状态行显示步骤与传输进度
- 无接收区 / 无快捷栏编辑

```powershell
cargo build --release --bin serialkit-upgrade
./target/release/serialkit-upgrade
```

配置保存在 `%APPDATA%/serialkit/upgrade.toml`（或对应平台配置目录），仅记住上次端口与波特率。

## 下载与构建

### 预编译版本（GitHub Releases）

在 [Releases](https://github.com/shouchengcheng/serialkit/releases) 页面可直接下载各平台预编译包（每个压缩包均包含 `serialkit` 与 `serialkit-upgrade` 以及 `SHA256SUMS.txt` 校验）：

- `windows-x86_64.zip` / `windows-i686.zip`：支持 Windows 7 SP1 及以上（静态 CRT + YY-Thunks，免装 VC 运行库）
- `linux-x86_64.tar.gz`：Linux x64
- `macos-aarch64.tar.gz` / `macos-x86_64.tar.gz`：macOS Apple Silicon / Intel

推送 `v*` 标签（如 `git tag v0.1.0 && git push origin v0.1.0`）或在 Actions 页面手动触发 `Release` 工作流即可自动构建并发布上述全部平台产物。

### 从源码构建

```powershell
cargo build --release              # 同时构建 serialkit 与 serialkit-upgrade
./target/release/serialkit
```

- **Windows 7 兼容**：Windows MSVC 构建默认启用静态 CRT（`.cargo/config.toml`）并由 `build.rs` 自动下载并链接 `YY-Thunks`（`YY_Thunks_for_Win7.obj`），编译出的单文件 `.exe` 可直接拷贝到未安装 VC 运行库的 Windows 7 SP1 运行，不再报 `VCRUNTIME140.dll`、`api-ms-win-crt-*.dll`、`api-ms-win-core-synch-l1-2-0.dll`、`bcryptprimitives.dll` 等 DLL 缺失错误。
  - 离线或 GitHub 访问受限时，可手动下载 `YY-Thunks-Objs.zip` 解压后设置环境变量 `YY_THUNKS=<目录或 .obj 路径>`，或通过 `YY_THUNKS_URL=<镜像地址>` 指定下载地址；若仅面向 Win10+ 且希望跳过，可设置 `SERIALKIT_SKIP_WIN7_THUNKS=1`。
  - 界面使用 OpenGL 渲染，Win7 需显卡驱动支持 OpenGL 2.0+（老旧显卡或远程桌面环境可在 `.exe` 同目录放置 Mesa3D 软件版 `opengl32.dll`）。
- **Linux**：需要 `libudev-dev`、`pkg-config` 与 `libgtk-3-dev`（文件对话框后端，例如 `sudo apt install libudev-dev pkg-config libgtk-3-dev`），并把用户加入 `dialout` 组。

## 许可证

MIT，见 [LICENSE](LICENSE)。
