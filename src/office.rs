// SPDX-License-Identifier: MPL-2.0
//! Supervise only Rivet's own disposable broker. Never terminate Office.
mod host;
use crate::{
    preview::Output,
    search::{Row, Stop},
};
use std::{
    io::{Read, Write},
    os::windows::{ffi::OsStrExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::null_mut,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc::Sender,
    },
    thread::sleep,
    time::{Duration, Instant},
};

const SWITCH: &str = "--rivet-office-preview-host";
const MISSING: i32 = 10;
const UNAVAILABLE: i32 = 11;
const BLOCKED: i32 = 12;
const OFFLINE: i32 = 13;
const LARGE: i32 = 14;
const ACTIVATE: i32 = 15;
const SITE: i32 = 16;
const INIT: i32 = 17;
const WINDOW: i32 = 18;
const RENDER: i32 = 19;
const DENIED: i32 = 20;

pub fn dispatch() {
    if std::env::args_os().nth(1).is_some_and(|a| a == SWITCH) {
        std::process::exit(host::main());
    }
}
fn handler(kind: &str) -> Option<(&'static str, u128)> {
    Some(match kind {
        "DOC" | "DOCX" => (
            "{84F66100-FF7C-4FB4-B0C0-02CD7FB668FE}",
            0x84f66100_ff7c_4fb4_b0c0_02cd7fb668fe,
        ),
        "XLS" | "XLSX" => (
            "{00020827-0000-0000-C000-000000000046}",
            0x00020827_0000_0000_c000_000000000046,
        ),
        "PPT" | "PPTX" => (
            "{65235197-874B-4A07-BDC5-E65EA825B718}",
            0x65235197_874b_4a07_bdc5_e65ea825b718,
        ),
        _ => return None,
    })
}
pub fn supports(row: &Row) -> bool {
    !row.dir && handler(&row.kind).is_some()
}

fn pipe_open(pipe: &impl AsRawHandle) -> Option<u32> {
    let mut available = 0;
    let ok = unsafe {
        windows_sys::Win32::System::Pipes::PeekNamedPipe(
            pipe.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut available,
            null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

// A file operation in any Ctrl+N window must release Office and media previews
// before touching a selected source, a batch, or a destination.
static PAUSES: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub struct Pause;
impl Drop for Pause {
    fn drop(&mut self) {
        PAUSES.fetch_sub(1, SeqCst);
    }
}
pub fn pause() -> Result<Pause, String> {
    PAUSES.fetch_add(1, SeqCst);
    let guard = Pause;
    let deadline = Instant::now() + Duration::from_secs(4);
    while ACTIVE.load(SeqCst) > 0 {
        if Instant::now() >= deadline {
            return Err("A preview is still releasing its file. Please retry.".into());
        }
        sleep(Duration::from_millis(20));
    }
    Ok(guard)
}
pub(crate) struct Active;
pub(crate) fn paused() -> bool {
    PAUSES.load(SeqCst) > 0
}
pub(crate) fn try_activate() -> Option<Active> {
    ACTIVE.fetch_add(1, SeqCst);
    let guard = Active;
    (!paused()).then_some(guard)
}
impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, SeqCst);
    }
}

fn message(code: i32) -> &'static str {
    match code {
        OFFLINE => "Online only • make the file available locally to preview it.",
        MISSING => "File no longer available.",
        UNAVAILABLE => "Microsoft Office previewer unavailable or disabled.",
        BLOCKED => "Office preview skipped • file origin or access restrictions.",
        LARGE => "Office preview skipped • file exceeds 64 MiB.",
        ACTIVATE => "The registered Office previewer could not start.",
        DENIED => "Windows denied access to the Office previewer.",
        SITE => "Office preview could not connect to the pane.",
        INIT => "Office could not read this file for preview.",
        WINDOW => "Office could not display the preview in this pane.",
        RENDER => "Office declined this preview. The file may be protected.",
        _ => "Office preview unavailable.",
    }
}

pub fn supervise(row: &Row, hwnd: usize, stop: &Stop, tx: &Sender<Output>) -> Output {
    if row.cloud == "Online only" {
        return Output::Note(message(OFFLINE));
    }
    loop {
        if stop.load(SeqCst) {
            return Output::Note("");
        }
        if PAUSES.load(SeqCst) > 0 {
            sleep(Duration::from_millis(60));
            continue;
        }
        let Some(_guard) = try_activate() else {
            continue;
        };
        match launch(&row.path, hwnd, stop, tx) {
            Ok(None) if stop.load(SeqCst) => return Output::Note(""),
            Ok(None) => {
                let _ = tx.send(Output::OfficeStatus("Waiting for file operation…"));
            }
            Ok(Some(note)) => return Output::Note(note),
            Err(_) => return Output::Note("Rivet could not start its Office preview host."),
        }
    }
}
fn launch(
    path: &Path,
    hwnd: usize,
    stop: &Stop,
    tx: &Sender<Output>,
) -> std::io::Result<Option<&'static str>> {
    let words: Vec<_> = path.as_os_str().encode_wide().collect();
    if words.is_empty() || words.len() > 32767 {
        return Ok(Some(message(MISSING)));
    }
    let mut child = Command::new(std::env::current_exe()?)
        .arg(SWITCH)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    let mut data = Vec::with_capacity(16 + 2 * words.len());
    data.extend((hwnd as u64).to_le_bytes());
    data.extend(std::process::id().to_le_bytes());
    data.extend((words.len() as u32).to_le_bytes());
    for v in words {
        data.extend(v.to_le_bytes());
    }
    let mut deadline = Instant::now() + Duration::from_secs(12);
    let mut ready = false;
    let result = if input.write_all(&data).is_err() {
        Some(message(MISSING))
    } else {
        loop {
            if stop.load(SeqCst) || PAUSES.load(SeqCst) > 0 {
                break None;
            }
            if let Ok(Some(status)) = child.try_wait() {
                return Ok(Some(message(status.code().unwrap_or(-1))));
            }
            if pipe_open(&output).is_some_and(|n| n > 0) {
                let mut buf = [0; 64];
                if output.read(&mut buf).is_ok_and(|n| n > 0) {
                    if !ready {
                        let _ = tx.send(Output::OfficeStatus(""));
                        ready = true;
                    }
                    deadline = Instant::now() + Duration::from_secs(6);
                }
            }
            if Instant::now() >= deadline {
                break Some("Office preview timed out.");
            }
            sleep(Duration::from_millis(if ready { 80 } else { 30 }));
        }
    };
    drop(input);
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until {
        if let Ok(Some(_)) = child.try_wait() {
            return Ok(result);
        }
        sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_supported_office_extensions() {
        for ext in ["DOC", "DOCX", "PPT", "PPTX", "XLS", "XLSX"] {
            let (id, cls) = handler(ext).unwrap();
            assert_eq!(format!("{{{:?}}}", windows::core::GUID::from_u128(cls)), id);
        }
        for ext in ["DOCM", "PPTM", "XLSM", "XLSB", "PDF", "LNK", ""] {
            assert!(handler(ext).is_none());
        }
        let old: crate::model::Preferences = serde_json::from_str(r#"{"size":24}"#).unwrap();
        assert!(old.office);
        assert_eq!(old.size, 24);
    }

    #[test]
    fn selection_respects_offline_and_operation_guards() {
        let dir = std::env::temp_dir().join(format!("rivet-office-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("Rivet 你好.docx");
        fs::write(&path, b"").unwrap();
        let stop = Stop::default();
        let mut rows = vec![];
        crate::search::list(&dir, &stop, |r| rows.push(r)).unwrap();
        fs::remove_file(&path).unwrap();
        fs::remove_dir(dir).unwrap();
        let mut row = rows.remove(0);
        let (tx, _) = std::sync::mpsc::channel();
        assert!(supports(&row));
        row.cloud = "Online only";
        assert!(matches!(supervise(&row,0,&stop,&tx),Output::Note(n) if n==message(OFFLINE)));
        row.cloud = "";
        let one = pause().unwrap();
        let two = pause().unwrap();
        drop(one);
        assert_eq!(PAUSES.load(SeqCst), 1);
        stop.store(true, SeqCst);
        assert!(matches!(supervise(&row, 0, &stop, &tx), Output::Note("")));
        drop(two);
        assert_eq!(PAUSES.load(SeqCst), 0);
    }
}
