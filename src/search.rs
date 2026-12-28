// SPDX-License-Identifier: MPL-2.0
use crate::{model::*, network};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    ptr::null,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*, Storage::FileSystem::*, System::Time::FileTimeToSystemTime,
};
pub type Stop = Arc<AtomicBool>;
pub type Rows = Vec<Arc<Row>>;
#[derive(Debug)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    pub lower: String,
    pub dir: bool,
    pub size: u64,
    pub kind: String,
    pub modified: u64,
    pub date: String,
    pub cloud: &'static str,
    pub descend: bool,
}
pub fn cloud(a: u32, tag: u32) -> &'static str {
    if a & (FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
        | FILE_ATTRIBUTE_RECALL_ON_OPEN)
        != 0
    {
        "Online only"
    } else if a & FILE_ATTRIBUTE_PINNED != 0 {
        "Pinned"
    } else if a & FILE_ATTRIBUTE_UNPINNED != 0 || is_cloud(tag) {
        "Local / synced"
    } else {
        ""
    }
}
fn is_cloud(tag: u32) -> bool {
    tag & 0xffff0fff == 0x9000001a
}
impl Row {
    fn drive(path: PathBuf) -> Self {
        use windows_sys::Win32::System::WindowsProgramming::*;
        let root = wide(&path);
        let kind = match unsafe { GetDriveTypeW(root.as_ptr()) } {
            DRIVE_FIXED => "Local disk",
            DRIVE_REMOTE => "Network drive",
            DRIVE_REMOVABLE => "Removable drive",
            DRIVE_CDROM => "Optical drive",
            DRIVE_RAMDISK => "RAM disk",
            _ => "Drive",
        };
        // Avoid probing optical media or waking remote servers to draw the list.
        let mut volume = [0u16; 261];
        if kind == "Local disk" {
            unsafe {
                GetVolumeInformationW(
                    root.as_ptr(),
                    volume.as_mut_ptr(),
                    volume.len() as u32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                );
            }
        }
        let volume = os(&volume);
        let title = if volume.is_empty() {
            kind
        } else {
            volume.to_str().unwrap_or(kind)
        };
        let name = format!("{title} ({}:)", root[0] as u8 as char);
        Self {
            path,
            lower: name.to_lowercase(),
            name,
            dir: true,
            size: 0,
            kind: kind.into(),
            modified: 0,
            date: String::new(),
            cloud: "",
            descend: false,
        }
    }
    fn share(parent: &Path, name: OsString) -> Self {
        let path = parent.join(&name);
        let name = name.to_string_lossy().into_owned();
        Self {
            path,
            lower: name.to_lowercase(),
            name,
            dir: true,
            size: 0,
            kind: "Network share".into(),
            modified: 0,
            date: String::new(),
            cloud: "",
            descend: false,
        }
    }
    fn from(parent: &Path, d: &WIN32_FIND_DATAW, name: OsString) -> Self {
        let path = parent.join(&name);
        let name = name.to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let a = d.dwFileAttributes;
        let dir = a & FILE_ATTRIBUTE_DIRECTORY != 0;
        let kind = if dir {
            "Folder".into()
        } else {
            path.extension()
                .map(|v| v.to_string_lossy().to_uppercase())
                .unwrap_or_else(|| "File".into())
        };
        let t = d.ftLastWriteTime;
        let modified = (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        let mut local = FILETIME::default();
        let mut st = SYSTEMTIME::default();
        unsafe {
            FileTimeToLocalFileTime(&t, &mut local);
            FileTimeToSystemTime(&local, &mut st);
        }
        let date = format!(
            "{:04}-{:02}-{:02}  {:02}:{:02}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute
        );
        Self {
            path,
            name,
            lower,
            dir,
            size: (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64,
            kind,
            modified,
            date,
            cloud: cloud(a, d.dwReserved0),
            descend: dir && (a & FILE_ATTRIBUTE_REPARSE_POINT == 0 || is_cloud(d.dwReserved0)),
        }
    }
    pub fn cell(&self, i: usize) -> String {
        match i {
            0 => self.name.clone(),
            1 if self.dir => String::new(),
            1 => bytes(self.size),
            2 => self.kind.clone(),
            3 => self.date.clone(),
            4 => self.cloud.into(),
            _ => match self.path.parent() {
                Some(dir) => dir.display().to_string(),
                None => network::parent(&self.path)
                    .unwrap_or_default()
                    .display()
                    .to_string(),
            },
        }
    }
}
pub fn bytes(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB", "PB"] {
        if v < 1024. {
            return if unit == "B" {
                format!("{n} B")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1024.
    }
    n.to_string()
}
struct Find(HANDLE);
impl Drop for Find {
    fn drop(&mut self) {
        unsafe {
            FindClose(self.0);
        }
    }
}
fn first(p: &Path, d: &mut WIN32_FIND_DATAW) -> io::Result<Find> {
    let w = wide(ext(p));
    for flags in [FIND_FIRST_EX_LARGE_FETCH, 0] {
        let h = unsafe {
            FindFirstFileExW(
                w.as_ptr(),
                FindExInfoBasic,
                d as *mut _ as _,
                FindExSearchNameMatch,
                null(),
                flags,
            )
        };
        if h != INVALID_HANDLE_VALUE {
            return Ok(Find(h));
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(87) || flags == 0 {
            return Err(e);
        }
    }
    unreachable!()
}
pub fn list(p: &Path, stop: &AtomicBool, mut f: impl FnMut(Row)) -> io::Result<()> {
    if this_pc(p) {
        for drive in drives() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            f(Row::drive(drive));
        }
        return Ok(());
    }
    #[cfg(test)]
    if p.starts_with(r"\\rivet-test.invalid\Shared files") {
        return Ok(());
    }
    if let Some(host) = network::server(p) {
        return network::shares(host, stop, |name| f(Row::share(p, name)));
    }
    let mut d = WIN32_FIND_DATAW::default();
    let h = match first(&p.join("*"), &mut d) {
        Err(e) if e.raw_os_error() == Some(2) => return Ok(()),
        r => r?,
    };
    while !stop.load(Ordering::Relaxed) {
        let n = os(&d.cFileName);
        if n != "." && n != ".." {
            f(Row::from(p, &d, n))
        }
        if unsafe { FindNextFileW(h.0, &mut d) } == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(18) {
                return Err(err);
            }
            break;
        }
    }
    Ok(())
}
fn wildcard(pattern: &str, text: &str) -> bool {
    if !pattern.contains(['*', '?']) {
        return text.contains(pattern);
    }
    let p: Vec<_> = pattern.chars().collect();
    let t: Vec<_> = text.chars().collect();
    let (mut i, mut j, mut star, mut retry) = (0, 0, None, 0);
    while j < t.len() {
        match p.get(i) {
            Some('*') => {
                i += 1;
                star = Some(i);
                retry = j
            }
            Some(c) if *c == '?' || *c == t[j] => {
                i += 1;
                j += 1
            }
            _ => {
                if let Some(s) = star {
                    i = s;
                    retry += 1;
                    j = retry
                } else {
                    return false;
                }
            }
        }
    }
    p[i..].iter().all(|c| *c == '*')
}
fn size(s: &str) -> Option<u64> {
    let s = s.trim_end_matches('b');
    let n = s.trim_end_matches(['k', 'm', 'g', 't']);
    let f = match &s[n.len()..] {
        "" => 1,
        "k" => 1024,
        "m" => 1 << 20,
        "g" => 1 << 30,
        "t" => 1u64 << 40,
        _ => return None,
    };
    n.parse::<u64>().ok()?.checked_mul(f)
}
#[derive(Default, Clone)]
struct Query {
    term: String,
    content: String,
    ext: String,
    min: Option<u64>,
    max: Option<u64>,
    after: String,
    before: String,
}
impl Query {
    fn parse(s: &str) -> Result<Self, String> {
        let mut q = Self::default();
        let mut words = vec![];
        let s = s.to_lowercase();
        for t in s.split_whitespace() {
            if let Some(v) = t.strip_prefix("ext:") {
                q.ext = v.trim_start_matches('.').into()
            } else if let Some(v) = t.strip_prefix("content:") {
                q.content = v.into()
            } else if let Some(v) = t.strip_prefix("size>") {
                q.min = Some(size(v).ok_or("Use size>10mb")?)
            } else if let Some(v) = t.strip_prefix("size<") {
                q.max = Some(size(v).ok_or("Use size<10mb")?)
            } else if let Some(v) = t.strip_prefix("after:") {
                q.after = v.into()
            } else if let Some(v) = t.strip_prefix("before:") {
                q.before = v.into()
            } else {
                words.push(t)
            }
        }
        q.term = words.join(" ");
        Ok(q)
    }
    fn matches(&self, r: &Row) -> bool {
        (self.ext.is_empty() || (!r.dir && r.lower.ends_with(&format!(".{}", self.ext))))
            && self.min.is_none_or(|m| r.size > m)
            && self.max.is_none_or(|m| r.size < m)
            && (self.after.is_empty() || r.date >= self.after)
            && (self.before.is_empty() || r.date < self.before)
            && wildcard(&self.term, &r.lower)
    }
}
pub enum Update {
    Batch(Rows),
    Indexed(Rows),
    Index(bool),
    Progress(usize),
    Done(Rows, Option<Arc<Rows>>, String),
}
pub struct Job {
    pub stop: Stop,
    pub rx: Receiver<Update>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
fn sort(rows: &mut Rows, col: usize, desc: bool) {
    rows.sort_unstable_by(|a, b| {
        b.dir.cmp(&a.dir).then_with(|| {
            let c = match col {
                1 => a.size.cmp(&b.size),
                2 => a.kind.cmp(&b.kind),
                3 => a.modified.cmp(&b.modified),
                4 => a.cloud.cmp(b.cloud),
                5 => a.path.parent().cmp(&b.path.parent()),
                _ => a.lower.cmp(&b.lower),
            }
            .then(a.lower.cmp(&b.lower))
            .then_with(|| a.path.cmp(&b.path));
            if desc { c.reverse() } else { c }
        })
    })
}
static INDEX_BUSY: AtomicBool = AtomicBool::new(false);
#[derive(Clone)]
struct Publisher {
    tx: SyncSender<Update>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl Publisher {
    fn send(&self, u: Update) -> Result<(), mpsc::SendError<Update>> {
        let notify = matches!(&u, Update::Done(..) | Update::Indexed(_))
            || matches!(&u,Update::Batch(r) if r.len()==1);
        self.tx.send(u)?;
        if notify {
            (self.wake)()
        }
        Ok(())
    }
}
fn indexed(root: PathBuf, q: Query, tx: Publisher, stop: Stop, col: usize, desc: bool) {
    let content = !q.content.is_empty();
    let mut rows = Rows::new();
    if INDEX_BUSY.swap(true, Ordering::AcqRel) {
        let _ = tx.send(if content {
            Update::Done(rows, None, "Index busy • retry content search".into())
        } else {
            Update::Index(false)
        });
        return;
    }
    let ok = crate::index::lookup(
        &root,
        if content { &q.content } else { &q.term },
        content,
        &stop,
        |p| {
            if let Some(parent) = p.parent() {
                let mut d = WIN32_FIND_DATAW::default();
                if first(&p, &mut d).is_ok() {
                    let r = Row::from(parent, &d, os(&d.cFileName));
                    if q.matches(&r) {
                        rows.push(Arc::new(r));
                        if rows.len() == 1 || rows.len() % 64 == 0 {
                            let _ = tx.send(Update::Indexed(
                                rows[rows.len()
                                    - if rows.len() == 1 {
                                        1
                                    } else if rows.len() == 64 {
                                        63
                                    } else {
                                        64
                                    }..]
                                    .to_vec(),
                            ));
                        }
                    }
                }
            }
        },
    )
    .is_ok();
    INDEX_BUSY.store(false, Ordering::Release);
    if content {
        sort(&mut rows, col, desc);
        let _ = tx.send(Update::Done(
            rows,
            None,
            if ok {
                "Content • indexed locations only"
            } else {
                "Content index unavailable or incomplete"
            }
            .into(),
        ));
    } else {
        let _ = tx.send(Update::Index(ok));
    }
}
#[cfg(test)]
pub fn start(
    root: PathBuf,
    text: String,
    recursive: bool,
    col: usize,
    desc: bool,
    cache: Option<Arc<Rows>>,
) -> Job {
    start_notifying(root, text, recursive, col, desc, cache, || {})
}
pub fn start_notifying(
    root: PathBuf,
    text: String,
    recursive: bool,
    col: usize,
    desc: bool,
    cache: Option<Arc<Rows>>,
    wake: impl Fn() + Send + Sync + 'static,
) -> Job {
    let (tx, rx) = mpsc::sync_channel(12);
    let tx = Publisher {
        tx,
        wake: Arc::new(wake),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let job = Job {
        stop: stop.clone(),
        rx,
    };
    std::thread::spawn(move || {
        let q = match Query::parse(&text) {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send(Update::Done(vec![], None, e));
                return;
            }
        };
        let server = network::server(&root).is_some();
        let pc = this_pc(&root);
        if (server || pc) && !q.content.is_empty() {
            let _ = tx.send(Update::Done(
                vec![],
                None,
                if pc {
                    "Open a drive to search file contents"
                } else {
                    "Open a share to search file contents"
                }
                .into(),
            ));
            return;
        }
        let deep = !pc && !server && recursive && !text.trim().is_empty();
        if !q.content.is_empty() {
            indexed(root, q, tx, stop, col, desc);
            return;
        }
        if deep && !q.term.is_empty() {
            let (p, t, s, query) = (root.clone(), tx.clone(), stop.clone(), q.clone());
            std::thread::spawn(move || indexed(p, query, t, s, col, desc));
        }
        let mut rows = Rows::new();
        let mut all = Rows::new();
        let mut errors = 0;
        let mut first_error = String::new();
        let mut skipped = 0;
        let mut todo = vec![root];
        let mut n = 0;
        let mut sent = 0;
        let mut last = Instant::now();
        let mut accept = |r: Arc<Row>| {
            n += 1;
            if q.matches(&r) {
                rows.push(r)
            }
            if (rows.len() == 1 && sent == 0)
                || rows.len() - sent >= 512
                || last.elapsed() >= Duration::from_millis(48)
            {
                let msg = if sent < rows.len() {
                    Update::Batch(rows[sent..].to_vec())
                } else {
                    Update::Progress(n)
                };
                sent = rows.len();
                last = Instant::now();
                if tx.send(msg).is_err() {
                    stop.store(true, Ordering::Relaxed)
                }
            }
        };
        if let Some(c) = &cache {
            for r in c.iter() {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                accept(r.clone())
            }
        } else {
            while let Some(dir) = todo.pop() {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Err(e) = list(&dir, &stop, |r| {
                    if deep && r.dir {
                        if r.descend {
                            todo.push(r.path.clone())
                        } else {
                            skipped += 1
                        }
                    }
                    let r = Arc::new(r);
                    if !deep {
                        all.push(r.clone())
                    }
                    accept(r)
                }) {
                    errors += 1;
                    if errors == 1 {
                        first_error = if server {
                            e.to_string()
                        } else {
                            format!("{} — {e}", dir.display())
                        }
                    }
                }
            }
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if sent < rows.len() {
            let _ = tx.send(Update::Batch(rows[sent..].to_vec()));
        }
        sort(&mut rows, col, desc);
        let mut msg = if pc {
            format!("This PC • {n} drive{}", if n == 1 { "" } else { "s" })
        } else if server {
            if errors > 0 {
                format!(r"Cannot list shares • {first_error} • Try a full \\server\share path")
            } else if n == 0 {
                r"No visible shares • Try a full \\server\share path".into()
            } else {
                format!(
                    "Server • {n} visible share{}{}",
                    if n == 1 { "" } else { "s" },
                    if cache.is_some() {
                        " • Cached · F5 to refresh"
                    } else {
                        ""
                    }
                )
            }
        } else if deep {
            format!("Disk scan • {n} checked")
        } else {
            format!("Folder • {n} items")
        };
        if skipped > 0 {
            msg += &format!(" • {skipped} links skipped")
        }
        if !server && errors > 0 {
            msg += &format!(" • {errors} inaccessible • {first_error}")
        }
        let _ = tx.send(Update::Done(
            rows,
            if deep || errors > 0 || n > 100000 {
                None
            } else {
                Some(cache.unwrap_or_else(|| Arc::new(all)))
            },
            msg,
        ));
    });
    job
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patterns() {
        assert!(wildcard("*.jp?", "夜.jpg"));
        assert!(wildcard("abb", "cabbage"));
        assert!(!wildcard("a?", "a"));
        assert_eq!(size("2mb"), Some(2097152))
    }
    #[test]
    fn placeholders() {
        assert_eq!(
            cloud(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, 0),
            "Online only"
        );
        assert!(is_cloud(0x9000301a));
        assert!(!is_cloud(0xa0000003))
    }
}
#[cfg(test)]
#[test]
#[ignore = "manual benchmark on a synthetic Rivet fixture"]
fn benchmark() {
    let root = std::env::current_dir().unwrap().join("fixtures/large");
    assert!(root.join("needle-0.txt").is_file());
    let now = Instant::now();
    let mut indexed = 0;
    let probe = crate::index::lookup(&root, "needle", false, &AtomicBool::new(false), |_| {
        indexed += 1
    });
    println!("Index {:?}, {indexed} rows in {:?}", probe, now.elapsed());
    let mut cached = None;
    for (text, deep) in [("", false), ("needle", false), ("needle*.txt", true)] {
        let now = Instant::now();
        let j = start(
            root.clone(),
            text.into(),
            deep,
            0,
            false,
            if deep { None } else { cached.clone() },
        );
        let mut first = None;
        loop {
            match j.rx.recv_timeout(Duration::from_secs(15)).unwrap() {
                Update::Batch(_) => {
                    first.get_or_insert(now.elapsed());
                }
                Update::Done(v, c, m) => {
                    cached = c;
                    println!(
                        "{text:?} {} first {:?}, complete {:?}, {m}",
                        v.len(),
                        first,
                        now.elapsed()
                    );
                    assert_eq!(v.len(), if text.is_empty() { 20000 } else { 200 });
                    break;
                }
                _ => {}
            }
        }
    }
    let j = start(root, "*".into(), true, 0, false, None);
    while !matches!(j.rx.recv().unwrap(), Update::Batch(_)) {}
    j.stop.store(true, Ordering::Relaxed);
    let now = Instant::now();
    loop {
        match j.rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Update::Done(..)) => panic!("expected partial"),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => panic!("no cancellation"),
            _ => {}
        }
    }
    println!("Stopped after first batch in {:?}", now.elapsed());
}
