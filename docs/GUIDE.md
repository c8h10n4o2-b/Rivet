# <img src="images/rivet.png" width="40" height="40" align="left" alt=""> Rivet user guide

[Back to Rivet](../README.md) · [Download and run Rivet](../README.md#download)

## Installation and removal

[Download RivetSetup.exe](../README.md#download) and run it from **Downloads**. Select **Install** to add Rivet to your Start menu. You can also tick **Create a desktop shortcut** or clear **Open Rivet after installation**. Setup installs Rivet for your Windows account at `%LOCALAPPDATA%\Programs\Rivet\Rivet.exe`. You can delete the downloaded installer afterwards.

If you already use the standalone version, close it first. Installed Rivet uses your existing settings in `%LOCALAPPDATA%\Rivet`. [Portable settings](#layout) stay with the portable copy. Keep that copy in a separate folder.

Use [Download & restart](#updates) in Rivet for future updates. To uninstall, close Rivet, open **Settings → Apps → Installed apps**, find **Rivet** and select **… → Uninstall**. Setup removes the Windows integration it still controls. Your settings and favourites stay on this computer. Remove any separate PowerToys remapping yourself.

## Windows integration

Choose either option during installation or press **Ctrl+,** in installed Rivet to open **User Preferences**. Under **Windows integration**, tick or clear either box and select **OK**. **Cancel** leaves Windows unchanged. Both options start off and apply only to your Windows account.

- **Open folders and drives in Rivet by default** opens desktop folders and drives in a new tab in the frontmost Rivet window. If the window is minimised, Rivet restores it. Use **Ctrl+N** when you want a separate window. Clearing the box restores the previous action wherever Rivet is still the default.
- **Open Rivet with Win+E** opens a new **This PC** tab for each press. When Rivet is closed, it opens on **This PC** and keeps your restored tabs. The option starts `RivetShortcut.exe` now and at sign-in. Clear the box and select **OK** to stop the helper and remove its startup entry.

You can also select **This PC** in the sidebar. Double-click a drive to browse it and use **Up** at the root of a drive to return to **This PC**. Press **F5** to refresh the drive list.

The helper uses a Windows keyboard hook to recognise Win+E. It passes other shortcuts through and does not log, store or transmit what you type. If the shortcut stops working, check for `RivetShortcut.exe` in Task Manager, remove competing remappings and turn the option off and back on in Rivet. If it only fails after sign-in, check **Startup apps** in Task Manager. Setup refreshes the helper when you reinstall. In-app updates replace the main executable only.

Windows still runs the desktop, taskbar, special locations such as the Recycle Bin, and Open and Save dialogs. Apps that start Explorer directly can still open Explorer. Windows versions and policies can affect which actions are redirected.

Standalone copies show these options disabled. To launch a standalone copy quickly, pin it to the first position on the taskbar and press **Win+1**.

## Launch Rivet with PowerToys

If Windows ignores the built-in Win+E option, clear it in Rivet first. You can then use [Microsoft PowerToys Keyboard Manager](https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager) to open Rivet with the same keys.

1. [Install Microsoft PowerToys](https://learn.microsoft.com/en-us/windows/powertoys/install) if needed. Open **PowerToys Settings**, select **Keyboard Manager** and enable it.
2. Select **Open editor**, then **Add new remapping**. If you see the classic controls, select **Try the new editor** first.
3. Under **Trigger**, record **Win+E**. Under **Action**, select **Open app**.
4. Set **Program path** to `%LOCALAPPDATA%\Programs\Rivet\Rivet.exe`. If you saved Rivet elsewhere, use its full path instead.
5. Set **Run as** to **Normal** and **If already running** to **Show window**. Leave **Only apply to a specific app** unchecked. Select **Save**.
6. Press **Win+E** to test. Rivet should open or come to the front. Keep PowerToys running in the background for the shortcut to work.

To restore **Win+E** to File Explorer, turn off the remapping in Keyboard Manager. The shortcut leaves desktop folders and Windows file dialogs unchanged.

## Start here

Open a second tab with Ctrl+T. Press Ctrl+L to type a folder or UNC path. Select files, copy or cut, switch tabs with Ctrl+Tab and paste. Right-click a tab to pin or duplicate it. Drag its label to reorder it.

| Task | Control |
| --- | --- |
| New, close, reopen tab | Ctrl+T, Ctrl+W, Ctrl+Shift+T |
| Switch tabs in either direction | Ctrl+Tab, Ctrl+Shift+Tab |
| Temporary window | Ctrl+N |
| Back, forward, up, refresh | Alt+Left, Alt+Right, Alt+Up, F5 |
| Filter, toggle Folder / Subtree | Ctrl+F, Ctrl+E |
| Copy, cut, paste, copy paths | Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+Shift+C |
| Rename, batch rename, delete | F2 on one or more items, Delete |
| Create folder | Ctrl+Shift+N |
| Properties | Alt+Enter |
| View menu, change file layout | Alt+V, Ctrl+mouse wheel over the file list |
| Preview pane, Details pane | Alt+P, Alt+Shift+P |
| Favourites, settings, help | Star, top-right menu, F1 |

Drag files to another tab or to a list in another Ctrl+N window. Copy is the default. Hold Shift to move and confirm the destination. External file drops into Rivet copy. Dragging out to another application or across independent processes is unsupported. Use the clipboard there.

F2 and New Folder use the address field. Press Enter to apply or Escape to cancel. A batch adds a three-digit number to the base name and retains file extensions. It stops on a conflict and leaves earlier successful changes in place.

### File and folder menus

Starting with Rivet 1.0.1, right-click a file or folder, press the Menu key or use **Shift+F10** for the classic Windows Explorer menu. For a ZIP, look for **Extract All** or an installed tool such as **7-Zip**. Commands depend on the selection and installed extensions. Extensions exclusive to the newer Windows 11 menu may be absent. Press **F5** to see changes made by other programs.

For a folder, choose **Open in new Rivet tab**. Right-click empty space for **Paste here**, **New folder** and **Refresh**. Rivet keeps its own commands for This PC, server listings, items selected across different folders and locations where Windows cannot supply a menu.

## View and preview

Open **View** beside the tab controls. Choose Extra large, Large, Medium-sized or Small icons, List, Details, Tiles or Content. Hold Ctrl and scroll over the file list to move through these choices. **View → Show** controls Quick Launch and the optional Details columns. Icon views use Windows file-type icons.

- **Details pane** shows metadata only. Existing saved Details layouts keep this behaviour.
- **Preview pane** shows the selected file above its details. Choose the active pane again to hide it. Drag the dotted grip on its left edge to resize it, or double-click to reset the width to 320 logical pixels. The view and pane settings follow the same save and lock rules as the window layout. Narrow windows can temporarily hide the pane.
- Supported previews include JPEG, PNG, BMP, TIFF, GIF, the first page of a PDF, and common plain-text, code and data files. GIFs longer than 180 frames show their first frame. The text preview displays up to 32 KiB as plain text. Images and PDFs have a 32 MiB file limit. Unsupported formats retain their details.
- **Microsoft Office** previews use the installed Microsoft handlers for Word (.docx, .doc), Excel (.xlsx, .xls) and PowerPoint (.pptx, .ppt). Turn on **View → Preview pane** (Alt+P) and select a single local document. Office waits for the selection to stay put for 450 ms before starting. The Details pane stays metadata-only.
- Open **User Preferences → Preview file types** (Ctrl+,). Clear the **Microsoft Office** heading to turn off its six extensions without disturbing your other choices. **All except Office** enables all 59 other types. To keep just Word within Office, tick DOCX and DOC afterwards. A dash in a heading means some of its types are enabled.
- Use the other headings for **Images and PDF**, **Text and data** or **Code and scripts**. Select all and Clear all affect every group. Choose **OK** to apply across open windows and save. Excluded files show metadata only. Your previous Office setting is retained when upgrading.
- Office may start a separate process and use additional memory while rendering. Rivet skips files over 64 MiB, internet and restricted zones, encrypted filesystem entries and macro-enabled extensions such as .docm. Handler availability, document protection and Office policy can also prevent a preview. Rivet keeps the details visible and never unblocks files. No Office thumbnails are generated.
- Online-only files are skipped. Make a local copy available before previewing. Selecting a different file cancels pending work and clears the old preview.

### Multimedia

With **Preview pane** open (Alt+P), select a local movie or audio file. Press Play, pause, seek, stop or mute in the pane. **Auto-play** starts off. Ticking it starts the selected file and saves the choice. Subsequent selections wait 400 ms before playing, so you can move past files without starting each one. Unticking it leaves the current playback running until you stop it or change selections. Changing folders, hiding the pane or excluding a playing type stops playback.

Use **User Preferences → Multimedia** to include or exclude whole Video and Audio groups or individual extensions. Video includes MP4, M4V, MOV, MKV, AVI, WMV, WEBM, MPG, MPEG and M2TS. Audio includes MP3, WAV, M4A, AAC, FLAC, WMA, OGG, OPUS, AIFF and AIF. Playback depends on Windows Media Foundation, available codecs and the file's actual encoding. Unsupported files keep their details. Online-only files are skipped.

## Personalise Rivet

Open **☰ → User Preferences** or press **Ctrl+,**. Choose separate interface and file-list fonts (8–24 pt), including weight and italic styles. Select 16, 20, 24, 28 or 32 logical pixels for toolbar icons. Windows scales these sizes for the display. Reset defaults changes fonts, toolbar preferences, Auto-play and preview file types and keeps your shortcuts.

- **Quick Launch** is the row directly below the address bar. The folder-plus button pins or unpins the current folder. Right-click a shortcut to change its icon or colour, move it, remove it or open it in a new tab. Choose from 14 symbols, eight preset colours or the Windows colour picker. These settings affect Rivet's shortcuts only. Click the overflow menu to open a hidden shortcut or right-click it to customise one.
- **Favourites** has its own collapsible group in the tree. Use the star menu to add or remove the current folder. Right-click a favourite in the tree or press Shift+F10 on the selected favourite. Choose **Icon** or **Colour**, move it up or down, remove it or open it in a new tab. The same 14 icons, eight colours and custom picker are available here. A favourite can have a different appearance from the same folder on Quick Launch. These choices stay inside Rivet.
- Mouse buttons 4 and 5 follow the active tab's back and forward history. Use Up for the parent.
- File-type icons come from Windows associations. Unknown types may retain a generic icon. The compact cloud column shows a blue cloud for online-only files, an outlined green tick for local copies and a filled green tick for pinned items. Blank means no recognised availability flag. Alt+P also shows the text. The blue cloud in the column heading identifies Availability. The icons in each row indicate local availability. Provider sync health is separate.

## Layout

The folder tree follows the active tab. It expands the path, selects the folder and scrolls it into view. A direct address can show just the route to the folder. Rivet fills in nearby folders from recent listings to avoid reading each parent over the network. Expand a branch manually to browse it.

Drag the dotted vertical grip between the folder browser and file list to resize the tree. Double-click the divider to reset it to 216 logical pixels. The current width is saved when you close the primary window unless the default layout is locked. Resize or reorder the column headers and use the menu to toggle individual columns. Choose **Save as Default Layout** then **Lock default layout** to keep those dimensions. **Restore last tabs** remains independent. With restoration off, startup uses the explicitly saved tabs or Home. A pinned tab resists normal closure. Tab paths and pins persist, while queries, history and closed tabs are in memory. Ctrl+N windows cannot save over the primary session.

The **Appearance** command cycles through **System**, **Light** and **Dark** for all windows opened with Ctrl+N. System follows the Windows app colour setting. Context menus, submenus and the User Preferences dropdown follow the same choice. Windows manages its own dialogs, including the font and colour pickers.

The default settings file is `%LOCALAPPDATA%\Rivet\rivet.json`. For portable settings use `Rivet.exe --portable` or place an empty `Rivet.portable` next to the executable. This writes `rivet.json` beside it. Settings contain local path history for open tabs and favourites. Keep them private. A folder argument or `--this-pc` opens a new tab if a window using the same settings is already running.

## Search

**Folder** filters the current folder. **Subtree** searches the address and everything below it when the query is nonempty. Use a drive root or a synced library path as the address. Press Escape to stop, retaining partial results, or again to clear. Example queries follow.

- `invoice` matches a partial filename.
- `*.jp? after:2026-01-01 size>2mb` matches a wildcard with modified date and size limits.
- `report ext:pdf before:2026-12-01 size<1gb` combines filters.
- `content:proposal` explicitly uses indexed content in the subtree. Use one word. Unindexed content is excluded.

Dates use local time, inclusive after and exclusive before. Size comparisons are strict and use binary units. A wildcard applies to the whole filename. For filename queries the Windows index can supply early matches. The disk scan determines the final results. The status line identifies the source, skipped links and access errors. Check the status before relying on completeness. No background crawler runs.

**Cloud safety.** Lists, filters and the details pane use metadata only. Availability is inferred from attributes, without provider-specific sync or conflict reporting. Opening, copying or invoking a Shell extension may download data. Network volumes may lack a Recycle Bin. Review the destination and Windows prompts before confirming.

## Network addresses

Press **Ctrl+L**, type `\\server` or `\\server\` and press **Enter** to browse visible disk shares. Type part of a share name in the search box to filter the list. Double-click a share to open it. **Alt+Up** at a share root returns to the server. To search inside files or across subfolders, open a share first.

If Windows blocks share listing or the share is hidden, enter the full path directly, for example `\\server\share\folder`. Rivet uses your Windows session and shows listing errors in the status bar. While viewing a server, use **Ctrl+Shift+C** to copy a selected share's path.

Rivet reuses successful server share lists for up to 30 seconds when you return to a server. **F5** clears the window's recent listings and requests fresh data. Opening an ordinary folder still reads its current contents.

## Updates

Rivet checks public GitHub Releases 12 seconds after primary startup and every 24 hours while running. To turn this off, clear **Automatically check GitHub for updates** in **User Preferences**. **Check for updates** in the main menu works either way. File browsing still works offline.

A newer stable version adds an **Update** button to the left of Minimise. Open it to review the release notes. **Download & restart** downloads the release and verifies its signature before Rivet closes. Cancel during download to keep the running version. Finish file operations and edits first. Close separately launched copies of Rivet. Windows opened with Ctrl+N can stay open.

Rivet restores tabs, history, filters and window layouts across an update, even when your normal startup uses a locked layout or default tabs. If the new version fails to initialise its windows, the helper attempts to restore the original build and session. Automatic rollback covers startup only. Keep a separate backup for issues discovered later.

In-place updates require a writable local directory and the filename `Rivet.exe`. **View release on GitHub** opens the release page for manual recovery. Each release needs the executable, signed release manifest, root-authorised trust record and their three detached signatures. Missing assets disable automatic installation. Rivet verifies its own updates separately from Windows publisher signatures.

### Check your download

Open the [official releases](https://github.com/c8h10n4o2-b/Rivet/releases) and select the version you downloaded. Open its **SHA256SUMS.txt**. In PowerShell, run the following command from the folder containing your download. Substitute `Rivet.exe` for the standalone app.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\RivetSetup.exe
```

Compare the full hash with the entry for that filename. A match checks that the file matches the release. It does not establish publisher identity. If a **Digital Signatures** tab is present under file **Properties**, check the signer and signature details. If the hash differs, a signature is invalid or you are unsure of the source, choose **Don't run**. Keep SmartScreen enabled.
