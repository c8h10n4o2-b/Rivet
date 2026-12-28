# Release checklist

## Before signing

1. Confirm the Cargo version and [release notes](../RELEASE-NOTES.md). Build from a clean Windows x64 checkout with Rust, LLVM-MinGW, Git and PowerShell 7.2 or newer.
2. Run `cargo fetch --locked` if dependencies are missing. Use `.\scripts\Rivet-Notices.ps1 -Check` to compare the embedded notices with the locked dependencies and release toolchain. If a licence or toolchain changed, review its distribution terms, run the script without `-Check` and commit the reviewed diff. The script reads Rust's installed documentation and the LLVM-MinGW distribution.
3. Check that the active signing authority covers the release, the encrypted recovery copies are intact and the signing workstation has its user-protected release key. Never initialise a replacement signer to work around a missing key.
4. Run the [desktop tests](../QUALIFICATION.md) with synthetic files. In **About Rivet and licences**, check the version, source address and both text panels.

## Signing a release

Use PowerShell 7.2 or later with the Windows development environment loaded and a clean checkout. Add [Inno Setup 7](https://jrsoftware.org/inno-setup) (tested with 7.1.1) to PATH or pass the full path to `ISCC.exe` with `-Compiler`. Only release packaging needs this compiler. Commit the intended source and release notes before preparing the package.

```powershell
.\scripts\Rivet-Release.ps1 -NotesFile .\RELEASE-NOTES.md
```

This runs tests, builds x64 Windows Rivet, signs the binary and manifest, checks the package with the native verifier and builds `RivetSetup.exe` around the same executable. It leaves eight files under `dist\Rivet-<version>`. It never pushes, tags or publishes. Keep the Windows product version, Cargo version and GitHub tag in sync. Use a new version for each published build.

The installer test redirects shortcuts and program files into a fresh folder under `target` and skips Windows uninstall registration. It checks the installed hash, shortcuts, reinstall, portable folder protection, downgrade refusal and removal. Before release, test the final installer in a disposable Windows 11 account. Check the Start menu, optional desktop shortcut, launch, in-app update and removal through **Settings → Apps → Installed apps**. Confirm settings survive a reinstall.

### Windows publisher signing

The command above signs Rivet updates only. For Windows Authenticode, install Windows SDK SignTool on PATH and connect the certificate provider. List current-user signing certificates and check the name, expiry and thumbprint of the intended publisher. Use a publicly trusted code-signing certificate. Keep credentials and token approval codes outside the project.

```powershell
Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Format-Table Subject, NotAfter, Thumbprint
./scripts/Rivet-Release.ps1 -NotesFile ./RELEASE-NOTES.md -CertificateThumbprint '<40 hex digits>'
```

The script signs the staged application before generating update signatures and checksums. Inno Setup signs the final installer and its uninstaller. The isolated test installer stays unsigned. SignTool uses SHA-256 and an RFC 3161 timestamp. Both downloads must pass Windows signature, timestamp and publisher checks when a thumbprint is specified. If signing fails, fix the cause and use a fresh output directory. Never sign a finished package in place.

Check the publisher on the downloaded files and the installed uninstaller. [Microsoft’s SmartScreen guidance](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) explains why new files may still trigger warnings.

To preserve a previous unpublished candidate, specify a new output directory with `-Output`. Compare the manifest's `source_commit` with the reviewed Git revision. Distribute only the package built from that revision.

## Windows integration checks

The automated installer test checks all four combinations of the optional tasks without changing the desktop account. Rust tests use an in-memory registry. Verify the following in a disposable Windows 11 x64 account before publication.

1. Leave both options off. Check that a desktop folder and Win+E still open Explorer.
2. In User Preferences, select both and cancel. Verify no change. Enable each separately and confirm the state after restarting Rivet. Check a folder with spaces, a drive root, Win+E, the Recycle Bin and an Open dialog.
3. Clear both options and verify the earlier actions return. Install with both selected, then turn one off in Preferences and reinstall. Check that setup does not silently turn it on again.
4. With Win+E enabled, close every Rivet window. Check that one `RivetShortcut.exe` remains in Task Manager. Win+E should open Rivet on **This PC**. Press it again to add one **This PC** tab, then double-click a desktop folder to add a folder tab in the same window. Repeat while minimised. Try both Windows keys, hold the shortcut, and try plain E and Ctrl+Win+E. Only the exact shortcut should launch Rivet, once per press. Repeat after signing out and back in.
5. Disable Win+E and verify the helper exits and the **Rivet Win+E** startup entry disappears. Enable it again, change the folder default to another application and uninstall Rivet. Verify that the newer folder choice survives, the helper exits, and Win+E opens Explorer.
6. For upgrades from the first private installer, verify that setup removes the old Rivet Explorer launch override without enabling the new helper unless selected. Confirm an unrelated override survives.

## Publication

For a private review, leave the repository private and hold the tag and release. The updater makes unauthenticated requests, so it cannot deliver a private release. The version-specific source address becomes available when the matching tag is accessible.

After explicit release approval, publish the eight files under the matching stable tag at `c8h10n4o2-b/Rivet`. They are `RivetSetup.exe`, `Rivet.exe`, `Rivet.exe.sig`, `Rivet-trust.json`, `Rivet-trust.sig`, `Rivet-manifest.json`, `Rivet-manifest.sig` and `SHA256SUMS.txt`. The checksum list is for independent inspection. Do not reformat the signed JSON or change the executable after signing.

Link to the source for that exact tag and the MPL 2.0 text from the release page. Verify the links and downloads without an authenticated GitHub session and compare every downloaded asset with its local counterpart.

For the first public release, verify both `https://github.com/c8h10n4o2-b/Rivet/releases/latest/download/RivetSetup.exe` and `https://github.com/c8h10n4o2-b/Rivet/releases/latest/download/Rivet.exe` against the local package. Replace the [README review notice](../README.md#download) with a prominent installer link and a secondary standalone link. Keep the manual **Assets** instructions for users who want a specific release.

See [RECOVERY.md](../RECOVERY.md) for key backup, disaster recovery and rotation. Treat the entire `.rivet-signing` directory as confidential. It is excluded from source control.
