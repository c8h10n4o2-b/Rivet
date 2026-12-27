// SPDX-License-Identifier: MPL-2.0
//! Public GitHub Releases. Fixed endpoints, bounded downloads and no tokens.
use serde::Deserialize;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

pub const INSTALLED: &str = env!("CARGO_PKG_VERSION");
pub const REPO: &str = "c8h10n4o2-b/Rivet";
const NETWORK: &str = "Couldn’t reach GitHub. Check your connection and try again later.";
const INVALID: &str = "GitHub returned unexpected release information. Check the releases page.";
pub type Outcome = Result<Option<Release>, &'static str>;

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
}

#[derive(Debug)]
pub struct Release {
    pub tag: String,
    pub notes: String,
    pub signed: bool,
    pub proof: Option<crate::trust::Proof>,
}
pub fn page(release: Option<&Release>) -> String {
    let base = format!("https://github.com/{REPO}/releases");
    match release {
        Some(r) => format!("{base}/tag/{}", r.tag),
        None => base,
    }
}

pub(crate) fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.strip_prefix('v').unwrap_or(s).split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

fn parse(bytes: &[u8], installed: &str) -> Outcome {
    let m: Metadata = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let tag = m.tag_name;
    if m.draft
        || m.prerelease
        || version(&tag).ok_or(INVALID)? <= version(installed).ok_or(INVALID)?
    {
        return Ok(None);
    }
    let uploaded = |name: &str| {
        m.assets
            .iter()
            .any(|a| a.state == "uploaded" && a.name == name)
    };
    let signed = uploaded("Rivet.exe")
        && uploaded("Rivet.exe.sig")
        && crate::trust::FILES.iter().all(|n| uploaded(n));
    let mut notes = String::new();
    for line in m.body.as_deref().unwrap_or("").lines() {
        if notes.len() + line.len() > 32_000 {
            notes.push_str("… See the complete notes on GitHub.");
            break;
        }
        let line = line.trim_start_matches('#').trim_start();
        if line.starts_with("- ") || line.starts_with("* ") {
            notes.push_str("• ");
            notes.extend(line[2..].chars().filter(|c| !c.is_control()));
        } else {
            notes.extend(line.chars().filter(|c| !c.is_control()));
        }
        notes.push_str("\r\n");
    }
    if notes.trim().is_empty() {
        notes = "No release notes were provided.".into();
    }
    Ok(Some(Release {
        tag,
        notes,
        signed,
        proof: None,
    }))
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(p: *mut c_void) -> Result<Handle, &'static str> {
    if p.is_null() {
        Err(NETWORK)
    } else {
        Ok(Handle(p))
    }
}

pub fn check() -> Outcome {
    let bytes = get(
        &format!("/repos/{REPO}/releases/latest"),
        false,
        512 * 1024,
        &|_| true,
    )?;
    let Some(mut r) = parse(&bytes, INSTALLED)? else {
        return Ok(None);
    };
    if !r.signed {
        return Err(
            "This release is missing signed update files. Rivet has kept your current version.",
        );
    }
    let proof = proof(&r.tag)?;
    let verified = proof.authenticate(&r.tag, &crate::trust::state_path()?)?;
    r.notes = verified.notes.replace('\r', "").replace('\n', "\r\n");
    r.proof = Some(proof);
    Ok(Some(r))
}

fn proof(tag: &str) -> Result<crate::trust::Proof, &'static str> {
    let fetch = |i: usize, limit| {
        get(
            &format!("/{REPO}/releases/download/{tag}/{}", crate::trust::FILES[i]),
            true,
            limit,
            &|_| true,
        )
    };
    Ok(crate::trust::Proof {
        trust: fetch(0, 4096)?,
        authority: fetch(1, 64)?,
        manifest: fetch(2, 65536)?,
        signature: fetch(3, 64)?,
    })
}

pub const MAX_IMAGE: usize = 64 * 1024 * 1024;
pub fn download(
    tag: &str,
    reviewed: &crate::trust::Proof,
    progress: &dyn Fn(usize) -> bool,
) -> Result<(Vec<u8>, Vec<u8>), &'static str> {
    if version(tag).ok_or(INVALID)? <= version(INSTALLED).ok_or(INVALID)? {
        return Err(INVALID);
    }
    let current = proof(tag)?;
    let checked = current.authenticate(tag, &crate::trust::state_path()?)?;
    if &current != reviewed {
        return Err("Release metadata changed. Please reopen the update before installing.");
    }
    if !progress(0) {
        return Err("Update cancelled.");
    }
    let base = format!("/{REPO}/releases/download/{tag}/Rivet.exe");
    let signature = get(&format!("{base}.sig"), true, 64, progress)?;
    if signature.len() != 64 || !progress(0) {
        return Err("Missing signature or cancelled update.");
    }
    let image = get(&base, true, checked.size, progress)?;
    Ok((image, signature))
}

fn get(
    path: &str,
    asset: bool,
    limit: usize,
    progress: &dyn Fn(usize) -> bool,
) -> Result<Vec<u8>, &'static str> {
    let start = Instant::now();
    unsafe {
        let session = handle(WinHttpOpen(
            w!("Rivet"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 8000) == 0 {
            return Err(NETWORK);
        }
        let connection = handle(WinHttpConnect(
            session.0,
            if asset {
                w!("github.com")
            } else {
                w!("api.github.com")
            },
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let path = crate::model::wide(path);
        let req = handle(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        // Release assets redirect to GitHub’s HTTPS CDN. Metadata never redirects.
        let policy = if asset {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        };
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(
                req.0,
                if asset {
                    w!("Accept: application/octet-stream\r\n")
                } else {
                    w!("Accept: application/vnd.github+json\r\n")
                },
                u32::MAX,
                null(),
                0,
                0,
                0,
            ) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return Err(NETWORK);
        }
        let mut status: u32 = 0;
        let mut len = 4;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut len,
            null_mut(),
        ) == 0
        {
            return Err(NETWORK);
        }
        match status {
            200 => (),
            404 if asset => return Err("Release files are missing. The current version was kept."),
            404 => {
                return Err(
                    "No public release was found for Rivet. The repository or release may not be public yet.",
                );
            }
            403 | 429 => return Err("GitHub declined the request. Try again later."),
            _ => return Err(NETWORK),
        }
        let mut data = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let mut count = 0;
            if !progress(data.len()) {
                return Err("Update cancelled.");
            }
            if start.elapsed() > Duration::from_secs(if asset { 180 } else { 20 })
                || WinHttpReadData(
                    req.0,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as _,
                    &mut count,
                ) == 0
            {
                return Err(NETWORK);
            }
            if count == 0 {
                break;
            }
            if data.len() + count as usize > limit {
                return Err(INVALID);
            }
            data.extend_from_slice(&chunk[..count as usize]);
        }
        Ok(data)
    }
}

#[cfg(test)]
pub fn sample() -> Outcome {
    let [major, minor, _] = version(INSTALLED).unwrap();
    let data = serde_json::json!({
        "tag_name":format!("v{major}.{}.0", minor+1),"draft":false,"prerelease":false,
        "body":"## Navigation\n\n- Reveal the active folder in the tree as you browse.\n- Reuse recent share listings when you return to a server.\n\n## Updates\n\n- Review new releases from the title bar.\n- Choose whether to check automatically in User Preferences.\n\nSample release for interface testing.",
        "assets":[{"name":"Rivet.exe.sig","state":"uploaded"},{"name":"Rivet.exe","state":"uploaded"}]
    });
    let mut data = data;
    for name in crate::trust::FILES {
        data["assets"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name":name,"state":"uploaded"}));
    }
    parse(&serde_json::to_vec(&data).unwrap(), INSTALLED)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(tag: &str) -> serde_json::Value {
        serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false,"body":"## Changes\n- Fast folders\u{0}",
            "assets":[{"name":"Rivet.exe.sig","state":"uploaded"},{"name":"Rivet.exe","state":"uploaded","browser_download_url":"file:///other"}]})
    }
    fn read(v: &serde_json::Value) -> Outcome {
        parse(&serde_json::to_vec(v).unwrap(), "1.9.2")
    }
    #[test]
    fn stable_only() {
        for tag in ["1.9.2", "v1.9.1", "v0.99.99"] {
            assert!(read(&release(tag)).unwrap().is_none());
        }
        for field in ["draft", "prerelease"] {
            let mut m = release("v2.0.0");
            m[field] = true.into();
            assert!(read(&m).unwrap().is_none());
        }
        for tag in [
            "v1.1",
            "v2.1.1-beta",
            "v01.2.3",
            "v2.1.1/other",
            "v2.1.1?x",
            "+2.1.1",
            "v2.1.1.1",
        ] {
            assert!(read(&release(tag)).is_err());
        }
        assert!(parse(b"{}", "1.0.0").is_err());
    }
    #[test]
    fn pinned_asset_and_notes() {
        let mut m = release("v1.10.0");
        assert!(!read(&m).unwrap().unwrap().signed);
        for name in crate::trust::FILES {
            m["assets"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"name":name,"state":"uploaded"}));
        }
        let r = read(&m).unwrap().unwrap();
        assert_eq!(r.notes, "Changes\r\n• Fast folders\r\n");
        assert!(r.signed);
        m["assets"][0]["state"] = "new".into();
        assert!(!read(&m).unwrap().unwrap().signed);
        m["assets"][0]["state"] = "uploaded".into();
        m["assets"][0]["name"] = "../Rivet.exe".into();
        m["body"] = serde_json::Value::Null;
        assert!(!read(&m).unwrap().unwrap().signed);
    }
}
