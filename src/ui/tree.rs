use super::*;
use crate::art::Images;

pub(super) const FOLDER: i32 = 0;
pub(super) const DRIVE: i32 = 1;
pub(super) const STAR_IMAGE: i32 = 2;
pub(super) const PLUS: i32 = 3;
pub(super) const FIRST_FAV: i32 = 4;

const LOADING: isize = -3;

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
            let name = label(&path);
            self.node(parent, path, name);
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
