//! What's playing, from Windows' System Media Transport Controls (SMTC):
//! the same information Windows shows in its volume flyout. Spotify, browsers,
//! Media Player, MotionMusic and most players report to it.
//!
//! One background thread owns everything WinRT. It doesn't poll: it subscribes
//! to SMTC's change events (session added/removed, track changed, play state,
//! position) and refreshes only when one fires, plus a slow safety refresh in
//! case an app forgets to tell Windows. The bar is woken only when something
//! it shows actually changed.

mod music;
mod smtc;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, ColorImage};

#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Windows' id for the app playing it ("Spotify.exe", "308046B0AF4A39CB", ...).
    pub app_id: String,
    /// "Spotify", "Firefox", ...
    pub app_name: String,
    pub playing: bool,
    pub toggle: bool,
    pub shuffle: Option<bool>,
    pub repeat: Option<i32>,
    pub sources: usize,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_seek: bool,
    pub timeline: Option<Timeline>,
    /// Album art, decoded and premultiplied.
    pub art: Option<Arc<ColorImage>>,
    /// Changes when the track (or its art) changes.
    pub art_key: String,
}

/// Where playback was, and when that was true.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    pub position: f64,
    pub duration: f64,
    /// Unix time (seconds) at which `position` was measured.
    pub at: f64,
}

impl NowPlaying {
    /// The position now, moving on from the last report while playing.
    pub fn position(&self) -> Option<(f64, f64)> {
        let t = self.timeline?;
        let pos = if self.playing {
            t.position + (unix_now() - t.at).max(0.0)
        } else {
            t.position
        };
        Some((pos.clamp(0.0, t.duration), t.duration))
    }

    /// Same track, same play state, same buttons (ignores the position moving on).
    fn same_look(&self, other: &NowPlaying) -> bool {
        let strip = |n: &NowPlaying| NowPlaying {
            timeline: None,
            ..n.clone()
        };
        strip(self) == strip(other)
    }
}

pub fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Source,
    Shuffle(bool),
    Repeat(i32),
    Refresh,
    PlayPause,
    Next,
    Previous,
    /// Jump to this many seconds in.
    Seek(f64),
    /// Only the position changed (no need to re-read the track).
    Timeline,
    /// Track a different session (Windows switched, or one came or went).
    Resubscribe,
}

/// The UI's handle: cheap to read, commands are queued.
pub struct Media {
    pub rejected: Arc<std::sync::atomic::AtomicBool>,
    now: Arc<Mutex<Option<NowPlaying>>>,
    tx: Sender<Command>,
    /// Bumped whenever `now` changes, so the UI can tell cheaply.
    version: Arc<AtomicU64>,
}

impl Media {
    #[cfg(test)]
    pub fn recorder() -> (Self, std::sync::mpsc::Receiver<Command>) {
        let (tx, rx) = channel();
        (
            Self {
                tx,
                now: Default::default(),
                version: Default::default(),
                rejected: Default::default(),
            },
            rx,
        )
    }
    pub fn start(ctx: egui::Context) -> Self {
        let now: Arc<Mutex<Option<NowPlaying>>> = Arc::new(Mutex::new(None));
        let version = Arc::new(AtomicU64::new(0));
        let (tx, rx) = channel::<Command>();
        let (shared, ver, events) = (now.clone(), version.clone(), tx.clone());
        let rejected = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reject = rejected.clone();
        let spawned = std::thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                unsafe {
                    // WinRT objects here are agile; the multithreaded apartment means
                    // event callbacks never need this thread to pump messages.
                    let _ = windows::Win32::System::Com::CoInitializeEx(
                        None,
                        windows::Win32::System::Com::COINIT_MULTITHREADED,
                    );
                }
                let mut smtc = smtc::Smtc::new(events);
                let publish = |value: Option<NowPlaying>| {
                    let mut cur = shared.lock().unwrap_or_else(|e| e.into_inner());
                    if *cur == value {
                        return;
                    }
                    // Only the position moved on: store it, but don't wake the bar for it.
                    let quiet = matches!((&*cur, &value), (Some(a), Some(b)) if a.same_look(b));
                    *cur = value;
                    drop(cur);
                    ver.fetch_add(1, Ordering::SeqCst);
                    if !quiet {
                        ctx.request_repaint();
                    }
                };
                publish(smtc.now_playing(true));
                loop {
                    // With something to show, re-check every so often anyway.
                    let wait = if smtc.confirming() {
                        Duration::from_millis(180)
                    } else if smtc.has_session() {
                        Duration::from_secs(8)
                    } else {
                        Duration::from_secs(60)
                    };
                    let first = match rx.recv_timeout(wait) {
                        Ok(c) => c,
                        // The safety refresh also re-picks the session, in case Windows didn't say.
                        Err(RecvTimeoutError::Timeout) => Command::Resubscribe,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    // Events come in bursts (a track change fires three or four):
                    // collect them for a moment and refresh once.
                    let mut resubscribe = matches!(first, Command::Resubscribe | Command::Source);
                    let mut run = |cmd| {
                        let accepted = smtc.run(cmd);
                        if matches!(cmd, Command::Seek(_)) {
                            reject.store(!accepted, Ordering::Relaxed);
                            ctx.request_repaint();
                        }
                        accepted
                    };
                    let mut acted = run(first);
                    std::thread::sleep(Duration::from_millis(if acted { 350 } else { 60 }));
                    while let Ok(c) = rx.try_recv() {
                        resubscribe |= matches!(c, Command::Resubscribe | Command::Source);
                        acted |= run(c);
                    }
                    if acted {
                        // A command was sent: show its effect straight away where we can.
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    publish(smtc.now_playing(resubscribe));
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("couldn't start the media thread: {e}");
        }
        Self {
            now,
            tx,
            version,
            rejected,
        }
    }

    pub fn now(&self) -> Option<NowPlaying> {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }
}

/// "Spotify.exe" -> "Spotify", "308046B0AF4A39CB" -> "Firefox", ...
pub fn friendly_app_name(app_id: &str) -> String {
    let lower = app_id.to_lowercase();
    let squashed: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
    if squashed.contains("motionmusic") || squashed.contains("spotifast") {
        return "MotionMusic".into();
    }
    const KNOWN: [(&str, &str); 9] = [
        ("spotify", "Spotify"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("308046b0af4a39cb", "Firefox"),
        ("firefox", "Firefox"),
        ("zunemusic", "Media Player"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vlc", "VLC"),
    ];
    if let Some((_, name)) = KNOWN.iter().find(|(k, _)| lower.contains(k)) {
        return name.to_string();
    }
    let path_part = app_id.rsplit('\\').next().unwrap_or(app_id);
    if lower.ends_with(".exe") {
        return path_part[..path_part.len() - 4].to_string();
    }
    // A Store app id: "Company.App_hash!App" -> "App"
    let base = path_part.split('!').next().unwrap_or(path_part);
    let base = base.split('_').next().unwrap_or(base);
    let base = base.rsplit('.').next().unwrap_or(base);
    if base.is_empty() {
        "Media".into()
    } else {
        base.to_string()
    }
}

/// Is this tracked app the one playing? (For "bring the player forward".)
pub fn app_matches(app_id: &str, exe: &str, aumid: Option<&str>) -> bool {
    if app_id.is_empty() {
        return false;
    }
    let id = app_id.to_lowercase();
    if aumid.is_some_and(|a| a.to_lowercase() == id) {
        return true;
    }
    let file = exe.rsplit('\\').next().unwrap_or(exe).to_lowercase();
    if file == id || exe.to_lowercase() == id {
        return true;
    }
    // Browsers report a short name or hash instead of their .exe.
    const KNOWN: [(&str, &str); 5] = [
        ("chrome", "chrome.exe"),
        ("msedge", "msedge.exe"),
        ("308046b0af4a39cb", "firefox.exe"),
        ("brave", "brave.exe"),
        ("opera", "opera.exe"),
    ];
    KNOWN.iter().any(|(k, e)| id.contains(k) && file == *e)
}

/// 75.4 -> "1:15", 3725 -> "1:02:05".
pub fn format_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names() {
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_name("308046B0AF4A39CB"), "Firefox");
        assert_eq!(
            friendly_app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Media Player"
        );
        assert_eq!(friendly_app_name("Motion Music v20.1.exe"), "MotionMusic");
        assert_eq!(
            friendly_app_name("Some Player v2.1.exe"),
            "Some Player v2.1"
        );
        assert_eq!(
            friendly_app_name("SomeVendor.CoolPlayer_abc123!App"),
            "CoolPlayer"
        );
    }

    #[test]
    fn matching_the_player() {
        assert!(app_matches(
            "Spotify.exe",
            r"C:\Users\x\AppData\Roaming\Spotify\Spotify.exe",
            None
        ));
        assert!(app_matches(
            "Chrome",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            None
        ));
        assert!(app_matches(
            "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic",
            "x.exe",
            Some("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic")
        ));
        assert!(!app_matches("Spotify.exe", r"C:\Windows\notepad.exe", None));
        assert!(!app_matches("", r"C:\Windows\notepad.exe", None));
    }

    #[test]
    fn times() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(75.4), "1:15");
        assert_eq!(format_time(3725.0), "1:02:05");
    }

    #[test]
    fn position_moves_on_only_while_playing() {
        let mut n = NowPlaying {
            title: "t".into(),
            artist: String::new(),
            album: String::new(),
            app_id: String::new(),
            app_name: String::new(),
            playing: false,
            toggle: true,
            shuffle: None,
            repeat: None,
            sources: 1,
            can_previous: true,
            can_next: true,
            can_seek: true,
            timeline: Some(Timeline {
                position: 10.0,
                duration: 100.0,
                at: unix_now() - 5.0,
            }),
            art: None,
            art_key: String::new(),
        };
        assert_eq!(n.position().unwrap().0, 10.0);
        n.playing = true;
        let p = n.position().unwrap().0;
        assert!((14.9..15.5).contains(&p), "{p}");
        let mut m = n.clone();
        m.timeline = None;
        assert!(n.same_look(&m));
    }
}
