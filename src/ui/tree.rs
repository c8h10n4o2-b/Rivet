// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::art::Images;

pub(super) const FOLDER: i32 = 0;
pub(super) const DRIVE: i32 = 1;
pub(super) const STAR_IMAGE: i32 = 2;
pub(super) const PLUS: i32 = 3;
pub(super) const FIRST_FAV: i32 = 4;

const LOADING: isize = -3;

// The current file list always gets a fresh read on navigation. Tree branches
// can reuse recent complete listings, and only server roots can replay one
// into the main list. A cache hit never extends the original deadline.
#[derive(Default)]
pub(super) struct Recent(VecDeque<(PathBuf, Instant, Arc<Rows>)>);

impl Recent {
    const TTL: Duration = Duration::from_secs(30);
    const MAX_ROWS: usize = 4096;
    pub(super) fn get(&self, path: &std::path::Path) -> Option<Arc<Rows>> {
        self.0
            .iter()
            .find(|(p, time, _)| p == path && time.elapsed() < Self::TTL)
            .map(|(_, _, rows)| rows.clone())
    }
    pub(super) fn remember(&mut self, path: PathBuf, rows: Arc<Rows>) {
        self.0
            .retain(|(p, time, _)| p != &path && time.elapsed() < Self::TTL);
        if rows.len() > Self::MAX_ROWS {
            return;
        }
        let rows = if network::server(&path).is_some() {
            rows
        } else {
            // Retain only subdirectories for a return to this tree branch.
            let dirs: Rows = rows.iter().filter(|r| r.dir).cloned().collect();
            if dirs.is_empty() {
                return;
            }
            Arc::new(dirs)
        };
        self.0.push_front((path, Instant::now(), rows));
        while self.0.len() > 8 || self.0.iter().map(|v| v.2.len()).sum::<usize>() > Self::MAX_ROWS {
            self.0.pop_back();
        }
    }
}

// Root lookup is independent of Favourites. For a synced folder the deepest
// matching known location wins over Home or the drive. Children are keyed by
// their parent handle so favourite branches keep independent artwork.
#[derive(Default)]
pub(super) struct Branches {
    pub folders: isize,
    pub drives: isize,
    nodes: std::collections::HashMap<(isize, PathBuf), isize>,
}

fn key(path: &std::path::Path) -> PathBuf {
    match path.to_str() {
        Some(text) => text.to_lowercase().into(),
        None => path.to_owned(), // preserve unpaired UTF-16
    }
}

impl Branches {
    fn slot(&self, parent: isize, path: &std::path::Path) -> (isize, PathBuf) {
        let root = parent == self.folders || parent == self.drives;
        if root {
            (TVI_ROOT, key(path))
        } else {
            (
                parent,
                key(path.file_name().map(std::path::Path::new).unwrap_or(path)),
            )
        }
    }
    fn find(&self, parent: isize, path: &std::path::Path) -> Option<isize> {
        self.nodes.get(&self.slot(parent, path)).copied()
    }
    pub(super) fn record(&mut self, parent: isize, path: &std::path::Path, item: isize) {
        if item != 0 {
            self.nodes.entry(self.slot(parent, path)).or_insert(item);
        }
    }
}

fn index(h: H, item: isize) -> Option<usize> {
    let mut t = TVITEMW {
        mask: TVIF_PARAM,
        hItem: item,
        ..Default::default()
    };
    if item == 0 || send(h, TVM_GETITEMW, 0, &mut t as *mut _ as _) == 0 {
        return None;
    }
    usize::try_from(t.lParam).ok()
}

impl App {
    fn child_folder(&mut self, parent: isize, path: PathBuf) -> isize {
        if let Some(item) = self.branches.find(parent, &path) {
            return item;
        }
        let name = label(&path);
        // A previously empty folder may now contain the new location.
        let item = TVITEMW {
            mask: TVIF_CHILDREN,
            hItem: parent,
            cChildren: 1,
            ..Default::default()
        };
        send(self.c[TREE], TVM_SETITEMW, 0, ptr(&item));
        self.node(parent, path, name)
    }

    pub(super) fn tree_location(&self) -> Option<&PathBuf> {
        let h = self.c[TREE];
        let item = send(h, TVM_GETNEXTITEM, TVGN_CARET as _, 0);
        self.tree.get(index(h, item)?)
    }

    // Only the active list worker can confirm a new location. Stale tree
    // responses can fill siblings but never change the current selection.
    pub(super) fn follow_folder(&mut self) {
        if !self.follow_pending {
            return;
        }
        self.follow_pending = false;
        let h = self.c[TREE];
        let target = self.tab().path.clone();
        if self.tree_location() == Some(&target) {
            return;
        }
        let mut path = target;
        let mut below = vec![];
        let mut item = loop {
            if let Some(found) = self.branches.find(self.branches.folders, &path) {
                break found;
            }
            let Some(parent) = network::parent(&path) else {
                // Direct UNC input can skip listing the server entirely.
                let title = if network::server(&path).is_some() {
                    path.display().to_string().trim_end_matches('\\').to_owned()
                } else {
                    label(&path)
                };
                break self.node(self.branches.folders, path, title);
            };
            below.push(path);
            path = parent;
        };
        // Build only the path. Expanding a deep typed location must never
        // trigger an extra SMB or OneDrive listing per ancestor.
        self.view.following.set(true);
        for child in below.into_iter().rev() {
            if item == 0 {
                break;
            }
            let parent = item;
            item = self.child_folder(parent, child);
            send(h, TVM_EXPAND, TVE_EXPAND as _, parent);
            if let Some(i) = index(h, parent) {
                self.expand(i, parent, true);
            }
        }
        if item != 0 {
            send(h, TVM_SELECTITEM, TVGN_CARET as _, item);
            send(h, TVM_ENSUREVISIBLE, 0, item);
        }
        self.view.following.set(false);
    }
}

// The native tree cancels an expansion when TVN_ITEMEXPANDING returns with
// no children. Supply a temporary row while the worker enumerates the folder.
pub(super) fn loading(h: H, parent: isize) {
    if send(h, TVM_GETNEXTITEM, TVGN_CHILD as _, parent) != 0 {
        return;
    }
    let mut label = wide("Loading…");
    let item = TVITEMW {
        mask: TVIF_TEXT | TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE,
        pszText: label.as_mut_ptr(),
        lParam: LOADING,
        iImage: I_IMAGENONE,
        iSelectedImage: I_IMAGENONE,
        ..Default::default()
    };
    let data = TVINSERTSTRUCTW {
        hParent: parent,
        hInsertAfter: TVI_FIRST,
        Anonymous: TVINSERTSTRUCTW_0 { item },
    };
    send(h, TVM_INSERTITEMW, 0, ptr(&data));
}
impl App {
    pub(super) fn receive_children(&mut self, parent: isize, paths: Vec<PathBuf>, error: String) {
        let h = self.c[TREE];
        let first = send(h, TVM_GETNEXTITEM, TVGN_CHILD as _, parent);
        let mut t = TVITEMW {
            mask: TVIF_PARAM,
            hItem: first,
            ..Default::default()
        };
        let pending = first != 0
            && send(h, TVM_GETITEMW, 0, &mut t as *mut _ as _) != 0
            && t.lParam == LOADING;
        let empty = paths.is_empty();
        for path in paths {
            if self.branches.find(parent, &path).is_none() {
                let name = label(&path);
                self.node(parent, path, name);
            }
        }
        if pending {
            send(h, TVM_DELETEITEM, 0, first);
            if empty {
                t.hItem = parent;
                if error.is_empty() {
                    t.mask = TVIF_CHILDREN;
                    t.cChildren = 0;
                    send(h, TVM_SETITEMW, 0, ptr(&t));
                } else if send(h, TVM_GETITEMW, 0, &mut t as *mut _ as _) != 0 {
                    self.expanded.remove(&(t.lParam as usize));
                    send(
                        h,
                        TVM_EXPAND,
                        (TVE_COLLAPSE | TVE_COLLAPSERESET) as _,
                        parent,
                    );
                }
            }
        }
        if empty && error.is_empty() && !pending {
            // The target was inserted before its siblings. Sorting can move
            // it below the viewport. Never select a target from a late reply.
            send(h, TVM_SORTCHILDREN, 0, parent);
            let selected = send(h, TVM_GETNEXTITEM, TVGN_CARET as _, 0);
            let mut ancestor = selected;
            while ancestor != 0 {
                ancestor = send(h, TVM_GETNEXTITEM, TVGN_PARENT as _, ancestor);
                if ancestor == parent {
                    send(h, TVM_ENSUREVISIBLE, 0, selected);
                    break;
                }
            }
        }
        if !error.is_empty() {
            self.info = error
        }
    }
    // The tree borrows a single list for selected and normal items. Nested
    // folders share slot 0. No path lookup or shell work is needed on expansion.
    pub(super) fn tree_images(&mut self) {
        let icons = Images::new(self.px(16));
        icons.folder(0x29a1dc);
        icons.glyph(SYMBOLS[10].1, 0x999999);
        icons.glyph(SYMBOLS[6].1, 0x29a1dc);
        icons.glyph("\u{e710}", 0x999999);
        for q in &self.cfg.favourites {
            match SYMBOLS.get(q.icon) {
                Some((_, s)) if q.icon != 0 => icons.glyph(s, q.color),
                _ => icons.folder(q.color),
            };
        }
        send(
            self.c[TREE],
            TVM_SETIMAGELIST,
            TVSIL_NORMAL as _,
            icons.handle,
        );
        self.tree_art = icons;
        redraw(self.c[TREE]);
    }

    // A mouse menu targets the row under the pointer without navigating.
    // Shift+F10 follows the keyboard selection, even when the pointer is elsewhere.
    pub(super) fn favourite_at(&self, point: Option<POINT>) -> Option<(usize, POINT)> {
        let h = self.c[TREE];
        let (item, anchor) = if let Some(mut pt) = point {
            let screen = pt;
            unsafe {
                ScreenToClient(h, &mut pt);
            }
            let mut hit = TVHITTESTINFO {
                pt,
                ..Default::default()
            };
            let id = send(h, TVM_HITTEST, 0, &mut hit as *mut _ as _);
            if hit.flags & (TVHT_ONITEM | TVHT_ONITEMRIGHT) == 0 {
                return None;
            }
            (id, screen)
        } else {
            let id = send(h, TVM_GETNEXTITEM, TVGN_CARET as _, 0);
            let mut r = RECT::default();
            unsafe {
                std::ptr::write_unaligned((&mut r as *mut RECT).cast::<isize>(), id);
            }
            if send(h, TVM_GETITEMRECT, 1, &mut r as *mut _ as _) == 0 {
                return None;
            }
            let mut pt = POINT {
                x: r.left,
                y: r.bottom,
            };
            unsafe {
                ClientToScreen(h, &mut pt);
            }
            (id, pt)
        };
        if item == 0 {
            return None;
        }
        let mut t = TVITEMW {
            mask: TVIF_PARAM,
            hItem: item,
            ..Default::default()
        };
        if send(h, TVM_GETITEMW, 0, &mut t as *mut _ as _) == 0 {
            return None;
        }
        // roots() inserts all favourite paths first, before the ordinary roots.
        let i = t.lParam as usize;
        (i < self.cfg.favourites.len()).then_some((i, anchor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn share_cache_bounds_and_deadline() {
        let mut recent = Recent::default();
        let p = |i| PathBuf::from(format!(r"\\host{i}\"));
        for i in 0..9 {
            recent.remember(p(i), Arc::default());
        }
        assert!(recent.get(&p(0)).is_none());
        let now = recent.0[0].1;
        assert!(recent.get(&p(8)).is_some());
        assert_eq!(recent.0[0].1, now);
        recent.0[0].1 = now - Recent::TTL;
        assert!(recent.get(&p(8)).is_none());
    }
}
