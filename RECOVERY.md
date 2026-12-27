# Rivet signing and recovery

## What to protect

The root key authorises a release signer. The active signer creates the detached signatures for the executable and its release manifest. The public root, current public signer and signed trust records belong in Git. Private keys, passwords and vault data must stay out of repositories, release assets, issue reports and logs.

The first trust record expires on 27 December 2027 at 11:16:58 UTC. Plan renewal well in advance. The exact deadline for a later record is the Unix timestamp in `trust/Rivet-trust.json`. Offline file browsing remains available after expiry.

## Backup checklist

1. Keep the Windows user-protected signing file `.rivet-signing/release.dpapi` on the signing workstation. Its portability is limited. It is insufficient by itself for disaster recovery.
2. Preserve the four files in `.rivet-signing/recovery` on two independently held encrypted offline devices. These include encrypted PKCS#8 backups named `release.p8e` and `root.p8e` plus their public key files. Keep a trusted copy of the recovery tools and independently recorded public key fingerprints. Never send this folder to GitHub.
3. Each encrypted backup uses an independent 32-byte random password encoded as Base64. The password manager entries start with **Project Rivet** and identify the key role and first 12 digits of its public SHA-256 fingerprint. Keep a separate emergency path to your vault. Do not store passwords beside the encrypted backups.
4. Confirm the copied files match the originals with `Get-FileHash`. Test recovery from one copy on an isolated trusted Windows machine. Only after verifying independent copies should you remove the encrypted root backup from the online workstation. The root is not offline until that step is complete.
5. Repeat a recovery drill at least twice a year and after key rotation. Verify a test signature with the independently trusted public key.

## Restore a lost Windows profile

For a backup held in separate role folders, use the release folder with `-ReleaseOnly` to recover the signer. For a full test, assemble the four encrypted and public files in a clean directory on trusted encrypted media. Compare the public fingerprints with independent records. A checksum match confirms that the copy is intact. Only the signing challenge tests whether the password and private key work together. A network copy remains online while the server is reachable.

On a trusted Windows machine, use a verified checkout matching the backup. Use PowerShell 7.2 or later. Verify the public fingerprints against your independent records before running any tool. Enter passwords only in the secure local prompts. Substitute the path of the mounted backup.

```powershell
.\scripts\Rivet-Recovery.ps1 Test -Directory E:\Rivet
.\scripts\Rivet-Recovery.ps1 Restore -Directory E:\Rivet
```

Test checks the public identity and a fresh signature for both roles. Add `-ReleaseOnly` when only the signer is needed. Restore creates a fresh user-protected release key without overwriting an existing file. It never installs the root key. Use `-Destination` for an isolated drill. When ready, verify a local package with the public key and native updater before publishing.

## Renew or replace a signer

For renewal, mount the encrypted root backup on a trusted offline computer with the latest reviewed public records. For a different signer, first create the new release key in an isolated directory containing only the trusted scripts and an empty `src` folder. Run `sign-release.ps1 -Initialize` and `Rivet-Recovery.ps1 Prepare -ReleaseOnly` there. Back up the new signer before activating it. Use a verified, unlocked Bitwarden CLI scoped to the correct HTTPS vault to run `Rivet-Recovery.ps1 Store -ReleaseOnly -Bitwarden <client> -Server <server>`. It creates the private entry, syncs, verifies it and removes the pending password file. Log out afterwards.

With the latest trusted record and the original root backup, run

```powershell
.\scripts\Rivet-Trust.ps1 -Directory E:\Rivet -Output .\.rivet-signing\next-trust -ReleasePublic E:\NewSigner\release-public.bin
```

Omit `-ReleasePublic` for renewal with the same signer. This signs a record with a higher epoch. Never sign two different records with the same epoch. Review the output, replace the two public trust records together, and update the public signer in `src` plus the private signer in the protected signing environment. Leave the root public key unchanged. A new release signed with the replacement key is accepted by old clients that trust this root. Verify the transition on a disposable installed copy.

If a signer is compromised, suspend publication and secure the distribution account. Authorise a fresh key on a trusted machine. Older clients remain at risk until they see a newer valid authority record or their earlier authority expires. If the root is compromised or a malicious release ran, use an independent trusted recovery channel. A signed update alone cannot repair a compromised installation.
