<h1 align="center">
  <img src="docs/images/rivet.png" width="128" height="128" alt=""><br>
  Rivet
</h1>

<p align="center"><strong>A native, tabbed file manager for Windows 11 x64, written in Rust.</strong></p>

<p align="center">
  <strong><a href="#download">Download</a></strong> ·
  <a href="docs/GUIDE.md">User guide</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="RELEASE-NOTES.md">Release notes</a> ·
  <a href="LICENSE">MPL 2.0</a>
</p>

![Rivet in dark mode with four tabs, a pinned folder, colour-coded favourites and a preview of film notes](docs/images/preview.png)

## Download

**Windows 11 x64 · One executable · No installer or administrator access required**

> **Rivet 1.0.0 is in review.** There is no executable to download yet. Follow these steps once the first release is available.

### Download and run Rivet

1. Open [Rivet releases](https://github.com/c8h10n4o2-b/Rivet/releases) and choose the release marked **Latest**. Expand **Assets** and select **Rivet.exe**. That's the only file you need to run Rivet. The **Source code** archives are for developers.
2. Open File Explorer, press **Ctrl+L**, paste `%LOCALAPPDATA%` and press **Enter**. Open the `Programs` folder, creating it first if needed.
3. Inside `Programs`, create a folder named `Rivet`. Move `Rivet.exe` from **Downloads** into that folder.
4. Double-click **Rivet.exe** in its new folder. Leave it at `%LOCALAPPDATA%\Programs\Rivet\Rivet.exe` so your shortcuts and [in-place updates](docs/GUIDE.md#updates) keep working.

### Use Rivet as your everyday file manager

While Rivet is open, right-click its taskbar icon and choose **Pin to taskbar**. Drag it to the first pinned app position. Press **Win+1** to open Rivet or switch back to it.

Prefer **Win+E**? Follow the [optional PowerToys steps](docs/GUIDE.md#launch-rivet-with-powertoys) to make that shortcut open Rivet. Rivet doesn't register as a system-wide default file manager. Double-clicking a folder on the Windows desktop still opens File Explorer.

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
