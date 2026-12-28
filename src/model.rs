// SPDX-License-Identifier: MPL-2.0
use serde::{Deserialize, Serialize};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::*;

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
pub fn os(s: &[u16]) -> OsString {
    OsString::from_wide(s.split(|x| *x == 0).next().unwrap())
}
pub fn ext(p: &Path) -> PathBuf {
    let v: Vec<_> = p
        .as_os_str()
        .encode_wide()
        .map(|c| if c == 47 { 92 } else { c })
        .collect();
    if !p.is_absolute() || v.starts_with(&[92, 92, 63, 92]) {
        return p.into();
    }
    let mut q = if v.starts_with(&[92, 92]) {
        OsString::from(r"\\?\UNC\")
    } else {
        OsString::from(r"\\?\")
    };
    q.push(OsString::from_wide(if v.starts_with(&[92, 92]) {
        &v[2..]
    } else {
        &v
    }));
    q.into()
}
pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(Into::into)
        .unwrap_or_else(|| PathBuf::from(r"C:\"))
}
// Shell namespace identifier, never passed to filesystem operations. Unlike
// the display label, this cannot collide with a real folder named "This PC".
pub const THIS_PC: &str = "shell:MyComputerFolder";
pub fn this_pc(p: &Path) -> bool {
    p.as_os_str() == THIS_PC
}
pub fn address(p: &Path) -> &OsStr {
    if this_pc(p) {
        OsStr::new("This PC")
    } else {
        p.as_os_str()
    }
}
pub fn drive_root(p: &Path) -> bool {
    use std::path::{Component, Prefix};
    p.parent().is_none()
        && p.is_absolute()
        && matches!(p.components().next(), Some(Component::Prefix(c))
            if matches!(c.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}
pub fn drives() -> impl Iterator<Item = PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z')
        .filter(move |letter| mask & (1 << (letter - b'A')) != 0)
        .map(|letter| PathBuf::from(format!("{}:\\", letter as char)))
}
pub fn label(p: &Path) -> String {
    if this_pc(p) {
        return "This PC".into();
    }
    p.file_name()
        .or_else(|| crate::network::share(p).map(|(_, name)| name))
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
mod path16 {
    use super::*;
    pub fn serialize<S: serde::Serializer>(p: &Path, s: S) -> Result<S::Ok, S::Error> {
        p.as_os_str().encode_wide().collect::<Vec<_>>().serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<PathBuf, D::Error> {
        let v = Vec::<u16>::deserialize(d)?;
        let p = PathBuf::from(OsString::from_wide(&v));
        if v.contains(&0)
            || (!this_pc(&p) && !p.is_absolute() && crate::network::server(&p).is_none())
        {
            return Err(serde::de::Error::custom("Invalid path"));
        }
        Ok(p)
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Tab {
    #[serde(with = "path16")]
    pub path: PathBuf,
    pub pin: bool,
    #[serde(skip)]
    pub back: Vec<PathBuf>,
    #[serde(skip)]
    pub next: Vec<PathBuf>,
    #[serde(skip)]
    pub query: String,
    #[serde(skip)]
    pub recursive: bool,
}
impl Tab {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            pin: false,
            back: vec![],
            next: vec![],
            query: String::new(),
            recursive: false,
        }
    }
    pub fn go(&mut self, p: PathBuf) {
        if self.path != p {
            self.back.push(std::mem::replace(&mut self.path, p));
            self.next.clear();
            if self.back.len() > 128 {
                self.back.remove(0);
            }
        }
        self.query.clear()
    }
    pub fn history(&mut self, forward: bool) {
        let (a, b) = if forward {
            (&mut self.next, &mut self.back)
        } else {
            (&mut self.back, &mut self.next)
        };
        if let Some(p) = a.pop() {
            b.push(std::mem::replace(&mut self.path, p));
            self.query.clear()
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub enum FileView {
    ExtraLarge,
    Large,
    Medium,
    Small,
    List,
    #[default]
    Details,
    Tiles,
    Content,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Layout {
    pub device: String,
    pub pos: [i32; 4],
    pub source_dpi: i32,
    pub position_px: [i32; 4],
    pub column_px: [i32; 6],
    pub max: bool,
    pub tree: i32,
    pub columns: [i32; 6],
    pub order: [i32; 6],
    pub preview: bool,
    pub show_content: bool,
    pub pane_width: i32,
    pub view: FileView,
    pub sort: usize,
    pub desc: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            device: String::new(),
            pos: [72, 60, 1120, 700],
            source_dpi: 0,
            position_px: [0; 4],
            column_px: [0; 6],
            max: false,
            tree: 216,
            columns: [305, 105, 110, 165, 44, 300],
            order: [0, 1, 2, 3, 4, 5],
            preview: false,
            show_content: false,
            pane_width: 320,
            view: FileView::Details,
            sort: 0,
            desc: false,
        }
    }
}
impl Layout {
    pub fn rect(&self, work: [i32; 4], dpi: i32) -> [i32; 4] {
        let [left, top, right, bottom] = work;
        let [x, y, w, h] = if dpi == self.source_dpi {
            self.position_px.map(|v| v.clamp(-100000, 100000))
        } else {
            self.pos.map(|v| (v.clamp(-100000, 100000) * dpi + 48) / 96)
        };
        let w = w.max(520).min(right - left);
        let h = h.max(320).min(bottom - top);
        [
            (left + x).clamp(left, right - w),
            (top + y).clamp(top, bottom - h),
            w,
            h,
        ]
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Config {
    #[serde(default)]
    pub version: u32,
    pub preferences: Preferences,
    pub shortcuts: Vec<Shortcut>,
    pub layout: Layout,
    pub locked: bool,
    pub restore: bool,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub defaults: Vec<Tab>,
    pub default_active: usize,
    pub favourites: Vec<Shortcut>,
    pub theme: u8,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 3,
            preferences: Preferences::default(),
            shortcuts: standard_shortcuts(),
            layout: Layout::default(),
            locked: false,
            restore: true,
            tabs: vec![Tab::new(home())],
            active: 0,
            defaults: vec![],
            default_active: 0,
            favourites: vec![],
            theme: 0,
        }
    }
}
impl Config {
    pub fn read(p: &Path) -> io::Result<Self> {
        let mut s: Self = match fs::read(p) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e),
        };
        if !s.restore {
            s.tabs = s.defaults.clone();
            s.active = s.default_active
        }
        if s.tabs.is_empty() {
            s.tabs.push(Tab::new(home()))
        }
        s.active = s.active.min(s.tabs.len() - 1);
        s.preferences.sanitise();
        for q in s.shortcuts.iter_mut().chain(&mut s.favourites) {
            if q.title.is_empty() {
                q.title = label(&q.path)
            }
            q.color &= 0xffffff;
        }
        let l = &mut s.layout;
        if s.version < 2 && l.columns[4] == 120 {
            l.columns[4] = 44;
            l.column_px[4] = (44 * l.source_dpi.clamp(0, 960) + 48) / 96;
        }
        s.version = s.version.max(3);
        l.tree = l.tree.clamp(100, 16000);
        l.pane_width = l.pane_width.clamp(160, 16000);
        l.sort = l.sort.min(5);
        l.columns = l.columns.map(|v| v.clamp(0, 4000));
        l.columns[0] = l.columns[0].max(90);
        let mut check = l.order;
        check.sort();
        if check != [0, 1, 2, 3, 4, 5] {
            l.order = Layout::default().order
        }
        Ok(s)
    }
    pub fn save(&mut self, p: &Path, layout: Layout, explicit: bool) -> io::Result<()> {
        if explicit || !self.locked {
            self.layout = layout
        }
        if explicit {
            self.defaults = self.tabs.clone();
            self.default_active = self.active
        }
        fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)?;
        let result = (|| {
            f.write_all(&serde_json::to_vec(self)?)?;
            f.sync_all()?;
            drop(f);
            if unsafe {
                MoveFileExW(
                    wide(&tmp).as_ptr(),
                    wide(p).as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}
pub fn settings(portable: bool) -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    if portable || exe.with_extension("portable").exists() {
        exe.with_file_name("rivet.json")
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| home().into()))
            .join("Rivet/rivet.json")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn this_pc_is_a_virtual_root() {
        use crate::network::{parent, resolve};
        let pc = Path::new(THIS_PC);
        assert_eq!(parent(pc), None);
        assert_eq!(label(pc), "This PC");
        assert_eq!(resolve(Some(pc), Path::new("..")).unwrap(), pc);
        assert!(resolve(Some(pc), Path::new("relative")).is_err());
        let root = resolve(Some(pc), Path::new(r"C:\")).unwrap();
        assert!(drive_root(&root));
        assert!(!drive_root(Path::new(r"\\server\share")));
        assert_eq!(resolve(Some(&root), Path::new("This PC")).unwrap(), pc);
        assert!(!this_pc(Path::new(r"C:\This PC")));
        let tab = Tab::new(pc.into());
        let restored: Tab = serde_json::from_slice(&serde_json::to_vec(&tab).unwrap()).unwrap();
        assert_eq!(restored.path, pc);
    }
    #[test]
    fn separators() {
        assert_eq!(
            ext(Path::new("C:/abc/def")).as_os_str(),
            OsStr::new(r"\\?\C:\abc\def")
        )
    }
    #[test]
    fn unc() {
        assert_eq!(
            ext(Path::new(r"\\server\share\夜")),
            Path::new(r"\\?\UNC\server\share\夜")
        )
    }
    #[test]
    fn fractional_restore() {
        let l = Layout {
            source_dpi: 144,
            position_px: [41, 37, 1001, 753],
            ..Default::default()
        };
        assert_eq!(l.rect([-1800, 0, 0, 1080], 144), [-1759, 37, 1001, 753]);
        assert_eq!(l.rect([0, 0, 1600, 900], 96), [72, 60, 1120, 700]);
    }
    #[test]
    fn fit() {
        let mut l = Layout::default();
        l.pos = [4000, 1000, 900, 500];
        assert_eq!(l.rect([-1280, 0, 0, 720], 144), [-1280, 0, 1280, 720])
    }
    #[test]
    fn history() {
        let mut t = Tab::new(home());
        t.go(r"C:\abc".into());
        t.history(false);
        assert_eq!(t.path, home());
        t.history(true);
        assert_eq!(t.path, Path::new(r"C:\abc"))
    }
    #[test]
    fn preview_file_type_preferences() {
        use crate::preview_types::{GROUPS, OFFICE};
        let mut prefs: Preferences = serde_json::from_str(r#"{"office":false}"#).unwrap();
        let mut seen = std::collections::HashSet::new();
        for &ext in GROUPS.iter().flat_map(|types| types.iter()) {
            assert!(seen.insert(ext));
            assert_eq!(prefs.previews(ext), !OFFICE.contains(&ext));
        }
        prefs.office = true;
        prefs.preview_excluded = vec!["docx".into(), "JPG".into(), "jpg".into(), "exe".into()];
        prefs.sanitise();
        let saved = serde_json::to_string(&prefs).unwrap();
        let restored: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.preview_excluded, ["DOCX", "JPG"]);
        for ext in ["DOCX", "JPG", "EXE", "DOCM", "XLSM", "PPTM", ""] {
            assert!(!restored.previews(ext));
        }
        for ext in ["DOC", "XLSX", "PPTX", "TXT", "JPEG", "PDF", "CSS"] {
            assert!(restored.previews(ext));
        }
    }

    #[test]
    fn legacy_and_personalisation() {
        let p = std::env::temp_dir().join(format!("rivet-prefs-{}.json", std::process::id()));
        let mut original = Config::default();
        original.layout.columns[4] = 120;
        original.layout.source_dpi = 144;
        let mut data = serde_json::to_value(original).unwrap();
        let favourite = home().join("Studio");
        data["favourites"] = serde_json::to_value(vec![Tab::new(favourite.clone())]).unwrap();
        for key in ["preferences", "shortcuts", "version"] {
            data.as_object_mut().unwrap().remove(key);
        }
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&p)
            .unwrap()
            .write_all(&serde_json::to_vec(&data).unwrap())
            .unwrap();
        let mut s = Config::read(&p).unwrap();
        assert_eq!(s.layout.columns[4], 44);
        assert_eq!(s.layout.column_px[4], 66);
        assert_eq!(s.shortcuts.len(), 5);
        assert_eq!(s.favourites, vec![Shortcut::folder(favourite)]);
        s.favourites[0].icon = 4;
        s.favourites[0].color = 0x445566;
        s.shortcuts[0].icon = 7;
        s.shortcuts[0].color = 0x654321;
        s.preferences.size = 32;
        s.preferences.interface.name = "Arial".into();
        s.preferences.list.points = 14;
        s.layout.columns[4] = 120;
        s.layout.column_px[4] = 180;
        s.locked = true;
        s.save(&p, Layout::default(), false).unwrap();
        let restored = Config::read(&p).unwrap();
        assert_eq!(restored.layout.columns[4], 120);
        assert_eq!(s.preferences, restored.preferences);
        assert_eq!(s.shortcuts, restored.shortcuts);
        assert_eq!(s.favourites, restored.favourites);
        fs::remove_file(p).unwrap()
    }
    #[test]
    fn persistence() {
        let p = std::env::temp_dir().join(format!("rivet-test-{}.json", std::process::id()));
        assert!(!p.exists());
        let mut s = Config::default();
        s.tabs[0].path.push(OsString::from_wide(&[0xd800, 45]));
        s.locked = true;
        s.save(&p, Layout::default(), true).unwrap();
        let original = s.tabs[0].path.clone();
        s.tabs[0].path = home();
        let mut l = Layout::default();
        l.tree = 600;
        s.save(&p, l.clone(), false).unwrap();
        let read = Config::read(&p).unwrap();
        assert_eq!(read.layout.tree, 216);
        assert_eq!(read.tabs[0].path, home());
        s.restore = false;
        s.save(&p, l, false).unwrap();
        assert_eq!(Config::read(&p).unwrap().tabs[0].path, original);
        fs::remove_file(p).unwrap();
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Font {
    pub name: String,
    pub points: i32,
    pub weight: i32,
    pub italic: bool,
}
impl Default for Font {
    fn default() -> Self {
        Self {
            name: "Segoe UI".into(),
            points: 10,
            weight: 400,
            italic: false,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Preferences {
    pub interface: Font,
    pub list: Font,
    pub size: i32,
    pub quick: bool,
    pub office: bool,
    pub autoplay: bool,
    pub updates: bool,
    pub preview_excluded: Vec<String>,
}
pub const SIZES: [i32; 5] = [16, 20, 24, 28, 32];
impl Default for Preferences {
    fn default() -> Self {
        Self {
            interface: Font::default(),
            list: Font::default(),
            size: 16,
            quick: true,
            office: true,
            autoplay: false,
            updates: true,
            preview_excluded: Vec::new(),
        }
    }
}
impl Preferences {
    pub fn previews(&self, kind: &str) -> bool {
        use crate::preview_types::{GROUPS, OFFICE};
        GROUPS.iter().any(|exts| exts.contains(&kind))
            && (self.office || !OFFICE.contains(&kind))
            && !self.preview_excluded.iter().any(|x| x == kind)
    }

    pub fn sanitise(&mut self) {
        for ext in &mut self.preview_excluded {
            ext.make_ascii_uppercase();
        }
        self.preview_excluded.retain(|x| {
            crate::preview_types::GROUPS
                .iter()
                .any(|types| types.contains(&x.as_str()))
        });
        self.preview_excluded.sort_unstable();
        self.preview_excluded.dedup();
        for f in [&mut self.interface, &mut self.list] {
            if f.name.is_empty() || f.name.contains('\0') || f.name.encode_utf16().count() > 31 {
                f.name = "Segoe UI".into()
            }
            f.points = f.points.clamp(8, 24);
            f.weight = f.weight.clamp(100, 1000)
        }
        if !SIZES.contains(&self.size) {
            self.size = 16
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Shortcut {
    #[serde(with = "path16")]
    pub path: PathBuf,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: usize,
    #[serde(default = "brass")]
    pub color: u32,
    // v0.2 reads favourites as pinned/unpinned tabs. Keep its required field.
    #[serde(default, rename = "pin")]
    legacy_pin: bool,
}
fn brass() -> u32 {
    0x29a1dc
}
impl Shortcut {
    pub fn folder(path: PathBuf) -> Self {
        Self {
            title: label(&path),
            path,
            icon: 0,
            color: brass(),
            legacy_pin: false,
        }
    }
}
pub fn standard_shortcuts() -> Vec<Shortcut> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    let mut v = vec![Shortcut {
        title: "Home".into(),
        path: home(),
        icon: 1,
        color: 0x3797cb,
        legacy_pin: false,
    }];
    for (name, id, icon, color) in [
        ("Desktop", FOLDERID_Desktop, 2, 0xcf8e3c),
        ("Documents", FOLDERID_Documents, 3, 0xc98742),
        ("Downloads", FOLDERID_Downloads, 4, 0x7da540),
        ("Pictures", FOLDERID_Pictures, 5, 0xbc69a2),
    ] {
        let path = unsafe {
            SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None)
                .ok()
                .map(|p| {
                    let path = PathBuf::from(OsString::from_wide(p.as_wide()));
                    CoTaskMemFree(Some(p.0.cast()));
                    path
                })
        }
        .unwrap_or_else(|| home().join(name));
        v.push(Shortcut {
            title: name.into(),
            legacy_pin: false,
            path,
            icon,
            color,
        });
    }
    v
}
