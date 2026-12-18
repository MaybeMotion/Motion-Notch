//! The speakers' volume, through Core Audio (the same endpoint volume the
//! Windows volume flyout changes).
//!
//! A background thread (multithreaded COM apartment) owns the endpoint.
//! Windows calls us back when the volume or mute changes, from anywhere
//! (keyboard keys, the flyout, an app), and when the default output device
//! changes, so the bar never polls: it's woken only when something changed.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui;
use windows::core::{implement, Interface, GUID, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateActive, AudioSessionStateExpired, EDataFlow, ERole,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, ISimpleAudioVolume, MMDeviceEnumerator,
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};

/// Marks our own changes (Windows passes it back in the change callback).
const OUR_CONTEXT: GUID = GUID::from_u128(0x6f7c_fb00_4d6f_7469_6f6e_4261_7200_0001);

#[derive(Default)]
struct State {
    soloist: Mutex<Option<(f32, bool)>>,
    last_query: Mutex<Option<std::time::Instant>>,
    peak: AtomicU32,
    pending: AtomicBool,
    /// 0..1, as f32 bits.
    level: AtomicU32,
    muted: AtomicBool,
    /// There's an output device at all.
    present: AtomicBool,
    name: Mutex<String>,
}

#[derive(Clone, Copy)]
pub enum Soloist {
    Refresh,
    Set(f32),
    Step(f32),
    Mute(bool),
}
impl Soloist {
    fn apply(self, level: f32, muted: bool) -> (f32, bool) {
        let next = match self {
            Self::Refresh => return (level, muted),
            Self::Mute(value) => return (level, value),
            Self::Step(delta) => level + delta,
            Self::Set(value) => value,
        }
        .clamp(0., 1.);
        (next, muted && next == 0.)
    }
}

fn is_soloist(path: &str) -> bool {
    std::path::Path::new(path)
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("soloist.exe"))
}

#[test]
fn soloist_only() {
    assert!(is_soloist(r"C:\Apps\Soloist\SOLOIST.EXE"));
    for path in [
        "",
        "spotify.exe",
        "motion-music.exe",
        "other-soloist.exe",
        r"C:\Soloist.exe\player.exe",
    ] {
        assert!(!is_soloist(path));
    }
    assert_eq!(Soloist::Step(0.02).apply(0.99, true), (1., false));
    assert_eq!(Soloist::Set(0.25).apply(0.9, false), (0.25, false));
    assert_eq!(Soloist::Mute(true).apply(0.4, false), (0.4, true));
    assert_eq!(Soloist::Refresh.apply(0.4, true), (0.4, true));
}

enum Cmd {
    Sample,
    Soloist(Soloist),
    /// Read the apps making sound (answered on the sender).
    Apps(Sender<Vec<AppVolume>>),
    /// One app's volume (0..1), by process id.
    SetApp(u32, f32),
    /// Mute (true) or unmute one app.
    MuteApp(u32, bool),
    /// The default device changed: switch to the new one.
    Rebind,
}

pub struct Audio {
    mic: Arc<State>,
    state: Arc<State>,
    tx: Sender<Cmd>,
}

/// One app in the volume mixer (all its audio sessions together).
#[derive(Clone, Debug, PartialEq)]
pub struct AppVolume {
    pub pid: u32,
    /// The program's path ("" for system sounds).
    pub exe: String,
    /// The name the app gave its audio, if any.
    pub label: String,
    pub level: f32,
    pub muted: bool,
    /// Sound is playing right now.
    pub active: bool,
    pub system: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub level: f32,
    pub muted: bool,
    pub device: String,
}

impl Audio {
    pub fn microphone(&self) -> Option<bool> {
        self.mic
            .present
            .load(Ordering::SeqCst)
            .then(|| self.mic.muted.load(Ordering::SeqCst))
    }
    /// Sample on demand. At most one request may be waiting for the audio worker.
    pub fn peak(&self) -> f32 {
        if !self.state.pending.swap(true, Ordering::AcqRel) {
            let _ = self.tx.send(Cmd::Sample);
        }
        f32::from_bits(self.state.peak.load(Ordering::Relaxed))
    }
    pub fn start(ctx: egui::Context) -> Audio {
        let state = Arc::new(State::default());
        let (tx, rx) = channel::<Cmd>();
        let mic_state = Arc::new(State::default());
        let mic_shared = mic_state.clone();
        let (s, rebind) = (state.clone(), tx.clone());
        let spawned = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || unsafe { audio_worker(ctx, s, rebind, rx, mic_shared) });
        if let Err(e) = spawned {
            tracing::warn!("couldn't start the audio thread: {e}");
        }
        Audio {
            state,
            tx,
            mic: mic_state,
        }
    }

    /// The current volume, or None with no output device.
    pub fn volume(&self) -> Option<Volume> {
        let s = &self.state;
        s.present.load(Ordering::SeqCst).then(|| Volume {
            level: f32::from_bits(s.level.load(Ordering::SeqCst)),
            muted: s.muted.load(Ordering::SeqCst),
            device: s.name.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        })
    }

    pub fn soloist(&self, ctx: &egui::Context) -> Option<(f32, bool)> {
        let mut last = self
            .state
            .last_query
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let interval = std::time::Duration::from_millis(500);
        if last.is_none_or(|t| t.elapsed() >= interval) {
            *last = Some(std::time::Instant::now());
            self.control(Soloist::Refresh);
        }
        ctx.request_repaint_after(interval);
        *self.state.soloist.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn control(&self, action: Soloist) {
        let _ = self.tx.send(Cmd::Soloist(action));
    }
    /// The apps that have audio open, read now (waits at most a moment).
    pub fn apps(&self) -> Option<Vec<AppVolume>> {
        let (tx, rx) = channel();
        self.tx.send(Cmd::Apps(tx)).ok()?;
        rx.recv_timeout(std::time::Duration::from_millis(250)).ok()
    }

    pub fn set_app(&self, pid: u32, level: f32) {
        let _ = self.tx.send(Cmd::SetApp(pid, level));
    }

    pub fn mute_app(&self, pid: u32, muted: bool) {
        let _ = self.tx.send(Cmd::MuteApp(pid, muted));
    }
}

/// Opens the default output device's volume and listens to it.
unsafe fn bind(
    enumerator: &IMMDeviceEnumerator,
    callback: &IAudioEndpointVolumeCallback,
    s: &State,
    flow: EDataFlow,
) -> Option<IAudioEndpointVolume> {
    let device = match enumerator.GetDefaultAudioEndpoint(flow, eConsole) {
        Ok(d) => d,
        Err(_) => {
            s.present.store(false, Ordering::SeqCst);
            return None;
        }
    };
    let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
    let name = device
        .OpenPropertyStore(STGM_READ)
        .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName as *const PROPERTYKEY))
        .map(|v| v.to_string())
        .unwrap_or_default();
    s.level.store(
        endpoint
            .GetMasterVolumeLevelScalar()
            .unwrap_or(0.0)
            .to_bits(),
        Ordering::SeqCst,
    );
    s.muted.store(
        endpoint.GetMute().is_ok_and(|m| m.as_bool()),
        Ordering::SeqCst,
    );
    tracing::info!("volume: following \"{name}\"");
    *s.name.lock().unwrap_or_else(|e| e.into_inner()) = name;
    s.present.store(true, Ordering::SeqCst);
    let _ = endpoint.RegisterControlChangeNotify(callback);
    Some(endpoint)
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeWatcher {
    state: Arc<State>,
    ctx: egui::Context,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeWatcher_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if let Some(d) = unsafe { data.as_ref() } {
            self.state
                .level
                .store(d.fMasterVolume.to_bits(), Ordering::SeqCst);
            self.state.muted.store(d.bMuted.as_bool(), Ordering::SeqCst);
            self.ctx.request_repaint();
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceWatcher {
    tx: Sender<Cmd>,
}

impl IMMNotificationClient_Impl for DeviceWatcher_Impl {
    fn OnDeviceStateChanged(
        &self,
        _id: &PCWSTR,
        _state: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _id: &PCWSTR,
    ) -> windows::core::Result<()> {
        if role == eConsole && (flow == eRender || flow == windows::Win32::Media::Audio::eCapture) {
            let _ = self.tx.send(Cmd::Rebind);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(
        &self,
        _id: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Every audio session on the default output, one entry per app.
unsafe fn sessions(enumerator: &IMMDeviceEnumerator) -> Vec<AppVolume> {
    let mut out: Vec<AppVolume> = Vec::new();
    each_session(enumerator, |control, simple| {
        let pid = control.GetProcessId().unwrap_or(0);
        let system = control.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK;
        let state = control.GetState().unwrap_or(AudioSessionStateExpired);
        if state == AudioSessionStateExpired || (pid == 0 && !system) {
            return;
        }
        let level = simple.GetMasterVolume().unwrap_or(1.0);
        let muted = simple.GetMute().is_ok_and(|m| m.as_bool());
        let active = state == AudioSessionStateActive;
        if let Some(a) = out.iter_mut().find(|a| a.pid == pid) {
            a.active |= active;
            return;
        }
        let label = control
            .GetDisplayName()
            .ok()
            .and_then(|p| {
                let s = p.to_string().ok();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
                s
            })
            .filter(|s| !s.is_empty() && !s.starts_with('@'))
            .unwrap_or_default();
        let exe = if system {
            String::new()
        } else {
            process_path(pid).unwrap_or_default()
        };
        out.push(AppVolume {
            pid,
            exe,
            label,
            level,
            muted,
            active,
            system,
        });
    });
    out
}

/// Runs `f` on every session of one app.
unsafe fn for_app(enumerator: &IMMDeviceEnumerator, pid: u32, f: impl Fn(&ISimpleAudioVolume)) {
    each_session(enumerator, |control, simple| {
        if control.GetProcessId().unwrap_or(u32::MAX) == pid {
            f(simple);
        }
    });
}

unsafe fn each_session(
    enumerator: &IMMDeviceEnumerator,
    mut f: impl FnMut(&IAudioSessionControl2, &ISimpleAudioVolume),
) {
    let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
        return;
    };
    let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
        return;
    };
    let Ok(list) = manager.GetSessionEnumerator() else {
        return;
    };
    for i in 0..list.GetCount().unwrap_or(0) {
        let Ok(session) = list.GetSession(i) else {
            continue;
        };
        let (Ok(control), Ok(simple)) = (
            session.cast::<IAudioSessionControl2>(),
            session.cast::<ISimpleAudioVolume>(),
        ) else {
            continue;
        };
        f(&control, &simple);
    }
}

fn process_path(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
                .is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

unsafe fn audio_worker(
    ctx: egui::Context,
    s: Arc<State>,
    rebind: Sender<Cmd>,
    rx: std::sync::mpsc::Receiver<Cmd>,
    mic_shared: Arc<State>,
) {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let Ok(enumerator) =
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
    else {
        tracing::warn!("Core Audio isn't available; the volume module stays hidden");
        return;
    };
    let client: IMMNotificationClient = DeviceWatcher { tx: rebind }.into();
    let _ = enumerator.RegisterEndpointNotificationCallback(&client);
    let callback: IAudioEndpointVolumeCallback = VolumeWatcher {
        state: s.clone(),
        ctx: ctx.clone(),
    }
    .into();
    let mic_state = mic_shared;
    let mic_cb: IAudioEndpointVolumeCallback = VolumeWatcher {
        state: mic_state.clone(),
        ctx: ctx.clone(),
    }
    .into();
    let mut mic = bind(
        &enumerator,
        &mic_cb,
        &mic_state,
        windows::Win32::Media::Audio::eCapture,
    );
    let mut meter = None;
    let mut endpoint = bind(&enumerator, &callback, &s, eRender);
    ctx.request_repaint();
    for cmd in rx {
        match cmd {
            Cmd::Sample => {
                if meter.is_none() {
                    meter=enumerator.GetDefaultAudioEndpoint(eRender,eConsole).and_then(|d|d.Activate::<windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation>(CLSCTX_ALL,None)).ok();
                }
                let peak = meter
                    .as_ref()
                    .and_then(|v| v.GetPeakValue().ok())
                    .unwrap_or_default();
                s.peak.store(peak.to_bits(), Ordering::Relaxed);
                s.pending.store(false, Ordering::Release);
                continue;
            }
            Cmd::Rebind => {
                if let Some(old) = mic.take() {
                    let _ = old.UnregisterControlChangeNotify(&mic_cb);
                }
                meter = None;
                if let Some(old) = endpoint.take() {
                    let _ = old.UnregisterControlChangeNotify(&callback);
                }
                // Windows sends several of these in a row; settle first.
                std::thread::sleep(std::time::Duration::from_millis(150));
                mic = bind(
                    &enumerator,
                    &mic_cb,
                    &mic_state,
                    windows::Win32::Media::Audio::eCapture,
                );
                endpoint = bind(&enumerator, &callback, &s, eRender);
            }
            Cmd::Soloist(action) => {
                let mut status = None;
                each_session(&enumerator, |control, volume| {
                    let Ok(pid) = control.GetProcessId() else {
                        return;
                    };
                    if pid == 0
                        || control.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK
                        || control.GetState().unwrap_or(AudioSessionStateExpired)
                            == AudioSessionStateExpired
                        || !process_path(pid).is_some_and(|path| is_soloist(&path))
                    {
                        return;
                    }
                    let (Ok(level), Ok(muted)) = (volume.GetMasterVolume(), volume.GetMute())
                    else {
                        return;
                    };
                    let (target, mute) = action.apply(level, muted.as_bool());
                    if target != level {
                        let _ = volume.SetMasterVolume(target, &OUR_CONTEXT);
                    }
                    if mute != muted.as_bool() {
                        let _ = volume.SetMute(mute, &OUR_CONTEXT);
                    }
                    if let (Ok(level), Ok(muted)) = (volume.GetMasterVolume(), volume.GetMute()) {
                        status = Some((level, muted.as_bool()));
                    }
                });
                let mut current = s.soloist.lock().unwrap_or_else(|e| e.into_inner());
                if *current == status {
                    continue;
                }
                *current = status;
            }
            Cmd::Apps(reply) => {
                let _ = reply.send(sessions(&enumerator));
            }
            Cmd::SetApp(pid, v) => for_app(&enumerator, pid, |s| {
                let _ = s.SetMasterVolume(v.clamp(0.0, 1.0), &OUR_CONTEXT);
                if v > 0.0 {
                    let _ = s.SetMute(false, &OUR_CONTEXT);
                }
            }),
            Cmd::MuteApp(pid, m) => for_app(&enumerator, pid, |s| {
                let _ = s.SetMute(m, &OUR_CONTEXT);
            }),
        }
        ctx.request_repaint();
    }
    if let Some(e) = endpoint {
        let _ = e.UnregisterControlChangeNotify(&callback);
    }
    if let Some(old) = mic {
        let _ = old.UnregisterControlChangeNotify(&mic_cb);
    }
    let _ = enumerator.UnregisterEndpointNotificationCallback(&client);
}

#[cfg(test)]
mod tests {
    /// Reads (never changes) the apps on the default output. `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn lists_apps() {
        unsafe {
            let _ = super::CoInitializeEx(None, super::COINIT_MULTITHREADED);
            let e: super::IMMDeviceEnumerator =
                super::CoCreateInstance(&super::MMDeviceEnumerator, None, super::CLSCTX_ALL)
                    .unwrap();
            for a in super::sessions(&e) {
                println!(
                    "pid {} system {} active {} level {:.2} muted {} exe {}",
                    a.pid,
                    a.system,
                    a.active,
                    a.level,
                    a.muted,
                    a.exe.rsplit(std::path::MAIN_SEPARATOR).next().unwrap_or("")
                );
            }
        }
    }
}
