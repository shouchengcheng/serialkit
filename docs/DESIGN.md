# serialkit 设计文档 v0.1

## 1. 需求合理性评估

| # | 需求 | 结论 | 说明 / 需要补充的约定 |
|---|---|---|---|
| R1 | 多串口同时打开、参数各自独立 | 合理，必须做 | 每个串口一个“会话”，各自一个 I/O 线程，各自的配置，互不共享状态。同一个物理口不能被两个会话同时打开（操作系统会拒绝），UI 要把错误提示出来 |
| R2 | 每个串口独立日志、带时间戳、各自选文件夹、自动命名和追加写 | 合理 | 按换行（`\n`）或 50 ms 空闲切行。文件格式：`[2026-11-30 14:56:01.123] <接收内容>`，只记录接收数据（不记 TX，不加 `RX:` 标签），传输开始/结束等事件记为 `EVENT:` 行。跨本地日期时换文件，规则见 R10（日志） |
| R3 | Xmodem 固件上传 | 合理 | 方向：**PC 下发到设备**，PC 是发送方，设备（bootloader）是接收方。只实现发送方，不做 PC 接收。上传窗口可选择块大小（`128 字节` SOH / `1024 字节` STX，默认 1024），全程严格按所选块大小发送（不做自动回退，末块不足以 0x1A 填满，CRC16 校验）。流程：点击开始后持续等待设备发 `C` 握手，收到 `C` 后按包顺序发送，发完后发 EOT；等待 `C` 与传输期间的包/EOT 重试均不设次数上限，当前包连续收到 3 次 NAK 时自动尝试回退重发前一个序号的包，弹窗实时展示每一步详细流程日志，直到收到 ACK、用户取消、对端 CAN 或串口断开。传输期间这个会话的终端暂停显示，接收线程交给协议使用，其它串口不受影响，并显示进度 |
| R4 | 自定义快捷按钮绑定命令 | 合理 | 需要约定“对应串口”：按钮发送到**当前活动的会话**（默认），也可以在按钮里写死目标串口。命令支持文本（可选追加 `\r\n`）和 HEX 两种格式。按钮配置存 TOML，重启后还在 |
| R5 | 文本/HEX 切换、实时显示、清屏 | 合理，基础功能 | 显示缓冲有上限（默认 2 MB 环形），超出丢弃最旧的数据，日志文件不受影响 |

没有不合理或相互冲突的需求。唯一需要注意的是 R3 和 R1/R2 的交互：传输期间，这个会话的 RX 数据流归协议所有，日志只记录“开始传输/结束传输”的事件，不记录协议字节（否则会把握手字节当成日志）。

**R6（新增）传输期间允许用快捷按钮下发命令**：
- 发往**其它串口**的命令：不受影响，照常发送（每个会话有自己的线程）。
- 发往**正在传输的串口**的命令：Xmodem 是严格的“发一块→等 ACK”应答协议，任意时刻插入字节都会被 bootloader 当成坏包。所以命令不会立刻写出，而是先放进这个会话的待发队列，等**收到某块的 ACK 之后、发下一块之前**写出（这是协议里唯一的空档）。命令写出后照常发下一块；如果设备因此回 NAK，就按正常重传处理，不算失败。
- 风险：有的 bootloader 会把这些额外字节当成下一块的开头，导致多次 NAK 甚至 CAN。Xmodem 上传弹窗打开、传输进行中时，点击快捷按钮会直接把命令交给 worker，在块间插入下发，不再弹确认框；状态栏提示“已在传输块间插入快捷命令”，日志不记录这些 TX 数据。
- 传输期间设备对命令的回复会被协议读走，不会显示；如果要看回复，等传输结束再发。

**R7（新增）接收区搜索栏**：接收区上方一行搜索栏，下拉选择「匹配」（普通子串）或「正则」（`regex` crate，仅启用 `std,unicode-perl,unicode-case` 以控制体积）。只在显示缓冲（有上限的 RxBuffer）内搜索，不影响日志；正则语法错误时在搜索栏提示，不报错弹窗。实现位于 `ui/session_tab.rs`。

> 文档维护：后续每个新功能都在本节按 `R<n>` 追加

**R8（新增）选中右键自动复制**：接收区使用只读多行 `TextEdit`（自定义 `layouter` 保留 ANSI 颜色与时间戳）并持续追踪非空选区文本；在接收区左键按下时**冻结显示**（拖选过程中锁住当前可见页文本快照并暂停自动滚动；松开后保留已选文本、仍暂停自动滚动，但清除页内快照以便滚动换页；悬浮角标提示且不偏移滚动区布局），右键点击时直接将已记录的选区文本写入系统剪贴板并解冻，避免 `egui` 在右键按下时因 `any_pressed()` 将选区折叠为空导致复制整屏或错位；未选中时右键不改变剪贴板，单击无选区松开或按 Esc 自动解冻。

**R9（新增）UI 界面布局优化**：会话面板改用嵌套 `TopBottomPanel::top/bottom(...).show_inside` 与 `CentralPanel::default().show_inside` 自动分配高度，消除硬编码高度导致的发送栏裁切或底部留白；顶部收拢为连接主栏、可折叠「参数与日志」分组、合并后的显示/搜索工具栏；支持标签栏右侧切换快捷栏显隐，底部状态栏展示当前会话摘要与可清除通知，统一各弹窗表单宽度与空态提示。计划见 `docs/plans/2026-12-01-ui-layout-optimization.md`。

**R10（新增）Apple Design 风格 UI 重构**：引入 `ui/theme.rs` 实现浅色/深色自适应分层材质（默认启动为浅色主题；含窗口栏、侧边栏、圆角卡片、高对比终端画布）与系统语义色；标签栏支持浅/深色即时切换与胶囊高亮；`文本/HEX`、`匹配/正则`、发送格式改用分段控件；默认收起高级参数卡片以突出高频连接与终端主路径，选择冻结提示升级为着色胶囊条。计划见 `docs/plans/2026-12-03-apple-design-ui.md`。

**R10（日志）日志文件夹与自动命名**：用户只需输入或选择日志目录路径即可自动启用并保存日志，路径旁提供「开始记录 / 暂停记录」开关按钮随时启停（清空路径即停止记录），目录不存在时自动创建。文件按天命名为 `串口-YYYYMMDD.log`，日期取本地时间；串口名只取路径末段，非法字符和空白替换为 `_`，空名称用 `serial`。同一天多次打开或启停均追加写入同一文件；跨日先结束并刷新旧文件，再自动切换为新日期文件。不再按大小滚动或维护归档。`LogConfig.path` 保留 TOML 键名但改为目录；旧 `max_size_mb` 忽略，旧文件路径需手动改为目录。计划见 `docs/plans/2026-12-04-log-folder-naming.md`。

**R11（新增）快捷按钮工作流 DSL**：快捷按钮支持 `Once`（单次发送，兼容旧行为）与 `Workflow`（文本 DSL 编排）。DSL 语句：`send "..."`、`delay <ms>`、`expect /regex/ [interval=ms] [timeout=ms]`、`xmodem [block=128|1024]`、`#` 注释；`expect` 在 worker 的 RX 滑动窗口（上限 64 KiB）上匹配，写了 `interval` 则按间隔重发上一条 `send`，`timeout` 可选（省略则等到手动停止）。含 `xmodem` 的工作流在点击时弹文件选择框取得固件路径，再 `StartTransfer`；**不**在 DSL 里单独等待 `'C'`，以免吃掉协议握手字节。引擎位于 session worker（`Command::RunWorkflow` / `StopWorkflow`），UI 只负责解析校验、选文件与状态展示；Xmodem 进行中底部状态栏显示百分比与字节进度。首次无配置文件时种子化默认「校准升级」按钮（可编辑/删除；已有配置且列表为空则不回填），DSL 见 README「快捷工作流」示例与 `session/workflow.rs` 中 `DEFAULT_CALIBRATION_UPGRADE_DSL`。会话脚本对话框本期仍为 Send/Delay。计划见 `docs/plans/2026-12-15-quickbar-workflow-dsl.md`。

**R12（新增）串口升级小工具**：同仓库第二二进制 `serialkit-upgrade`，极简窗口（COM、波特率、打开/关闭、单一「校准升级」按钮、状态行；无接收区；点开 COM 下拉框自动刷新可用串口）。复用 session worker 与默认工作流 DSL；点升级每次弹固件选择框；配置独立为 `upgrade.toml`（仅端口与波特率）。计划见 `docs/plans/2026-12-16-serialkit-upgrade-tool.md`。

**R13（新增）Windows 7 兼容构建**：通过 `.cargo/config.toml` 为 Windows MSVC（x64/x86）启用静态 CRT（`+crt-static`）消除 `VCRUNTIME140.dll` / `api-ms-win-crt-*.dll` 依赖，并在 `build.rs` 中自动链接 `YY-Thunks`（`YY_Thunks_for_Win7.obj`）为 Rust 1.78+ `std` 与 GUI 依赖调用的 Win8/Win10+ API（如 `WaitOnAddress`、`ProcessPrng`、`GetSystemTimePreciseAsFileTime`、`shcore.dll` DPI API 等）提供运行时降级；同时在 Windows 字体列表中加入 `msyh.ttf` 适配 Win7 微软雅黑。支持 `YY_THUNKS` 本地路径、`YY_THUNKS_URL` 镜像地址与 `SERIALKIT_SKIP_WIN7_THUNKS=1` 开关，零新增 Cargo 依赖。计划见 `docs/plans/2026-12-23-win7-compatibility.md`。

**R14（新增）GitHub Releases 多平台自动发布**：新增 `.github/workflows/release.yml`，推送 `v*` tag 或手动触发 `workflow_dispatch` 时在 GitHub Actions 原生构建 `windows-x86_64`、`windows-i686`（均含 Win7 兼容层）、`linux-x86_64`、`macos-aarch64`、`macos-x86_64` 五个平台包（内含 `serialkit` 与 `serialkit-upgrade`）并附带 `SHA256SUMS.txt` 发布到 GitHub Releases。计划见 `docs/plans/2026-12-23-github-release-workflow.md`。

## 2. 实施难度评估

| 模块 | 难度 | 风险点 |
|---|---|---|
| 串口会话（多线程收发） | 中 | 线程退出、拔线后报错处理、读超时要设短（10 ms）避免 CPU 空转 |
| 日志（时间戳切分、追加） | 低 | 用 `BufWriter`，定时 flush（1 s）防止丢数据 |
| Xmodem-1K 发送 | 中 | 超时重传、NAK/CAN 处理、首字符 `C` 和 NAK 协商；纯逻辑可以单元测试（用模拟串口） |
| 快捷按钮 + 配置持久化 | 低 | HEX 字符串解析容错 |
| GUI（egui 多标签页） | 中 | 大量数据时的渲染性能：只渲染可见行 |
| 跨平台 | 低-中 | Linux 需要 libudev；macOS 用 `/dev/cu.*` |

整体工作量：约 2,000 行 Rust，核心逻辑可以单测，GUI 需要人工验证。

## 3. 架构

### 3.1 分层原则

```
┌──────────────── ui（egui，只做展示和交互）────────────────┐
│ app.rs  session_tab.rs  quickbar.rs  transfer.rs          │
│ script.rs  theme.rs  （另有 bin/serialkit_upgrade/）       │
└──────────────┬───────────────────────────▲────────────────┘
        Command (mpsc)                SessionEvent (mpsc)
┌──────────────▼───────────────────────────┴────────────────┐
│ core（与 GUI 无关，可单测）                                 │
│  session/   SessionManager → Session(worker 线程)           │
│  transport/ trait Transport  ← SerialTransport / MockTransport │
│  protocol/  trait FileTransfer ← Xmodem1k                   │
│  log/       LogSink（时间戳切分 + 自动命名 + 跨日换文件）      │
│  view/      RxBuffer（环形）+ ANSI 解析 + 文本/HEX 格式化    │
│  config/    AppConfig / PortConfig / QuickButton（TOML）     │
└───────────────────────────────────────────────────────────┘
```

- **UI 线程从不直接读写串口**，只通过 channel 发 `Command`，收 `SessionEvent`（符合 AGENTS.md 的约束）。
- **`Transport` trait** 屏蔽串口：以后加 TCP/Telnet/SSH 只需要新增一个实现。
- **`FileTransfer` trait** 屏蔽协议：以后加 Ymodem/Zmodem 只需要新增一个实现。
- 核心逻辑全部放在 `lib.rs` 下，`main.rs` 与 `bin/serialkit_upgrade/main.rs` 只负责启动各自 GUI，方便测试和扩展独立工具。

### 3.2 目录

```
.cargo/config.toml                Windows MSVC 静态 CRT 配置（+crt-static）
build.rs                          Windows MSVC 自动链接 YY-Thunks（Win7 API 兼容层）
src/
  main.rs                         启动主程序 eframe（serialkit）
  lib.rs                          导出 core 模块
  bin/serialkit_upgrade/main.rs   启动精简升级工具（serialkit-upgrade）
  bin/serialkit_upgrade/app.rs    极简串口升级界面与配置（upgrade.toml）
  config/mod.rs                   PortConfig, LogConfig, QuickButton, AppConfig（serde+TOML）
  transport/mod.rs                trait Transport
  transport/serial.rs             SerialTransport（serialport crate）
  transport/mock.rs               MockTransport（测试用，内存回环/脚本应答）
  session/mod.rs                  SessionId, Command, SessionEvent, SessionState
  session/script.rs               会话脚本 Send/Delay 解析
  session/workflow.rs             快捷工作流 DSL（send/expect/delay/xmodem）
  session/worker.rs               每个会话的 I/O 线程主循环
  session/manager.rs              SessionManager：创建/关闭/路由命令
  log/mod.rs                      LogSink：行切分、自动命名及跨日换文件
  protocol/mod.rs                 trait FileTransfer, Progress
  protocol/xmodem.rs              Xmodem 发送状态机（128/1024 字节块）+ CRC16
  view/mod.rs                     RxBuffer（有上限）, DisplayMode{Text,Hex}, 格式化
  view/ansi.rs                    ANSI SGR 前景色解析与日志控制序列清理
  ui/mod.rs                       UI 模块导出
  ui/app.rs                       顶层：会话标签页、新建会话、全局快捷栏、浅/深色主题切换
  ui/theme.rs                     Apple Design 分层材质、浅/深色配色、分段控件与语义徽章
  ui/session_tab.rs               单会话面板：参数、接收区、发送框、日志设置
  ui/quickbar.rs                  快捷按钮栏 + 编辑对话框（单次发送 / 工作流）
  ui/script.rs                    会话脚本编辑与运行对话框
  ui/transfer.rs                  Xmodem 上传对话框 + 进度条 + 步骤日志
```

### 3.3 关键接口

```rust
// transport
pub trait Transport: Send {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>; // 超时返回 Ok(0)
    fn write_all(&mut self, data: &[u8]) -> io::Result<()>;
    fn set_timeout(&mut self, t: Duration) -> io::Result<()>;
}

// session
pub enum Command {
    Send(Vec<u8>),
    StartTransfer { path: PathBuf, block_size: BlockSize },
    CancelTransfer,
    SetLog(Option<LogConfig>),
    SetPeriodic(Option<(Vec<u8>, Duration)>),
    RunScript(Vec<ScriptStep>),
    StopScript,
    RunWorkflow { steps: Vec<WorkflowStep>, firmware: Option<PathBuf> },
    StopWorkflow,
    Close,
}
pub enum SessionEvent {
    Opened { id }, Reconnecting { id, msg }, Reconnected { id },
    ScriptRunning { id, running },
    WorkflowRunning { id, running }, WorkflowStep { id, msg },
    WorkflowDone { id }, WorkflowFailed { id, msg },
    Rx { id, data, ts }, Tx { id, data, ts, during_transfer },
    Transfer { id, progress }, TransferStep { id, msg, ts },
    TransferDone { id }, TransferFailed { id, msg },
    LogChanged { id, enabled }, Error { id, msg }, Closed { id },
}

// protocol
pub trait FileTransfer {
    fn send(
        &mut self,
        t: &mut dyn Transport,
        data: &[u8],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
        inject: &mut dyn FnMut() -> Option<Vec<u8>>,
        step: &mut dyn FnMut(String),
    ) -> Result<(), XferError>;
}

// log
pub struct LogSink { /* BufWriter<File>, 行缓冲, 上次收到数据的时间 */ }
impl LogSink {
    pub fn open(cfg: &LogConfig, port_name: &str) -> io::Result<Self>; // 自动命名、同名追加
    pub fn feed(&mut self, dir: Dir, data: &[u8], now: DateTime<Local>);
    pub fn tick(&mut self, now: DateTime<Local>);            // 空闲切行 + 定时 flush
}
```

### 3.4 线程模型

- 每个会话一个 worker 线程：循环 `try_recv` 处理命令 → `read`（10 ms 超时）→ 有数据时写日志并发送 `Rx` 事件 → `tick()`。
- Xmodem 在 worker 线程内同步执行（此时它独占 transport），通过 `AtomicBool` 取消，进度与步骤通过事件回传。
- 传输期间 worker 照常接收 `Command::Send`，放进待发队列；`FileTransfer::send` 通过 `inject: &mut dyn FnMut() -> Option<Vec<u8>>` 在每次收到 ACK 后把队列里的命令写出，再发下一块（R6）。
- UI 每帧把所有事件读完，有数据时 `ctx.request_repaint()`；空闲时不重绘，CPU 接近 0。

### 3.5 依赖（控制体积）

`serialport`, `eframe`（glow 后端）, `rfd`（文件对话框）, `chrono`, `serde`+`toml`, `regex`（R7 搜索，精简 feature）。不引入异步运行时。

## 4. 扩展点

| 以后的需求 | 改动位置 |
|---|---|
| TCP/Telnet/SSH | 新增 `transport/*.rs` |
| Ymodem/Zmodem | 新增 `protocol/*.rs` |
| 脚本/定时发送 | 已实现：`RunScript` + `SetPeriodic`（DESIGN 旧草图作废） |
| 快捷工作流 DSL | 已实现：`session/workflow.rs` + `RunWorkflow`（R11）；会话脚本 UI 可再升级到完整 DSL |
| ANSI 颜色 | 已实现：`view/ansi.rs`（支持 SGR 普通/高亮前景色及日志控制序列清理） |
| 独立工具 / CLI 模式 | 新增 `src/bin/`，复用 `lib.rs`（已有 `src/bin/serialkit_upgrade/`） |

## 5. 验证计划

- 单元测试：CRC16 已知向量；Xmodem 状态机用 MockTransport 模拟 `C`/ACK/NAK/CAN；LogSink 换行切分、空闲切分、文件命名、追加及跨日换文件；HEX 解析；RxBuffer 上限；配置 TOML 往返。
- 集成：MockTransport 回环会话的收发。
- 手工：在虚拟串口对（com0com / socat）上，两个会话对发 + 用 `lrzsz`/`rx` 接收验证 Xmodem。

## 6. 实施顺序

1. config + transport + view + log（纯逻辑 + 测试）
2. protocol/xmodem（+ Mock 测试）
3. session worker/manager
4. ui（标签页、接收区、快捷栏、传输对话框）
5. README/AGENTS 更新，`cargo test` + `cargo clippy` + release 构建
