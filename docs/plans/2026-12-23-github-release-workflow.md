# GitHub Releases 多平台自动构建与发布

- 日期：2026-12-23
- 对应需求：DESIGN.md R14

## 目标

通过 GitHub Actions 自动编译各平台 release 版本（`serialkit` 与 `serialkit-upgrade`）并上传到 GitHub Releases，附带 `SHA256SUMS.txt` 校验文件。

## 方案（改动模块 / 接口 / 依赖）

- 新增 `.github/workflows/release.yml`：
  - 触发方式：推送 `v*` tag 或手动 `workflow_dispatch`；
  - 构建矩阵：
    - `windows-x86_64`（`x86_64-pc-windows-msvc`，默认静态 CRT + `YY_Thunks_for_Win7.obj`，兼容 Win7 SP1+）
    - `windows-i686`（`i686-pc-windows-msvc`，32 位 Win7 SP1+）
    - `linux-x86_64`（`x86_64-unknown-linux-gnu`）
    - `macos-aarch64`（`aarch64-apple-darwin`）
    - `macos-x86_64`（`x86_64-apple-darwin`）
  - 打包内容：每个归档包含 `serialkit`、`serialkit-upgrade`、`README.md`、`LICENSE`；Windows 为 `.zip`，Linux/macOS 为 `.tar.gz`；
  - 发布阶段汇总生成 `SHA256SUMS.txt`，通过 `gh release create`（已存在则 `gh release upload --clobber`）上传到 GitHub Release。
- 同步更新 `README.md`、`docs/DESIGN.md`、`docs/plans/README.md`。
- 不新增任何 Cargo 依赖。

## 风险与取舍

- Windows 产物由 GitHub Actions `windows-latest` 原生 MSVC 编译并自动下载链接 `YY-Thunks`；若首次运行中某平台失败，`fail-fast: false` 可确保其他平台继续完成，便于定位。
- 推送 `.github/workflows/release.yml` 需要 GitHub 凭据具备 `workflows` 权限；若当前凭据无该权限则需由用户在本地推送该 workflow，或先手动上传本机可编译平台产物。

## 验证方式

- 推送 `.github/workflows/release.yml` 与 tag `v0.1.0`，观察 GitHub Actions `Release` 工作流全部 5 个平台构建与发布通过，确认 Release 页面包含所有压缩包与 `SHA256SUMS.txt`。

## 实施结果

- 改动文件：
  - `.github/workflows/release.yml`（新建）：5 平台构建与 GitHub Release 自动发布工作流
  - `README.md`、`docs/DESIGN.md`（R14）、`docs/plans/README.md`、`docs/plans/2026-12-23-github-release-workflow.md`
- 验证命令与结果：
  - 推送 `v0.1.0` tag 触发 GitHub Actions Run `51290403511`，全部 5 个平台构建（`windows-x86_64`、`windows-i686`、`linux-x86_64`、`macos-aarch64`、`macos-x86_64`）与 `Publish GitHub Release` 均一次性通过。
  - `gh release view v0.1.0` 确认已上传 6 个资产：`serialkit-v0.1.0-windows-x86_64.zip`、`serialkit-v0.1.0-windows-i686.zip`、`serialkit-v0.1.0-linux-x86_64.tar.gz`、`serialkit-v0.1.0-macos-aarch64.tar.gz`、`serialkit-v0.1.0-macos-x86_64.tar.gz`、`SHA256SUMS.txt`。
- 遗留问题：无。
