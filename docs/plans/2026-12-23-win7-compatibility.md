# Windows 7 兼容构建（消除 DLL 缺失错误）

- 日期：2026-12-23
- 对应需求：DESIGN.md R13

## 目标

解决当前在 Windows（现代 Rust 1.78+ / MSVC）下编译出的 `serialkit.exe` 与 `serialkit-upgrade.exe` 直接拷贝到 Windows 7 时报 DLL 缺失或找不到入口点的问题，使默认 Windows MSVC 构建产物可直接单文件运行在 Windows 7（SP1）及更高版本上。

## 根因分析

1. **VC 运行库动态依赖**：MSVC 默认动态链接 CRT，未安装 VC++ 2015–2022 Redistributable 或 KB2999226（Universal CRT）的 Win7 会报缺少 `VCRUNTIME140.dll` / `api-ms-win-crt-*.dll`。
2. **Rust 1.78+ 标准库与依赖导入 Win8/Win10+ API**：Rust 1.78 起 `std`（以及 `winit` 等 crate）直接导入 Win7 不存在的系统函数，如 `api-ms-win-core-synch-l1-2-0.dll`（`WaitOnAddress`）、`bcryptprimitives.dll`（`ProcessPrng`）、`kernel32.dll`（`GetSystemTimePreciseAsFileTime`、`SetThreadDescription`）和 `shcore.dll`（DPI 相关 API）。
3. **Win7 字体路径**：Win7 微软雅黑文件名为 `C:\Windows\Fonts\msyh.ttf`（Win8.1+ 为 `msyh.ttc`）。

## 方案（改动模块 / 接口 / 依赖）

- 不新增任何 Cargo 依赖，保持 release 配置不变。
- 新增 `.cargo/config.toml`：为 `x86_64-pc-windows-msvc` 与 `i686-pc-windows-msvc` 启用 `-C target-feature=+crt-static`，将 VCRUNTIME / UCRT 静态链接进 exe，彻底消除 VC 运行库 DLL 依赖。
- 新增 `build.rs`：仅在 Windows MSVC（`x86_64` / `x86`）目标生效，向链接器传入 `YY-Thunks`（v1.2.3）的 `YY_Thunks_for_Win7.obj`，在链接期为所有 Win8/Win10+ API 提供运行时动态降级到 Win7 原生 API 的兼容层：
  - 优先读取 `YY_THUNKS` 环境变量（支持目录或 `.obj` 文件路径，便于离线构建）；
  - 未设置时自动用 Windows 自带 `curl` 下载 `YY-Thunks-Objs.zip`（支持 `YY_THUNKS_URL` 自定义镜像），并用系统自带 `tar`（失败回退 PowerShell `Expand-Archive`）解压到 `OUT_DIR` 缓存，无需安装 `7z`；
  - 支持 `SERIALKIT_SKIP_WIN7_THUNKS=1` 临时跳过。
- 更新 `src/ui/app.rs` 与 `src/bin/serialkit_upgrade/app.rs`：Windows 中文字体回退列表加入 `C:\Windows\Fonts\msyh.ttf`。
- 同步更新 `docs/DESIGN.md`（R13、目录结构）、`README.md`、`docs/plans/README.md`。

## 风险与取舍

- `+crt-static` 与 `YY_Thunks_for_Win7.obj` 会使 Windows exe 体积略增（约数百 KB），换取免装 VC 运行库与零 `7z` 构建依赖。
- 本机无网络且未设置 `YY_THUNKS` 时首次 Windows MSVC 构建会提示离线配置方法；配置 `YY_THUNKS` 后即可完全离线构建。
- `eframe` 使用 OpenGL（`glow`）渲染：Win7 需要显卡驱动支持 OpenGL 2.0+（极老核显或远程桌面环境可同目录放置 Mesa3D 软件 `opengl32.dll`）。
- 仅在 Windows MSVC 目标下启用 `YY_Thunks_for_Win7.obj`；Linux / macOS 与 MinGW 构建不受影响。

## 验证方式

- 本机 Linux：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings -A deprecated`、`cargo test`、`cargo build --release`（验证 `build.rs` 编译无警告且在非 Windows 平台安全跳过）。
- Windows 实机：`cargo build --release` 后可用 `dumpbin /imports target\release\serialkit.exe` 确认无 `VCRUNTIME140.dll` / `api-ms-win-crt-*` / `api-ms-win-core-synch-l1-2-0.dll` / `bcryptprimitives.dll` 依赖，并拷贝至 Win7 运行验证。

## 实施结果

- 改动文件：
  - `.cargo/config.toml`（新建）：为 `x86_64-pc-windows-msvc` 与 `i686-pc-windows-msvc` 启用 `-C target-feature=+crt-static`
  - `build.rs`（新建）：Windows MSVC 目标下自动解析/下载/缓存并链接 `YY-Thunks` v1.2.3 的 `YY_Thunks_for_Win7.obj`，支持 `YY_THUNKS`、`YY_THUNKS_URL`、`SERIALKIT_SKIP_WIN7_THUNKS`
  - `src/ui/app.rs`、`src/bin/serialkit_upgrade/app.rs`：Windows 字体回退列表补充 `C:\Windows\Fonts\msyh.ttf`
  - `docs/DESIGN.md`（R13、§3.2 目录）、`README.md`、`docs/plans/README.md`、`docs/plans/2026-12-23-win7-compatibility.md`
- 验证命令与结果：
  - `cargo fmt --check`：通过
  - `cargo clippy --all-targets -- -D warnings -A deprecated`：通过（`build.rs` 0 警告）
  - `cargo test`：37 passed, 0 failed
  - `cargo build`：通过（Linux 下 `build.rs` 安全跳过）
- 遗留问题：
  - 当前环境为 Linux，尚未在 Windows MSVC 上实机编译并在 Windows 7 SP1 上运行验证；需用户在 Windows 上重新执行 `cargo build --release` 后拷入 Win7 实测（可用 `dumpbin /imports` 确认无 Win8+/CRT DLL 依赖）。
