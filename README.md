<h1 align="center">
  <img src="docs/images/rivet.png" width="128" height="128" alt=""><br>
  Rivet
</h1>

<p align="center"><strong>A native, tabbed file manager for Windows 11 x64, written in Rust.</strong></p>

<p align="center">
  <strong><a href="#download">Download</a></strong> ·
  <a href="docs/GUIDE.md">User guide</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="https://github.com/c8h10n4o2-b/Rivet/releases/latest">Release notes</a> ·
  <a href="LICENSE">MPL 2.0</a>
</p>

![Rivet in dark mode with four tabs, a pinned folder, colour-coded favourites and a preview of film notes](docs/images/preview.png)

## Download

**Windows 11 x64 · No administrator access required**

**[Download RivetSetup.exe](https://github.com/c8h10n4o2-b/Rivet/releases/latest/download/RivetSetup.exe)** (recommended) · [Standalone Rivet.exe](https://github.com/c8h10n4o2-b/Rivet/releases/latest/download/Rivet.exe) · [Release notes and checksums](https://github.com/c8h10n4o2-b/Rivet/releases/latest)

**SmartScreen warning** — Windows may show “Windows protected your PC” for a new download. The v1.0.0 installer and standalone app lack Windows publisher signatures. [Check your download](docs/GUIDE.md#check-your-download) before running it.

### Install Rivet (recommended)

1. Download and run **RivetSetup.exe** from **Downloads**.
2. Choose your shortcuts and [Windows integration](docs/GUIDE.md#windows-integration), then select **Install**.

Rivet opens automatically by default. Next time, open **Start**, type **Rivet** and press **Enter**. [Setup and removal](docs/GUIDE.md#installation-and-removal)

**Prefer a portable copy?** Run **Rivet.exe** from a writable folder. To keep [settings beside the executable](docs/GUIDE.md#layout), start it with `--portable`.

For a specific version, open [Rivet releases](https://github.com/c8h10n4o2-b/Rivet/releases), choose the version and expand **Assets** to find both downloads.

### Use Rivet as your everyday file manager

During setup, tick **Open folders and drives in Rivet by default** or **Open Rivet with Win+E**, or choose both. When Rivet is running, double-clicking a desktop folder opens it in a new tab. **Win+E** opens a new **This PC** tab listing your drives. The optional Win+E helper starts at sign-in and works even with all Rivet windows closed. Both options are off by default and apply only to your Windows account.

To change either choice later, press **Ctrl+,** in Rivet, find **Windows integration** in **User Preferences** and select **OK** after making your changes. [See what changes and how to switch back](docs/GUIDE.md#windows-integration). Windows still handles special locations and file dialogs.

## Get started

Keep several folders open, search across a directory tree and preview a file without leaving the list. Rivet runs from a single executable alongside Windows Explorer.

Rivet saves your settings in `%LOCALAPPDATA%\Rivet\rivet.json`. For [portable settings](docs/GUIDE.md#layout), run `Rivet.exe --portable` to keep them beside the executable.

| What you want to do | How to do it |
| --- | --- |
| Keep two locations handy | Press **Ctrl+T** for a new tab, then **Ctrl+L** to enter a local path or network address. Right-click a tab to pin it. |
| Inspect a file | Press **Alt+P** for a preview or **Alt+Shift+P** for details. Choose which file types can open in **User Preferences**. |
| Find a file | Press **Ctrl+F** to filter. Use **Ctrl+E** to switch between the current folder and its subfolders. |
| Reuse a layout | Arrange the panes and columns, then choose **Save as Default Layout**. You can lock that layout and still restore your last tabs. |
| Customise the workspace | Press **Ctrl+,** for fonts and toolbar sizes. Right-click a favourite or Quick Launch shortcut to change its icon and colour. |

## Search across folders

In **Subtree** mode, `Roll ext:txt` finds text files with “Roll” in their names. The **Folder** column shows where each match lives. Try `*.jpg size>5mb after:2026-01-01` to narrow a photo collection by size and date.

![Rivet in light mode showing a Subtree search for Roll ext:txt across four folders](docs/images/search.png)

Filename searches scan the selected tree on demand. Use `content:word` for a Windows Search index query. Press **Esc** to stop a scan and keep the partial results.

## Previews and updates

Rivet previews images, text, the first page of a PDF and supported audio and video. Office previews use installed Windows preview handlers. Media playback depends on available codecs. Online-only files are skipped during preview. Opening a file may download it.

Rivet checks for public releases on GitHub. You can disable automatic checks in **User Preferences**. When you choose **Download & restart**, Rivet verifies the release metadata and executable before replacing the running copy. Its update signatures are separate from Windows Authenticode, so Windows may show an unknown publisher. See the [update guide](docs/GUIDE.md#updates) for local folder requirements and rollback behaviour.

## Build from source

Use a Windows x64 Rust toolchain with edition 2024 support. The tested configuration uses Rust 1.101.0 and LLVM-MinGW with `clang` and `windres` on PATH. In PowerShell, from the repository root, run

```powershell
$env:CARGO_BUILD_TARGET = 'x86_64-pc-windows-gnullvm'
cargo test --locked
cargo build --release --locked
.\target\x86_64-pc-windows-gnullvm\release\rivet.exe --portable
```

The standard MSVC toolchain is another build option with Visual Studio and the Windows SDK resource compiler. The Windows qualification runs use LLVM-MinGW. Building and testing the application requires no private signing keys.

[Architecture](ARCHITECTURE.md) · [Test coverage and limitations](QUALIFICATION.md) · [Release checklist](docs/RELEASE.md) · [Key recovery](RECOVERY.md)

## Licence and branding

Copyright © 2026 Project Rivet. Rivet source code is available under the [Mozilla Public License 2.0](LICENSE). The [branding policy](BRANDING.md) explains how to identify official builds and independent forks. Dependencies retain their [own licence terms](THIRD-PARTY-NOTICES.txt).

The **About Rivet and licences** menu item includes the licence, third-party notices and source address for the installed version.
