# Rivet 1.0.1 Windows menu checks

Run the menu suite on Windows 11 with a disposable profile. It sends mouse and keyboard messages to its own Rivet window, checks empty space, single and multiple selections, and checks the folder tab command. If the 7-Zip submenu is present, it opens it. When the English **Extract Here** command is available, the suite extracts a synthetic ZIP into its temporary folder and compares the contents.

```powershell
pwsh -NoProfile -File .\tests\qualify.ps1 -MenuOnly -Exe .\target\x86_64-pc-windows-gnullvm\release\rivet.exe
```

## Rivet 1.0.0 private review

The [Windows integration checks](docs/RELEASE.md#windows-integration-checks) distinguish simulated association changes from live desktop tests. Run `cargo test --locked integration::` to exercise independent choices, previous folder actions, conflicts with other applications, failed writes and Windows path quoting. Run `cargo test --locked shortcut::` for shortcut matching and the stop event. On a machine that permits desktop creation, `cargo test --locked isolated_shortcut_lifecycle -- --ignored` checks listener startup and shutdown on a separate desktop without sending keystrokes. Packaging checks that both installed executables match the signed image in a disposable folder with shell registration disabled. The theme suite checks that both Windows integration options are visible and disabled in a standalone copy.

The Windows x64 build includes a version-specific source address, MPL 2.0 and third-party notices in **About Rivet**. The desktop test compared the full text in both panels to the repository files, switched back to the licence and checked the source URL. The guide screenshots use a synthetic photo catalogue and a separate portable profile.

The main regression suite passed with 20,000 entries across eight views. The notification, playback and theme checks also passed. Early runs missed the favourite icon menu and sampled a preferences window before it was visible. The tests now wait for the Windows controls before checking them. The six isolated update scenarios below passed with the new binary resources.

To repeat the desktop checks from the repository root after building, set the Cargo target as described in the [README](README.md). Run each suite in a separate PowerShell process.

```powershell
$exe = '.\target\x86_64-pc-windows-gnullvm\release\rivet.exe'
pwsh -NoProfile -File .\tests\qualify.ps1 -Exe $exe
pwsh -NoProfile -File .\tests\qualify.ps1 -Exe $exe -LaunchOnly
pwsh -NoProfile -File .\tests\qualify.ps1 -Exe $exe -ThemeOnly
pwsh -NoProfile -File .\tests\qualify.ps1 -Exe $exe -MediaOnly
$test = cargo test --locked --no-run --message-format=json | ConvertFrom-Json | Where-Object { $_.profile.test -and $_.executable -and $_.target.name -eq 'rivet' }
pwsh -NoProfile -File .\tests\qualify.ps1 -Exe $test.executable -UpdatesOnly
```

## Rivet 1.0.0 candidate with root-authorised updates

The tests build an isolated trust root and two disposable signing identities. The existing app trusts the original signer at epoch 1. The next release uses a different signer authorised by the same root at epoch 2. The fixture exercises password-encrypted recovery, Windows key re-protection and signing with a rotated key. It never uses production passwords. The six desktop cases passed. Signed notes replaced untrusted feed text, an altered manifest was rejected before installation, and a modified executable was rejected before exit. Cancellation, rollback after a failed restart, recovery from a locked executable, two windows and tab restoration passed. Rust tests also cover expired, conflicting, altered and older trust records.

Live GitHub asset delivery, disaster recovery on an independent machine and offline custody require separate verification. The tests do not simulate a compromised operating system or lost root credentials.

# Previous Rivet 1.0.0 candidate with signed self-updates

The x64 build is 1,707,008 bytes. All 32 regular Rust tests passed. The additional signed-build test accepted the packaged executable and rejected a changed byte and a different version. The desktop notification and general regression suites passed. The signed build showed 2,695,168 bytes of idle private working set and 0 ms CPU in a five-second sample before the scheduled check. The 20,000-item folder took 177 ms to list in that run.

Two disposable optimised builds used a local feed and a separate test key. The update from 1.0.0 to 1.0.1 reopened both windows and their tabs at their original positions. A forced startup failure and a locked installation both recovered the original executable and session. Cancellation and altered bytes left the old process running. Each successful restart removed the temporary helper. The tests ran with portable settings. A real GitHub asset download, a physical mixed-DPI transition and power loss during replacement remain unverified.

Run the isolated replacement tests from the project root in the Windows development shell. The fixture builds use a separate ignored target directory. Run each case in its own PowerShell process.

```powershell
.\tests\build-update.ps1
foreach ($case in 'Success','Rollback','Locked','Reject','Cancel','BadManifest') {
    pwsh -NoProfile -File .\tests\qualify.ps1 -Exe .\target\update-test\old\Rivet.exe -InstallTest $case
    if ($LASTEXITCODE) { throw "Failed $case" }
}
```

# Earlier Rivet 1.0.0 candidate with public release checks

The x64 candidate is 1,613,824 bytes. All 30 regular Rust tests passed. The separate update fixture passed on the Windows desktop. The private-station clipboard test and standalone benchmark stayed skipped.

- A simulated later stable release exercised the automatic notification, mouse click, release notes, enabled actions, dismissal, window movement, minimise, maximise, restore, a secondary window, preference persistence and a manual check after opting out. The maximised badge began two pixels below the screen edge at 100% scaling. Mixed-DPI monitor transitions remain unverified.
- The packaged build received HTTP 404 for the planned public release endpoint. A manual check explained that no public release was available and disabled downloading. No live newer release or asset was available to test the browser download. The fixture never opened an external link.
- The Windows icon and version checks, theme suite and desktop regression suite passed. A small-folder sample used 2,678,784 bytes of private working set with 0 ms measured CPU in five seconds before the scheduled check. A 20,000-entry folder reported 174 ms. The recursive filename query showed matches after 112 ms and completed after 172 ms.

# Rivet 0.7.3 folder tree and network navigation

The 1,562,112-byte x64 build passed 28 regular Rust tests, the desktop UI script and the icon checks. The isolated clipboard test and standalone search benchmark stayed skipped.

- The release window's native tree selection followed the initial path, Up and mouse history. The Rust UI test also exercised tab changes, shortcuts and an offline UNC fixture. A 32-level synthetic path under a nested library root scrolled into the visible tree rectangle. Rapid Back and Forward produced no duplicate path nodes.
- The synthetic server received one listing request across opening the server, filtering, entering a share and returning via Up and history. F5 caused a second request. Reopening the share obtained a fresh folder listing. Separate tests cover expiry and eviction. Live SMB speed and a connected OneDrive provider were not measured.
- In one local run the 20,000-item listing reported 164 ms. The small-folder idle private working set was 2,641,920 bytes and the process used 0 ms of measured CPU over five seconds.

# Rivet 0.7.2 UNC server navigation

The 1,547,264-byte x64 release passed the Windows UI script, including primary and temporary windows, layout restoration, 20,000 rows and filtering. All icon sizes passed. Rust tests passed 27 of 27 regular cases. The isolated clipboard and standalone benchmark tests stayed skipped.

- Reproduced the drive-prefix error with a bare UNC host. A debug build in an isolated portable profile retained the typed UNC address on Enter, showed the Windows error and navigated Back. Windows returned access denied (5) for both the requested server and localhost in this test session. Successful live share discovery and SMB file operations remain unverified.
- The native UI test injected synthetic level-1 share records, checked the share list, filtered by name, opened a share and navigated with Up, Back, Forward and Refresh. Other tests covered hidden shares, cancellation, DNS and IPv4 forms, optional trailing separators, long Unicode paths and saved tabs and shortcuts. No network files were modified.

# Rivet 0.7.1 native menus and dropdowns

The 1,535,488-byte x64 release passed 22 regular Rust tests, the native UI and media checks, and the icon test. The isolated clipboard and standalone benchmark tests stayed skipped.

- The new -ThemeOnly test passed 37 rendered-colour checks on Windows 11. It opened the main, View, Show, Favourites, file and tab menus, User Preferences and the icon size dropdown. It cycled System → Light → Dark → System in one process, sent settings and theme notifications and tested both directions across two windows. Median green-channel values for the menus were 44 in dark mode and 249 in light mode.
- Windows was set to dark for apps. The test used Rivet's own Light override. A real Windows settings change, contrast themes and other Windows builds remain unverified. Font and colour picker dialogs remain Windows-managed.

# Rivet 0.7.0 multimedia previews

The 1,531,904-byte x64 release passed 22 regular Rust tests, the Windows UI and media scripts, and all icon sizes. The separate clipboard and standalone benchmark tests were skipped. The Office message now reads “Office previews are turned off in User Preferences.”

- A fresh portable profile waited for Play. Checking Auto-play started the selected WAV. The setting survived restart. The test covered pausing, seeking while paused, resuming, stopping, the mute button, switching files, a malformed MP4, closing and reopening the pane, disabling Audio, re-enabling WAV separately and switching Auto-play off. Tests checked exclusive access after playback stopped.
- The resizable pane rendered a generated H.264 MP4 at 300 and 420 pixels wide, including a paused frame. The playhead also advanced on synthetic MKV and MOV with H.264 video and silent AAC audio, and WAV, MP3, M4A, AAC and FLAC audio samples. Only silent content was used. Audible output, other codecs, physical audio devices, protected media, network shares, mixed DPI and live cloud placeholders were not verified. FFmpeg was used only to generate test inputs and is absent from the release.
- Additional checks passed for preview preferences across windows, Office fallback, both dividers, locked geometry and all eight file layouts.

| Measurement | Result |
| --- | --- |
| Idle private working set, preview closed | 2.54 MiB, 0 ms of CPU recorded over five seconds |
| Private working set in a separate playback run | 3.07 MiB waiting for Play, 5.48 MiB playing WAV and 16.41 MiB playing 480 × 270 MP4 |
| Warm startup, five runs | 244, 223, 211, 262, 212 ms. Median 223 ms |
| 20,000 files | 177 ms enumeration, 343 ms launch to ready |
| Cached filter, first subset / complete | 60 / 98 ms |
| Recursive disk wildcard, first subset / complete | 109 / 182 ms, 20,000 entries checked |

These are observations from a Windows VM. Playback figures exclude shared and GPU memory. Peak usage can be higher.

# Rivet 0.6.0 preview file types

The 1,478,656-byte x64 executable passed 22 regular Rust tests, the Win32 UI script and all ten icon sizes. The opt-in clipboard and standalone benchmark tests were skipped.

- The native dialog exposes 45 extensions in four groups. Tests clicked the Office heading, individual boxes and all three presets. Turning TXT off in a temporary window cleared text in both open windows. Cancel left exclusions unchanged. Re-enabling TXT restored the current previews. Excluding JPG left JPEG enabled after restart. Reset selected every type.
- A separate portable profile selected All except Office, enabled only DOCX within Office and restarted. The three synthetic files had the Internet zone marker. DOCX reached the origin block. Excluded PPTX and XLSX showed the disabled message and details after 50 and 34 ms respectively. These are single UI observations on a VM. Native Office rendering was verified in 0.5.0 and was not remeasured in this test.
- Folder and preview dividers, tabs, favourites, saved geometry, locked defaults, secondary windows, Ctrl+wheel and all eight views with 20,000 files passed. These tests ran at 96 DPI.

| Release measurement | Result |
| --- | --- |
| Warm ready, five launches | 240, 239, 243, 223, 227 ms. Median 239 ms |
| Idle, preview closed | 2.96 MiB private working set, 0 ms CPU recorded over five seconds |
| 20,000 local files | 383 ms enumeration, 541 ms launch to ready |
| Cached filter, first subset / complete | 62 / 91 ms |
| Recursive wildcard, first subset / complete | 3 / 352 ms including provisional results. All 20,000 entries checked |

# Rivet 0.5.0 native Office previews

The 1,444,352-byte x64 executable passed 20 regular Rust tests and the Windows UI and icon checks. The dedicated clipboard and standalone benchmark tests stayed opt-in. No work documents were used.

- The interactive Windows desktop rendered synthetic DOCX text, PPTX slide artwork and XLSX cells in the release pane. The restricted command session denied COM activation, so it was used for fallback tests. Word was visible at the first release UI observation about 1.33 seconds after starting the click, including automation overhead. Loading labels lagged the visible Office window in accessibility queries. Reliable per-handler timings and total memory including Office were unavailable.
- Additional desktop checks during development covered resizing a rendered slide and renaming a workbook with its preview live. After closing the release test window, all three files opened exclusively and moved to a different folder and back.
- Automated checks covered existing preferences, disabling Office, restart, reset, metadata fallback, a local NTFS Zone.Identifier with ZoneId=3, switching back to text, an offline row, cancellation, nested operation guards, extension allowlisting and the size limit. The UI run covered layout, a temporary window, both pane widths, favourites, Ctrl+wheel, and 20,000 rows in all eight views. Earlier runs encountered popup and drag timing failures and a stall during a large-folder test. The harness now sends related keys together, uses explicit drag endpoints, bounds synchronous row queries and checks for 20,000 files scanned before reporting completion. The final run passed.
- Untested cases include legacy binary Office formats, very long Office paths, real cloud hydration races, protected documents, a wedged Office process and simultaneous live Office previews across windows. The helper never forcibly closes Office. An external file lock can still prevent a change.

| Release measurement | Result |
| --- | --- |
| Warm ready, five launches with preview closed | 439, 448, 442, 418, 429 ms. Median 439 ms |
| Idle private working set and CPU | 2.86 MiB and 0 ms recorded over five seconds |
| 20,000 files, preview closed | 13.87 MiB private working set. 534 ms enumeration, 776 ms launch to ready |
| Cached filtering, first observed subset / complete | 83 / 201 ms |
| Recursive wildcard disk scan, first observed subset / complete | 4 / 417 ms. The final status confirmed all 20,000 entries checked |

The first subset timing is a UI sample and can include provisional matches from the folder cache. These are individual VM runs with variable load. They do not measure Windows Search index latency.

# Rivet 0.4.0 views and preview

The 1,358,336-byte x64 release passed 17 regular tests, the Win32 UI script and the embedded icon checks. The two opt-in clipboard and standalone benchmark tests were excluded.

- The native View popup changed layouts. Two 60-unit Ctrl+wheel inputs moved one step and a reverse detent returned to Details. Switching through all eight modes retained selection and column geometry in the window test. The release maintained 20,000 virtual rows in all modes.
- The text preview showed the selected synthetic text. The right pane's inner width went from 300 to 230 pixels, survived restart with Tiles enabled, and reset to 300 on double-click. The left tree, secondary window, locked layout and maximise tests also passed. A narrow window and the resized window were visually inspected.
- Synthetic tests covered a two-frame GIF with different delays, a rendered PDF page, a malformed image, UTF-8 text, truncation, stale work and an offline row. A PNG, plain text and unsupported file were visually checked in the pane. Live cloud libraries, physical precision-wheel hardware and mixed-monitor transitions were not exercised.

| Release check | Result |
| --- | --- |
| Warm startup to ready, five runs | 153, 115, 107, 111 and 122 ms rounded. Median 115 ms |
| Idle private working set | 2.54 MiB |
| Idle CPU over five seconds | 0 ms recorded at process timer resolution |
| 20,000 local files | 71 ms reported, 165 ms launch to ready |
| Cached filter, first / complete | 49 / 61 ms |
| Recursive wildcard disk scan, first / complete | 110 / 136 ms |

Times include UI debounce and polling. The idle sample had no active preview. The disk scan does not measure Windows Search index latency.

# Rivet 0.3.1 application icon

The 1,275,904-byte x64 release passed 14 regular tests. The two opt-in clipboard and benchmark cases were excluded. The window test verified the small and large Win32 icon handles and dimensions for 96, 120, 144 and 192 DPI using simulated DPI inputs. A separate portable launch confirmed the title-bar icon on the test desktop.

The icon test reads resource group 101 directly from the linked EXE. It verifies geometry, colours, transparency, masks and antialiasing, then uses LoadImageW and DrawIconEx to render all ten sizes on white and black. The 16, 20, 24, 32, 40, 48, 64, 96, 128 and 256 px results passed visual inspection. Existing Explorer caches and physical monitor transitions were outside this check.

# Rivet 0.3.0 qualification

The 938,496-byte x64 release passed 14 automated tests and the Windows UI script. Two opt-in cases (live clipboard and standalone worker benchmark) were excluded. All new checks used synthetic folders and isolated settings. The local Rust toolchain lacks Clippy. Formatting and the locked build passed.

- Dragging the separate divider changed the tree from 216 to 346 pixels at 100% scale. The primary window restored 346 after resizing and closing a temporary window. Double-click reset it to 216.
- The keyboard context menu set a favourite to a blue Home icon. It survived restart and left the matching Quick Launch shortcut unchanged. Tests also covered older settings, pointer hit testing, selected and normal images, and first expansion of a nested folder. Physical right-click and live mixed-monitor transitions were not exercised.
- Visual checks in light and dark modes showed a teal folder, a purple camera, nested folder icons, the divider grip and matching clouds in the header and online-only row. The row used an offline file attribute. No live sync provider was tested in this pass.

| Release check | Result |
| --- | --- |
| Warm startup to ready, five runs | 145, 115, 121, 111 and 176 ms rounded. Median 121 ms |
| Idle private working set | 2.04 MiB |
| Idle CPU over five seconds | 0 ms recorded at process timer resolution |
| 20,000 local files | 57 ms reported by Rivet, 162 ms launch to ready |
| Cached filter, first / complete | 46 / 61 ms |
| Recursive wildcard disk scan, first / complete | 110 / 136 ms |

Search times include debounce and polling. This run did not measure Windows Search index latency.

# Rivet 0.2.0 qualification

The 927,232-byte x64 release passed 14 automated tests and the Windows UI qualification script. The two opt-in tests for isolated clipboard access and the standalone worker benchmark were excluded. The UI run used synthetic fixtures on the same Windows 11 environment as the earlier build.

| Release check | Result |
| --- | --- |
| Warm startup to ready, five runs | 125, 113, 110, 106 and 135 ms rounded. Median 113 ms |
| Idle private working set | 1.97 MiB |
| Idle CPU over five seconds | 0 ms recorded at process timer resolution |
| 20,000 files | 80 ms reported by Rivet, 167 ms launch to ready |
| Cached filter, first / complete | 39 / 52 ms |
| Recursive wildcard, first / complete | 109 / 135 ms |

The first launch of the fresh copy took 1,074 ms. Both queries found all 200 matches. Five consecutive suites passed after the shortcut test switched from setting thread keyboard state to injecting the modifiers directly into the key dispatcher. That test covers shortcut handling and native tab controls but does not exercise the physical keyboard. The test sent mouse-button messages over the list, tree and search box, checked that Quick Launch and Favourites persist independently, selected 32 px through User Preferences, restarted and verified the setting. Locked layout and secondary window tests passed again. The control test also verified shortcut context-menu routing. Settings tests cover migration from v0.1, customised icon and colour, separate font choices and preservation of a subsequently resized cloud column.

Visually checked the native preferences dialog, 16 and 32 px icons, different interface and file-list fonts, registered file-type icons and the three availability icons with synthetic attribute flags. Physical mouse hardware, individual provider integrations and every combination of fonts and DPI were not exercised. No assertion of live cloud sync status is made.

## Earlier measurements for Rivet 0.1.0

Windows 11 x64, build 26200. Rust 1.101.0, x86_64-pc-windows-gnullvm, release profile. All filesystem fixtures were synthetic. These results describe this VM and run only.

| Measurement | Result |
| --- | --- |
| Release executable | 826,880 bytes |
| First launch of new test copy to ready | 1,079 ms |
| Five warm launches to three-item folder ready | 88, 86, 91, 91, 87 ms rounded, median 88 ms |
| Idle private working set / total working set | 1.61 / 19.44 MiB |
| Idle private commit | 3.60 MiB |
| Idle CPU over five seconds | 0 ms recorded at process timer resolution |
| 20,000-file folder, launch through enumeration | 197 ms, including 107 ms reported by the UI |
| Private working set after loading 20,000 files | 12.77 MiB |
| Cached filter, first observation / completion | 33 / 47 ms |
| Recursive wildcard, first observation / completion | 107 / 142 ms |
| Longest observed list and status poll in those searches | 4.1 / 3.1 ms respectively |

The PowerShell harness measures from setting the edit field through the control count and status update, including debounce and sampling time. Both queries returned 200 matches. The 20,000 files were in one flat folder. The recursive test forces traversal mode. It does not model deep network latency. Poll times are samples, not worst-case frame bounds.

A separate optimised worker run measured enumeration at 5.25 ms to first batch and 29.42 ms total. Cached partial name matching took 0.13 / 1.43 ms. A recursive wildcard took 4.32 / 31.72 ms with disk fallback. A scan stopped after its first batch and disconnected in 0.056 ms. The local Search provider returned access denied, so there is no indexed latency claim.

### 0.1.0 coverage

- 13 automated tests passed. Two opt-in tests are excluded from the default suite. The release benchmark passed separately. The isolated live clipboard test could not create a private Windows station in this sandbox. No existing clipboard data was replaced for the test.
- The tab test drove real controls, Ctrl+T, Ctrl+W, Ctrl+Shift+T, Ctrl+Tab in both directions, Ctrl+C/X/V, in-memory DROPFILES decoded by Windows, and real Shell copy and move. Explorer and other applications were not end-to-end clipboard tested.
- Tested extended paths over 330 UTF-16 units, Unicode creation, enumeration, search, conflict preservation, cancellation before copying, directory copying, same-volume move, rename and direct synthetic cleanup. Recycle Bin behaviour and long-path Shell handlers remain unverified.
- Verified a locked window returned to (120, 90) at 936 × 612 with two tabs after resizing the primary and secondary, closing the secondary and restarting. A maximised restart also passed. Fractional DPI and monitor fallback were tested mathematically. Physical mixed-monitor transitions were not exercised.
- Light and dark controls inspected. Live drag-and-drop, mid-operation Shell cancellation, permission failures on work folders, SMB disconnects, indexed content, real cloud hydration, OneDrive and synced Teams or SharePoint remain unqualified. No real synced files were opened. Cloud status tests used synthetic attribute flags.

Use `tests\qualify.ps1` on the release executable to repeat the UI run. It creates a unique test directory under the ignored fixtures folder and removes that directory after testing. The optional worker benchmark expects 20,000 fixture files under `fixtures\large` named sample-N.txt, replacing sample with needle for multiples of 100 starting at zero. Run `cargo test --release benchmark -- --ignored --nocapture` after generating that fixture.
