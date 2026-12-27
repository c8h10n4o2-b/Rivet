// SPDX-License-Identifier: MPL-2.0
//! On-demand preview. One in-flight decode per window, with only the latest
//! selection pending. Office preview handlers run in a separate process.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::{
    model::ext,
    search::{Row, Stop, cloud},
};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    ptr::null_mut,
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{Graphics::GdiPlus as gd, Storage::FileSystem::*};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const TEXT_BYTES: u64 = 32 * 1024;
const OFFLINE: &str = "Online only • download the file first to preview it.";
const FAILED: &str = "Preview unavailable • the file is unreadable or has changed.";
pub enum Output {
    Image(Picture),
    Text(String),
    Note(&'static str),
    OfficeStatus(&'static str),
}
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub original: (u32, u32),
    pub frames: Vec<Vec<u32>>,
    delays: Vec<u32>,
    pub index: usize,
    due: Instant,
}
impl Picture {
    pub fn advance(&mut self) -> bool {
        if self.frames.len() < 2 || Instant::now() < self.due {
            return false;
        }
        self.index = (self.index + 1) % self.frames.len();
        self.due = Instant::now() + Duration::from_millis(self.delays[self.index] as _);
        true
    }
}
#[derive(Default)]
pub struct Worker {
    current: Option<Arc<Row>>,
    pub pane: usize,
    office_live: bool,
    pending: Option<Instant>,
    running: Option<(Stop, Receiver<Output>)>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel()
    }
}
impl Worker {
    fn cancel(&mut self) {
        self.pending = None;
        self.office_live = false;
        if let Some((stop, _)) = &self.running {
            stop.store(true, Ordering::Relaxed)
        }
    }
    pub fn select(&mut self, row: Option<Arc<Row>>) -> bool {
        match (&self.current, &row) {
            (None, None) => return false,
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => return false,
            _ => {}
        }
        self.cancel();
        self.current = row;
        if let Some(row) = self.current.as_deref() {
            // Avoid starting Office while the user is moving down a list.
            let delay = if crate::office::supports(row) {
                450
            } else {
                95
            };
            self.pending = Some(Instant::now() + Duration::from_millis(delay))
        }
        true
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || (self.running.is_some() && !self.office_live)
    }
    pub fn poll(&mut self) -> Option<Output> {
        if let Some((stop, rx)) = &self.running {
            let result = match rx.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Output::Note(FAILED),
                Ok(out) => out,
            };
            let discard = stop.load(Ordering::Relaxed);
            if matches!(result, Output::OfficeStatus(_)) {
                if !discard {
                    self.office_live = true;
                    return Some(result);
                }
                return None;
            }
            self.office_live = false;
            self.running = None;
            if !discard {
                return Some(result);
            }
        }
        if self.pending.is_some_and(|due| Instant::now() >= due) {
            self.pending = None;
            let row = self.current.clone()?;
            let hwnd = self.pane;
            let stop = Stop::default();
            let cancel = stop.clone();
            let (tx, rx) = mpsc::channel();
            self.running = Some((stop, rx));
            let _ = std::thread::Builder::new()
                .name("Rivet preview".into())
                .spawn(move || {
                    let out = if crate::office::supports(&row) && hwnd != 0 {
                        crate::office::supervise(&row, hwnd, &cancel, &tx)
                    } else {
                        load(&row, &cancel).unwrap_or_else(Output::Note)
                    };
                    if !cancel.load(Ordering::Relaxed) {
                        let _ = tx.send(out);
                    }
                });
        }
        None
    }
}

fn load(row: &Row, stop: &Stop) -> Result<Output, &'static str> {
    if row.dir {
        return Err("Folder selected");
    }
    if row.cloud == "Online only" {
        return Err(OFFLINE);
    }
    use crate::preview_types::{CODE, TEXT, VISUAL};
    let kind = row.kind.as_str();
    let image = VISUAL.contains(&kind);
    if !image && !TEXT.contains(&kind) && !CODE.contains(&kind) {
        return Err("No preview for this file type.");
    }
    let path = ext(&row.path);
    let check = |m: fs::Metadata| -> Result<(), &'static str> {
        let a = m.file_attributes();
        if cloud(a, 0) == "Online only" {
            return Err(OFFLINE);
        }
        if m.is_dir()
            || m.file_type().is_symlink()
            || (a & FILE_ATTRIBUTE_REPARSE_POINT != 0 && row.cloud.is_empty())
        {
            return Err("Preview skipped for a link.");
        }
        if image && m.len() > MAX_BYTES {
            return Err("File exceeds the 32 MiB preview limit.");
        }
        Ok(())
    };
    check(fs::symlink_metadata(&path).map_err(|_| FAILED)?)?;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| FAILED)?;
    check(file.metadata().map_err(|_| FAILED)?)?;
    let limit = if image { MAX_BYTES } else { TEXT_BYTES };
    let mut data = Vec::new();
    let mut block = [0; 16384];
    while data.len() <= limit as usize {
        if stop.load(Ordering::Relaxed) {
            return Err(FAILED);
        }
        let remaining = (limit as usize + 1 - data.len()).min(block.len());
        let n = file.read(&mut block[..remaining]).map_err(|_| FAILED)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&block[..n]);
    }
    drop(file);
    if image {
        if data.len() > MAX_BYTES as usize {
            return Err("File exceeds the 32 MiB preview limit.");
        }
        if row.kind == "PDF" {
            data = first_page(&data, stop)
                .map_err(|_| "Cannot preview this PDF. It may be protected or damaged.")?;
        }
        return unsafe { decode(&data, stop) }.map(Output::Image);
    }
    let truncated = data.len() > TEXT_BYTES as usize;
    data.truncate(TEXT_BYTES as usize);
    let mut text = if data.starts_with(&[255, 254]) || data.starts_with(&[254, 255]) {
        let little = data[0] == 255;
        String::from_utf16_lossy(
            &data[2..]
                .chunks_exact(2)
                .map(|p| {
                    if little {
                        u16::from_le_bytes([p[0], p[1]])
                    } else {
                        u16::from_be_bytes([p[0], p[1]])
                    }
                })
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(data.strip_prefix(&[239, 187, 191]).unwrap_or(&data)).into_owned()
    };
    if text.contains('\0') {
        return Err("Binary file • text preview unavailable.");
    }
    if text.is_empty() {
        return Err("Empty file");
    }
    if truncated {
        text.push_str("\n\n… First 32 KiB shown.")
    }
    Ok(Output::Text(
        text.replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', "\r\n"),
    ))
}

// Render only the first page with the Windows PDF renderer. Use a memory
// stream so the renderer cannot reopen the path or leave the file locked.
fn first_page(data: &[u8], stop: &Stop) -> windows::core::Result<Vec<u8>> {
    use windows::{Data::Pdf::*, Storage::Streams::*, Win32::System::WinRT::*};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _apartment = Apartment;
    let input = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(data)?;
    input.WriteAsync(&writer.DetachBuffer()?)?.join()?;
    input.Seek(0)?;
    let doc = PdfDocument::LoadFromStreamAsync(&input)?.join()?;
    let page = doc.GetPage(0)?;
    let size = page.Size()?;
    if stop.load(Ordering::Relaxed)
        || !size.Width.is_finite()
        || !size.Height.is_finite()
        || size.Width <= 0.
        || size.Height <= 0.
    {
        return Err(windows::core::Error::empty());
    }
    let scale = 1280. / size.Width.max(size.Height);
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth((size.Width * scale).max(1.) as u32)?;
    options.SetDestinationHeight((size.Height * scale).max(1.) as u32)?;
    let output = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&output, &options)?
        .join()?;
    page.Close()?;
    output.Seek(0)?;
    let length = output.Size()?;
    if length > MAX_BYTES || stop.load(Ordering::Relaxed) {
        return Err(windows::core::Error::empty());
    }
    let length = length as u32;
    let buffer = output
        .ReadAsync(&Buffer::Create(length)?, length, InputStreamOptions::None)?
        .join()?;
    let mut image = vec![0; length as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut image)?;
    Ok(image)
}

struct Session(usize);
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { gd::GdiplusShutdown(self.0) }
    }
}
struct Image(*mut gd::GpImage);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            gd::GdipDisposeImage(self.0);
        }
    }
}

unsafe fn delays(image: *mut gd::GpImage, count: usize) -> Vec<u32> {
    let mut times = vec![100; count];
    let mut size = 0;
    if count > 1
        && gd::GdipGetPropertyItemSize(image, gd::PropertyTagFrameDelay, &mut size) == 0
        && (size_of::<gd::PropertyItem>()..=65536).contains(&(size as usize))
    {
        let mut block = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        let prop = block.as_mut_ptr().cast::<gd::PropertyItem>();
        if gd::GdipGetPropertyItem(image, gd::PropertyTagFrameDelay, size, prop) == 0 {
            let addr = (*prop).value as usize;
            if (*prop).length as usize >= 4 * count
                && addr >= prop as usize
                && addr.saturating_add(4 * count) <= prop as usize + size as usize
            {
                for (i, t) in times.iter_mut().enumerate() {
                    *t = std::ptr::read_unaligned((*prop).value.cast::<u32>().add(i))
                        .saturating_mul(10)
                        .clamp(30, 60000);
                }
            }
        }
    }
    times
}

unsafe fn decode(data: &[u8], stop: &Stop) -> Result<Picture, &'static str> {
    use windows::{Win32::UI::Shell::SHCreateMemStream, core::Interface};
    let bad = "Image preview unavailable • unsupported or damaged image.";
    if ![
        b"\xff\xd8\xff".as_slice(),
        b"\x89PNG\r\n\x1a\n",
        b"GIF87a",
        b"GIF89a",
        b"BM",
        b"II*\0",
        b"MM\0*",
    ]
    .iter()
    .any(|s| data.starts_with(s))
    {
        return Err(bad);
    }
    let mut token = 0;
    let startup = gd::GdiplusStartupInput {
        GdiplusVersion: 1,
        SuppressExternalCodecs: 1,
        ..Default::default()
    };
    if gd::GdiplusStartup(&mut token, &startup, null_mut()) != 0 {
        return Err(bad);
    }
    let _session = Session(token);
    let stream = SHCreateMemStream(Some(data)).ok_or(bad)?;
    let mut raw = null_mut();
    if gd::GdipLoadImageFromStream(stream.as_raw(), &mut raw) != 0 {
        return Err(bad);
    }
    let src = Image(raw);
    let (mut w, mut h) = (0, 0);
    gd::GdipGetImageWidth(src.0, &mut w);
    gd::GdipGetImageHeight(src.0, &mut h);
    if w == 0 || h == 0 || w.max(h) > 32768 || w as u64 * h as u64 > 64_000_000 {
        return Err("Image dimensions exceed the preview limit.");
    }
    let mut count = 1;
    if data.starts_with(b"GIF") {
        gd::GdipImageGetFrameCount(src.0, &gd::FrameDimensionTime, &mut count);
    }
    if count == 0 || count > 180 {
        count = 1
    }
    let delays = delays(src.0, count as usize);
    // At most 20 MiB of ready-to-paint frames per pane.
    let scale = (1280. / w.max(h) as f64)
        .min(1.)
        .min((5_000_000. / (w as f64 * h as f64 * count as f64)).sqrt());
    let width = (w as f64 * scale).floor().max(1.) as i32;
    let height = (h as f64 * scale).floor().max(1.) as i32;
    let mut frames = Vec::new();
    for i in 0..count {
        if stop.load(Ordering::Relaxed) {
            return Err(FAILED);
        }
        if i > 0 && gd::GdipImageSelectActiveFrame(src.0, &gd::FrameDimensionTime, i) != 0 {
            break;
        }
        let mut pixels = vec![0u32; (width * height) as usize];
        let mut bitmap = null_mut();
        // PixelFormat32bppARGB, composited on a neutral background.
        if gd::GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            0x26200a,
            pixels.as_mut_ptr().cast(),
            &mut bitmap,
        ) != 0
        {
            return Err(bad);
        }
        let surface = Image(bitmap.cast());
        let mut g = null_mut();
        if gd::GdipGetImageGraphicsContext(surface.0, &mut g) != 0 {
            return Err(bad);
        }
        gd::GdipGraphicsClear(g, 0xfff6f6f6);
        gd::GdipSetInterpolationMode(g, gd::InterpolationModeHighQualityBicubic);
        let status = gd::GdipDrawImageRectI(g, src.0, 0, 0, width, height);
        gd::GdipDeleteGraphics(g);
        drop(surface);
        if status != 0 {
            return Err(bad);
        }
        frames.push(pixels);
    }
    Ok(Picture {
        width,
        height,
        original: (w, h),
        frames,
        index: 0,
        due: Instant::now() + Duration::from_millis(delays[0] as _),
        delays,
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animated_gif_and_cancellation() {
        // Two 1x1 frames with a red/blue palette and 10/15 hundredth delays.
        let mut bytes = b"GIF89a\x01\0\x01\0\x80\0\0\xff\0\0\0\0\xff".to_vec();
        for (delay, pixel) in [(10, 0x44), (15, 0x4c)] {
            bytes.extend([
                33, 249, 4, 0, delay, 0, 0, 0, 44, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, pixel, 1, 0,
            ]);
        }
        bytes.push(59);
        let stop = Stop::default();
        let mut picture = unsafe { decode(&bytes, &stop) }.unwrap();
        assert_eq!(picture.delays, [100, 150]);
        assert_eq!(picture.frames.len(), 2);
        assert_ne!(picture.frames[0], picture.frames[1]);
        picture.due = Instant::now();
        assert!(picture.advance());
        assert_eq!(picture.index, 1);
        stop.store(true, Ordering::Relaxed);
        assert!(unsafe { decode(&bytes, &stop) }.is_err());
        assert!(unsafe { decode(b"not a picture", &Stop::default()) }.is_err());
    }

    #[test]
    fn pdf_page() {
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = String::new();
        for (i,obj) in [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 200 100] /Contents 4 0 R >>",
            "<< /Length 24 >>\nstream\n1 0 0 rg 0 0 60 60 re f\nendstream"
        ].iter().enumerate(){
            offsets.push_str(&format!("{:010} 00000 n \n",pdf.len()));
            pdf.push_str(&format!("{} 0 obj\n{}\nendobj\n",i+1,obj));
        }
        pdf.push_str(&format!("xref\n0 5\n0000000000 65535 f \n{offsets}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",pdf.len()));
        let stop = Stop::default();
        let data = first_page(pdf.as_bytes(), &stop).unwrap();
        let image = unsafe { decode(&data, &stop) }.unwrap();
        assert_eq!(image.width, 2 * image.height);
        assert!(image.frames[0].iter().any(|c| c & 0xffffff == 0xff0000));
    }

    #[test]
    fn office_selection_can_change_before_launch() {
        let mut worker = Worker::default();
        let row = Row {
            path: "synthetic.docx".into(),
            name: "synthetic.docx".into(),
            lower: "synthetic.docx".into(),
            dir: false,
            size: 1,
            kind: "DOCX".into(),
            modified: 0,
            date: String::new(),
            cloud: "",
            descend: false,
        };
        let now = Instant::now();
        worker.select(Some(Arc::new(row)));
        assert!(worker.pending.unwrap() >= now + Duration::from_millis(450));
        worker.select(None);
        assert!(!worker.busy());
        assert!(worker.poll().is_none());
        assert!(worker.running.is_none());
    }

    #[test]
    fn selection_and_offline() {
        use crate::search;
        let dir = std::env::temp_dir().join(format!("rivet-preview-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("Test.txt");
        fs::write(&path, "Preview ✓\nSecond line").unwrap();
        let stop = Stop::default();
        let mut rows = vec![];
        search::list(&dir, &stop, |r| rows.push(r)).unwrap();
        let mut row = rows.remove(0);
        assert!(matches!(load(&row,&stop),Ok(Output::Text(t)) if t=="Preview ✓\r\nSecond line"));
        fs::write(&path, vec![b'A'; 65536]).unwrap();
        assert!(
            matches!(load(&row,&stop),Ok(Output::Text(t)) if t.ends_with("First 32 KiB shown."))
        );
        fs::remove_file(&path).unwrap();
        fs::remove_dir(dir).unwrap();
        row.cloud = "Online only";
        assert!(matches!(load(&row, &stop), Err(OFFLINE)));
        let mut worker = Worker::default();
        let row = Arc::new(row);
        worker.select(Some(row.clone()));
        worker.pending = Some(Instant::now());
        assert!(worker.poll().is_none());
        worker.select(None);
        for _ in 0..100 {
            assert!(worker.poll().is_none());
            if !worker.busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5))
        }
        assert!(!worker.busy());
    }
}
