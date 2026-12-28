// SPDX-License-Identifier: MPL-2.0
//! Window callbacks answer synchronous display requests. All mutations are
//! queued and applied by the outer pump, including during nested Shell loops.
#![allow(unsafe_op_in_unsafe_fn)]
mod about;
mod divider;
mod launch;
mod pane;
mod playback;
use pane::*;
use playback::*;
mod preferences;
mod shell_menu;
mod theme;
mod toolbar;
mod tree;
mod updater;
mod views;
use crate::{
    clipboard,
    model::*,
    network,
    ops::{self, Action},
    search::{self, Rows, Stop, Update},
};
use std::{
    cell::RefCell,
    collections::{HashSet, VecDeque},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};
use toolbar::*;
use views::*;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::*, Registry::*},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
const TITLES: [&str; 6] = ["Name", "Size", "Type", "Modified", "Availability", "Folder"];
const APP_ICON: *const u16 = 101 as _;
const CLASS: *const u16 = w!("Rivet.Main.1");
const DIVIDER: usize = 32;
const BACK: usize = 10;
const NEXT: usize = 11;
const UP: usize = 12;
const REFRESH: usize = 13;
const FAV: usize = 14;
const MODE: usize = 15;
const MENU: usize = 16;
const ADD: usize = 17;
const CLOSE: usize = 18;
const ADDR: usize = 21;
const QUERY: usize = 22;
const TABS: usize = 23;
const LIST: usize = 24;
const TREE: usize = 25;
const STATUS: usize = 26;
const PREVIEW: usize = 27;
const APPLY: usize = 28;
const CANCEL: usize = 29;
const NEW: usize = 40;
const REOPEN: usize = 41;
const PIN: usize = 42;
const DUP: usize = 43;
const DEFAULT: usize = 44;
const LOCK: usize = 45;
const SESSION: usize = 46;
const THEME: usize = 47;
const PANE: usize = 48;
const STAR: usize = 49;
const OPEN: usize = 50;
const COPY: usize = 51;
const CUT: usize = 52;
const PASTE: usize = 53;
const RENAME: usize = 54;
const DELETE: usize = 55;
const MKDIR: usize = 56;
const PROP: usize = 57;
const WITH: usize = 58;
const PATH: usize = 59;
const ALL: usize = 60;
const HELP: usize = 61;
const NEWTAB: usize = 62;
const EXIT: usize = 63;
const ITEMS: usize = 64;
const TABMENU: usize = 65;
const UPDATES: usize = 69;
const REVIEW_UPDATE: usize = 133;
const ABOUT: usize = 134;
const SORT: usize = 70;
const COL: usize = 80;
const BOOKMARK: usize = 65536;
type H = HWND;
fn send(h: H, m: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, m, w, l) }
}
fn ptr<T>(x: &T) -> isize {
    x as *const _ as isize
}
fn set(h: H, s: impl AsRef<std::ffi::OsStr>) {
    unsafe {
        SetWindowTextW(h, wide(s).as_ptr());
    }
}
fn read(h: H) -> std::ffi::OsString {
    unsafe {
        let mut s = vec![0; GetWindowTextLengthW(h) as usize + 1];
        GetWindowTextW(h, s.as_mut_ptr(), s.len() as _);
        os(&s)
    }
}
fn show(h: H, b: bool) {
    unsafe {
        ShowWindow(h, if b { SW_SHOWNA } else { SW_HIDE });
    }
}
fn key(k: u16) -> bool {
    unsafe { GetKeyState(k as i32) < 0 }
}
fn pos() -> POINT {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        p
    }
}
fn hit(t: H, mut pt: POINT) -> isize {
    unsafe {
        ScreenToClient(t, &mut pt);
        let mut ht = TCHITTESTINFO { pt, flags: 0 };
        send(t, TCM_HITTEST, 0, &mut ht as *mut _ as _)
    }
}
fn rect(h: H) -> RECT {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        r
    }
}
fn message(h: H, s: &str, style: u32) -> i32 {
    unsafe { MessageBoxW(h, wide(s).as_ptr(), w!("Rivet"), style) }
}
fn error(h: H, s: impl ToString) {
    message(h, &s.to_string(), MB_ICONWARNING);
}
fn point(l: isize) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
fn selected(l: H) -> Vec<usize> {
    let mut idx = -1;
    let mut v = vec![];
    loop {
        idx = send(l, LVM_GETNEXTITEM, idx as usize, LVNI_SELECTED as _);
        if idx < 0 {
            break;
        }
        v.push(idx as usize)
    }
    v
}
fn select(h: H, i: isize, v: u32) {
    let item = LVITEMW {
        stateMask: LVIS_SELECTED | LVIS_FOCUSED,
        state: v,
        ..Default::default()
    };
    send(h, LVM_SETITEMSTATE, i as usize, ptr(&item));
}
fn focus(h: H) {
    unsafe {
        SetFocus(h);
    }
}
fn edit(h: H) {
    focus(h);
    send(h, EM_SETSEL, 0, -1);
}
fn redraw(h: H) {
    unsafe {
        InvalidateRect(h, null(), 1);
    }
}
fn system_dark() -> bool {
    unsafe {
        let mut v = 1u32;
        let mut n = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut v as *mut _ as _,
            &mut n,
        );
        v == 0
    }
}
#[derive(Default)]
struct View {
    badge: H,
    rows: Rows,
    following: std::cell::Cell<bool>,
    mode: FileView,
    picture: Option<crate::preview::Picture>,
    media_icon: Option<&'static str>,
    text: bool,
    note: &'static str,
    grid: std::cell::Cell<(i32, i32)>,
    icons: crate::icons::Types,
    symbols: HFONT,
    shortcuts: Vec<Shortcut>,
    size: i32,
    dark: bool,
    bg: HBRUSH,
    field: HBRUSH,
}
enum Event {
    Layout,
    Dpi(RECT),
    Display,
    Cmd(usize),
    Close,
    Tick,
    Query,
    Select,
    Tab(usize),
    OpenTab(PathBuf),
    Go(usize),
    Expand(usize, isize),
    Drag,
    Width(bool, Option<i32>),
    Motion,
    Release,
    Drop(Vec<PathBuf>),
    ChangeTheme,
    Custom(usize),
    Favourite(Option<POINT>),
    ItemMenu(POINT, Option<usize>),
}
thread_local! {static QUEUE:RefCell<VecDeque<(H,Event)>>=RefCell::new(VecDeque::new());}
fn push(h: H, e: Event) {
    QUEUE.with_borrow_mut(|q| q.push_back((h, e)))
}
fn navigation(h: H, m: u32, w: usize, l: isize) -> bool {
    let code = match m {
        WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => return matches!(w >> 16, 1 | 2),
        WM_XBUTTONUP => w >> 16,
        WM_APPCOMMAND => ((l as usize) >> 16) & 0xfff,
        _ => return false,
    };
    let id = match code {
        1 => BACK,
        2 => NEXT,
        _ => return false,
    };
    push(h, Event::Cmd(id));
    true
}
unsafe extern "system" fn proc(h: H, m: u32, w: usize, l: isize) -> isize {
    let v = GetWindowLongPtrW(h, GWLP_USERDATA) as *const View;
    if v.is_null() {
        return DefWindowProcW(h, m, w, l);
    }
    let v = &*v;
    match m {
        WM_COPYDATA => return launch::receive(h, l),
        WM_CLOSE => push(h, Event::Close),
        WM_MOVE | WM_SIZE => {
            if !v.badge.is_null() {
                updater::position(h, v.badge);
            }
            if m == WM_SIZE {
                push(h, Event::Layout);
            }
        }
        WM_DPICHANGED => push(h, Event::Dpi(*(l as *const RECT))),
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => push(h, Event::ChangeTheme),
        WM_DISPLAYCHANGE => push(h, Event::Display),
        WM_GETMINMAXINFO => (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 640, y: 360 },
        WM_TIMER | WM_APP => push(h, Event::Tick),
        WM_DRAWITEM => {
            let d = &*(l as *const DRAWITEMSTRUCT);
            if d.CtlID as usize == PICTURE {
                pane::paint(v, d);
                return 1;
            }
            let dc = d.hDC;
            let active = d.itemState & ODS_SELECTED != 0;
            let disabled = d.itemState & ODS_DISABLED != 0;
            let r = d.rcItem;
            let fg = if disabled {
                0x888888
            } else if d.CtlID == FAV as u32 || active {
                if v.dark { 0x79c9ed } else { 0x176591 }
            } else if v.dark {
                0xf4f4f4
            } else {
                0x262321
            };
            FillRect(dc, &r, if active { v.field } else { v.bg });
            SetBkMode(dc, TRANSPARENT as _);
            toolbar::draw(v, d, fg);
            return 1;
        }
        WM_ERASEBKGND => {
            FillRect(w as _, &rect(h), v.bg);
            return 1;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let dc = w as HDC;
            let field = m == WM_CTLCOLOREDIT;
            SetTextColor(dc, if v.dark { 0xf5f4ef } else { 0x252321 });
            SetBkColor(
                dc,
                match (v.dark, field) {
                    (true, true) => 0x282421,
                    (true, _) => 0x211e1c,
                    (false, true) => 0xffffff,
                    _ => 0xf6f5f3,
                },
            );
            return if field { v.field } else { v.bg } as isize;
        }
        WM_CONTEXTMENU if w != 0 && w != h as usize => {
            let id = GetDlgCtrlID(w as H) as usize;
            if id >= QUICK || id == OVERFLOW || id == ADD_QUICK {
                push(h, Event::Custom(id));
                return 0;
            }
            return DefWindowProcW(h, m, w, l);
        }
        WM_HSCROLL if l != 0 && GetDlgCtrlID(l as H) == SEEK as i32 => {
            let code = (w & 65535) as u32;
            if code != TB_ENDTRACK {
                push(
                    h,
                    Event::Cmd(if code == TB_THUMBTRACK {
                        TRACKING
                    } else {
                        SEEK_TO
                    }),
                );
            }
        }
        WM_COMMAND => {
            let id = w & 65535;
            if id == AUTO && l != 0 && w >> 16 == 0 {
                push(h, Event::Cmd(AUTOPLAY))
            } else if id == QUERY && w >> 16 == EN_CHANGE as usize {
                push(h, Event::Query)
            } else if w >> 16 == 0 && id != ADDR && id != QUERY {
                push(h, Event::Cmd(id))
            }
        }
        WM_NOTIFY => {
            let n = &*(l as *const NMHDR);
            match (n.idFrom, n.code) {
                (LIST, NM_CUSTOMDRAW) => {
                    return views::draw(v, &*(l as *const NMCUSTOMDRAW));
                }
                (LIST, LVN_GETINFOTIPW) => {
                    let tip = &mut *(l as *mut NMLVGETINFOTIPW);
                    if let Some(row) = v.rows.get(tip.iItem as usize) {
                        if !row.cloud.is_empty() && tip.cchTextMax > 0 && !tip.pszText.is_null() {
                            let s = wide(format!("{} — {}", row.name, row.cloud));
                            let len = s.len().min(tip.cchTextMax as _);
                            std::ptr::copy_nonoverlapping(s.as_ptr(), tip.pszText, len);
                            *tip.pszText.add(len - 1) = 0;
                        }
                    }
                }
                (LIST, LVN_GETDISPINFOW) => {
                    let item = &mut (*(l as *mut NMLVDISPINFOW)).item;
                    if let Some(r) = v.rows.get(item.iItem as usize) {
                        if item.mask & LVIF_TEXT != 0
                            && item.cchTextMax > 0
                            && !item.pszText.is_null()
                        {
                            let s = if item.iSubItem == 4 {
                                vec![0]
                            } else {
                                wide(r.cell(item.iSubItem as _))
                            };
                            let count = s.len().min(item.cchTextMax as _);
                            std::ptr::copy_nonoverlapping(s.as_ptr(), item.pszText, count);
                            *item.pszText.add(count - 1) = 0
                        }
                        if item.mask & LVIF_IMAGE != 0 && item.iSubItem == 0 {
                            item.iImage = if v.mode.grid() { 0 } else { v.icons.lookup(r) };
                        }
                    }
                }
                (LIST, LVN_ITEMCHANGED | LVN_ODSTATECHANGED) => push(h, Event::Select),
                (LIST, LVN_BEGINDRAG) => push(h, Event::Drag),
                (LIST, LVN_COLUMNCLICK) => push(
                    h,
                    Event::Cmd(SORT + (*(l as *const NMLISTVIEW)).iSubItem as usize),
                ),
                (LIST, NM_DBLCLK) => {
                    if (*(l as *const NMLISTVIEW)).iItem >= 0 {
                        push(h, Event::Cmd(OPEN))
                    }
                }
                (LIST, NM_RCLICK) => {
                    let mut hit = LVHITTESTINFO {
                        pt: (*(l as *const NMITEMACTIVATE)).ptAction,
                        ..Default::default()
                    };
                    let test = if v.mode == FileView::Details {
                        LVM_SUBITEMHITTEST
                    } else {
                        LVM_HITTEST
                    };
                    let row = send(n.hwndFrom, test, 0, &mut hit as *mut _ as _);
                    ClientToScreen(n.hwndFrom, &mut hit.pt);
                    push(h, Event::ItemMenu(hit.pt, usize::try_from(row).ok()));
                    return 1;
                }
                (TABS, TCN_SELCHANGE) => push(
                    h,
                    Event::Tab(send(n.hwndFrom, TCM_GETCURSEL, 0, 0) as usize),
                ),
                (TABS, NM_RCLICK) => push(h, Event::Cmd(TABMENU)),
                (TREE, NM_RCLICK) => {
                    push(h, Event::Favourite(Some(pos())));
                    return 1;
                }
                (TREE, TVN_SELCHANGEDW) => {
                    let t = &*(l as *const NMTREEVIEWW);
                    if t.action != 0 && !v.following.get() {
                        push(h, Event::Go(t.itemNew.lParam as _))
                    }
                }
                (TREE, TVN_ITEMEXPANDINGW) => {
                    let t = &*(l as *const NMTREEVIEWW);
                    if t.action == TVE_EXPAND && t.itemNew.lParam >= 0 && !v.following.get() {
                        tree::loading(n.hwndFrom, t.itemNew.hItem);
                        push(h, Event::Expand(t.itemNew.lParam as _, t.itemNew.hItem))
                    }
                }
                _ => {}
            }
        }

        WM_MOUSEMOVE => {
            if GetCapture() == h {
                push(h, Event::Motion)
            }
        }
        WM_LBUTTONUP => push(h, Event::Release),
        WM_DROPFILES => {
            let files = clipboard::paths(w as _);
            DragFinish(w as _);
            push(h, Event::Drop(files))
        }
        WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK | WM_APPCOMMAND => {
            if navigation(h, m, w, l) {
                return 1;
            }
            return DefWindowProcW(h, m, w, l);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
#[derive(Clone, Default)]
struct Monitor {
    name: String,
    work: [i32; 4],
    offset: [i32; 2],
    dpi: i32,
}
unsafe fn monitor(m: HMONITOR) -> Monitor {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as _;
    GetMonitorInfoW(m, &mut info.monitorInfo);
    let r = info.monitorInfo.rcWork;
    let a = info.monitorInfo.rcMonitor;
    let (mut x, mut y) = (96, 96);
    GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    Monitor {
        name: os(&info.szDevice).to_string_lossy().into(),
        work: [r.left, r.top, r.right, r.bottom],
        offset: [r.left - a.left, r.top - a.top],
        dpi: x.max(96) as i32,
    }
}
unsafe extern "system" fn mon(m: HMONITOR, _: HDC, _: *mut RECT, l: isize) -> i32 {
    (*(l as *mut Vec<Monitor>)).push(monitor(m));
    1
}
fn target(l: &Layout) -> [i32; 4] {
    unsafe {
        let mut list = Vec::<Monitor>::new();
        EnumDisplayMonitors(null_mut(), null(), Some(mon), &mut list as *mut _ as _);
        let m = list
            .into_iter()
            .find(|m| m.name == l.device)
            .unwrap_or_else(|| {
                monitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY))
            });
        l.rect(m.work, m.dpi)
    }
}
enum Reply {
    Nodes(u32, isize, Vec<PathBuf>, String),
    Progress(usize),
    Finished(Result<(), String>, u32, bool),
}
struct App {
    h: H,
    c: [H; 44],
    player: Player,
    worker: crate::preview::Worker,
    wheel: i32,
    window_icons: [HICON; 2],
    quick: Vec<H>,
    tooltip: H,
    tool_text: Vec<Vec<u16>>,
    list_font: HFONT,
    line: i32,
    view: Box<View>,
    cfg: Config,
    layout: Layout,
    file: Option<PathBuf>,
    font: HFONT,
    dpi: i32,
    closed: Vec<Tab>,
    tree: Vec<PathBuf>,
    branches: tree::Branches,
    follow_pending: bool,
    recent: tree::Recent,
    tree_art: crate::art::Images,
    expanded: HashSet<usize>,
    epoch: u32,
    tree_stop: Stop,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    cache: Option<Arc<Rows>>,
    job: Option<search::Job>,
    delay: Option<Instant>,
    start: Instant,
    info: String,
    indexed: bool,
    scanning: bool,
    selection: bool,
    prompt: Option<(bool, Vec<PathBuf>)>,
    op: Option<Stop>,
    progress: String,

    drag: Vec<PathBuf>,
    moving: Option<usize>,
    last_tick: u32,
}
impl App {
    // Request both sizes explicitly. LR_SHARED can reuse the wrong size
    // across monitors, so own these handles separately from the class icon.
    unsafe fn set_window_icons(&mut self) {
        let module = GetModuleHandleW(null());
        for (slot, (kind, metric)) in self
            .window_icons
            .iter_mut()
            .zip([(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)])
        {
            let size = GetSystemMetricsForDpi(metric, self.dpi as u32);
            let icon = LoadImageW(module, APP_ICON, IMAGE_ICON, size, size, 0);
            if !icon.is_null() {
                send(self.h, WM_SETICON, kind as _, icon as _);
                if !slot.is_null() {
                    DestroyIcon(*slot);
                }
                *slot = icon;
            }
        }
    }
    fn tab(&self) -> &Tab {
        &self.cfg.tabs[self.cfg.active]
    }
    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.cfg.tabs[self.cfg.active]
    }
    fn px(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }
    fn dip(&self, v: i32) -> i32 {
        (v * 96 + if v < 0 { -self.dpi / 2 } else { self.dpi / 2 }) / self.dpi
    }
    unsafe fn create(cfg: Config, file: Option<PathBuf>, secondary: bool) -> Self {
        Self::build(cfg, file, secondary, None)
    }
    unsafe fn build(
        mut cfg: Config,
        file: Option<PathBuf>,
        secondary: bool,
        resume: Option<Layout>,
    ) -> Self {
        let restoring = resume.is_some();
        let mut layout = resume.unwrap_or_else(|| cfg.layout.clone());
        if secondary && !restoring {
            layout.pos[0] = layout.pos[0].saturating_add(36);
            layout.pos[1] = layout.pos[1].saturating_add(36);
            layout.source_dpi = 0;
            layout.max = false;
            cfg.restore = false;
        }
        let [x, y, w, h] = target(&layout);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            CLASS,
            w!("Rivet"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(
            !hwnd.is_null(),
            "Window: {}",
            std::io::Error::last_os_error()
        );
        let (tx, rx) = channel();
        let mut a = App {
            h: hwnd,
            c: [null_mut(); 44],
            player: Player::default(),
            worker: Default::default(),
            wheel: 0,
            window_icons: [null_mut(); 2],
            quick: vec![],
            tooltip: null_mut(),
            tool_text: vec![],
            list_font: null_mut(),
            line: 18,
            cfg,
            layout,
            file,
            view: Box::default(),
            font: null_mut(),
            dpi: GetDpiForWindow(hwnd).max(96) as i32,
            closed: vec![],
            tree: vec![],
            branches: Default::default(),
            follow_pending: true,
            recent: Default::default(),
            tree_art: Default::default(),
            expanded: HashSet::new(),
            epoch: 0,
            tree_stop: Arc::default(),
            tx,
            rx,
            cache: None,
            job: None,
            delay: None,
            start: Instant::now(),
            info: String::new(),
            indexed: false,
            scanning: false,
            selection: false,
            prompt: None,
            op: None,
            progress: String::new(),

            drag: vec![],
            moving: None,
            last_tick: 0,
        };
        a.palette();
        a.set_window_icons();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr(&*a.view));
        for (id, name) in [
            (BACK, "←"),
            (NEXT, "→"),
            (UP, "↑"),
            (REFRESH, "↻"),
            (FAV, "★"),
            (MODE, "Folder ▾"),
            (VIEW, "View  ▾"),
            (MENU, "☰"),
            (ADD, "＋"),
            (CLOSE, "×"),
            (APPLY, "Apply"),
            (CANCEL, "Cancel"),
            (ADD_QUICK, "Pin current folder to Quick Launch"),
            (OVERFLOW, "More folders"),
        ] {
            a.control(id, w!("BUTTON"), name, BS_OWNERDRAW as _);
        }
        for id in [ADDR, QUERY] {
            a.control(id, w!("EDIT"), "", WS_BORDER | ES_AUTOHSCROLL as u32);
            send(a.c[id], EM_SETLIMITTEXT, 32767, 0);
        }
        send(
            a.c[QUERY],
            EM_SETCUEBANNER,
            1,
            w!("Search names   Ctrl+F") as _,
        );
        a.control(TABS, WC_TABCONTROLW, "", TCS_SINGLELINE | TCS_FOCUSNEVER);
        a.control(
            TREE,
            WC_TREEVIEWW,
            "",
            TVS_HASBUTTONS | TVS_HASLINES | TVS_LINESATROOT | TVS_SHOWSELALWAYS | TVS_INFOTIP,
        );
        a.control(
            LIST,
            WC_LISTVIEWW,
            "",
            LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS | LVS_AUTOARRANGE,
        );
        a.control(DIVIDER, w!("STATIC"), "", 0x100 /* SS_NOTIFY */);
        SetWindowSubclass(a.c[DIVIDER], Some(divider::procedure), 3, hwnd as _);
        a.control(STATUS, w!("STATIC"), "", 0x80 /* SS_NOPREFIX */);
        a.create_media();
        a.control(PANE_DIVIDER, w!("STATIC"), "", 0x100);
        SetWindowSubclass(a.c[PANE_DIVIDER], Some(divider::procedure), 4, hwnd as _);
        a.control(
            PICTURE,
            w!("STATIC"),
            "",
            WS_CLIPCHILDREN | 0x0d, /* SS_OWNERDRAW */
        );
        a.control(
            SNIPPET,
            w!("EDIT"),
            "",
            WS_VSCROLL | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
        );
        a.control(
            PREVIEW,
            w!("EDIT"),
            "",
            (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
        );
        SetWindowSubclass(a.c[TABS], Some(strip), 1, hwnd as _);
        SetWindowSubclass(
            send(a.c[LIST], LVM_GETHEADER, 0, 0) as _,
            Some(strip),
            2,
            hwnd as _,
        );
        a.set_font();
        a.rebuild_quick();
        a.colors();
        let l = a.c[LIST];
        send(
            l,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            0,
            (LVS_EX_FULLROWSELECT
                | LVS_EX_DOUBLEBUFFER
                | LVS_EX_HEADERDRAGDROP
                | LVS_EX_LABELTIP
                | LVS_EX_INFOTIP) as _,
        );
        for (i, s) in TITLES.iter().enumerate() {
            let mut title = wide(s);
            let col = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
                cx: if a.layout.source_dpi == a.dpi && a.layout.column_px[0] >= 80 {
                    a.layout.column_px[i].clamp(0, 16000)
                } else {
                    a.px(a.layout.columns[i])
                },
                pszText: title.as_mut_ptr(),
                fmt: if i == 1 { LVCFMT_RIGHT } else { LVCFMT_LEFT },
                ..Default::default()
            };
            send(l, LVM_INSERTCOLUMNW, i, ptr(&col));
        }
        send(l, LVM_SETCOLUMNORDERARRAY, 6, ptr(&a.layout.order));
        a.arrange();
        a.roots();
        a.navigate();
        a.timer(20);
        let icon_size = a.px(16);
        a.view.icons.attach(l, icon_size);
        a.change_view(a.layout.view);
        launch::register(hwnd);
        if !restoring {
            ShowWindow(hwnd, if a.layout.max { SW_MAXIMIZE } else { SW_SHOW });
            focus(l);
        }
        a
    }
    unsafe fn control(&mut self, id: usize, class: *const u16, title: &str, style: u32) {
        self.c[id] = CreateWindowExW(
            0,
            class,
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | style,
            0,
            0,
            1,
            1,
            self.h,
            id as _,
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!self.c[id].is_null(), "control {id}");
    }
    fn timer(&mut self, ms: u32) {
        if self.last_tick != ms {
            unsafe {
                SetTimer(self.h, 1, ms, None);
            }
            self.last_tick = ms;
        }
    }
    fn palette(&mut self) {
        unsafe {
            let v = &mut self.view;
            v.dark = theme::apply(self.h, self.cfg.theme);
            if !v.bg.is_null() {
                DeleteObject(v.bg);
                DeleteObject(v.field);
            }
            v.bg = CreateSolidBrush(if v.dark { 0x211e1c } else { 0xf6f5f3 });
            v.field = CreateSolidBrush(if v.dark { 0x282421 } else { 0xffffff });
        }
    }
    fn colors(&self) {
        unsafe {
            let d = self.view.dark;
            if !self.view.badge.is_null() {
                redraw(self.view.badge);
            }
            let fg = if d { 0xf5f3ef } else { 0x282420 };
            let bg = if d { 0x282421 } else { 0xffffff };
            for c in self.c.iter().filter(|c| !c.is_null()) {
                theme::control(*c, d);
                redraw(*c);
            }
            if !self.tooltip.is_null() {
                theme::control(self.tooltip, d);
            }
            for (id, m, v) in [
                (LIST, LVM_SETBKCOLOR, bg),
                (LIST, LVM_SETTEXTBKCOLOR, bg),
                (LIST, LVM_SETTEXTCOLOR, fg),
                (TREE, TVM_SETBKCOLOR, bg),
                (TREE, TVM_SETTEXTCOLOR, fg),
            ] {
                send(self.c[id], m, 0, v);
            }
            redraw(self.h);
        }
    }
    fn capture(&self) -> Layout {
        unsafe {
            let mut l = self.layout.clone();
            let mut wp = WINDOWPLACEMENT::default();
            wp.length = size_of::<WINDOWPLACEMENT>() as _;
            if GetWindowPlacement(self.h, &mut wp) != 0 {
                let r = wp.rcNormalPosition;
                let m = monitor(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST));
                l.device = m.name;
                l.max = IsZoomed(self.h) != 0
                    || (IsIconic(self.h) != 0 && wp.flags & WPF_RESTORETOMAXIMIZED != 0);
                let dip = |v: i32| ((v as f64) * 96. / m.dpi as f64).round() as i32;
                l.source_dpi = m.dpi;
                l.position_px = [
                    r.left + m.offset[0] - m.work[0],
                    r.top + m.offset[1] - m.work[1],
                    r.right - r.left,
                    r.bottom - r.top,
                ];
                l.pos = [
                    dip(r.left + m.offset[0] - m.work[0]),
                    dip(r.top + m.offset[1] - m.work[1]),
                    dip(r.right - r.left),
                    dip(r.bottom - r.top),
                ];
            }
            for i in 0..6 {
                l.column_px[i] = self.column_width(i);
                l.columns[i] = self.dip(l.column_px[i])
            }
            send(
                self.c[LIST],
                LVM_GETCOLUMNORDERARRAY,
                6,
                l.order.as_mut_ptr() as _,
            );
            l
        }
    }
    fn save(&mut self, explicit: bool) -> bool {
        if let Some(p) = &self.file {
            let l = self.capture();
            if let Err(e) = self.cfg.save(p, l, explicit) {
                error(
                    self.h,
                    format!("Layout and tabs could not be saved.\n{}\n{e}", p.display()),
                );
                return false;
            }
        }
        true
    }
    fn node(&mut self, parent: isize, p: PathBuf, title: String) -> isize {
        self.node_image(parent, p, title, tree::FOLDER)
    }
    fn node_image(&mut self, parent: isize, p: PathBuf, title: String, image: i32) -> isize {
        let mut s = wide(title);
        let item = TVITEMW {
            mask: TVIF_TEXT | TVIF_PARAM | TVIF_CHILDREN | TVIF_IMAGE | TVIF_SELECTEDIMAGE,
            iImage: image,
            iSelectedImage: image,
            pszText: s.as_mut_ptr(),
            lParam: self.tree.len() as _,
            cChildren: 1,
            ..Default::default()
        };
        self.tree.push(p);
        let insert = TVINSERTSTRUCTW {
            hParent: parent,
            hInsertAfter: TVI_LAST,
            Anonymous: TVINSERTSTRUCTW_0 { item },
        };
        let id = send(self.c[TREE], TVM_INSERTITEMW, 0, ptr(&insert));
        if image < tree::FIRST_FAV {
            self.branches.record(parent, self.tree.last().unwrap(), id);
        }
        id
    }
    fn roots(&mut self) {
        self.epoch += 1;
        self.tree_stop.store(true, Ordering::Relaxed);
        self.tree_stop = Arc::default();
        self.expanded.clear();
        send(self.c[TREE], TVM_DELETEITEM, 0, TVI_ROOT);
        self.tree.clear();
        self.branches = Default::default();
        self.tree_images();
        let fav = self.group("Favourites", tree::STAR_IMAGE);
        if self.cfg.favourites.is_empty() {
            self.special(fav, "Add current folder", -2, false, tree::PLUS);
        }
        for (i, f) in self.cfg.favourites.clone().into_iter().enumerate() {
            self.node_image(fav, f.path, f.title, tree::FIRST_FAV + i as i32);
        }
        send(self.c[TREE], TVM_EXPAND, TVE_EXPAND as _, fav);
        let folders = self.group("Folders", tree::FOLDER);
        self.branches.folders = folders;
        for q in standard_shortcuts() {
            self.node(folders, q.path, q.title);
        }
        for v in ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"] {
            if let Some(v) = std::env::var_os(v) {
                let p = PathBuf::from(v);
                if !self.tree[self.cfg.favourites.len()..].contains(&p) {
                    self.node(folders, p.clone(), label(&p));
                }
            }
        }
        send(self.c[TREE], TVM_EXPAND, TVE_EXPAND as _, folders);
        let pc = self.tree.len();
        self.tree.push(THIS_PC.into());
        self.expanded.insert(pc);
        let drives_root = self.special(TVI_ROOT, "This PC", pc as _, true, tree::DRIVE);
        self.branches.drives = drives_root;
        self.branches
            .record(drives_root, &self.tree[pc], drives_root);
        for drive in drives() {
            let name = label(&drive);
            self.node_image(drives_root, drive, name, tree::DRIVE);
        }
        send(self.c[TREE], TVM_EXPAND, TVE_EXPAND as _, drives_root);
        if !self.follow_pending {
            self.follow_pending = true;
            self.follow_folder();
        }
    }
    fn special(&self, parent: isize, title: &str, value: isize, group: bool, image: i32) -> isize {
        let mut text = wide(title);
        let item = TVITEMW {
            mask: TVIF_PARAM
                | TVIF_TEXT
                | TVIF_CHILDREN
                | TVIF_STATE
                | TVIF_IMAGE
                | TVIF_SELECTEDIMAGE,
            iImage: image,
            iSelectedImage: image,
            stateMask: TVIS_BOLD,
            state: if group { TVIS_BOLD } else { 0 },
            pszText: text.as_mut_ptr(),
            lParam: value,
            cChildren: group as _,
            ..Default::default()
        };
        let data = TVINSERTSTRUCTW {
            hParent: parent,
            hInsertAfter: TVI_LAST,
            Anonymous: TVINSERTSTRUCTW_0 { item },
        };
        send(self.c[TREE], TVM_INSERTITEMW, 0, ptr(&data))
    }
    fn group(&self, title: &str, image: i32) -> isize {
        self.special(TVI_ROOT, title, -1, true, image)
    }
    fn expand(&mut self, i: usize, id: isize, automatic: bool) {
        let Some(p) = self.tree.get(i).cloned() else {
            return;
        };
        if self.expanded.contains(&i) {
            return;
        }
        let snapshot = if automatic {
            let Some(rows) = self.recent.get(&p) else {
                return;
            };
            Some(rows)
        } else {
            None
        };
        self.expanded.insert(i);
        let (tx, epoch, stop) = (self.tx.clone(), self.epoch, self.tree_stop.clone());
        let hwnd = self.h as usize;
        std::thread::spawn(move || {
            let mut children = vec![];
            let e = if let Some(rows) = snapshot {
                children.extend(rows.iter().filter(|r| r.dir).map(|r| r.path.clone()));
                String::new()
            } else {
                search::list(&p, &stop, |r| {
                    if r.dir {
                        children.push(r.path)
                    }
                })
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default()
            };
            children.sort_unstable();
            if !stop.load(Ordering::Relaxed) {
                for chunk in children.chunks(128) {
                    if tx
                        .send(Reply::Nodes(epoch, id, chunk.to_vec(), String::new()))
                        .is_err()
                    {
                        return;
                    }
                }
                if tx.send(Reply::Nodes(epoch, id, vec![], e)).is_ok() {
                    unsafe {
                        PostMessageW(hwnd as _, WM_APP, 0, 0);
                    }
                }
            }
        });
    }
    fn tabs(&self) {
        let t = self.c[TABS];
        send(t, WM_SETREDRAW, 0, 0);
        send(t, TCM_DELETEALLITEMS, 0, 0);
        for (i, tab) in self.cfg.tabs.iter().enumerate() {
            let mut name = label(&tab.path);
            if name.chars().count() > 28 {
                name = name.chars().take(26).collect();
                name.push('…')
            }
            let mut s = wide(format!(
                " {}{} ",
                if tab.pin { "●  " } else { "" },
                name.replace('&', "&&")
            ));
            let item = TCITEMW {
                mask: TCIF_TEXT,
                pszText: s.as_mut_ptr(),
                ..Default::default()
            };
            send(t, TCM_INSERTITEMW, i, ptr(&item));
        }
        send(t, TCM_SETCURSEL, self.cfg.active, 0);
        send(t, WM_SETREDRAW, 1, 0);
        redraw(t);
    }
    fn navigate(&mut self) {
        self.prompt = None;
        self.arrange();
        self.tabs();
        self.follow_pending = true;
        if self.tree_location() != Some(&self.tab().path) {
            send(self.c[TREE], TVM_SELECTITEM, TVGN_CARET as _, 0);
        }
        self.cache = if network::server(&self.tab().path).is_some() {
            self.recent.get(&self.tab().path)
        } else {
            None
        };
        self.delay = None;
        let t = self.tab();
        set(self.c[ADDR], address(&t.path));
        set(self.c[QUERY], &t.query);
        let server = network::server(&t.path).is_some();
        let pc = this_pc(&t.path);
        set(
            self.c[MODE],
            if pc {
                "Drives"
            } else if server {
                "Shares"
            } else if t.recursive {
                "Subtree"
            } else {
                "Folder"
            },
        );
        set(
            self.h,
            format!(
                "{}  —  Rivet{}",
                label(&t.path),
                if self.file.is_none() {
                    "   ·   Temporary"
                } else {
                    ""
                }
            ),
        );
        unsafe {
            EnableWindow(self.c[MODE], (!server && !pc) as _);
            EnableWindow(self.c[UP], (!server && !pc) as _);
            EnableWindow(self.c[BACK], (!t.back.is_empty()) as _);
            EnableWindow(self.c[NEXT], (!t.next.is_empty()) as _);
        }
        self.scan();
        focus(self.c[LIST])
    }
    fn go(&mut self, p: PathBuf) {
        self.tab_mut().go(p);
        self.navigate()
    }
    fn count(&self, reset: bool) {
        send(
            self.c[LIST],
            LVM_SETITEMCOUNT,
            self.view.rows.len(),
            if reset {
                0
            } else {
                (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as _
            },
        );
        if reset {
            redraw(self.c[LIST])
        }
    }
    fn scan(&mut self) {
        self.job = None;
        self.delay = None;
        self.indexed = false;
        self.scanning = false;
        self.start = Instant::now();
        self.info = if network::server(&self.tab().path).is_some() {
            "Reading network shares…  ·  Esc to stop"
        } else {
            "Reading…"
        }
        .into();
        unsafe {
            let header = send(self.c[LIST], LVM_GETHEADER, 0, 0) as H;
            SetPropW(
                header,
                w!("Rivet.Sort"),
                (1 + self.layout.sort + if self.layout.desc { 10 } else { 0 }) as _,
            );
            redraw(header);
        }
        select(self.c[LIST], -1, 0);
        self.view.rows.clear();
        self.count(true);
        set(self.c[PREVIEW], "");
        let t = self.tab();
        let cache =
            if network::server(&t.path).is_none() && t.recursive && !t.query.trim().is_empty() {
                None
            } else {
                self.cache.clone()
            };
        let handle = self.h as usize;
        self.job = Some(search::start_notifying(
            t.path.clone(),
            t.query.clone(),
            t.recursive,
            self.layout.sort,
            self.layout.desc,
            cache,
            move || unsafe {
                PostMessageW(handle as _, WM_APP, 0, 0);
            },
        ));
        self.timer(20);
        self.status()
    }
    fn status(&mut self) {
        let indices = selected(self.c[LIST]);
        let n = indices.len();
        let sum = indices
            .iter()
            .filter_map(|&i| self.view.rows.get(i))
            .fold(0u64, |n, r| n.saturating_add(r.size));
        self.update_pane(&indices, sum);
        let info = if self.progress.is_empty() {
            &self.info
        } else {
            &self.progress
        };
        set(
            self.c[STATUS],
            format!(
                "{} shown   ·   {n} selected   ·   {}      |      {info}",
                self.view.rows.len(),
                search::bytes(sum)
            ),
        );
    }
    fn tick(&mut self) {
        let now = Instant::now();
        if self.delay.is_some_and(|v| v <= now) {
            self.scan()
        }
        if self.view.icons.drain(self.c[LIST]) {
            redraw(self.c[LIST])
        }
        let mut dirty = self.selection || self.poll_preview();
        self.selection = false;
        while now.elapsed() < Duration::from_millis(7) {
            let Some(msg) = self.job.as_ref().and_then(|j| j.rx.try_recv().ok()) else {
                break;
            };
            dirty = true;
            match msg {
                Update::Indexed(rows) if !self.scanning => {
                    self.indexed = true;
                    self.view.rows.extend(rows);
                    self.info = "Indexed matches • checking disk…".into();
                    self.count(false)
                }
                Update::Indexed(_) => {}
                Update::Index(ok) => {
                    if !self.scanning {
                        self.info = if ok {
                            "Index checked • scanning disk…"
                        } else {
                            "Index unavailable • scanning disk…"
                        }
                        .into()
                    }
                }
                Update::Progress(n) => self.info = format!("Disk scan • {n} checked…"),
                Update::Batch(rows) => {
                    self.follow_folder();
                    if !self.scanning {
                        self.scanning = true;
                        if self.indexed {
                            select(self.c[LIST], -1, 0);
                            self.view.rows.clear();
                            self.count(true)
                        }
                    }
                    self.view.rows.extend(rows);
                    self.count(false);
                    self.info = format!("Scanning…   {} ms", self.start.elapsed().as_millis())
                }
                Update::Done(rows, cache, msg) => {
                    let keep: HashSet<_> = self.files().into_iter().collect();
                    select(self.c[LIST], -1, 0);
                    self.view.rows = rows;
                    if let Some(rows) = cache {
                        if self.cache.is_none() {
                            self.recent.remember(self.tab().path.clone(), rows.clone());
                        }
                        self.cache = Some(rows);
                        self.follow_folder();
                    }
                    self.count(true);
                    if !keep.is_empty() {
                        for (i, r) in self.view.rows.iter().enumerate() {
                            if keep.contains(&r.path) {
                                select(self.c[LIST], i as _, LVIS_SELECTED)
                            }
                        }
                    }
                    self.info = format!(
                        "{}{}   ·   {} ms",
                        if self.indexed && self.scanning {
                            "Index + "
                        } else {
                            ""
                        },
                        msg,
                        self.start.elapsed().as_millis()
                    );
                    self.job = None;
                    break;
                }
            }
        }
        while now.elapsed() < Duration::from_millis(10) {
            let Ok(msg) = self.rx.try_recv() else { break };
            dirty = true;
            match msg {
                Reply::Nodes(epoch, id, paths, err) => {
                    if epoch == self.epoch {
                        self.receive_children(id, paths, err);
                    }
                }
                Reply::Progress(n) => {
                    self.progress = format!("{n} items processed  ·  Esc to stop")
                }
                Reply::Finished(result, seq, refresh) => {
                    self.op = None;
                    self.progress.clear();
                    if refresh {
                        self.recent = Default::default();
                        self.cache = None;
                        self.scan()
                    }
                    match result {
                        Ok(()) => {
                            if seq != 0 {
                                clipboard::clear_cut(self.h, seq)
                            }
                        }
                        Err(e) => error(self.h, e),
                    }
                }
            }
        }
        if dirty {
            self.status()
        }
        self.timer(
            if self.job.is_some()
                || self.delay.is_some()
                || self.op.is_some()
                || self.worker.busy()
                || self.player.due.is_some()
                || self
                    .view
                    .picture
                    .as_ref()
                    .is_some_and(|p| p.frames.len() > 1)
            {
                20
            } else {
                160
            },
        )
    }
    fn files(&self) -> Vec<PathBuf> {
        selected(self.c[LIST])
            .into_iter()
            .filter_map(|i| self.view.rows.get(i).map(|r| r.path.clone()))
            .collect()
    }
    fn operation(&mut self, files: Vec<PathBuf>, a: Action, seq: u32) {
        if files.is_empty() {
            return;
        }
        if self.op.is_some() {
            error(self.h, "An operation is already running in this window.");
            return;
        }
        let refresh = !matches!(a, Action::Open | Action::Properties | Action::With);
        let stop = Arc::new(AtomicBool::new(false));
        self.op = Some(stop.clone());
        let tx = self.tx.clone();
        let hwnd = self.h as usize;
        self.progress = format!("Working on {} item(s)…", files.len());
        self.status();
        self.timer(20);
        std::thread::spawn(move || {
            let result = crate::office::pause().and_then(|_paused| {
                ops::run(hwnd, files, a, stop, |i| {
                    if i == 1 || i % 16 == 0 {
                        let _ = tx.send(Reply::Progress(i));
                    }
                })
            });
            let _ = tx.send(Reply::Finished(result, seq, refresh));
        });
    }
    fn transfer(&mut self, files: Vec<PathBuf>, dest: PathBuf, cut: bool, seq: u32) {
        if files.is_empty() {
            return;
        }
        if this_pc(&dest) {
            error(self.h, "Open a drive before transferring files.");
            return;
        }
        if network::server(&dest).is_some() {
            error(self.h, "Open a network share before transferring files.");
            return;
        }
        if files.iter().any(|f| dest.starts_with(f)) {
            error(self.h, "Choose a destination outside the source folder.");
            return;
        }
        self.operation(
            files,
            if cut {
                Action::Move(dest)
            } else {
                Action::Copy(dest)
            },
            if cut { seq } else { 0 },
        )
    }
    fn prompt(&mut self, new: bool) {
        let files = if new {
            vec![self.tab().path.clone()]
        } else {
            self.files()
        };
        if files.is_empty() {
            return;
        }
        let name = if new {
            "New folder".into()
        } else if files.len() == 1 {
            label(&files[0])
        } else {
            if message(
                self.h,
                &format!(
                    "Rename {} items in list order?\nEnter a base name in the address field. Rivet adds 001, 002, … and keeps file extensions. A conflict stops the batch. Earlier changes remain.",
                    files.len()
                ),
                MB_OKCANCEL | MB_ICONINFORMATION,
            ) != IDOK
            {
                return;
            }
            "Base name".into()
        };
        self.prompt = Some((new, files));
        self.arrange();
        set(self.c[ADDR], name);
        edit(self.c[ADDR]);
    }
    fn finish_prompt(&mut self, apply: bool) {
        let text = read(self.c[ADDR]);
        if let Some((new, files)) = self.prompt.take() {
            self.arrange();
            set(self.c[ADDR], address(&self.tab().path));
            focus(self.c[LIST]);
            if apply {
                let name = text.to_string_lossy().into_owned();
                self.operation(
                    files,
                    if new {
                        Action::New(name)
                    } else {
                        Action::Rename(name)
                    },
                    0,
                )
            }
        } else if apply {
            let p = PathBuf::from(text);
            if p.as_os_str().is_empty() {
                return;
            }
            match network::resolve(Some(&self.tab().path), &p) {
                Ok(p) => self.go(p),
                Err(e) => error(self.h, e),
            }
        }
    }

    fn menu(&mut self, which: usize, p: POINT, background: bool) {
        unsafe {
            let mut items: Vec<(usize, String, bool)> = vec![];
            let mut add = |id, title: &str, check| items.push((id, title.into(), check));
            match which {
                ITEMS if background || send(self.c[LIST], LVM_GETSELECTEDCOUNT, 0, 0) == 0 => {
                    if !this_pc(&self.tab().path) && network::server(&self.tab().path).is_none() {
                        add(PASTE, "Paste here\tCtrl+V", false);
                        add(MKDIR, "New folder\tCtrl+Shift+N", false);
                    }
                    add(REFRESH, "Refresh\tF5", false);
                }
                ITEMS
                    if this_pc(&self.tab().path) || network::server(&self.tab().path).is_some() =>
                {
                    add(OPEN, "Open\tEnter", false);
                    add(
                        NEWTAB,
                        if this_pc(&self.tab().path) {
                            "Open drive in new tab"
                        } else {
                            "Open share in new tab"
                        },
                        false,
                    );
                    add(PATH, "Copy path\tCtrl+Shift+C", false);
                    add(REFRESH, "Refresh\tF5", false);
                }
                ITEMS => {
                    let files = self.files();
                    let folder = files.len() == 1
                        && selected(self.c[LIST])
                            .first()
                            .and_then(|&i| self.view.rows.get(i))
                            .is_some_and(|r| r.dir);
                    if shell_menu::show(self.h, &files, folder, p) {
                        return;
                    }
                    // Keep Rivet operations available for mixed-parent search results
                    // and locations where the Shell cannot supply a menu.
                    add(OPEN, "Open\tEnter", false);
                    if folder {
                        add(NEWTAB, "Open folder in new tab", false);
                    }
                    for (id, s) in [
                        (WITH, "Open with…"),
                        (0, ""),
                        (CUT, "Cut\tCtrl+X"),
                        (COPY, "Copy\tCtrl+C"),
                        (PASTE, "Paste here\tCtrl+V"),
                        (PATH, "Copy path\tCtrl+Shift+C"),
                        (0, ""),
                        (MKDIR, "New folder\tCtrl+Shift+N"),
                        (RENAME, "Rename selection…\tF2"),
                        (DELETE, "Delete…\tDel"),
                        (PROP, "Properties\tAlt+Enter"),
                    ] {
                        add(id, s, false)
                    }
                }
                TABMENU => {
                    let i = hit(self.c[TABS], p);
                    if i >= 0 && i as usize != self.cfg.active {
                        self.switch(i as _)
                    }
                    add(PIN, "Pin tab", self.tab().pin);
                    add(DUP, "Duplicate tab", false);
                    add(CLOSE, "Close tab\tCtrl+W", false);
                    add(REOPEN, "Reopen tab\tCtrl+Shift+T", false);
                }
                FAV => {
                    add(
                        STAR,
                        "Favourite this folder",
                        self.cfg
                            .favourites
                            .iter()
                            .any(|f| f.path == self.tab().path),
                    );
                    add(
                        ADD_QUICK,
                        "Pin to Quick Launch",
                        self.cfg.shortcuts.iter().any(|s| s.path == self.tab().path),
                    );
                    for (i, t) in self.cfg.favourites.iter().enumerate() {
                        add(
                            BOOKMARK + i,
                            &t.path.display().to_string().replace('&', "&&"),
                            false,
                        )
                    }
                }
                _ => {
                    add(PREFERENCES, "User Preferences…\tCtrl+,", false);
                    add(TOGGLE, "Show Quick Launch", self.cfg.preferences.quick);
                    add(
                        ADD_QUICK,
                        "Pin current folder to Quick Launch",
                        self.cfg.shortcuts.iter().any(|s| s.path == self.tab().path),
                    );
                    add(0, "", false);
                    add(NEW, "New window\tCtrl+N", false);
                    add(ADD, "New tab\tCtrl+T", false);
                    add(DUP, "Duplicate tab", false);
                    add(PIN, "Pin tab", self.tab().pin);
                    add(REOPEN, "Reopen closed tab\tCtrl+Shift+T", false);
                    add(0, "", false);
                    add(MKDIR, "New folder\tCtrl+Shift+N", false);
                    add(
                        DETAILS_PANE,
                        "Details pane\tAlt+Shift+P",
                        self.layout.preview && !self.layout.show_content,
                    );
                    add(
                        PANE,
                        "Preview pane\tAlt+P",
                        self.layout.preview && self.layout.show_content,
                    );
                    add(
                        THEME,
                        [
                            "Appearance • System",
                            "Appearance • Light",
                            "Appearance • Dark",
                        ][self.cfg.theme.min(2) as usize],
                        false,
                    );
                    add(0, "", false);
                    for i in 1..6 {
                        add(COL + i, TITLES[i], self.column_width(i) > 0)
                    }
                    if self.file.is_some() {
                        add(0, "", false);
                        add(DEFAULT, "Save as Default Layout", false);
                        add(LOCK, "Lock default layout", self.cfg.locked);
                        add(SESSION, "Restore last tabs", self.cfg.restore);
                    }
                    add(0, "", false);
                    add(UPDATES, "Check for updates…", false);
                    add(HELP, "Search and shortcuts\tF1", false);
                    add(ABOUT, "About Rivet and licences...", false);
                    add(EXIT, "Close window\tAlt+F4", false);
                }
            }
            let menu = CreatePopupMenu();
            for (id, s, checked) in items {
                AppendMenuW(
                    menu,
                    if id == 0 {
                        MF_SEPARATOR
                    } else if checked {
                        MF_CHECKED
                    } else {
                        MF_STRING
                    },
                    id,
                    wide(s).as_ptr(),
                );
            }
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.h,
                null(),
            );
            DestroyMenu(menu);
            if chosen > 0 {
                push(self.h, Event::Cmd(chosen as _))
            }
        }
    }
    fn switch(&mut self, i: usize) {
        if i < self.cfg.tabs.len() {
            self.cfg.active = i;
            self.navigate()
        }
    }
    fn add(&mut self, t: Tab) {
        self.cfg.tabs.push(t);
        self.switch(self.cfg.tabs.len() - 1)
    }
    fn command(&mut self, id: usize) {
        let h = self.h;
        let i = self.cfg.active;
        let p = self.tab().path.clone();
        let files = || self.files();
        match id {
            PLAY | STOP_MEDIA | MUTE | AUTOPLAY | SEEK_TO | TRACKING => self.media_command(id),
            ADD => self.add(Tab::new(p)),
            PREFERENCES => self.preferences(),
            ABOUT => about::show(h, self.cfg.theme),
            TOGGLE => {
                self.cfg.preferences.quick = !self.cfg.preferences.quick;
                self.arrange();
                self.save(false);
            }
            ADD_QUICK => self.toggle_quick(),
            OVERFLOW => self.overflow(false),
            QUICK..BOOKMARK => {
                if let Some(q) = self.cfg.shortcuts.get(id - QUICK) {
                    self.go(q.path.clone())
                }
            }
            DUP => {
                let mut t = self.tab().clone();
                t.pin = false;
                self.add(t)
            }
            PIN => {
                self.tab_mut().pin = !self.tab().pin;
                self.tabs()
            }
            CLOSE => {
                if self.tab().pin {
                    self.info = "Pinned tab • unpin to close".into();
                    self.status()
                } else if self.cfg.tabs.len() == 1 {
                    push(h, Event::Close)
                } else {
                    self.closed.push(self.cfg.tabs.remove(i));
                    if self.closed.len() > 24 {
                        self.closed.remove(0);
                    }
                    self.switch(i.min(self.cfg.tabs.len() - 1))
                }
            }
            REOPEN => {
                if let Some(t) = self.closed.pop() {
                    self.add(t)
                }
            }
            EXIT => push(h, Event::Close),
            UP => {
                if drive_root(&p) {
                    self.go(THIS_PC.into())
                } else if let Some(parent) = network::parent(&p) {
                    self.go(parent)
                }
            }
            BACK | NEXT => {
                self.tab_mut().history(id == NEXT);
                self.navigate()
            }
            REFRESH => {
                self.recent = Default::default();
                self.follow_pending = true;
                self.roots();
                self.navigate()
            }
            MODE | PASTE | CUT | COPY | DELETE | RENAME | MKDIR | WITH | PROP if this_pc(&p) => {
                self.info =
                    "Open a drive to work with files. Ctrl+Shift+C copies a drive path.".into();
                self.status()
            }
            MODE | PASTE | CUT | COPY | DELETE | RENAME | MKDIR | WITH | PROP
                if network::server(&p).is_some() =>
            {
                self.info =
                    "Open a share to work with files. Ctrl+Shift+C copies a share path.".into();
                self.status()
            }
            MODE => {
                self.tab_mut().recursive = !self.tab().recursive;
                set(
                    self.c[MODE],
                    if self.tab().recursive {
                        "Subtree"
                    } else {
                        "Folder"
                    },
                );
                self.scan();
                edit(self.c[QUERY])
            }
            STAR => {
                if let Some(i) = self.cfg.favourites.iter().position(|t| t.path == p) {
                    self.cfg.favourites.remove(i);
                } else {
                    self.cfg.favourites.push(Shortcut::folder(p))
                }
                self.roots();
                self.save(false);
            }
            ITEMS => self.menu(id, shell_menu::anchor(self.c[LIST]), false),
            MENU | FAV | TABMENU => self.menu(id, pos(), false),
            DEFAULT => {
                if (!self.cfg.locked
                    || message(
                        h,
                        "Replace the locked layout and its default tabs?",
                        MB_YESNO | MB_DEFBUTTON2,
                    ) == IDYES)
                    && self.save(true)
                {
                    self.info = "Default layout and tabs saved".into();
                    self.status()
                }
            }
            LOCK => {
                if !self.cfg.locked && self.cfg.defaults.is_empty() && !self.save(true) {
                    return;
                }
                self.cfg.locked = !self.cfg.locked;
                self.save(false);
            }
            SESSION => {
                self.cfg.restore = !self.cfg.restore;
                self.save(false);
            }
            VIEW => self.view_menu(),
            _ if (FIRST_VIEW..FIRST_VIEW + MODES.len()).contains(&id) => {
                self.wheel = 0;
                self.change_view(MODES[id - FIRST_VIEW].0);
                focus(self.c[LIST]);
            }
            PANE | DETAILS_PANE => {
                let content = id == PANE;
                self.layout.preview = !self.layout.preview || self.layout.show_content != content;
                self.layout.show_content = content;
                if !self.layout.preview || !content {
                    focus(self.c[LIST]);
                }
                self.arrange();
                self.status()
            }
            ALL => select(self.c[LIST], -1, LVIS_SELECTED),
            COPY | CUT | PATH => {
                let f = files();
                if !f.is_empty() {
                    match clipboard::set(h, &f, id == CUT, id == PATH) {
                        Err(e) => error(h, e),
                        Ok(()) => {
                            self.info = format!(
                                "{} {} item(s)",
                                if id == CUT { "Cut" } else { "Copied" },
                                f.len()
                            );
                            self.status()
                        }
                    }
                }
            }
            PASTE => match clipboard::get(h) {
                Ok((f, c, s)) => self.transfer(f, p, c, s),
                Err(e) => error(h, e),
            },
            RENAME | MKDIR => self.prompt(id == MKDIR),
            APPLY | CANCEL => self.finish_prompt(id == APPLY),
            DELETE => {
                let f = files();
                if !f.is_empty()
                    && message(
                        h,
                        &format!(
                            "Delete {} selected item(s) via Windows?\n\nWindows may permanently delete items on network shares or volumes without a Recycle Bin. Cloud deletions can sync to other devices.",
                            f.len()
                        ),
                        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                    ) == IDYES
                {
                    self.operation(f, Action::Recycle, 0)
                }
            }
            OPEN | NEWTAB => {
                if let Some(r) = selected(self.c[LIST])
                    .first()
                    .and_then(|&i| self.view.rows.get(i))
                {
                    if r.dir {
                        let path = r.path.clone();
                        if id == NEWTAB {
                            self.add(Tab::new(path))
                        } else {
                            self.go(path)
                        }
                    } else if id == OPEN {
                        self.operation(vec![r.path.clone()], Action::Open, 0)
                    }
                }
            }
            PROP | WITH => self.operation(
                files(),
                if id == PROP {
                    Action::Properties
                } else {
                    Action::With
                },
                0,
            ),
            HELP => {
                message(
                    h,
                    "Ctrl+,   User Preferences     •     Right-click shortcuts for icon and colour\nCtrl+L   Address       Ctrl+F   Search       Ctrl+E   Folder / Subtree\nCtrl+T   New tab       Ctrl+Shift+T   Reopen       Ctrl+N   Window\nRight-click a tab to pin or duplicate. Drag tabs to reorder.\nDrag files to a tab or Rivet list to copy. Hold Shift to move.\nCtrl+Shift+C   Copy path       Ctrl+Shift+N   New folder\nF2   Rename selection       Alt+P   Preview pane       Alt+Shift+P   Details pane\nAlt+V   View menu       Ctrl+wheel   Change file layout       F5   Refresh\n\nSearch by partial name or wildcard. Combine with\next:jpg   size>1mb   size<5gb   after:2025-01-01   before:2026-01-01\nSubtree checks disk as well as indexed hints. Links are skipped.\ncontent:word   Windows index only, including subfolders.\nEsc stops a scan or clears a filter. Use Windows’ Cancel for Shell operations.",
                    MB_ICONINFORMATION,
                );
            }
            _ if (SORT..SORT + 6).contains(&id) => {
                self.layout.desc = self.layout.sort == id - SORT && !self.layout.desc;
                self.layout.sort = id - SORT;
                self.scan()
            }
            _ if (COL + 1..COL + 6).contains(&id) => {
                let n = id - COL;
                let width = if self.column_width(n) > 0 {
                    0
                } else {
                    self.px(Layout::default().columns[n])
                };
                self.layout.column_px[n] = width;
                self.layout.columns[n] = self.dip(width);
                if self.view.mode == FileView::Details {
                    send(self.c[LIST], LVM_SETCOLUMNWIDTH, n, width as _);
                }
            }
            _ if id >= BOOKMARK => {
                if let Some(t) = self.cfg.favourites.get(id - BOOKMARK) {
                    self.go(t.path.clone())
                }
            }
            _ => {}
        }
    }
    fn keys(&mut self, m: &MSG) -> bool {
        self.dispatch_key(m, key(VK_CONTROL), key(VK_MENU), key(VK_SHIFT))
    }
    fn dispatch_key(&mut self, m: &MSG, ctrl: bool, alt: bool, shift: bool) -> bool {
        let k = m.wParam as u16;
        if (m.hwnd == self.c[SNIPPET] || m.hwnd == self.c[PREVIEW])
            && !alt
            && !matches!(k, VK_ESCAPE | VK_TAB | VK_F5)
            && !(ctrl && matches!(k, VK_L | VK_T | VK_W | VK_N | VK_F))
        {
            return false;
        }
        if m.hwnd == self.c[SEEK]
            && !ctrl
            && !alt
            && matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END)
        {
            return false;
        }
        let editbox = m.hwnd == self.c[ADDR] || m.hwnd == self.c[QUERY];
        let id = match k {
            VK_ESCAPE => {
                if self.prompt.is_some() {
                    self.finish_prompt(false)
                } else if let Some(s) = &self.op {
                    s.store(true, Ordering::Relaxed);
                    self.progress =
                        "Stop requested • use Cancel in any Windows progress dialog".into();
                    self.status()
                } else if self.job.take().is_some() || self.delay.is_some() {
                    self.delay = None;
                    self.info = "Stopped • partial results".into();
                    self.status()
                } else if !self.tab().query.is_empty() {
                    set(self.c[QUERY], "");
                    focus(self.c[LIST])
                } else {
                    set(self.c[ADDR], address(&self.tab().path));
                    focus(self.c[LIST])
                }
                return true;
            }
            VK_F1 => HELP,
            VK_OEM_COMMA if ctrl => PREFERENCES,
            VK_F5 => REFRESH,
            VK_F2 if !editbox => RENAME,
            VK_APPS | VK_F10 if m.hwnd == self.c[TREE] && (k == VK_APPS || shift) => {
                push(self.h, Event::Favourite(None));
                return true;
            }
            VK_F10 if shift => ITEMS,
            VK_APPS => ITEMS,
            VK_L if ctrl => {
                edit(self.c[ADDR]);
                return true;
            }
            VK_F if ctrl => {
                edit(self.c[QUERY]);
                return true;
            }
            VK_E if ctrl => MODE,
            VK_T if ctrl && shift => REOPEN,
            VK_T if ctrl => ADD,
            VK_W if ctrl => CLOSE,
            VK_N if ctrl && shift => MKDIR,
            VK_N if ctrl => NEW,
            VK_TAB if ctrl => {
                let len = self.cfg.tabs.len();
                self.switch((self.cfg.active + if shift { len - 1 } else { 1 }) % len);
                return true;
            }
            VK_TAB => {
                let mut order = vec![LIST, TREE, ADDR, QUERY, SNIPPET, PREVIEW];
                order.retain(|&id| unsafe { IsWindowVisible(self.c[id]) != 0 });
                if let Some(i) = order.iter().position(|&x| self.c[x] == m.hwnd) {
                    let step = if shift { order.len() - 1 } else { 1 };
                    focus(self.c[order[(i + step) % order.len()]]);
                } else {
                    focus(self.c[LIST]);
                }
                return true;
            }
            VK_P if alt && shift => DETAILS_PANE,
            VK_P if alt => PANE,
            VK_V if alt => VIEW,
            VK_BROWSER_BACK => BACK,
            VK_BROWSER_FORWARD => NEXT,
            VK_LEFT if alt => BACK,
            VK_RIGHT if alt => NEXT,
            VK_UP if alt => UP,
            VK_RETURN if m.hwnd == self.c[ADDR] => APPLY,
            VK_RETURN if m.hwnd == self.c[QUERY] => {
                focus(self.c[LIST]);
                return true;
            }
            VK_A if ctrl && editbox => {
                edit(m.hwnd);
                return true;
            }
            _ if editbox => return false,
            VK_RETURN if alt => PROP,
            VK_RETURN if m.hwnd == self.c[LIST] => OPEN,
            VK_BACK => UP,
            VK_A if ctrl => ALL,
            VK_C if ctrl && shift => PATH,
            VK_C if ctrl => COPY,
            VK_V if ctrl => PASTE,
            VK_X if ctrl => CUT,
            VK_DELETE if m.hwnd == self.c[LIST] => DELETE,
            _ => return false,
        };
        push(self.h, Event::Cmd(id));
        true
    }
    fn event(&mut self, e: Event) {
        unsafe {
            match e {
                Event::Cmd(id) => self.command(id),
                Event::ItemMenu(p, row) => {
                    let list = self.c[LIST];
                    if let Some(i) = row {
                        if self.view.rows.get(i).is_none() {
                            return;
                        }
                        if !selected(list).contains(&i) {
                            select(list, -1, 0);
                            select(list, i as isize, LVIS_SELECTED | LVIS_FOCUSED);
                        }
                    }
                    self.menu(ITEMS, p, row.is_none());
                }
                Event::Layout => {
                    self.arrange();
                    if self.layout.preview && self.layout.show_content {
                        self.status();
                    }
                }
                Event::Tick => self.tick(),
                Event::Select => {
                    self.selection = true;
                    self.timer(20)
                }
                Event::Dpi(r) => {
                    let l = self.capture();
                    self.dpi = GetDpiForWindow(self.h).max(96) as _;
                    self.set_window_icons();
                    self.view.icons = crate::icons::Types::default();
                    let size = self.px(16);
                    self.view.icons.attach(self.c[LIST], size);
                    self.tree_images();
                    self.set_font();
                    for (i, v) in l.columns.iter().enumerate() {
                        self.layout.column_px[i] = self.px(*v);
                        if self.view.mode == FileView::Details {
                            send(self.c[LIST], LVM_SETCOLUMNWIDTH, i, self.px(*v) as _);
                        }
                    }
                    SetWindowPos(
                        self.h,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    self.arrange()
                }
                Event::Display => {
                    if IsIconic(self.h) == 0 && IsZoomed(self.h) == 0 {
                        let [x, y, w, h] = target(&self.capture());
                        SetWindowPos(
                            self.h,
                            null_mut(),
                            x,
                            y,
                            w,
                            h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                Event::ChangeTheme => {
                    self.palette();
                    self.colors()
                }
                Event::Query => {
                    let s = read(self.c[QUERY]).to_string_lossy().into_owned();
                    if s != self.tab().query {
                        self.tab_mut().query = s;
                        self.job = None;
                        self.delay = Some(
                            Instant::now()
                                + Duration::from_millis(if self.tab().recursive { 70 } else { 18 }),
                        );
                        self.timer(20)
                    }
                }
                Event::OpenTab(path) => {
                    if IsIconic(self.h) != 0 {
                        ShowWindow(self.h, SW_RESTORE);
                    }
                    SetForegroundWindow(self.h);
                    self.add(Tab::new(path));
                }
                Event::Tab(i) => {
                    if i != self.cfg.active {
                        self.switch(i)
                    }
                }
                Event::Favourite(point) => {
                    if let Some((index, anchor)) = self.favourite_at(point) {
                        self.edit_link(index, true, anchor)
                    }
                }
                Event::Custom(id) => {
                    if id == OVERFLOW {
                        self.overflow(true)
                    } else if id == ADD_QUICK {
                        self.preferences()
                    } else if id >= QUICK {
                        self.customise(id - QUICK)
                    }
                }
                Event::Go(i) => {
                    if i == (-2isize) as usize {
                        self.command(STAR);
                        return;
                    }
                    if let Some(p) = self.tree.get(i) {
                        self.go(p.clone());
                        focus(self.c[TREE])
                    }
                }
                Event::Expand(i, id) => self.expand(i, id, false),
                Event::Width(right, x) => self.resize_panel(right, x),
                Event::Motion => {
                    if !self.drag.is_empty() {
                        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                        set(
                            self.c[STATUS],
                            if key(VK_SHIFT) {
                                "Move to tab or window"
                            } else {
                                "Copy to tab or window   ·   Hold Shift to move"
                            },
                        )
                    }
                }
                Event::Drag
                    if !this_pc(&self.tab().path)
                        && network::server(&self.tab().path).is_none() =>
                {
                    self.drag = self.files();
                    if !self.drag.is_empty() {
                        SetCapture(self.h);
                    }
                }
                Event::Drop(f) => {
                    let i = hit(self.c[TABS], pos());
                    let dest = self
                        .cfg
                        .tabs
                        .get(i as usize)
                        .unwrap_or(self.tab())
                        .path
                        .clone();
                    self.transfer(f, dest, false, 0)
                }
                _ => {}
            }
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            self.player.session = None;
            self.tree_stop.store(true, Ordering::Relaxed);
            launch::unregister(self.h);
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
            if !self.tooltip.is_null() {
                DestroyWindow(self.tooltip);
            }
            if !self.view.badge.is_null() {
                DestroyWindow(self.view.badge);
            }
            DestroyWindow(self.h);
            for icon in self.window_icons {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
            DeleteObject(self.font);
            DeleteObject(self.list_font);
            DeleteObject(self.view.symbols);
            DeleteObject(self.view.bg);
            DeleteObject(self.view.field);
        }
    }
}

fn release(apps: &mut [App], i: usize) {
    unsafe {
        ReleaseCapture();

        let pt = pos();
        if let Some(from) = apps[i].moving.take() {
            let to = hit(apps[i].c[TABS], pt) as usize;
            let a = &mut apps[i];
            if from < a.cfg.tabs.len() && to < a.cfg.tabs.len() && from != to {
                let t = a.cfg.tabs.remove(from);
                a.cfg.tabs.insert(to, t);
                a.switch(to)
            }
        }
        let files = std::mem::take(&mut apps[i].drag);
        if files.is_empty() {
            return;
        }
        apps[i].status();
        let over = WindowFromPoint(pt);
        let dest = apps.iter().find_map(|a| {
            if over == a.c[LIST] {
                Some(a.tab().path.clone())
            } else if over == a.c[TABS] {
                a.cfg
                    .tabs
                    .get(hit(over, pt) as usize)
                    .map(|t| t.path.clone())
            } else {
                None
            }
        });
        if let Some(d) = dest {
            let cut = key(VK_SHIFT) && !key(VK_CONTROL);
            if message(
                apps[i].h,
                &format!(
                    "{} {} item(s) to\n{}?",
                    if cut { "Move" } else { "Copy" },
                    files.len(),
                    d.display()
                ),
                MB_OKCANCEL | MB_ICONQUESTION,
            ) == IDOK
            {
                apps[i].transfer(files, d, cut, 0)
            }
        }
    }
}
pub fn run() {
    unsafe {
        let _ole = windows::Win32::System::Ole::OleInitialize(None);
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
            dwICC: ICC_WIN95_CLASSES,
        });
        let module = GetModuleHandleW(null());
        let icon = LoadIconW(module, APP_ICON);
        let wc = WNDCLASSW {
            lpszClassName: CLASS,
            lpfnWndProc: Some(proc),
            hInstance: module,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            error(null_mut(), std::io::Error::last_os_error());
            return;
        }
        let mut resume = crate::install::dispatch();
        let mut portable = resume.as_ref().is_some_and(|s| s.portable);
        let mut arg = None;
        for s in std::env::args_os().skip(if resume.is_some() { 2 } else { 1 }) {
            if s == "--portable" {
                portable = true
            } else if s == "--this-pc" {
                arg = Some(THIS_PC.into())
            } else if let Ok(p) = network::resolve(None, s.as_ref()) {
                arg = Some(p)
            }
        }
        #[cfg(test)]
        if let Some(root) = std::env::var_os("RIVET_QA_UPDATES") {
            portable = true;
            arg = Some(PathBuf::from(root));
        }
        let path = settings(portable);
        portable = path == settings(true);
        crate::trust::configure(portable);
        use std::hash::{Hash, Hasher};
        let mut key = std::hash::DefaultHasher::new();
        path.to_string_lossy().to_lowercase().hash(&mut key);
        let profile = (key.finish() as usize).max(1);
        let handle = format!("Local\\Rivet-{profile:016x}");
        let mutex =
            windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, wide(handle).as_ptr());
        let secondary = mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS;
        if resume.is_some() && secondary {
            return;
        }
        if secondary
            && let Some(p) = &arg
            && launch::forward(profile, p)
        {
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            if _ole.is_ok() {
                windows::Win32::System::Ole::OleUninitialize()
            }
            return;
        }
        if !secondary {
            launch::PROFILE.set(profile);
        }
        let restore_before_pc = arg.as_deref().is_some_and(this_pc) && path.is_file();
        let (mut cfg, file) = match Config::read(&path) {
            Err(_) if resume.is_some() => return,
            Ok(c) => (c, Some(path)),
            Err(e) => {
                error(
                    null_mut(),
                    format!(
                        "Could not read settings. Starting without saving to protect your layout.\n{e}"
                    ),
                );
                (Config::default(), None)
            }
        };
        if secondary {
            cfg.tabs = vec![Tab::new(arg.unwrap_or_else(home))];
            cfg.active = 0
        } else if let Some(p) = arg {
            if restore_before_pc {
                if !this_pc(&cfg.tabs[cfg.active].path) {
                    cfg.active = cfg.tabs.len();
                    cfg.tabs.push(Tab::new(p));
                }
            } else {
                cfg.tabs = vec![Tab::new(p)];
                cfg.active = 0
            }
        }
        let mut apps = if let Some(s) = resume.as_mut() {
            let mut apps = Vec::new();
            for (i, win) in std::mem::take(&mut s.windows).into_iter().enumerate() {
                let mut current = cfg.clone();
                let layout = win.restore(&mut current);
                apps.push(App::build(
                    current,
                    if i == 0 { file.clone() } else { None },
                    i != 0,
                    Some(layout),
                ));
            }
            if crate::install::acknowledge(s).is_err() {
                return;
            }
            for app in &apps {
                ShowWindow(app.h, if app.layout.max { SW_MAXIMIZE } else { SW_SHOW });
            }
            let active = &apps[s.active];
            SetForegroundWindow(active.h);
            focus(active.c[LIST]);
            if s.rollback {
                error(
                    active.h,
                    "The update could not start. Rivet restored your previous version and session.",
                );
            }
            apps
        } else {
            vec![App::create(
                cfg,
                if secondary { None } else { file },
                secondary,
            )]
        };
        let mut checker = updater::Checker::new(!secondary);
        let mut msg = MSG::default();
        while !apps.is_empty() && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let host = GetAncestor(msg.hwnd, GA_ROOT);
            let mut handled = false;
            if let Some(a) = apps.iter_mut().find(|a| a.h == host) {
                handled = navigation(host, msg.message, msg.wParam, msg.lParam);
                if msg.message == WM_MOUSEWHEEL && msg.wParam & 8 != 0 {
                    let mut bounds = RECT::default();
                    GetWindowRect(a.c[LIST], &mut bounds);
                    let (x, y) = point(msg.lParam);
                    if PtInRect(&bounds, POINT { x, y }) != 0 {
                        a.zoom((msg.wParam >> 16) as i16 as i32);
                        handled = true;
                    }
                }
                if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                    handled = a.keys(&msg)
                }
                if msg.hwnd == a.c[TABS] && msg.message == WM_LBUTTONDOWN {
                    let idx = hit(a.c[TABS], msg.pt);
                    if idx >= 0 {
                        a.moving = Some(idx as usize);
                        if idx as usize != a.cfg.active {
                            a.switch(idx as _);
                        }
                        SetCapture(a.h);
                        handled = true
                    }
                }
                if msg.message == WM_MBUTTONUP && msg.hwnd == a.c[TABS] {
                    let idx = hit(a.c[TABS], msg.pt);
                    if idx >= 0 {
                        a.switch(idx as _);
                        a.command(CLOSE);
                        handled = true
                    }
                }
            }
            if !handled {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while let Some((h, e)) = QUEUE.with_borrow_mut(|q| q.pop_front()) {
                let Some(i) = apps.iter().position(|a| a.h == h) else {
                    continue;
                };
                if matches!(e, Event::Tick) {
                    checker.tick(&mut apps);
                }
                match e {
                    Event::Cmd(id @ (UPDATES | REVIEW_UPDATE)) => {
                        if checker.review(&mut apps, i, id == UPDATES, portable) {
                            apps.clear();
                            break;
                        }
                    }
                    Event::Close => {
                        if apps[i].op.is_some() {
                            error(h, "Finish or cancel the running operation first.");
                            continue;
                        }
                        if apps[i].save(false)
                            || message(h, "Close without saving changes?", MB_YESNO | MB_DEFBUTTON2)
                                == IDYES
                        {
                            apps.remove(i);
                        }
                    }
                    Event::Cmd(NEW) => {
                        let a = &apps[i];
                        let mut c = a.cfg.clone();
                        c.tabs = vec![Tab::new(a.tab().path.clone())];
                        c.active = 0;
                        c.layout = a.capture();
                        apps.push(App::create(c, None, true))
                    }
                    Event::Cmd(THEME) => {
                        let mode = (apps[i].cfg.theme.min(2) + 1) % 3;
                        for app in &mut apps {
                            app.cfg.theme = mode;
                            app.palette();
                            app.colors();
                        }
                    }
                    Event::Release => release(&mut apps, i),
                    _ => {
                        let settings = matches!(
                            &e,
                            Event::Cmd(PREFERENCES | ADD_QUICK | TOGGLE | STAR | AUTOPLAY)
                                | Event::Custom(_)
                                | Event::Favourite(_)
                        ) || matches!(&e,Event::Go(i) if *i==(-2isize) as usize);
                        apps[i].event(e);
                        if settings && apps.len() > 1 {
                            let pref = apps[i].cfg.preferences.clone();
                            let shortcuts = apps[i].cfg.shortcuts.clone();
                            let favourites = apps[i].cfg.favourites.clone();
                            for (j, a) in apps.iter_mut().enumerate() {
                                if i != j && a.cfg.favourites != favourites {
                                    let same_paths = a
                                        .cfg
                                        .favourites
                                        .iter()
                                        .map(|q| &q.path)
                                        .eq(favourites.iter().map(|q| &q.path));
                                    a.cfg.favourites = favourites.clone();
                                    if same_paths {
                                        a.tree_images()
                                    } else {
                                        a.roots()
                                    }
                                    a.save(false);
                                }
                                if i != j
                                    && (a.cfg.preferences != pref || a.cfg.shortcuts != shortcuts)
                                {
                                    a.cfg.preferences = pref.clone();
                                    a.cfg.shortcuts = shortcuts.clone();
                                    a.set_font();
                                    a.rebuild_quick();
                                    a.tabs();
                                    a.arrange();
                                    a.colors();
                                    a.status();
                                    a.save(false);
                                }
                            }
                        }
                    }
                }
            }
        }
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
        if _ole.is_ok() {
            windows::Win32::System::Ole::OleUninitialize()
        }
    }
}

// Preserve native tab/header hit testing, resizing, reordering and accessibility.
// Paint just the visible rectangles so the tab strip also follows the app palette.
unsafe extern "system" fn strip(
    h: H,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    owner: usize,
) -> isize {
    let view = GetWindowLongPtrW(owner as _, GWLP_USERDATA) as *const View;
    if view.is_null() || !matches!(m, WM_PAINT | WM_PRINTCLIENT | WM_ERASEBKGND) {
        return DefSubclassProc(h, m, w, l);
    }
    if m == WM_ERASEBKGND {
        return 1;
    }
    let v = &*view;
    let tabs = id == 1;
    let mut ps = PAINTSTRUCT::default();
    let dc = if m == WM_PAINT {
        BeginPaint(h, &mut ps)
    } else {
        w as _
    };
    if dc.is_null() {
        return 0;
    }
    let old = SaveDC(dc);
    let font = send(h, WM_GETFONT, 0, 0);
    if font != 0 {
        SelectObject(dc, font as _);
    }
    SetBkMode(dc, TRANSPARENT as _);
    let bounds = rect(h);
    FillRect(dc, &bounds, v.bg);
    let count = send(
        h,
        if tabs {
            TCM_GETITEMCOUNT
        } else {
            HDM_GETITEMCOUNT
        },
        0,
        0,
    )
    .max(0) as usize;
    let selected = if tabs {
        send(h, TCM_GETCURSEL, 0, 0) as usize
    } else {
        usize::MAX
    };
    let sort = GetPropW(h, w!("Rivet.Sort")) as usize;
    let scale = |n: i32| (n * GetDpiForWindow(h) as i32 + 48) / 96;
    for i in 0..count {
        let mut r = RECT::default();
        send(
            h,
            if tabs {
                TCM_GETITEMRECT
            } else {
                HDM_GETITEMRECT
            },
            i,
            &mut r as *mut _ as _,
        );
        if r.right <= r.left || r.left >= bounds.right || r.right <= 0 {
            continue;
        }
        r.top = 0;
        r.bottom = bounds.bottom;
        let mut s = if tabs {
            let mut buf = [0; 256];
            let mut item = TCITEMW {
                mask: TCIF_TEXT,
                pszText: buf.as_mut_ptr(),
                cchTextMax: 256,
                ..Default::default()
            };
            send(h, TCM_GETITEMW, i, &mut item as *mut _ as _);
            wide(os(&buf))
        } else {
            let arrow = if sort % 10 == i + 1 {
                if sort > 10 { "  ↓" } else { "  ↑" }
            } else {
                ""
            };
            if i == 4 && r.right - r.left < scale(95) {
                wide(arrow.trim())
            } else {
                wide(format!("{}{arrow}", TITLES.get(i).unwrap_or(&"")))
            }
        };
        if i == selected {
            FillRect(dc, &r, v.field);
            let line = RECT {
                top: r.bottom - scale(2),
                ..r
            };
            let accent = CreateSolidBrush(if v.dark { 0x71bfe4 } else { 0x2878a5 });
            FillRect(dc, &line, accent);
            DeleteObject(accent);
        } else {
            let line = RECT {
                left: r.right - 1,
                top: scale(4),
                bottom: r.bottom - scale(4),
                ..r
            };
            let edge = CreateSolidBrush(if v.dark { 0x454240 } else { 0xe0dfdb });
            FillRect(dc, &line, edge);
            DeleteObject(edge);
        }
        if !tabs && i == 4 && r.right - r.left < scale(95) {
            let arrow = sort % 10 == 5;
            let mut cloud_rect = r;
            if arrow {
                cloud_rect.right -= scale(11);
            }
            v.icons.clouds.draw_cloud(dc, cloud_rect, v.dark);
            if !arrow {
                continue;
            }
            r.left = r.right - scale(23);
        }
        SetTextColor(dc, if v.dark { 0xf1f0ec } else { 0x35302b });
        r.left += scale(6);
        r.right -= scale(5);
        if r.right > r.left {
            DrawTextW(
                dc,
                s.as_mut_ptr(),
                -1,
                &mut r,
                DT_VCENTER
                    | DT_SINGLELINE
                    | DT_END_ELLIPSIS
                    | if tabs {
                        DT_CENTER
                    } else if i == 1 {
                        DT_RIGHT
                    } else {
                        DT_LEFT
                    },
            );
        }
    }
    RestoreDC(dc, old);
    if m == WM_PAINT {
        EndPaint(h, &ps);
    }
    0
}

#[cfg(test)]
#[test]
fn tabs_and_transfers() {
    fn settle(a: &mut App) {
        let now = Instant::now();
        loop {
            while let Some((_, e)) = QUEUE.with_borrow_mut(|q| q.pop_front()) {
                a.event(e)
            }
            a.tick();
            if a.job.is_none() && a.op.is_none() && a.delay.is_none() {
                break;
            }
            assert!(now.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(10))
        }
    }
    fn chord(a: &mut App, k: u16, shift: bool) {
        // Inject the chord into the real dispatcher without altering the keyboard queue.
        assert!(a.dispatch_key(
            &MSG {
                hwnd: a.c[LIST],
                message: WM_KEYDOWN,
                wParam: k as _,
                ..Default::default()
            },
            true,
            false,
            shift
        ));
        settle(a)
    }
    clipboard::FIXTURE.set(Some((vec![], false)));
    let base = std::env::temp_dir().join(format!("rivet-tabs-{}", std::process::id()));
    let src = base.join("A");
    let dest = base.join("B");
    let other = base.join("C");
    std::fs::create_dir(&base).unwrap();
    for p in [&src, &dest, &other] {
        std::fs::create_dir(p).unwrap()
    }
    std::fs::write(src.join("sample.txt"), b"rivet").unwrap();
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
            dwICC: ICC_WIN95_CLASSES,
        });
        assert_ne!(
            RegisterClassW(&WNDCLASSW {
                lpszClassName: CLASS,
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(null()),
                ..Default::default()
            }),
            0
        );
        let mut a = App::create(
            Config {
                tabs: vec![Tab::new(src.clone())],
                ..Default::default()
            },
            None,
            false,
        );
        ShowWindow(a.h, SW_HIDE);
        // Exercise the actual WM_SETICON path without changing desktop scaling.
        let initial_dpi = a.dpi;
        for dpi in [96, 120, 144, 192, initial_dpi] {
            a.dpi = dpi;
            a.set_window_icons();
            for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
                let icon = send(a.h, WM_GETICON, kind as _, 0) as HICON;
                assert!(!icon.is_null());
                let mut info = ICONINFO::default();
                assert_ne!(GetIconInfo(icon, &mut info), 0);
                let mut bmp = BITMAP::default();
                assert_ne!(
                    GetObjectW(
                        info.hbmColor,
                        size_of::<BITMAP>() as _,
                        (&mut bmp as *mut BITMAP).cast()
                    ),
                    0
                );
                DeleteObject(info.hbmMask);
                DeleteObject(info.hbmColor);
                let size = GetSystemMetricsForDpi(metric, dpi as u32);
                assert_eq!((bmp.bmWidth, bmp.bmHeight), (size, size));
            }
        }
        settle(&mut a);
        let list = a.c[LIST];
        assert_eq!(a.tree_location(), Some(&src));
        let original = a.capture();
        select(list, 0, LVIS_SELECTED | LVIS_FOCUSED);
        a.zoom(60);
        assert_eq!(a.layout.view, FileView::Details);
        a.zoom(60);
        assert_eq!(a.layout.view, FileView::List);
        a.zoom(-120);
        assert_eq!(a.layout.view, FileView::Details);
        for (i, (mode, _)) in MODES.iter().enumerate() {
            a.command(FIRST_VIEW + i);
            assert_eq!(a.view.mode, *mode);
            assert_eq!(selected(list), [0]);
            assert_eq!(a.capture().column_px, original.column_px);
            assert_eq!(a.capture().order, original.order);
        }
        a.change_view(FileView::Details);
        select(list, -1, 0);
        chord(&mut a, VK_T, false);
        a.go(dest.clone());
        settle(&mut a);
        assert_eq!(a.tree_location(), Some(&dest));
        chord(&mut a, VK_TAB, true);
        assert_eq!(a.tab().path, src);
        assert_eq!(a.tree_location(), Some(&src));
        select(a.c[LIST], 0, LVIS_SELECTED);
        chord(&mut a, VK_C, false);
        chord(&mut a, VK_TAB, false);
        chord(&mut a, VK_V, false);
        assert_eq!(std::fs::read(dest.join("sample.txt")).unwrap(), b"rivet");
        select(a.c[LIST], 0, LVIS_SELECTED);
        chord(&mut a, VK_X, false);
        chord(&mut a, VK_T, false);
        a.go(other.clone());
        settle(&mut a);
        chord(&mut a, VK_V, false);
        assert!(!dest.join("sample.txt").exists());
        assert_eq!(std::fs::read(other.join("sample.txt")).unwrap(), b"rivet");
        assert!(src.join("sample.txt").exists());
        chord(&mut a, VK_W, false);
        assert_eq!(a.tab().path, dest);
        chord(&mut a, VK_T, true);
        assert_eq!(a.tab().path, other);
        assert_eq!(a.tree_location(), Some(&other));
        assert!(navigation(a.h, WM_XBUTTONDOWN, 1 << 16, 0));
        assert!(navigation(a.h, WM_XBUTTONUP, 1 << 16, 0));
        settle(&mut a);
        assert_eq!(a.tab().path, dest);
        assert!(navigation(a.h, WM_APPCOMMAND, 0, 2 << 16));
        settle(&mut a);
        assert_eq!(a.tab().path, other);
        assert_eq!(a.tree_location(), Some(&other));
        assert!(!navigation(a.h, WM_APPCOMMAND, 0, 9 << 16));
        for ext in ["xlsx", "docx", "pdf", "png", "pptx", "url", "exe", "zip"] {
            std::fs::write(other.join(format!("Example.{ext}")), b"test").unwrap();
        }
        a.navigate();
        settle(&mut a);
        for r in &a.view.rows {
            a.view.icons.lookup(r);
        }
        let t = Instant::now();
        loop {
            a.tick();
            if a.view
                .rows
                .iter()
                .all(|r| a.view.icons.lookup(r) > 1 || a.view.icons.fallback(r))
            {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(20))
        }
        let mut indexes = HashSet::new();
        for r in &a.view.rows {
            let slot = a.view.icons.lookup(r);
            println!("{} icon slot {slot}", r.kind);
            if slot > 1 {
                assert!(indexes.insert(slot));
            }
        }
        assert!(!indexes.is_empty());
        a.command(STAR);
        assert_eq!(a.cfg.favourites[0].path, other);
        let root = send(a.c[TREE], TVM_GETNEXTITEM, TVGN_ROOT as _, 0);
        let child = send(a.c[TREE], TVM_GETNEXTITEM, TVGN_CHILD as _, root);
        assert_ne!(child, 0);
        let mut item = TVITEMW {
            mask: TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE,
            hItem: child,
            ..Default::default()
        };
        send(a.c[TREE], TVM_GETITEMW, 0, &mut item as *mut _ as _);
        assert_eq!(a.tree[item.lParam as usize], other);
        assert_eq!(
            (item.iImage, item.iSelectedImage),
            (tree::FIRST_FAV, tree::FIRST_FAV)
        );
        std::fs::create_dir(other.join("Nested")).unwrap();
        assert_ne!(send(a.c[TREE], TVM_EXPAND, TVE_EXPAND as _, child), 0);
        let start = Instant::now();
        while !a.tree.contains(&other.join("Nested")) {
            settle(&mut a);
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "waiting for nested folders"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let nested = send(a.c[TREE], TVM_GETNEXTITEM, TVGN_CHILD as _, child);
        assert_eq!(
            send(a.c[TREE], TVM_GETNEXTITEM, TVGN_NEXTVISIBLE as _, child),
            nested
        );
        item.hItem = nested;
        assert_ne!(
            send(a.c[TREE], TVM_GETITEMW, 0, &mut item as *mut _ as _),
            0
        );
        assert_eq!(a.tree[item.lParam as usize], other.join("Nested"));
        assert_eq!(
            (item.iImage, item.iSelectedImage),
            (tree::FOLDER, tree::FOLDER)
        );
        let before = a.cfg.shortcuts.clone();
        send(a.c[TREE], TVM_SELECTITEM, TVGN_CARET as _, child);
        let (i, mut anchor) = a.favourite_at(None).unwrap();
        assert_eq!(i, 0);
        anchor.y -= 4;
        assert_eq!(a.favourite_at(Some(anchor)).unwrap().0, 0);
        a.apply_link(i, true, 107);
        a.apply_link(i, true, 202);
        assert_eq!(a.cfg.favourites[i].icon, 7);
        assert_eq!(a.cfg.favourites[i].color, 0x989008);
        assert_eq!(a.cfg.shortcuts, before);
        assert_eq!(
            ImageList_GetImageCount(a.tree_art.handle),
            tree::FIRST_FAV + 1
        );
        assert_eq!(send(a.c[TREE], TVM_GETNEXTITEM, TVGN_CARET as _, 0), child);
        let folders = send(a.c[TREE], TVM_GETNEXTITEM, TVGN_NEXT as _, root);
        item.hItem = send(a.c[TREE], TVM_GETNEXTITEM, TVGN_CHILD as _, folders);
        assert_ne!(
            send(a.c[TREE], TVM_GETITEMW, 0, &mut item as *mut _ as _),
            0
        );
        assert_eq!(
            (item.iImage, item.iSelectedImage),
            (tree::FOLDER, tree::FOLDER)
        );
        let n = a.quick.len();
        a.command(ADD_QUICK);
        assert_eq!(a.quick.len(), n + 1);
        assert_eq!(a.view.shortcuts[n].path, other);
        // A real button forwards the right-click notification to the parent.
        send(a.quick[n], WM_CONTEXTMENU, a.quick[n] as _, -1);
        let menu = QUEUE.with_borrow_mut(|q| q.pop_back());
        assert!(matches!(menu,Some((_,Event::Custom(id))) if id==QUICK+n));
        a.command(BACK);
        settle(&mut a);
        a.command(QUICK + n);
        settle(&mut a);
        assert_eq!(a.tab().path, other);
        assert_eq!(a.tree_location(), Some(&other));
        a.command(ADD_QUICK);
        assert_eq!(a.quick.len(), n);
        assert_eq!(a.cfg.favourites.len(), 1);
        // A shortcut to a nested sync root must win over the drive and Home.
        let library = other.join("Nested");
        let mut deep = library.clone();
        for i in 0..32 {
            deep.push(format!("Level-{i}"));
        }
        std::fs::create_dir_all(&deep).unwrap();
        let library_node = a.node(
            a.branches.folders,
            library.clone(),
            "Test library".to_owned(),
        );
        let history = a.tab().back.len();
        a.go(deep.clone());
        settle(&mut a);
        assert_eq!(a.tree_location(), Some(&deep));
        let mut cursor = send(a.c[TREE], TVM_GETNEXTITEM, TVGN_CARET as _, 0);
        let mut rect = RECT::default();
        std::ptr::write_unaligned((&mut rect as *mut RECT).cast::<isize>(), cursor);
        assert_ne!(
            send(a.c[TREE], TVM_GETITEMRECT, 1, &mut rect as *mut _ as _),
            0
        );
        let mut client = RECT::default();
        GetClientRect(a.c[TREE], &mut client);
        assert!(
            rect.top >= 0 && rect.bottom <= client.bottom,
            "folder outside viewport"
        );
        for _ in 0..32 {
            cursor = send(a.c[TREE], TVM_GETNEXTITEM, TVGN_PARENT as _, cursor);
        }
        assert_eq!(cursor, library_node);
        assert_eq!(a.tab().back.len(), history + 1);
        let before_count = a.tree.len();
        a.command(BACK);
        a.command(NEXT);
        settle(&mut a);
        assert_eq!(a.tree_location(), Some(&deep));
        assert_eq!(a.tree.len(), before_count);
        a.go(library.clone());
        settle(&mut a);
        assert_eq!(a.tree_location(), Some(&library));
        // Exercise address Enter, filtering and share navigation entirely offline.
        let address = a.c[ADDR];
        let host = r"\\rivet-test.invalid\";
        let share = r"\\rivet-test.invalid\Shared files";
        set(address, host);
        assert!(a.dispatch_key(
            &MSG {
                hwnd: address,
                message: WM_KEYDOWN,
                wParam: VK_RETURN as _,
                ..Default::default()
            },
            false,
            false,
            false
        ));
        settle(&mut a);
        assert_eq!(read(address), host);
        assert_eq!(a.tree_location(), Some(&a.tab().path));
        assert_eq!(read(a.c[MODE]), "Shares");
        assert_eq!(network::SHARE_READS.load(Ordering::Relaxed), 1);
        assert_eq!(a.view.rows.len(), 2);
        set(a.c[QUERY], "shared");
        settle(&mut a);
        assert_eq!(a.view.rows.len(), 1);
        assert_eq!(a.view.rows[0].cell(5), host);
        assert_eq!(a.view.rows[0].path.as_os_str(), share);
        select(a.c[LIST], 0, LVIS_SELECTED | LVIS_FOCUSED);
        a.command(OPEN);
        settle(&mut a);
        assert_eq!(read(address), share);
        assert_eq!(a.tree_location(), Some(&a.tab().path));
        let share_rows = a.cache.clone().unwrap();
        assert_ne!(read(a.c[MODE]), "Shares");
        for (id, expected) in [
            (UP, host),
            (UP, host),
            (BACK, share),
            (NEXT, host),
            (REFRESH, host),
        ] {
            a.command(id);
            settle(&mut a);
            assert_eq!(read(address), expected);
            assert_eq!(a.tree_location(), Some(&a.tab().path));
            assert_eq!(
                network::SHARE_READS.load(Ordering::Relaxed),
                if id == REFRESH { 2 } else { 1 }
            );
            if expected != host {
                assert!(!Arc::ptr_eq(a.cache.as_ref().unwrap(), &share_rows));
            }
        }
        set(address, r"\\rivet-test.invalid\Shared files\資料");
        a.command(APPLY);
        settle(&mut a);
        assert_eq!(read(address), r"\\rivet-test.invalid\Shared files\資料");
        a.command(UP);
        settle(&mut a);
        assert_eq!(a.tab().path, std::path::Path::new(share));
        assert_eq!(network::SHARE_READS.load(Ordering::Relaxed), 2);
        assert_eq!(a.tree_location(), Some(&a.tab().path));
    }
    std::fs::remove_dir_all(base).unwrap()
}
