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
