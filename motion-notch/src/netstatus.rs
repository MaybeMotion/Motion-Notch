//! Network status for the "network" module: wired or Wi-Fi (and its signal),
//! and whether there's internet.
//!
//! - Which connection: the interface Windows would route to the internet
//!   through (`GetBestInterface`, a routing-table lookup; nothing is sent).
//! - Internet: Windows' own Network List Manager verdict (the same one that
//!   shows "No internet" in the taskbar).
//! - Wi-Fi name and signal: the WLAN API. (Windows 11 may withhold the
//!   network's name unless location access is allowed; then it just says "Wi-Fi".)
//!
//! A background thread re-checks when Windows reports an IP interface change
//! (`NotifyIpInterfaceChange`) and every 20 s for the signal, and wakes the
//! bar only when something it shows changed.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use eframe::egui;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{
    GetBestInterface, GetIfEntry2, NotifyIpInterfaceChange, MIB_IF_ROW2, MIB_IPINTERFACE_ROW,
    MIB_NOTIFICATION_TYPE,
};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_interface_state_connected, wlan_intf_opcode_current_connection, WlanEnumInterfaces,
    WlanFreeMemory, WlanOpenHandle, WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::Networking::NetworkListManager::{
    INetworkListManager, NetworkListManager, NLM_CONNECTIVITY_IPV4_INTERNET,
    NLM_CONNECTIVITY_IPV6_INTERNET,
};
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    None,
    Ethernet,
    Wifi,
    Other,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetState {
    pub link: Link,
    pub internet: bool,
    pub ssid: Option<String>,
    /// Wi-Fi signal quality, 0..100.
    pub signal: Option<u8>,
}

impl NetState {
    /// "Home Wi-Fi", "Ethernet", "No internet", ...
    pub fn describe(&self) -> String {
        let name = match self.link {
            Link::None => return "Not connected".into(),
            Link::Wifi => self.ssid.clone().unwrap_or_else(|| "Wi-Fi".into()),
            Link::Ethernet => "Ethernet".into(),
            Link::Other => "Connected".into(),
        };
        if self.internet {
            name
        } else {
            format!("{name} · no internet")
        }
    }
}

const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_IEEE80211: u32 = 71;

static CHANGED: OnceLock<Mutex<Sender<()>>> = OnceLock::new();

unsafe extern "system" fn on_interface_change(
    _: *const core::ffi::c_void,
    _: *const MIB_IPINTERFACE_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    if let Some(tx) = CHANGED.get() {
        let _ = tx.lock().map(|t| t.send(()));
    }
}

pub struct NetStatus {
    state: Arc<Mutex<Option<NetState>>>,
}

impl NetStatus {
    pub fn start(ctx: egui::Context) -> NetStatus {
        let state: Arc<Mutex<Option<NetState>>> = Arc::new(Mutex::new(None));
        let shared = state.clone();
        let (tx, rx) = channel::<()>();
        let _ = CHANGED.set(Mutex::new(tx));
        let spawned = std::thread::Builder::new()
            .name("netstatus".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let nlm: Option<INetworkListManager> =
                    CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok();
                let mut wlan = HANDLE::default();
                let mut ver = 0;
                if WlanOpenHandle(2, None, &mut ver, &mut wlan) != 0 {
                    wlan = HANDLE::default(); // no Wi-Fi service (desktop without Wi-Fi)
                }
                let mut notify = HANDLE::default();
                let _ = NotifyIpInterfaceChange(
                    AF_UNSPEC,
                    Some(on_interface_change),
                    None,
                    false,
                    &mut notify,
                );
                loop {
                    let next = read(nlm.as_ref(), wlan);
                    // Hold the lock only to compare and swap: never across the wait below.
                    let changed = {
                        let mut cur = shared.lock().unwrap_or_else(|e| e.into_inner());
                        let changed = cur.as_ref() != Some(&next);
                        if changed {
                            tracing::debug!("network: {}", next.describe());
                            *cur = Some(next);
                        }
                        changed
                    };
                    if changed {
                        ctx.request_repaint();
                    }
                    match rx.recv_timeout(Duration::from_secs(20)) {
                        Ok(()) => {
                            // Changes come in bursts (an adapter reconnecting fires several):
                            // let it settle and look once.
                            std::thread::sleep(Duration::from_millis(600));
                            while rx.try_recv().is_ok() {}
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("couldn't start the network thread: {e}");
        }
        NetStatus { state }
    }

    pub fn state(&self) -> Option<NetState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

unsafe fn read(nlm: Option<&INetworkListManager>, wlan: HANDLE) -> NetState {
    let mut s = NetState::default();
    // 8.8.8.8 in network byte order: just "the internet" for the routing table.
    let mut idx = 0u32;
    if GetBestInterface(u32::from_ne_bytes([8, 8, 8, 8]), &mut idx) == 0 {
        let mut row = MIB_IF_ROW2 {
            InterfaceIndex: idx,
            ..Default::default()
        };
        s.link = if GetIfEntry2(&mut row).is_ok() {
            match row.Type {
                IF_TYPE_IEEE80211 => Link::Wifi,
                IF_TYPE_ETHERNET => Link::Ethernet,
                _ => Link::Other,
            }
        } else {
            Link::Other
        };
    }
    s.internet = match nlm.and_then(|n| n.GetConnectivity().ok()) {
        Some(c) => c.0 & (NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0) != 0,
        None => s.link != Link::None,
    };
    if s.link == Link::Wifi && !wlan.is_invalid() && !wlan.0.is_null() {
        if let Some((ssid, signal)) = wifi(wlan) {
            s.ssid = ssid;
            s.signal = Some(signal);
        }
    }
    s
}

/// The connected Wi-Fi network's name (if Windows shares it) and signal.
unsafe fn wifi(wlan: HANDLE) -> Option<(Option<String>, u8)> {
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if WlanEnumInterfaces(wlan, None, &mut list) != 0 || list.is_null() {
        return None;
    }
    let infos = std::slice::from_raw_parts(
        (*list).InterfaceInfo.as_ptr(),
        (*list).dwNumberOfItems as usize,
    );
    let mut out = None;
    for info in infos {
        if info.isState != wlan_interface_state_connected {
            continue;
        }
        let mut size = 0u32;
        let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
        if WlanQueryInterface(
            wlan,
            &info.InterfaceGuid,
            wlan_intf_opcode_current_connection,
            None,
            &mut size,
            &mut data,
            None,
        ) == 0
            && !data.is_null()
        {
            let attrs = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
            let a = &attrs.wlanAssociationAttributes;
            let len = (a.dot11Ssid.uSSIDLength as usize).min(32);
            let ssid = String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..len]).into_owned();
            out = Some((
                (!ssid.is_empty()).then_some(ssid),
                a.wlanSignalQuality.min(100) as u8,
            ));
            WlanFreeMemory(data);
            break;
        }
    }
    WlanFreeMemory(list as *const _);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions() {
        assert_eq!(NetState::default().describe(), "Not connected");
        let wifi = NetState {
            link: Link::Wifi,
            internet: true,
            ssid: Some("Home".into()),
            signal: Some(80),
        };
        assert_eq!(wifi.describe(), "Home");
        let no_name = NetState {
            ssid: None,
            ..wifi.clone()
        };
        assert_eq!(no_name.describe(), "Wi-Fi");
        let cable = NetState {
            link: Link::Ethernet,
            internet: false,
            ..Default::default()
        };
        assert_eq!(cable.describe(), "Ethernet · no internet");
    }
}
