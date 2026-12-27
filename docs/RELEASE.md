# Release checklist

## Before signing

1. Confirm the Cargo version and [release notes](../RELEASE-NOTES.md). Build from a clean Windows x64 checkout with Rust, LLVM-MinGW, Git and PowerShell 7.2 or newer.
2. Run `cargo fetch --locked` if dependencies are missing. Use `.\scripts\Rivet-Notices.ps1 -Check` to compare the embedded notices with the locked dependencies and release toolchain. If a licence or toolchain changed, review its distribution terms, run the script without `-Check` and commit the reviewed diff. The script reads Rust's installed documentation and the LLVM-MinGW distribution.
3. Check that the active signing authority covers the release, the encrypted recovery copies are intact and the signing workstation has its user-protected release key. Never initialise a replacement signer to work around a missing key.
4. Run the [desktop tests](../QUALIFICATION.md) with synthetic files. In **About Rivet and licences**, check the version, source address and both text panels.

## Signing a release

Use PowerShell 7.2 or later with the Windows development environment loaded and a clean checkout. Commit the intended source and release notes before preparing the package.

```powershell
.\scripts\Rivet-Release.ps1 -NotesFile .\RELEASE-NOTES.md
```

This runs tests, builds x64 Windows Rivet, signs the binary and manifest, checks the package with the native verifier and leaves seven files under `dist\Rivet-<version>`. It never pushes, tags or publishes. Keep the Windows product version, Cargo version and GitHub tag in sync. Use a new version for each published build.

To preserve a previous unpublished candidate, specify a new output directory with `-Output`. Compare the manifest's `source_commit` with the reviewed Git revision. Distribute only the package built from that revision.

## Publication

For a private review, leave the repository private and hold the tag and release. The updater makes unauthenticated requests, so it cannot deliver a private release. The version-specific source address becomes available when the matching tag is accessible.

After explicit release approval, publish the seven files under the matching stable tag at `c8h10n4o2-b/Rivet`. They are `Rivet.exe`, `Rivet.exe.sig`, `Rivet-trust.json`, `Rivet-trust.sig`, `Rivet-manifest.json`, `Rivet-manifest.sig` and `SHA256SUMS.txt`. The checksum list is for independent inspection. Do not reformat the signed JSON or change the executable after signing.

Link to the source for that exact tag and the MPL 2.0 text from the release page. Verify the links and downloads without an authenticated GitHub session and compare every downloaded asset with its local counterpart.

For the first public release, verify `https://github.com/c8h10n4o2-b/Rivet/releases/latest/download/Rivet.exe` against the signed package. Once it works, replace the review notice in the [README Download section](../README.md#download) with that link. Keep the manual **Assets** instructions for users who want a specific release.

See [RECOVERY.md](../RECOVERY.md) for key backup, disaster recovery and rotation. Treat the entire `.rivet-signing` directory as confidential. It is excluded from source control.
