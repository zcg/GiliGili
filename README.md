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

## 写在前面：关于稳定与变化的一点认知

在软件工程领域，其实没有真正意义上的「稳定 API」与「不稳定 API」。

这个世界处于绝对的运动之中：今天稳定的，明天可能就会变得不稳定；今天稳定或不稳定的，明天可能就消失了；不稳定的，也可能在某一天变成事实上的标准。一切都在转化与变化之中——代码会腐朽，工具会过时，系统会迁移，连我们写下的每一行也会慢慢老去。每天都有东西死去，也每天都有新东西诞生。

但世界就是这样：看起来草台班子一般的拼凑、妥协与凑合，却最终组成了如此精妙、如此不可思议的机器。

既然变化才是唯一的常态，我只在乎当下的享受：此刻用起来是否舒服、是否顺手、是否赏心悦目。至于一年、两年、三年、五年、十年，甚至一百年后的未来，我不在意，也不替未来做任何承诺。

这便是我做这个软件的哲学：不追求永恒的稳定，只认真对待当下的每一处体验。

更可笑的是，Windows 这个庞然大物本身就是靠无数历史包袱、补丁和妥协堆出来的屎山，各种 bug、各种问题层出不穷、修都修不完，却还有人一本正经地在意某个 API 是不是「未公开的」、是不是「官方没有明确列出来的」。在一个能把东西跑起来就已经不容易的平台上，能用、好用，本身就已经很不错了，还去计较这些，真尼玛搞笑。

### 补充：公开 / 未公开，与稳定 / 不稳定

我前面说的「稳定 / 不稳定 API」可能理解得还不够准确。更准确地说：

- 「公开 / 未公开」说的是微软有没有把接口写进官方文档、写进公开的 SDK 和头文件；
- 「稳定 / 不稳定」说的是这个接口事实上会不会因为系统版本更新而被改掉、破坏兼容。

这两件事从来不是一回事。公开的 API 可能被废弃、被改行为，也可能只是「文档上存在」；未公开的接口反而可能因为几十年的依赖而比公开 API 还稳定——不是因为它被官方承认，而是因为动它就会有一堆东西出事。

Windows 内部每天都有各种各样的 hook、各种各样的黑魔法、各种各样的注入与补丁，各种各样的病毒与灰色软件每天都在滋生、每天都在运行。就连微软自己的 Explorer 这个官方文件浏览器，也因为有无数 hook（包括 360 等安全软件、Shell 扩展、输入法、网盘等塞进去的 hook），不得不保留大量兼容性代码、不得不小心翼翼地绕开或迁就它们。微软早年就是靠兼容性起家的，直到今天它仍然能运行 XP 时代甚至 Win98 时代的软件。它的兼容性，很大程度上就是靠这些被反复依赖的 API 保证下来的：别人依赖了，它就不敢随便动，也动不了；这恰恰是它兼容性最根本的保证之一。

所以所谓公开与不公开，其实没有那么重要。真正决定一个接口生命力的，是现实世界里有多少东西在依赖它、有多少人愿意为它兜底；在 Windows 这样一个充满历史包袱、hook 与黑魔法的生态里，能用、能稳定运行，比名义上是否「官方公开」重要得多。希望读到这里的你能对这件事有点新的认知。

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
