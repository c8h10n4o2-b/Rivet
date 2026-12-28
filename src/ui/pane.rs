// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::preview::{Output, Picture};
pub(super) const PANE_DIVIDER: usize = 34;
pub(super) const PICTURE: usize = 35;
pub(super) const SNIPPET: usize = 36;

impl App {
    pub(super) fn pane_space(&self, width: i32) -> i32 {
        if self.layout.preview && width >= 520 {
            (self.layout.pane_width + divider::WIDTH).min(width - 340)
        } else {
            0
        }
    }
    pub(super) fn resize_panel(&mut self, right: bool, x: Option<i32>) {
        let width = self.dip(rect(self.h).right);
        if right {
            let value = x
                .map_or(Layout::default().pane_width, |v| {
                    width - self.dip(v) - divider::WIDTH
                })
                .clamp(160, (width - 340 - divider::WIDTH).max(160));
            self.layout.pane_width = value;
        } else {
            let value = x
                .map_or(Layout::default().tree, |v| self.dip(v))
                .clamp(100, divider::limit(width, self.pane_space(width)));
            self.layout.tree = value;
        }
        self.arrange();
    }
    pub(super) fn update_pane(&mut self, indices: &[usize], sum: u64) {
        let row = if indices.len() == 1 {
            self.view.rows.get(indices[0]).cloned()
        } else {
            None
        };
        let content = self.layout.preview
            && self.layout.show_content
            && self.pane_space(self.dip(rect(self.h).right)) > 0
            && unsafe { IsIconic(self.h) == 0 };
        // Filter before scheduling any worker or opening the selected file.
        let skip = row.as_deref().filter(|_| content).and_then(|r| {
            let prefs = &self.cfg.preferences;
            if r.dir {
                Some("Folder selected")
            } else if prefs.previews(&r.kind) {
                None
            } else if !prefs.office && crate::office::supports(r) {
                Some("Office previews are turned off in User Preferences.")
            } else if crate::preview_types::GROUPS
                .iter()
                .any(|types| types.contains(&r.kind.as_str()))
            {
                Some("Preview disabled for this file type in User Preferences.")
            } else {
                Some("No preview for this file type.")
            }
        });
        self.worker.pane = self.c[PICTURE] as usize;
        let mut target = if content && skip.is_none() {
            row.clone()
        } else {
            None
        };
        let media_changed = self.media_select(&mut target);
        if self.worker.select(target) || media_changed {
            self.view.picture = None;
            self.view.text = false;
            if self.player.row.is_none() {
                self.view.note = "Loading preview…";
            }
            set(self.c[SNIPPET], "");
            self.arrange();
            self.timer(20);
        }
        if !self.layout.preview {
            return;
        }
        if let Some(note) = skip {
            self.view.note = note;
        }
        if row.is_none() {
            self.view.note = if indices.len() > 1 {
                "Select one file to preview"
            } else {
                "Select a file to preview"
            };
        }
        let text = if let Some(row) = row {
            let dimensions = self
                .view
                .picture
                .as_ref()
                .map(|p| {
                    if row.kind == "PDF" {
                        "    Page 1".to_owned()
                    } else {
                        format!("    {} × {}", p.original.0, p.original.1)
                    }
                })
                .unwrap_or_default();
            if crate::model::drive_root(&row.path) {
                format!("{}\r\n{}\r\n{}", row.name, row.kind, row.path.display())
            } else if crate::network::share(&row.path).is_some() {
                format!("{}\r\nNetwork share\r\n{}", row.name, row.path.display())
            } else {
                format!(
                    "{}\r\n{}    {}{}\r\nModified    {}\r\n{}{}",
                    row.name,
                    row.kind,
                    row.cell(1),
                    dimensions,
                    row.date,
                    if row.cloud.is_empty() {
                        String::new()
                    } else {
                        format!("{}\r\n", row.cloud)
                    },
                    row.cell(5)
                )
            }
        } else if !indices.is_empty() {
            format!("{} selected\r\n{}", indices.len(), search::bytes(sum))
        } else {
            "Select an item to see its details.".to_string()
        };
        set(self.c[PREVIEW], format!("DETAILS\r\n\r\n{text}"));
        if content {
            set(self.c[PICTURE], self.view.note);
            redraw(self.c[PICTURE]);
        }
    }
    pub(super) fn poll_preview(&mut self) -> bool {
        if self.poll_media() {
            return true;
        }
        if let Some(result) = self.worker.poll() {
            match result {
                Output::Image(image) => self.view.picture = Some(image),
                Output::OfficeStatus(note) | Output::Note(note) => self.view.note = note,
                Output::Text(text) => {
                    set(self.c[SNIPPET], text);
                    self.view.text = true;
                }
            }
            self.arrange();
            return true;
        }
        if let Some(picture) = &mut self.view.picture {
            if picture.advance() {
                redraw(self.c[PICTURE])
            }
        }
        false
    }
}

pub(super) unsafe fn paint(v: &View, d: &DRAWITEMSTRUCT) {
    let dc = d.hDC;
    let mut r = d.rcItem;
    let old = SaveDC(dc);
    if let Some(Picture {
        width,
        height,
        frames,
        index,
        ..
    }) = &v.picture
    {
        let scale = ((r.right - r.left) as f64 / *width as f64)
            .min((r.bottom - r.top) as f64 / *height as f64);
        let w = (*width as f64 * scale).round().max(1.) as i32;
        let h = (*height as f64 * scale).round().max(1.) as i32;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: *width,
                biHeight: -*height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let x = (r.right + r.left - w) / 2;
        let y = (r.bottom + r.top - h) / 2;
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            x,
            y,
            w,
            h,
            0,
            0,
            *width,
            *height,
            frames[*index].as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        ExcludeClipRect(dc, x, y, x + w, y + h);
        FillRect(dc, &r, v.bg);
    } else {
        FillRect(dc, &r, v.field);
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, if v.dark { 0xc9c1bb } else { 0x685e55 });
        SelectObject(dc, send(d.hwndItem, WM_GETFONT, 0, 0) as _);
        let mut note = wide(v.note);
        let flags = DT_CENTER | DT_NOPREFIX | DT_WORDBREAK;
        r.left += 8;
        r.right -= 8;
        let mut measure = r;
        DrawTextW(dc, note.as_mut_ptr(), -1, &mut measure, flags | DT_CALCRECT);
        let spare = r.bottom - r.top - (measure.bottom - measure.top);
        r.top += (spare / 2).max(0);
        if let Some(symbol) = v.media_icon.filter(|_| spare > 90) {
            let size = (40 * GetDpiForWindow(d.hwndItem) as i32 / 96).min(spare - 12);
            let icon = CreateFontW(
                -size,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                w!("Segoe MDL2 Assets"),
            );
            if !icon.is_null() {
                let previous = SelectObject(dc, icon);
                let color = SetTextColor(dc, if v.dark { 0x7ec9ee } else { 0x366b94 });
                let mut area = r;
                r.top += (size + 10) / 2;
                area.bottom = r.top - 10;
                area.top = area.bottom - size;
                DrawTextW(
                    dc,
                    wide(symbol).as_mut_ptr(),
                    -1,
                    &mut area,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                SetTextColor(dc, color);
                SelectObject(dc, previous);
                DeleteObject(icon);
            }
        }
        DrawTextW(dc, note.as_mut_ptr(), -1, &mut r, flags);
    }
    RestoreDC(dc, old);
}
