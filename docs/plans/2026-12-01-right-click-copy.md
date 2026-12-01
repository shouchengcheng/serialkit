# 选中右键自动复制

- 日期：2026-12-01
- 对应需求：DESIGN.md R8

## 目标
接收区选中文本后，右键即复制到剪贴板，无需菜单或 Ctrl+C。

## 方案
- 接收区标签 `selectable(true)`，沿用 egui 跨标签选区。
- 右键且指针在接收区内时，在渲染行之前向输入事件注入 `Event::Copy`，egui 在同一帧把选区文本写入剪贴板。
- 状态栏提示“已复制选中内容”。

## 风险与取舍
- 只复制可见（已渲染）行内的选区；超出可见范围的部分 egui 不会参与复制。
- 不新增依赖。

## 验证方式
clippy、cargo test、release 构建；手工在界面拖选后右键，粘贴核对。

## 实施结果
- 改动文件：`src/ui/session_tab.rs`、`README.md`、`docs/DESIGN.md`、本文件、`docs/plans/README.md`
- 验证命令与结果：见提交记录
- 遗留问题：界面需人工验证
