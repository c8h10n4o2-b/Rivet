// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::{
    media::{Control, Position, Session, Update},
    preview_types::{AUDIO, VIDEO},
    search::Row,
};

// Button IDs 37..39 are consecutive in App.c. The remaining children have
// non-command IDs. Route their notifications separately from menu commands.
pub(super) const PLAY: usize = 37;
pub(super) const STOP_MEDIA: usize = 38;
pub(super) const MUTE: usize = 39;
pub(super) const SEEK: usize = 40;
pub(super) const TIME: usize = 41;
pub(super) const SCREEN: usize = 42;
pub(super) const AUTO: usize = 43;
pub(super) const AUTOPLAY: usize = 130;
pub(super) const SEEK_TO: usize = 131;
pub(super) const TRACKING: usize = 132;

#[derive(Default)]
pub(super) struct Player {
    pub row: Option<Arc<Row>>,
    pub session: Option<Session>,
    pub due: Option<Instant>,
    pub video: bool,
    releasing: std::sync::Weak<AtomicBool>,
    wait_since: Option<Instant>,
    muted: bool,
    paused: bool,
    tracking: bool,
    time: String,
}
fn clock(value: f64) -> String {
    let s = value as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
impl App {
    pub(super) unsafe fn create_media(&mut self) {
        for (id, name) in [(PLAY, "Play"), (STOP_MEDIA, "Stop"), (MUTE, "Mute")] {
            self.control(id, w!("BUTTON"), name, BS_OWNERDRAW as _);
        }
        self.control(SEEK, TRACKBAR_CLASSW, "Seek", TBS_NOTICKS);
        send(self.c[SEEK], TBM_SETRANGEMAX, 1, 1000);
        self.control(TIME, w!("STATIC"), "", 1 | 0x200);
        self.control(SCREEN, w!("STATIC"), "", 4);
        self.control(AUTO, w!("BUTTON"), "Auto-play", BS_AUTOCHECKBOX as _);
        self.media_buttons();
    }
    pub(super) fn media_select(&mut self, target: &mut Option<Arc<Row>>) -> bool {
        let media = if target
            .as_ref()
            .is_some_and(|r| AUDIO.contains(&r.kind.as_str()) || VIDEO.contains(&r.kind.as_str()))
        {
            target.take()
        } else {
            None
        };
        let autoplay = self.cfg.preferences.autoplay;
        if media.is_some() {
            send(self.c[AUTO], BM_SETCHECK, autoplay as _, 0);
            if !autoplay && self.player.wait_since.is_none() && self.player.due.take().is_some() {
                self.media_buttons();
            }
        }
        match (&self.player.row, &media) {
            (None, None) => return false,
            (Some(old), Some(new)) if Arc::ptr_eq(old, new) => return false,
            _ => {}
        }
        self.view.media_icon = media.as_ref().map(|r| {
            if AUDIO.contains(&r.kind.as_str()) {
                "\u{e8d6}"
            } else {
                "\u{e714}"
            }
        });
        self.player.row = media;
        self.stop_media();
        if let Some(row) = &self.player.row {
            self.view.note = if row.cloud == "Online only" {
                "Online only • download the file first to preview it."
            } else {
                if autoplay {
                    self.player.due = Some(Instant::now() + Duration::from_millis(400));
                }
                if AUDIO.contains(&row.kind.as_str()) {
                    "Audio preview • press Play"
                } else {
                    "Video preview • press Play"
                }
            };
        }
        self.media_buttons();
        true
    }
    fn media_buttons(&self) {
        let p = &self.player;
        let playing = p.session.is_some() && !p.paused;
        set(self.c[PLAY], if playing { "Pause" } else { "Play" });
        set(self.c[MUTE], if p.muted { "Unmute" } else { "Mute" });
        unsafe {
            EnableWindow(
                self.c[PLAY],
                p.row.as_ref().is_some_and(|r| r.cloud != "Online only") as _,
            );
            EnableWindow(
                self.c[STOP_MEDIA],
                (p.session.is_some() || p.due.is_some()) as _,
            );
        }
        redraw(self.c[PLAY]);
        redraw(self.c[MUTE]);
    }
    fn stop_media(&mut self) {
        let p = &mut self.player;
        if let Some(session) = p.session.take() {
            p.releasing = session.lifetime();
        }
        p.wait_since = None;
        p.paused = false;
        p.video = false;
        p.due = None;
        p.tracking = false;
        p.time.clear();
        set(self.c[TIME], "–:––");
        send(self.c[SEEK], TBM_SETPOS, 1, 0);
        unsafe {
            EnableWindow(self.c[SEEK], 0);
        }
    }
    fn start_media(&mut self) {
        let Some(row) = self.player.row.clone() else {
            return;
        };
        self.player.due = None;
        if row.cloud == "Online only" || self.player.session.is_some() {
            return;
        }
        // A slow provider may still be closing the old stream. Keep only
        // the most recent selection and never accumulate playback threads.
        if self.player.releasing.upgrade().is_some() {
            let since = self.player.wait_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(4) {
                self.view.note = "Previous preview is still closing. Try Play again.";
                self.player.wait_since = None;
                self.media_buttons();
            } else {
                self.player.due = Some(Instant::now() + Duration::from_millis(80));
                self.view.note = "Waiting for previous preview…";
            }
            return;
        }
        self.player.wait_since = None;
        self.player.session = Some(Session::start(row, self.c[SCREEN] as _, self.player.muted));
        self.view.note = "Opening media…";
        self.media_buttons();
        self.timer(20);
    }
    pub(super) fn media_command(&mut self, id: usize) {
        if self.player.row.is_none() {
            return;
        }
        let p = &mut self.player;
        match id {
            PLAY => {
                if let Some(s) = &p.session {
                    p.paused = !p.paused;
                    s.send(Control::Pause(p.paused));
                    self.view.note = if p.paused { "Paused" } else { "Playing" };
                } else {
                    self.start_media();
                }
            }
            STOP_MEDIA => {
                self.stop_media();
                self.view.note = "Stopped";
            }
            MUTE => {
                p.muted = !p.muted;
                if let Some(s) = &p.session {
                    s.send(Control::Mute(p.muted));
                }
            }
            AUTOPLAY => {
                let on = send(self.c[AUTO], BM_GETCHECK, 0, 0) == 1;
                self.cfg.preferences.autoplay = on;
                if on {
                    self.start_media();
                } else {
                    p.due = None;
                }
                self.save(false);
            }
            TRACKING => {
                p.tracking = true;
                return;
            }
            SEEK_TO => {
                p.tracking = false;
                if let Some(s) = &p.session {
                    let fraction = send(self.c[SEEK], WM_USER, 0, 0) as f64 / 1000.;
                    s.send(Control::Seek(fraction));
                }
                return;
            }
            _ => return,
        }
        self.media_buttons();
        self.arrange();
        self.status();
    }

    pub(super) fn poll_media(&mut self) -> bool {
        if self.player.due.is_some_and(|d| Instant::now() >= d) {
            self.start_media();
            return true;
        }
        let mut dirty = false;
        while let Some(update) = self.player.session.as_ref().and_then(Session::poll) {
            match update {
                Update::Finished(result) => {
                    self.stop_media();
                    self.media_buttons();
                    self.view.note = result.err().unwrap_or("Playback finished");
                    dirty = true;
                    break;
                }
                Update::Progress(Position {
                    video,
                    seconds,
                    duration,
                }) => {
                    if self.player.video != video || self.player.time.is_empty() {
                        self.player.video = video;
                        self.view.note = if self.player.paused {
                            "Paused"
                        } else {
                            "Playing"
                        };
                        dirty = true;
                    }
                    let known = duration.is_finite() && duration > 0.;
                    let time = if known {
                        format!("{} / {}", clock(seconds), clock(duration))
                    } else {
                        clock(seconds)
                    };
                    if self.player.time != time {
                        set(self.c[TIME], &time);
                        self.player.time = time;
                        unsafe {
                            EnableWindow(self.c[SEEK], known as _);
                        }
                    }
                    if known && !self.player.tracking {
                        send(
                            self.c[SEEK],
                            TBM_SETPOS,
                            1,
                            (seconds / duration * 1000.) as _,
                        );
                    }
                }
            }
        }
        if dirty {
            self.arrange();
        }
        dirty
    }
}
