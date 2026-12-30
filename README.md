<p align="center">
  <img src="./assets/brand/logo.svg" alt="GiliGili logo" width="128">
</p>

<h1 align="center">GiliGili</h1>

<p align="center">简体中文 · <a href="README.en.md">English</a></p>

<p align="center">用 Rust 和 GPUI 构建的开源第三方哔哩哔哩客户端，支持 macOS、Windows 和 Linux。</p>

<p align="center">
  <a href="https://giligili.wenmou.top/">官网</a> ·
  <a href="#安装">下载与安装</a> ·
  <a href="https://github.com/zcg/GiliGili/releases">GitHub Releases</a> ·
  <a href="docs/BENCHMARK.md">性能实测</a>
</p>

[![GiliGili 首页、外观设置、标准播放和影院模式](docs/screenshot/overview.webp)](docs/screenshot/overview.webp)

## 本项目与官方版本的区别

本仓库是独立维护的 GiliGili 版本，不是官方仓库的 GitHub Fork，也不使用官方仓库的 Issue 和发布流程。代码基于官方开源的 MIT 许可版本，感谢原作者与所有贡献者。

本仓库专注于 Windows 平台相关的功能与修复，不会向上游原项目回馈代码或 PR。

与官方版本的主要区别：

- **Windows「轻薄亚克力」窗口背景**：本项目的 Windows 窗口背景在官方 #107 的「云母 / 深云母 / 亚克力」之外，额外保留了**轻薄亚克力**（`BackdropStyle::Thin`，中文标签「轻薄亚克力」）。它使用 `SetWindowCompositionAttribute` 的 Accent Acrylic（先设置 `DWMSBT_NONE` 再启用 `ACCENT_ENABLE_ACRYLICBLURBEHIND`），与标准亚克力（`DWMSBT_TRANSIENTWINDOW`）视觉可明显区分，并支持原有的默认不透明度/浓度与设置页预览。官方在 #107 重构跨平台窗口背景时去掉了该样式，官方版本暂未提供愿意添加的计划；我们已提交 issue 请求补回：<https://github.com/mengdehong/GiliGili/issues/113> 。在官方补回前，本项目继续保留并维护该样式。
- **半透明表面一致性修复**：修复对话框、Sheet、详情页、评论区、搜索弹层等在窗口背景半透明时出现实心块或文字透出的问题。
- **发布渠道**：本项目仅面向 Windows x64 提供构建与安装包，请从本仓库的 [Releases](https://github.com/zcg/GiliGili/releases) 下载 `giligili-windows-x64.exe`。

## 下载与安装（Windows）

本仓库只提供 Windows x64 版本，请从本仓库的 [Releases](https://github.com/zcg/GiliGili/releases) 下载最新安装包：

- 最新版本：[v0.2.0](https://github.com/zcg/GiliGili/releases/tag/v0.2.0)
- 安装包：[giligili-windows-x64.exe](https://github.com/zcg/GiliGili/releases/download/v0.2.0/giligili-windows-x64.exe)

安装步骤：

1. 下载 `giligili-windows-x64.exe` 并运行。
2. 安装包未签名，浏览器或 SmartScreen 可能提示风险，请确认文件来自本仓库 Releases 后选择「保留」/「仍要运行」。
3. 按向导完成安装；保持勾选「添加到当前用户的 PATH」即可在终端使用 `gili` 或 `giligili` 启动。
4. 安装完成后从开始菜单、桌面快捷方式或终端启动 GiliGili。
5. 如需卸载，可在「设置 → 应用」中卸载，或运行安装目录中的卸载程序。

窗口背景材质（含 Windows 轻薄亚克力）可在「设置 → 外观」中切换。
