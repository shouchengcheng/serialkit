# AGENTS.md — serialkit 协作约定

给 AI Agent / 工程师进入本项目时的第一份阅读材料。

## 项目定位
跨平台（Windows/Linux/macOS）轻量串口助手，替代 SecureCRT 串口功能。核心指标：**低内存、低 CPU、单二进制**。

## 技术约束
- 语言 Rust（edition 2021），GUI 统一用 `egui/eframe`，禁止引入 WebView / Electron 类依赖。
- 新增依赖前评估体积与传递依赖；release 配置（`opt-level="z"`、LTO、strip）不得随意改动。
- 串口 I/O 放独立线程，通过 channel 与 UI 通信，UI 线程禁止阻塞读写。
- 接收缓冲必须有上限（环形缓冲），防止长时间运行内存增长。

## 目录规划
```
src/
  main.rs        入口
  serial/        串口枚举、打开、读写线程
  term/          终端缓冲、ANSI/HEX 渲染
  ui/            egui 界面
  config/        会话配置（TOML）
```

## 开发命令
```powershell
cargo build              # 调试构建
cargo build --release    # 发布构建
cargo test
cargo clippy -- -D warnings
cargo fmt
```

## 提交规范
- 提交前通过 `cargo fmt`、`cargo clippy`、`cargo test`。

## 文档同步规则（强制）
- **任何功能新增或行为变更，必须在同一次提交里同步更新文档**：
  - `docs/DESIGN.md`：需求表 / 架构 / 目录 / 扩展点中受影响的部分，新需求按 `R<n>` 编号追加；
  - `README.md`：功能路线图与“使用说明”。
- **新功能开工前先写 plan**，保存为 `docs/plans/YYYY-MM-DD-<主题>.md`（格式见 `docs/plans/README.md`），实施完成后在 plan 末尾补“实施结果”（改动文件、验证命令与结果、遗留问题）。
- 文档与代码不一致视为缺陷；评审时代码改了但文档没改，不得合入。
- Commit message 用 Conventional Commits：`feat: / fix: / docs: / refactor: / chore:`。
- 不提交 `target/`、本地会话配置与日志文件。

## 底线
- 不写入任何口令、密钥。
- 不擅自修改串口设备固件或参数下发逻辑中的默认值；涉及写设备的功能需要显式确认。
