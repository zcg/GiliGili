<p align="center">
  <img src="./assets/brand/logo.svg" alt="GiliGili logo" width="128">
</p>

<h1 align="center">GiliGili</h1>

<p align="center"><a href="README.md">简体中文</a> · English</p>

<p align="center">An open-source third-party Bilibili client for macOS, Windows, and Linux, built with Rust and GPUI.</p>

<p align="center">
  <a href="https://giligili.wenmou.top/">Website</a> ·
  <a href="#installation">Download and install</a> ·
  <a href="https://github.com/zcg/GiliGili/releases">GitHub Releases</a> ·
  <a href="docs/BENCHMARK.md">Benchmarks</a>
</p>

[![GiliGili home screen, appearance settings, standard playback, and theater mode](docs/screenshot/overview.webp)](docs/screenshot/overview.webp)

## A note on stability and change

In software engineering, there is really no such thing as a "stable API" or an "unstable API".

The world is in constant motion: what is stable today may become unstable tomorrow; what is stable or unstable today may disappear tomorrow; and what is unstable today may one day become the de facto standard. Everything is transforming — code decays, tools become obsolete, systems migrate, and even every line we write grows old. Something dies every day, and something new is born every day.

Yet that is how the world works: a seemingly makeshift patchwork of compromises somehow comes together into a machine of astonishing intricacy.

Since change is the only constant, I care only about the enjoyment of the present: whether it feels comfortable, smooth, and pleasing right now. As for one, two, three, five, ten, or even a hundred years from now — I do not care, and I make no promises on the future's behalf.

That is the philosophy behind this software: I do not chase eternal stability; I take the experience of the present seriously.

What is even more absurd is that Windows itself is a colossal pile of legacy baggage, patches and compromises — bugs and problems keep piling up and never really get fixed — yet some people still solemnly care whether an API is "undocumented" or "not explicitly listed as supported by the official docs". On a platform where getting things to run at all is already a small miracle, being usable and pleasant is good enough; fussing over that is genuinely laughable.

### Addendum: public / undocumented vs. stable / unstable

Perhaps I was using "stable API" and "unstable API" too loosely. More precisely:

- "Public / undocumented" is about whether Microsoft writes an interface into the official documentation and public SDK headers.
- "Stable / unstable" is about whether an interface actually breaks compatibility across OS updates.

These have never been the same thing. A public API can be deprecated or change behavior — or simply exist only on paper; an undocumented interface can be more stable than a public one because decades of software depend on it. Not because it is officially blessed, but because touching it would break too many things.

Every day Windows runs all kinds of hooks, black magic, injections and patches; viruses and greyware multiply and operate every day. Even Microsoft's own Explorer — its official file browser — carries countless hooks (including hooks injected by utilities such as 360, shell extensions, input methods, cloud-drive clients and so on), forcing Microsoft to keep a large amount of compatibility code and to carefully work around or accommodate them. Microsoft built its business on compatibility from the very beginning, and even today it can still run software from the XP era, or even the Windows 98 era. Much of that compatibility is guaranteed by exactly these heavily relied-upon APIs: once others depend on them, Microsoft dares not casually change them — and often cannot. That is one of the most fundamental reasons its compatibility holds.

So whether an interface is public or not is far less important than it seems. What really determines an interface's vitality is how much of the real world depends on it and how many people are willing to keep it working. In an ecosystem like Windows — full of legacy baggage, hooks and black magic — being usable and running reliably matters far more than whether something is nominally "officially documented". I hope reading this gives you a slightly different perspective on the matter.

## Differences from the official build

This repository is an independently maintained build of GiliGili. It is not a GitHub fork of the official repository and does not use the official issue tracker or release pipeline. The code is based on the official open-source MIT-licensed version; thanks to the original author and all contributors. This repository focuses only on Windows-related features and fixes and will not contribute code or pull requests back to the upstream project.

Key differences from the official build:

- **Windows "thin acrylic" window backdrop**: In addition to the official #107 styles (Mica / Mica Alt / Acrylic), this build keeps **thin acrylic** (`BackdropStyle::Thin`). It uses `SetWindowCompositionAttribute` with Accent Acrylic (`DWMSBT_NONE` plus `ACCENT_ENABLE_ACRYLICBLURBEHIND`) instead of standard Acrylic (`DWMSBT_TRANSIENTWINDOW`), giving a visibly lighter, clearer glass effect with its own opacity/effect defaults and settings preview. The style was dropped when the official #107 refactored the cross-platform window backdrop and has not been added back; we filed an issue asking for it: <https://github.com/mengdehong/GiliGili/issues/113> . This repository keeps and maintains the style until it is restored upstream.
- **Translucent surface consistency fixes**: dialogs, sheets, detail pages, comments and search popovers no longer show opaque blocks or text bleed-through when the window backdrop is translucent.
- **Distribution**: this repository ships Windows x64 builds only. Download `giligili-windows-x64.exe` from this repository's [Releases](https://github.com/zcg/GiliGili/releases).

## Download and install (Windows)

This repository provides Windows x64 builds only. Download the latest installer from this repository's [Releases](https://github.com/zcg/GiliGili/releases):

- Latest release: [v0.2.0](https://github.com/zcg/GiliGili/releases/tag/v0.2.0)
- Installer: [giligili-windows-x64.exe](https://github.com/zcg/GiliGili/releases/download/v0.2.0/giligili-windows-x64.exe)

Steps:

1. Download and run `giligili-windows-x64.exe`.
2. The installer is unsigned, so the browser or SmartScreen may warn you. Confirm it comes from this repository's Releases, then choose "Keep" / "Run anyway".
3. Follow the wizard. Keep "Add to the current user's PATH" checked to launch from a terminal with `gili` or `giligili`.
4. After installation, start GiliGili from the Start menu, desktop shortcut, or a terminal.
5. To uninstall, use Settings → Apps, or run the uninstaller in the installation directory.

Window backdrop styles (including Windows thin acrylic) can be switched in Settings → Appearance.
