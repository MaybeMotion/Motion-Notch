//! The WinRT side: GlobalSystemMediaTransportControlsSessionManager and the
//! session it picks. Lives on the media thread only.

use std::hash::{Hash, Hasher};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use eframe::egui::ColorImage;
use windows::core::Interface;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::IRandomAccessStream;

use super::{friendly_app_name, unix_now, Command, NowPlaying, Timeline};

/// Album art is decoded this big: sharp in the pop-out (88 pt) at 200% scaling.
const ART_PX: u32 = 384;
/// 1601-01-01 to 1970-01-01 in 100 ns ticks (WinRT DateTime  Unix time).
const EPOCH_DIFF: i64 = 116_444_736_000_000_000;

struct Tracked {
    session: Session,
    tokens: [i64; 3],
}

struct Track {
    title: String,
    artist: String,
    album: String,
    key: String,
    art: Option<(String, Arc<ColorImage>)>,
}

pub struct Smtc {
    music: Option<fastframe_instance::Slot>,
    confirm_until: Option<std::time::Instant>,
    preferred: Option<String>,
    tx: Sender<Command>,
    manager: Option<Manager>,
    tracked: Option<Tracked>,
    track: Option<Track>,
    /// The track needs reading again (it changed, or we just switched session).
    props_dirty: bool,
}

impl Smtc {
    pub fn new(tx: Sender<Command>) -> Self {
        let manager = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
        match &manager {
            Some(m) => {
                // Windows switching session, or one coming or going.
                let t = tx.clone();
                let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = t.send(Command::Resubscribe);
                    Ok(())
                }));
                let t = tx.clone();
                let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = t.send(Command::Resubscribe);
                    Ok(())
                }));
            }
            None => tracing::warn!(
                "Windows' media controls aren't available; the media player stays hidden"
            ),
        }
        Self {
            preferred: None,
            tx,
            manager,
            tracked: None,
            track: None,
            music: None,
            confirm_until: None,
            props_dirty: true,
        }
    }

    pub fn confirming(&self) -> bool {
        self.confirm_until
            .is_some_and(|t| std::time::Instant::now() < t)
    }
    pub fn has_session(&self) -> bool {
        self.tracked.is_some()
    }

    /// Carries out a command. True if it asked the player to do something.
    pub fn run(&mut self, cmd: Command) -> bool {
        let Some(s) = self.tracked.as_ref().map(|t| t.session.clone()) else {
            return false;
        };
        macro_rules! ok {
            ($e:expr) => {
                $e.ok().and_then(|op| op.join().ok()).unwrap_or(false)
            };
        }
        match cmd {
            Command::Refresh | Command::Resubscribe => {
                self.props_dirty = true;
                false
            }
            Command::Source => {
                let apps = self.sources();
                let i = self
                    .preferred
                    .as_ref()
                    .and_then(|key| apps.iter().position(|a| a == key))
                    .map_or(0, |i| i + 1);
                self.preferred = apps.get(i).cloned();
                self.props_dirty = true;
                false
            }
            Command::Shuffle(b) => ok!(s.TryChangeShuffleActiveAsync(b)),
            Command::Repeat(n) => {
                ok!(s.TryChangeAutoRepeatModeAsync(windows::Media::MediaPlaybackAutoRepeatMode(n)))
            }
            Command::Timeline => false,
            Command::PlayPause => ok!(s.TryTogglePlayPauseAsync()),
            Command::Next => {
                self.props_dirty = true;
                ok!(s.TrySkipNextAsync())
            }
            Command::Previous => {
                self.props_dirty = true;
                ok!(s.TrySkipPreviousAsync())
            }
            Command::Seek(secs) => {
                self.confirm_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
                if friendly_app_name(&app_id(&s)) == "MotionMusic" {
                    if let Some(track) = &self.track {
                        if self.music.is_none() {
                            self.music = super::music::connect(&track.title);
                        }
                        if let Some(result) = self
                            .music
                            .as_ref()
                            .and_then(|slot| super::music::seek(slot, &track.title, secs))
                        {
                            return result;
                        }
                        self.music = None;
                    }
                }
                let start = s
                    .GetTimelineProperties()
                    .and_then(|t| t.StartTime())
                    .map(|d| d.Duration)
                    .unwrap_or(0);
                ok!(s.TryChangePlaybackPositionAsync(start + (secs.max(0.0) * 1e7) as i64))
            }
        }
    }

    /// The session worth showing: one that's playing (MotionMusic first), else Windows' current one.
    fn sources(&self) -> Vec<String> {
        self.manager
            .as_ref()
            .and_then(|m| m.GetSessions().ok())
            .map(|list| list.into_iter().map(|s| app_id(&s)).collect())
            .unwrap_or_default()
    }
    fn pick(&self) -> Option<Session> {
        let m = self.manager.as_ref()?;
        if let Some(key) = &self.preferred {
            if let Some(session) = m
                .GetSessions()
                .ok()
                .and_then(|v| v.into_iter().find(|s| app_id(s) == *key))
            {
                return Some(session);
            }
        }
        let current = m.GetCurrentSession().ok();
        let status = |s: &Session| s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).ok();
        let playing: Vec<Session> = m
            .GetSessions()
            .map(|list| {
                list.into_iter()
                    .filter(|s| status(s) == Some(Status::Playing))
                    .collect()
            })
            .unwrap_or_default();
        let is_motion = |s: &Session| friendly_app_name(&app_id(s)) == "MotionMusic";
        if let Some(s) = playing.iter().find(|s| is_motion(s)) {
            return Some(s.clone());
        }
        if let Some(c) = &current {
            if status(c) == Some(Status::Playing) {
                return current;
            }
        }
        playing.into_iter().next().or(current)
    }

    fn follow(&mut self, session: Option<Session>) {
        let same = match (&self.tracked, &session) {
            (Some(t), Some(s)) => {
                t.session.as_raw() == s.as_raw()
                    || (app_id(&t.session) == app_id(s) && !app_id(s).is_empty())
            }
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.music = None;
        self.confirm_until = None;
        if let Some(old) = self.tracked.take() {
            let _ = old.session.RemoveMediaPropertiesChanged(old.tokens[0]);
            let _ = old.session.RemovePlaybackInfoChanged(old.tokens[1]);
            let _ = old.session.RemoveTimelinePropertiesChanged(old.tokens[2]);
        }
        self.props_dirty = true;
        let Some(s) = session else { return };
        let (a, b, c) = (self.tx.clone(), self.tx.clone(), self.tx.clone());
        let t0 = s
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = a.send(Command::Refresh);
                Ok(())
            }))
            .unwrap_or_default();
        let t1 = s
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = b.send(Command::Refresh);
                Ok(())
            }))
            .unwrap_or_default();
        let t2 = s
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = c.send(Command::Timeline);
                Ok(())
            }))
            .unwrap_or_default();
        tracing::debug!("following media from {}", app_id(&s));
        self.tracked = Some(Tracked {
            session: s,
            tokens: [t0, t1, t2],
        });
    }

    pub fn now_playing(&mut self, repick: bool) -> Option<NowPlaying> {
        if repick || self.tracked.is_none() {
            let s = self.pick();
            self.follow(s);
        }
        let session = self.tracked.as_ref()?.session.clone();
        let info = session.GetPlaybackInfo().ok()?;
        let status = info.PlaybackStatus().ok()?;
        if matches!(status, Status::Closed | Status::Stopped) {
            return None;
        }
        if self.props_dirty || self.track.is_none() {
            self.read_track(&session);
        }
        let track = self.track.as_ref()?;
        if track.title.is_empty() && track.artist.is_empty() {
            return None;
        }
        let controls = info.Controls().ok();
        let flag = |f: fn(
            &windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls,
        ) -> windows::core::Result<bool>| {
            controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(false)
        };
        let id = app_id(&session);
        Some(NowPlaying {
            title: if track.title.is_empty() {
                "Unknown track".into()
            } else {
                track.title.clone()
            },
            artist: track.artist.clone(),
            album: track.album.clone(),
            app_name: friendly_app_name(&id),
            app_id: id,
            playing: status == Status::Playing,
            toggle: flag(|c| c.IsPlayPauseToggleEnabled()),
            sources: self.sources().len(),
            shuffle: if flag(|c| c.IsShuffleEnabled()) {
                info.IsShuffleActive().and_then(|x| x.Value()).ok()
            } else {
                None
            },
            repeat: if flag(|c| c.IsRepeatEnabled()) {
                info.AutoRepeatMode()
                    .and_then(|x| x.Value())
                    .ok()
                    .map(|x| x.0)
            } else {
                None
            },
            can_previous: flag(|c| c.IsPreviousEnabled()),
            can_next: flag(|c| c.IsNextEnabled()),
            can_seek: controls
                .as_ref()
                .and_then(|c| c.IsPlaybackPositionEnabled().ok())
                .unwrap_or(false),
            timeline: self
                .music
                .as_ref()
                .and_then(|slot| super::music::snapshot(slot, &track.title))
                .or_else(|| timeline(&session)),
            art: track.art.as_ref().map(|(_, img)| img.clone()),
            art_key: track
                .art
                .as_ref()
                .map(|(k, _)| k.clone())
                .unwrap_or_default(),
        })
    }

    fn read_track(&mut self, session: &Session) {
        let Some(props) = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.join().ok())
        else {
            return;
        };
        self.props_dirty = false;
        let text = |r: windows::core::Result<windows::core::HSTRING>| {
            r.map(|h| h.to_string()).unwrap_or_default()
        };
        let (title, artist, album) = (
            text(props.Title()),
            text(props.Artist()),
            text(props.AlbumTitle()),
        );
        let key = format!("{}|{title}|{artist}|{album}", app_id(session));
        // Re-read the art on every change event: players often send the new
        // track's text first and its picture a moment later.
        let art = decode_thumbnail(&props).map(|img| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            img.size.hash(&mut h);
            for p in img.pixels.iter().step_by(37) {
                p.to_array().hash(&mut h);
            }
            (format!("{key}#{:x}", h.finish()), Arc::new(img))
        });
        // Same track and no picture this time: keep the one we had.
        let art = match (&self.track, art) {
            (Some(old), None) if old.key == key => old.art.clone(),
            (_, art) => art,
        };
        self.track = Some(Track {
            title,
            artist,
            album,
            key,
            art,
        });
    }
}

impl Drop for Smtc {
    fn drop(&mut self) {
        self.follow(None);
    }
}

fn app_id(s: &Session) -> String {
    s.SourceAppUserModelId()
        .map(|h| h.to_string())
        .unwrap_or_default()
}

fn timeline(s: &Session) -> Option<Timeline> {
    let t = s.GetTimelineProperties().ok()?;
    let start = t.StartTime().ok()?.Duration;
    let end = t.EndTime().ok()?.Duration;
    let pos = t.Position().ok()?.Duration;
    let duration = (end - start) as f64 / 1e7;
    if duration <= 0.5 {
        return None; // live streams and players that don't say
    }
    let now = unix_now();
    let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
    let mut at = if updated > EPOCH_DIFF {
        (updated - EPOCH_DIFF) as f64 / 1e7
    } else {
        now
    };
    if at > now + 1.0 || at < now - 86_400.0 {
        at = now;
    }
    Some(Timeline {
        position: ((pos - start) as f64 / 1e7).clamp(0.0, duration),
        duration,
        at,
    })
}

/// Decodes the track's thumbnail into a small premultiplied RGBA image.
fn decode_thumbnail(props: &Properties) -> Option<ColorImage> {
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let stream: IRandomAccessStream = stream.cast().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (ART_PX as f32 / w.max(h) as f32).min(1.0);
    let (sw, sh) = (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    );
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(sw).ok()?;
    transform.SetScaledHeight(sh).ok()?;
    transform
        .SetInterpolationMode(BitmapInterpolationMode::Fant)
        .ok()?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?
        .DetachPixelData()
        .ok()?;
    let n = (sw * sh * 4) as usize;
    (pixels.len() >= n)
        .then(|| ColorImage::from_rgba_premultiplied([sw as usize, sh as usize], &pixels[..n]))
}
