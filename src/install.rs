// SPDX-License-Identifier: MPL-2.0
//! The old, trusted binary acts as a temporary helper. Session data goes
//! over inherited pipes only. Never accept a destination or command from a URL.
use crate::{
    model::{self, Config, Layout, wide},
    trust, updates,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::Cryptography::*,
    Storage::FileSystem::*,
    System::{Pipes::PeekNamedPipe, Threading::*, WindowsProgramming::DRIVE_REMOTE},
    UI::WindowsAndMessaging::*,
};

const APPLY: &str = "--rivet-apply";
const RESUME: &str = "--rivet-resume";
const MAX_PLAN: usize = 32 * 1024 * 1024;
const MANUAL: &str = "Rivet needs a writable local folder and the name Rivet.exe. Use the GitHub release page for a manual update.";
const FAILED: &str = "Couldn’t prepare the update. Check folder permissions and close other Rivet processes, then try again.";
const WAIT: Duration = Duration::from_secs(30);

#[derive(Serialize, Deserialize)]
struct History {
    back: Vec<Vec<u16>>,
    next: Vec<Vec<u16>>,
    query: String,
    recursive: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Window {
    layout: Layout,
    tabs: Vec<model::Tab>,
    active: usize,
    history: Vec<History>,
}
impl Window {
    pub fn capture(config: &Config, layout: Layout) -> Self {
        let paths = |list: &[PathBuf]| {
            list.iter()
                .map(|p| p.as_os_str().encode_wide().collect())
                .collect()
        };
        let history = config
            .tabs
            .iter()
            .map(|t| History {
                back: paths(&t.back),
                next: paths(&t.next),
                query: t.query.clone(),
                recursive: t.recursive,
            })
            .collect();
        Self {
            layout,
            tabs: config.tabs.clone(),
            active: config.active,
            history,
        }
    }
    pub fn restore(self, config: &mut Config) -> Layout {
        let paths = |list: Vec<Vec<u16>>| {
            list.into_iter()
                .map(|p| PathBuf::from(std::ffi::OsString::from_wide(&p)))
                .collect()
        };
        config.tabs = self.tabs;
        config.active = self.active;
        for (tab, h) in config.tabs.iter_mut().zip(self.history) {
            tab.back = paths(h.back);
            tab.next = paths(h.next);
            tab.query = h.query;
            tab.recursive = h.recursive;
        }
        self.layout
    }
}
#[derive(Serialize, Deserialize)]
pub struct Session {
    pub windows: Vec<Window>,
    pub portable: bool,
    pub active: usize,
    id: u64,
    helper: u32,
    version: String,
    pub rollback: bool,
}
impl Session {
    pub fn new(windows: Vec<Window>, portable: bool, active: usize) -> Self {
        Self {
            windows,
            portable,
            active,
            id: 0,
            helper: 0,
            version: String::new(),
            rollback: false,
        }
    }
}
#[derive(Serialize, Deserialize)]
struct Plan {
    pid: u32,
    tag: String,
    sig: Vec<u8>,
    proof: trust::Proof,
    session: Session,
}

fn stage(exe: &Path, id: u64) -> PathBuf {
    exe.with_file_name(format!(".rivet-update-{id:016x}"))
}

pub(crate) fn same_process(pid: u32, exe: &Path) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::FromRawHandle;
    unsafe {
        let h = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if h.is_null() {
            return None;
        }
        let handle = std::os::windows::io::OwnedHandle::from_raw_handle(h);
        let mut name = vec![0; 32768];
        let mut n = name.len() as u32;
        if QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut n) != 0
            && model::os(&name).eq_ignore_ascii_case(exe.as_os_str())
        {
            Some(handle)
        } else {
            None
        }
    }
}

fn cleanup(dir: &Path) {
    for name in ["next.exe", "helper.exe"] {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_dir(dir);
}
fn create_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(data)?;
    f.sync_all()
}
fn protected(path: &Path) -> io::Result<(File, Vec<u8>)> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(updates::MAX_IMAGE as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > updates::MAX_IMAGE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((file, bytes))
}

// Length-framed pipes let the sender withhold a final commit until both
// parties have checked their prerequisites. Broken pipes mean cancel.
fn read_frame<T: serde::de::DeserializeOwned>() -> io::Result<T> {
    let mut n = [0; 4];
    io::stdin().read_exact(&mut n)?;
    let size = u32::from_le_bytes(n) as usize;
    if size > MAX_PLAN {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; size];
    io::stdin().read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn ready() -> io::Result<()> {
    io::stdout().write_all(b"R")?;
    io::stdout().flush()?;
    let mut ok = [0];
    io::stdin().read_exact(&mut ok)?;
    if ok != *b"Y" {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}
fn send(child: &mut Child) -> io::Result<()> {
    child.stdin.take().unwrap().write_all(b"Y")
}
fn launch(exe: &Path, arg: &str, data: &impl Serialize) -> io::Result<Child> {
    let bytes = serde_json::to_vec(data)?;
    if bytes.len() > MAX_PLAN {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut child = Command::new(exe)
        .arg(arg)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let writer = thread::spawn(move || {
        input.write_all(&(bytes.len() as u32).to_le_bytes())?;
        input.write_all(&bytes)?;
        Ok::<_, io::Error>(input)
    });
    let start = Instant::now();
    while start.elapsed() < WAIT {
        let output = child.stdout.as_mut().unwrap();
        let mut count = 0;
        if unsafe {
            PeekNamedPipe(
                output.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut count,
                std::ptr::null_mut(),
            )
        } == 0
        {
            break;
        }
        if count != 0 {
            let mut reply = [0];
            if output.read_exact(&mut reply).is_ok()
                && reply == *b"R"
                && let Ok(Ok(input)) = writer.join()
            {
                child.stdin = Some(input);
                return Ok(child);
            }
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    // Only the unpublished child launched above, still waiting for our commit.
    let _ = child.kill();
    let _ = child.wait();
    Err(io::ErrorKind::TimedOut.into())
}

pub struct Prepared {
    child: Child,
    dir: PathBuf,
    committed: bool,
}
impl Prepared {
    pub fn commit(mut self) -> io::Result<()> {
        send(&mut self.child)?;
        self.committed = true;
        Ok(())
    }
}
impl Drop for Prepared {
    fn drop(&mut self) {
        if !self.committed {
            drop(self.child.stdin.take());
            let dir = self.dir.clone();
            let _ = thread::Builder::new().spawn(move || {
                for _ in 0..30 {
                    cleanup(&dir);
                    if !dir.exists() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            });
        }
    }
}
pub fn prepare(
    tag: String,
    proof: trust::Proof,
    mut session: Session,
    progress: &dyn Fn(usize) -> bool,
) -> Result<Prepared, &'static str> {
    let exe = std::env::current_exe().map_err(|_| MANUAL)?;
    if !exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Rivet.exe"))
        || unsafe { GetDriveTypeW(wide(exe.ancestors().last().ok_or(MANUAL)?).as_ptr()) }
            == DRIVE_REMOTE
    {
        return Err(MANUAL);
    }
    let (image, sig) = updates::download(&tag, &proof, progress)?;
    proof.verify(&tag, &image, &sig, &trust::state_path()?)?;
    if !progress(usize::MAX) {
        return Err("Update cancelled.");
    }
    let mut nonce = [0u8; 8];
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            nonce.as_mut_ptr(),
            8,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err(FAILED);
    }
    session.id = u64::from_le_bytes(nonce);
    let dir = stage(&exe, session.id);
    fs::create_dir(&dir).map_err(|_| MANUAL)?;
    let result = (|| -> io::Result<Child> {
        let helper = dir.join("helper.exe");
        create_file(&dir.join("next.exe"), &image)?;
        let old = fs::read(&exe)?;
        create_file(&helper, &old)?;
        let (_guard, copy) = protected(&helper)?;
        if copy != old {
            return Err(io::ErrorKind::InvalidData.into());
        }
        launch(
            &helper,
            APPLY,
            &Plan {
                pid: std::process::id(),
                tag,
                sig,
                proof,
                session,
            },
        )
    })();
    match result {
        Ok(child) => Ok(Prepared {
            child,
            dir,
            committed: false,
        }),
        Err(_) => {
            cleanup(&dir);
            Err(FAILED)
        }
    }
}

fn replace(target: &Path, source: &Path, backup: Option<&Path>) -> io::Result<()> {
    let backup = backup.map(|p| wide(model::ext(p)));
    let ok = unsafe {
        ReplaceFileW(
            wide(model::ext(target)).as_ptr(),
            wide(model::ext(source)).as_ptr(),
            backup.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn restart(exe: &Path, session: &Session, expected: &[u8]) -> io::Result<()> {
    let (_lock, bytes) = protected(exe)?;
    if bytes != expected {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut child = launch(exe, RESUME, session)?;
    send(&mut child)
}
fn helper() -> io::Result<()> {
    let Plan {
        pid,
        tag,
        sig,
        proof,
        mut session,
    } = read_frame()?;
    let own = std::env::current_exe()?;
    let dir = own.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let exe = dir.with_file_name("Rivet.exe");
    let invalid = io::ErrorKind::InvalidData;
    if stage(&exe, session.id) != dir
        || own != dir.join("helper.exe")
        || updates::version(&tag).ok_or(invalid)?
            <= updates::version(updates::INSTALLED).ok_or(invalid)?
    {
        return Err(invalid.into());
    }
    let parent = same_process(pid, &exe).ok_or(invalid)?;
    let next = dir.join("next.exe");
    let backup = dir.join("previous.exe");
    let old = fs::read(&own)?;
    if fs::read(&exe)? != old || backup.exists() {
        return Err(invalid.into());
    }
    let (lock, image) = protected(&next)?;
    let state = trust::state_for(&exe, session.portable).map_err(|_| invalid)?;
    proof
        .verify(&tag, &image, &sig, &state)
        .map_err(|_| invalid)?;
    session.helper = std::process::id();
    session.version = tag.trim_start_matches('v').to_owned();
    ready()?;
    if unsafe { WaitForSingleObject(parent.as_raw_handle(), 30_000) } != WAIT_OBJECT_0 {
        report("The original Rivet process is still running. Update cancelled.");
        return Ok(());
    }
    drop(lock);
    let result = (|| -> io::Result<()> {
        if fs::read(&exe)? != old {
            return Err(invalid.into());
        }
        replace(&exe, &next, Some(&backup))?;
        restart(&exe, &session, &image)
    })();
    if result.is_ok() {
        let _ = fs::remove_file(&backup);
        return Ok(());
    }
    // ReplaceFileW may leave the original at either name. Never overwrite an
    // unrelated file, even if another installer ran at the same time.
    let restore = (|| -> io::Result<()> {
        match fs::read(&exe) {
            Ok(current) if current == old => (),
            Ok(current) if current == image && fs::read(&backup)? == old => {
                replace(&exe, &backup, None)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && fs::read(&backup)? == old => {
                fs::rename(&backup, &exe)?;
            }
            _ => return Err(invalid.into()),
        }
        session.rollback = true;
        session.version = updates::INSTALLED.into();
        restart(&exe, &session, &old)
    })();
    if restore.is_err() {
        report(&format!(
            "Update failed and Rivet could not restart automatically. Check the original file and the recovery folder:\n{}",
            dir.display()
        ));
    }
    Ok(())
}
fn report(text: &str) {
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(text).as_ptr(),
            wide("Rivet update").as_ptr(),
            MB_ICONERROR,
        );
    }
}

pub fn dispatch() -> Option<Session> {
    let arg = std::env::args_os().nth(1)?;
    if arg == APPLY {
        std::process::exit(if helper().is_ok() { 0 } else { 1 });
    }
    if arg != RESUME {
        return None;
    }
    let Ok(session) = read_frame::<Session>() else {
        std::process::exit(1)
    };
    let Ok(exe) = std::env::current_exe() else {
        std::process::exit(1)
    };
    if same_process(session.helper, &stage(&exe, session.id).join("helper.exe")).is_none()
        || session.version != updates::INSTALLED
        || session.windows.is_empty()
        || session.active >= session.windows.len()
        || session.windows.iter().any(|w| {
            w.active >= w.tabs.len() || w.layout.sort >= 6 || w.tabs.len() != w.history.len()
        })
    {
        std::process::exit(1);
    }
    Some(session)
}

pub fn acknowledge(session: &Session) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let dir = stage(&exe, session.id);
    let handle =
        same_process(session.helper, &dir.join("helper.exe")).ok_or(io::ErrorKind::InvalidInput)?;
    ready()?;
    let _ = thread::Builder::new().spawn(move || {
        if unsafe { WaitForSingleObject(handle.as_raw_handle(), 30_000) } == WAIT_OBJECT_0 {
            cleanup(&dir);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_live_tabs_without_changing_defaults() {
        let mut cfg = Config {
            locked: true,
            restore: false,
            ..Default::default()
        };
        let mut tab = model::Tab::new(PathBuf::from(r"C:\Files\資料"));
        tab.go(PathBuf::from(r"C:\Files\New"));
        tab.go(PathBuf::from(r"C:\Files\Next"));
        tab.history(false);
        tab.pin = true;
        tab.query = "*.pdf".into();
        tab.recursive = true;
        cfg.tabs = vec![tab.clone()];
        let layout = Layout {
            tree: 440,
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&Window::capture(&cfg, layout)).unwrap();
        cfg.tabs.clear();
        let live: Window = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(live.restore(&mut cfg).tree, 440);
        assert_eq!(cfg.layout.tree, Layout::default().tree);
        assert!(cfg.locked && !cfg.restore && cfg.defaults.is_empty());
        let resumed = &cfg.tabs[0];
        assert!(resumed.pin && resumed.recursive);
        assert_eq!(resumed.query, tab.query);
        assert_eq!(resumed.path, tab.path);
        assert_eq!(resumed.next, tab.next);
        assert_eq!(resumed.back, tab.back);
    }
}
