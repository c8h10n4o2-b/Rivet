// SPDX-License-Identifier: MPL-2.0
//! Root-signed release authority, with a persisted lower bound on trust epochs.
use crate::{model, signature, updates};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const FILES: [&str; 4] = [
    "Rivet-trust.json",
    "Rivet-trust.sig",
    "Rivet-manifest.json",
    "Rivet-manifest.sig",
];
const ROOT: &[u8; 72] = include_bytes!("root-public.bin");
const INITIAL: &[u8] = include_bytes!("../trust/Rivet-trust.json");
const AUTHORITY: &[u8] = include_bytes!("../trust/Rivet-trust.sig");
const BAD: &str =
    "The release signature is invalid or its metadata does not match. Update blocked.";
const TIME: &str =
    "Update authorisation is expired or not yet valid. Check the clock and try again.";
const OLD: &str = "This release uses a retired signing key or conflicting authorisation.";
const STORAGE: &str = "Couldn’t record the trusted key version. Check settings folder permissions.";
type Checked<T> = Result<T, &'static str>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Proof {
    pub trust: Vec<u8>,
    pub authority: Vec<u8>,
    pub manifest: Vec<u8>,
    pub signature: Vec<u8>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Authority {
    schema: u32,
    repository: String,
    epoch: u64,
    issued: u64,
    expires: u64,
    key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    repository: String,
    epoch: u64,
    tag: String,
    target: String,
    artifact: String,
    size: usize,
    sha256: String,
    source_commit: String,
    notes: String,
}
pub struct Verified {
    pub size: usize,
    pub notes: String,
    digest: [u8; 32],
    key: [u8; 72],
}
fn hex<const N: usize>(s: &str) -> Checked<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| BAD)?;
    }
    Ok(out)
}
fn signed<T: serde::de::DeserializeOwned>(
    key: &[u8; 72],
    purpose: &str,
    record: &[u8],
    sig: &[u8],
) -> Checked<T> {
    let mut data = format!("Rivet/{purpose}/v1/").into_bytes();
    data.extend_from_slice(record);
    signature::verify_message(key, &data, sig).map_err(|_| BAD)?;
    serde_json::from_slice(record).map_err(|_| BAD)
}

static PORTABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
pub fn configure(portable: bool) {
    let _ = PORTABLE.set(portable);
}
pub fn state_path() -> Checked<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| STORAGE)?;
    state_for(&exe, *PORTABLE.get().ok_or(STORAGE)?)
}
pub fn state_for(exe: &Path, portable: bool) -> Checked<PathBuf> {
    let settings = if portable {
        exe.to_owned()
    } else {
        model::settings(false)
    };
    let name = u64::from_le_bytes(signature::sha256(ROOT)?[..8].try_into().unwrap());
    Ok(settings.with_file_name(format!("Rivet-trust-{name:016x}")))
}

// The embedded record is the minimum for a fresh installation. Keep an
// append-only record per accepted epoch. A torn or conflicting entry fails closed.
fn remember(path: &Path, epoch: u64, record: &[u8]) -> Checked<()> {
    let initial: Authority = signed(ROOT, "trust", INITIAL, AUTHORITY)?;
    if epoch < initial.epoch || (epoch == initial.epoch && record != INITIAL) {
        return Err(OLD);
    }
    fs::create_dir_all(path).map_err(|_| STORAGE)?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path.join("lock"))
        .map_err(|_| STORAGE)?;
    guard.try_lock().map_err(|_| STORAGE)?;
    for entry in fs::read_dir(path).map_err(|_| STORAGE)? {
        let name = entry.map_err(|_| STORAGE)?.file_name();
        if let Ok(n) = name.to_string_lossy().parse::<u64>()
            && n > epoch
        {
            return Err(OLD);
        }
    }
    let file = path.join(epoch.to_string());
    let digest = signature::sha256(record)?;
    match fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&file)
    {
        Ok(mut out) => out
            .write_all(&digest)
            .and_then(|_| out.sync_all())
            .map_err(|_| STORAGE)?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if fs::read(&file).map_err(|_| STORAGE)? != digest {
                return Err(OLD);
            }
        }
        Err(_) => return Err(STORAGE),
    }
    Ok(())
}
impl Proof {
    fn authority(&self, path: &Path, now: u64) -> Checked<(u64, [u8; 72])> {
        if self.trust.len() > 4096 {
            return Err(BAD);
        }
        let a: Authority = signed(ROOT, "trust", &self.trust, &self.authority)?;
        if a.schema != 1 || a.repository != updates::REPO || a.epoch == 0 {
            return Err(BAD);
        }
        if a.issued > now + 300
            || a.expires <= now
            || a.expires <= a.issued
            || a.expires - a.issued > 366 * 86400
        {
            return Err(TIME);
        }
        let key = hex(&a.key)?;
        // Remember an authenticated revocation even if a later manifest is invalid.
        remember(path, a.epoch, &self.trust)?;
        Ok((a.epoch, key))
    }
    pub fn authenticate(&self, tag: &str, path: &Path) -> Checked<Verified> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| TIME)?
            .as_secs();
        let (epoch, key) = self.authority(path, now)?;
        if self.manifest.len() > 65536 {
            return Err(BAD);
        }
        let m: Manifest = signed(&key, "manifest", &self.manifest, &self.signature)?;
        if m.schema != 1
            || m.epoch != epoch
            || m.repository != updates::REPO
            || m.tag != tag
            || m.target != "windows-x64"
            || m.artifact != "Rivet.exe"
            || m.size == 0
            || m.size > updates::MAX_IMAGE
            || m.notes.len() > 32000
            || m.notes.contains('\0')
            || hex::<20>(&m.source_commit).is_err()
        {
            return Err(BAD);
        }
        Ok(Verified {
            key,
            size: m.size,
            digest: hex(&m.sha256)?,
            notes: m.notes,
        })
    }
    pub fn verify(&self, tag: &str, image: &[u8], sig: &[u8], path: &Path) -> Checked<()> {
        let m = self.authenticate(tag, path)?;
        if image.len() != m.size || signature::sha256(image)? != m.digest {
            return Err(BAD);
        }
        signature::verify_image(&m.key, tag, image, sig)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local release package"]
    fn signed_build_metadata() {
        let p = PathBuf::from(std::env::var_os("RIVET_VERIFY_EXE").unwrap());
        let read = |i: usize| fs::read(p.with_file_name(FILES[i])).unwrap();
        let mut proof = Proof {
            trust: read(0),
            authority: read(1),
            manifest: read(2),
            signature: read(3),
        };
        let tag = format!("v{}", updates::INSTALLED);
        let d = std::env::temp_dir().join(format!("rivet-trust-package-{}", std::process::id()));
        fs::create_dir(&d).unwrap();
        let sig = fs::read(p.with_extension("exe.sig")).unwrap();
        proof
            .verify(&tag, &fs::read(&p).unwrap(), &sig, &d)
            .unwrap();
        assert!(proof.authenticate("v999.0.0", &d).is_err());
        proof.manifest[1] ^= 1;
        assert!(proof.authenticate(&tag, &d).is_err());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn root_and_expiry() {
        let mut p = Proof {
            trust: INITIAL.into(),
            authority: AUTHORITY.into(),
            manifest: vec![],
            signature: vec![],
        };
        let a: Authority = signed(ROOT, "trust", INITIAL, AUTHORITY).unwrap();
        let d = std::env::temp_dir().join(format!("rivet-trust-test-{}", std::process::id()));
        fs::create_dir(&d).unwrap();
        assert_eq!(
            p.authority(&d, a.issued).unwrap().1,
            *include_bytes!("release-public.bin")
        );
        assert_eq!(p.authority(&d, a.expires).unwrap_err(), TIME);
        assert_eq!(remember(&d, a.epoch, b"changed").unwrap_err(), OLD);
        remember(&d, a.epoch + 1, b"later").unwrap();
        assert_eq!(p.authority(&d, a.issued).unwrap_err(), OLD);
        p.trust[0] ^= 1;
        assert_eq!(p.authority(&d, a.issued).unwrap_err(), BAD);
        fs::remove_dir_all(d).unwrap();
    }
}
