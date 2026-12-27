// SPDX-License-Identifier: MPL-2.0
//! Detached IEEE-P1363 signature matching scripts/sign-release.ps1.
//! CNG verifies the pinned release key. No private material is shipped.
use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Cryptography::*;

#[cfg(test)]
const PUBLIC: &[u8; 72] = include_bytes!("release-public.bin");
const INVALID: &str = "The release signature is invalid. Rivet has kept your current version.";

pub fn sha256(bytes: &[u8]) -> Result<[u8; 32], &'static str> {
    let mut hash = [0; 32];
    let size = bytes.len().try_into().map_err(|_| INVALID)?;
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            bytes.as_ptr(),
            size,
            hash.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return Err(INVALID);
    }
    Ok(hash)
}

#[cfg(test)]
pub fn verify(tag: &str, image: &[u8], sig: &[u8]) -> Result<(), &'static str> {
    verify_image(PUBLIC, tag, image, sig)
}
pub fn verify_image(
    public: &[u8; 72],
    tag: &str,
    image: &[u8],
    signature: &[u8],
) -> Result<(), &'static str> {
    let [major, minor, patch] = crate::updates::version(tag).ok_or(INVALID)?;
    if signature.len() != 64 || image.is_empty() || image.len() > crate::updates::MAX_IMAGE {
        return Err(INVALID);
    }
    let mut message = format!("Rivet/windows-x64/v1/v{major}.{minor}.{patch}/").into_bytes();
    message.extend_from_slice(&sha256(image)?);
    verify_message(public, &message, signature)
}
pub fn verify_message(
    public: &[u8; 72],
    message: &[u8],
    signature: &[u8],
) -> Result<(), &'static str> {
    if signature.len() != 64 || &public[..8] != b"ECS1\x20\0\0\0" {
        return Err(INVALID);
    }
    let digest = sha256(message)?;
    let mut key = null_mut();
    unsafe {
        if BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            null_mut(),
            BCRYPT_ECCPUBLIC_BLOB,
            &mut key,
            public.as_ptr(),
            public.len() as _,
            0,
        ) != 0
        {
            return Err("Windows could not load the Rivet release key.");
        }
        let status =
            BCryptVerifySignature(key, null(), digest.as_ptr(), 32, signature.as_ptr(), 64, 0);
        BCryptDestroyKey(key);
        if status != 0 {
            return Err(INVALID);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_unsigned() {
        for sig in [vec![], vec![0; 64], vec![1; 65]] {
            assert!(verify("v1.0.0", b"MZ", &sig).is_err());
        }
    }
    #[test]
    #[ignore = "supply a signed local release via RIVET_VERIFY_EXE"]
    fn signed_build() {
        let p = std::path::PathBuf::from(std::env::var_os("RIVET_VERIFY_EXE").unwrap());
        let mut image = std::fs::read(&p).unwrap();
        let sig = std::fs::read(p.with_extension("exe.sig")).unwrap();
        verify(crate::updates::INSTALLED, &image, &sig).unwrap();
        assert!(verify("v9999.0.0", &image, &sig).is_err());
        image[0] ^= 1;
        assert!(verify(crate::updates::INSTALLED, &image, &sig).is_err());
    }
}
