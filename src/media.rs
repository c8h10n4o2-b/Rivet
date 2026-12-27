// SPDX-License-Identifier: MPL-2.0
//! Local, on-demand playback using the Windows Media Foundation Media Engine.
//! All COM and filesystem work stays on the playback thread.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::{
    model::{ext, wide},
    search::{Row, cloud},
};
use std::{
    ffi::c_void,
    os::windows::fs::MetadataExt,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{Foundation::RECT, Media::MediaFoundation::*, System::Com::*},
    core::{BSTR, HRESULT, Interface, implement},
};
use windows_sys::Win32::{System::LibraryLoader::*, UI::WindowsAndMessaging::GetClientRect};
type Outcome = Result<(), &'static str>;
const UNAVAILABLE: &str = "Windows Media Foundation is unavailable.";
const UNSUPPORTED: &str =
    "Windows could not play this file. Check the format, codec and output device.";
const MISSING: &str = "File unavailable for playback.";
const INTERRUPTED: &str = "Playback stopped for a file operation.";

// Load on first Play so Windows editions without the Media Feature Pack can
// still run the rest of Rivet. Resolve exclusively from the system directory.
struct Platform {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    attrs: unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT,
    open: unsafe extern "system" fn(i32, i32, i32, *const u16, *mut *mut c_void) -> HRESULT,
}
impl Platform {
    unsafe fn load() -> Option<Self> {
        let dll = LoadLibraryExW(
            windows_sys::core::w!("mfplat.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if dll.is_null() {
            return None;
        }
        macro_rules! api {
            ($name:literal) => {
                std::mem::transmute(GetProcAddress(dll, concat!($name, "\0").as_ptr())?)
            };
        }
        Some(Self {
            startup: api!("MFStartup"),
            shutdown: api!("MFShutdown"),
            attrs: api!("MFCreateAttributes"),
            open: api!("MFCreateFile"),
        })
    }
}
struct Runtime(&'static Platform);
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.0.shutdown)();
        }
    }
}

#[implement(IMFMediaEngineNotify)]
struct Notify(Arc<AtomicBool>);
impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> windows::core::Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            self.0.store(true, SeqCst);
        }
        Ok(())
    }
}
struct Engine(IMFMediaEngineEx);
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Shutdown();
        }
    }
}
pub enum Control {
    Pause(bool),
    Mute(bool),
    Seek(f64),
}
#[derive(Clone, Copy, Default)]
pub struct Position {
    pub seconds: f64,
    pub duration: f64,
    pub video: bool,
}
pub enum Update {
    Progress(Position),
    Finished(Outcome),
}
pub struct Session {
    tx: SyncSender<Control>,
    rx: Receiver<Update>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.store(true, SeqCst);
    }
}
impl Session {
    pub fn start(row: Arc<Row>, window: usize, muted: bool) -> Self {
        let (tx, control) = mpsc::sync_channel(16);
        let (updates, rx) = mpsc::sync_channel(2);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let _ = std::thread::Builder::new()
            .name("Rivet media".into())
            .spawn(move || unsafe {
                let result = if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                    let result = play(&row, window, muted, &stop, control, &updates);
                    CoUninitialize();
                    result
                } else {
                    Err(UNAVAILABLE)
                };
                let _ = updates.send(Update::Finished(result));
            });
        Self { tx, rx, cancel }
    }
    pub fn lifetime(&self) -> std::sync::Weak<AtomicBool> {
        Arc::downgrade(&self.cancel)
    }
    pub fn send(&self, c: Control) {
        let _ = self.tx.try_send(c);
    }
    pub fn poll(&self) -> Option<Update> {
        match self.rx.try_recv() {
            Ok(update) => Some(update),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Update::Finished(Err(UNSUPPORTED))),
        }
    }
}

unsafe fn play(
    row: &Row,
    window: usize,
    muted: bool,
    stop: &AtomicBool,
    rx: Receiver<Control>,
    tx: &SyncSender<Update>,
) -> Outcome {
    let _active = crate::office::try_activate().ok_or(INTERRUPTED)?;
    let active = || !stop.load(SeqCst) && !crate::office::paused();
    let path = ext(&row.path);
    let check = || {
        let m = std::fs::symlink_metadata(&path).map_err(|_| MISSING)?;
        if row.cloud == "Online only" || cloud(m.file_attributes(), 0) == "Online only" {
            return Err("Online only • download the file first to preview it.");
        }
        if !m.is_file()
            || m.file_type().is_symlink()
            || (m.file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                != 0
                && row.cloud.is_empty())
        {
            return Err(MISSING);
        }
        Ok(())
    };
    check()?;
    static PLATFORM: OnceLock<Option<Platform>> = OnceLock::new();
    let mf = PLATFORM
        .get_or_init(|| Platform::load())
        .as_ref()
        .ok_or(UNAVAILABLE)?;
    (mf.startup)(MF_VERSION, MFSTARTUP_FULL)
        .ok()
        .map_err(|_| UNAVAILABLE)?;
    let _runtime = Runtime(mf);
    let factory: IMFMediaEngineClassFactory =
        CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|_| UNAVAILABLE)?;
    let mut raw = std::ptr::null_mut();
    (mf.attrs)(&mut raw, 2).ok().map_err(|_| UNAVAILABLE)?;
    let attrs = IMFAttributes::from_raw(raw);
    let failed = Arc::new(AtomicBool::new(false));
    let notify: IMFMediaEngineNotify = Notify(failed.clone()).into();
    attrs
        .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
        .map_err(|_| UNAVAILABLE)?;
    let audio = crate::preview_types::AUDIO.contains(&row.kind.as_str());
    let flags = if audio {
        MF_MEDIA_ENGINE_AUDIOONLY.0 as u32
    } else {
        attrs
            .SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, window as u64)
            .map_err(|_| UNAVAILABLE)?;
        0
    };
    let base = factory
        .CreateInstance(flags, &attrs)
        .map_err(|_| UNSUPPORTED)?;
    let engine = Engine(base.cast().map_err(|_| UNSUPPORTED)?);
    let player = &engine.0;
    if !active() {
        return Err(INTERRUPTED);
    }
    // Supply only a local read-only byte stream, never a user-supplied URL.
    check()?;
    let mut raw = std::ptr::null_mut();
    (mf.open)(
        MF_ACCESSMODE_READ.0,
        MF_OPENMODE_FAIL_IF_NOT_EXIST.0,
        MF_FILEFLAGS_NONE.0,
        wide(&path).as_ptr(),
        &mut raw,
    )
    .ok()
    .map_err(|_| MISSING)?;
    let stream = IMFByteStream::from_raw(raw);
    player.SetMuted(muted).map_err(|_| UNSUPPORTED)?;
    player
        .SetSourceFromByteStream(
            &stream,
            &BSTR::from(format!("file:///preview.{}", row.kind.to_ascii_lowercase())),
        )
        .map_err(|_| UNSUPPORTED)?;
    let started = Instant::now();
    let mut playing = false;
    let mut paused = false;
    let mut refresh = true;
    let mut bounds = RECT::default();
    while active() {
        if failed.load(SeqCst) {
            return Err(UNSUPPORTED);
        }
        if player.IsEnded().as_bool() {
            return Ok(());
        }
        if !playing && player.GetReadyState() >= MF_MEDIA_ENGINE_READY_HAVE_CURRENT_DATA.0 as u16 {
            if !paused && active() {
                player.Play().map_err(|_| UNSUPPORTED)?;
            }
            playing = true;
        }
        if playing {
            let video = !audio && player.HasVideo().as_bool();
            if video {
                let mut r = Default::default();
                if GetClientRect(window as _, &mut r) == 0 {
                    break;
                }
                let new = RECT {
                    left: 0,
                    top: 0,
                    right: r.right,
                    bottom: r.bottom,
                };
                if new != bounds || refresh {
                    refresh = false;
                    player
                        .UpdateVideoStream(None, Some(&new), None)
                        .map_err(|_| UNSUPPORTED)?;
                    bounds = new;
                }
            }
            let _ = tx.try_send(Update::Progress(Position {
                seconds: player.GetCurrentTime(),
                duration: player.GetDuration(),
                video,
            }));
        } else if started.elapsed() > Duration::from_secs(12) {
            return Err("Playback timed out.");
        }
        match rx.recv_timeout(Duration::from_millis(if playing { 80 } else { 30 })) {
            Ok(Control::Pause(value)) => {
                paused = value;
                refresh = true;
                if playing {
                    if value { player.Pause() } else { player.Play() }.map_err(|_| UNSUPPORTED)?;
                }
            }
            Ok(Control::Mute(value)) => {
                player.SetMuted(value).map_err(|_| UNSUPPORTED)?;
            }
            Ok(Control::Seek(fraction)) => {
                refresh = true;
                let duration = player.GetDuration();
                if duration.is_finite() && duration > 0. {
                    player
                        .SetCurrentTime(fraction.clamp(0., 1.) * duration)
                        .map_err(|_| "Seeking is unavailable.")?;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    Err(INTERRUPTED)
}
