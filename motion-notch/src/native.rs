use eframe::egui;
use std::sync::atomic::AtomicU32;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};
use windows::Win32::{
    Foundation as f,
    UI::Shell::{DefSubclassProc, SetWindowSubclass},
};
use windows_sys::Win32::System::{
    Power::*, RemoteDesktop::*, SystemServices::GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
};
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Threading::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub static BRIGHT: AtomicU32 = AtomicU32::new(101);
pub static LOCKED: AtomicBool = AtomicBool::new(false);
pub static CHANGED: AtomicBool = AtomicBool::new(true);
unsafe extern "system" fn foreground_change(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    obj: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_OBJECT_LOCATIONCHANGE && (obj != 0 || h != GetForegroundWindow()) {
        return;
    }
    if !CHANGED.swap(true, Ordering::Relaxed) {
        if let Some(c) = CTX.get() {
            c.request_repaint()
        }
    }
}
static CTX: OnceLock<egui::Context> = OnceLock::new();
pub static HOT: AtomicBool = AtomicBool::new(false);
pub static DISPLAY: AtomicBool = AtomicBool::new(true);
pub static DEVICE: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn proc(
    h: f::HWND,
    msg: u32,
    w: f::WPARAM,
    l: f::LPARAM,
    _: usize,
    _: usize,
) -> f::LRESULT {
    match msg {
        // Keep the overlay borderless when winit reapplies its window styles.
        WM_STYLECHANGING if l.0 != 0 => {
            let style = &mut *(l.0 as *mut STYLESTRUCT);
            style.styleNew = overlay_style(w.0 as i32, style.styleNew);
            return DefSubclassProc(h, msg, w, l);
        }
        WM_NCACTIVATE => return DefSubclassProc(h, msg, w, f::LPARAM(-1)),
        WM_NCPAINT | 0x00ae | 0x00af => return f::LRESULT(0),
        WM_DWMCOMPOSITIONCHANGED | WM_THEMECHANGED => clear_frame(h),

        WM_TIMER if w.0 == 0x4e23 => {
            let mut p = POINT::default();
            let mut b = RECT::default();
            GetCursorPos(&mut p);
            GetWindowRect(h.0, &mut b);
            let at = p.y == b.top && (p.x - (b.left + b.right) / 2).abs() <= 110;
            if EDGE.swap(at, Ordering::Relaxed) == at {
                return f::LRESULT(0);
            }
        }
        WM_TIMER if w.0 == 0x4e21 => {
            if !outside(h.0 as isize) && !escape() {
                return f::LRESULT(0);
            }
            DISMISS.store(true, Ordering::Relaxed);
        }
        WM_TIMER if w.0 == 0x4e22 => {
            let [a, b] = locks();
            let state = a as u32 + 2 * b as u32;
            if KEY_STATE.swap(state, Ordering::Relaxed) == state {
                return f::LRESULT(0);
            }
        }
        WM_CLIPBOARDUPDATE => CLIP.store(true, Ordering::Relaxed),
        WM_HOTKEY => HOT.store(true, Ordering::Relaxed),
        WM_DISPLAYCHANGE | WM_DPICHANGED => DISPLAY.store(true, Ordering::Relaxed),
        WM_DEVICECHANGE if w.0 == 0x8000 => DEVICE.store(true, Ordering::Relaxed),
        WM_WTSSESSION_CHANGE => {
            if w.0 == 7 || w.0 == 8 {
                LOCKED.store(w.0 == 7, Ordering::Relaxed);
            }
        }
        WM_POWERBROADCAST => {
            if w.0 == 0x8013 && l.0 != 0 {
                let data = &*(l.0 as *const POWERBROADCAST_SETTING);
                if data.PowerSetting.data1 == GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS.data1
                    && data.DataLength >= 4
                {
                    BRIGHT.store(
                        std::ptr::read_unaligned(data.Data.as_ptr() as *const u32),
                        Ordering::Relaxed,
                    );
                }
            }
        }
        _ => return DefSubclassProc(h, msg, w, l),
    }
    if let Some(c) = CTX.get() {
        c.request_repaint()
    }
    DefSubclassProc(h, msg, w, l)
}
pub fn unique() -> bool {
    unsafe {
        let m = CreateMutexW(
            std::ptr::null(),
            0,
            windows_sys::w!("Local\\MaybeMotion.MotionNotch"),
        );
        !m.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}
pub fn init(id: isize, ctx: egui::Context) {
    unsafe {
        let _ = CTX.set(ctx);
        let h = id as HWND;
        WTSRegisterSessionNotification(h, 0);
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_LOCATIONCHANGE] {
            SetWinEventHook(
                event,
                event,
                std::ptr::null_mut(),
                Some(foreground_change),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
        }
        RegisterPowerSettingNotification(h, &GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS, 0);
        let _ = SetWindowSubclass(f::HWND(h), Some(proc), 17, 0);
        for index in [GWL_STYLE, GWL_EXSTYLE] {
            let bits = GetWindowLongPtrW(h, index) as u32;
            SetWindowLongPtrW(h, index, overlay_style(index, bits) as isize);
        }
        SetWindowPos(
            h,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER,
        );
        clear_frame(f::HWND(h));
    }
}
pub fn shortcut(id: isize, key: u8) -> bool {
    unsafe {
        UnregisterHotKey(id as HWND, 32);
        key == 0
            || RegisterHotKey(
                id as HWND,
                32,
                MOD_ALT | MOD_CONTROL | MOD_NOREPEAT,
                key as u32,
            ) != 0
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub id: isize,
}
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        let list = &mut *(data as *mut Vec<Screen>);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(m, &mut info) != 0 {
            let r = info.rcMonitor;
            let (mut dpi, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
            let screen = Screen {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                scale: dpi as f32 / 96.,
                id: m as _,
            };
            if info.dwFlags & 1 == 1 {
                list.insert(0, screen)
            } else {
                list.push(screen)
            }
        }
        1
    }
    let mut v = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(add),
            &mut v as *mut _ as _,
        );
    }
    v
}
pub fn foreground() -> (isize, bool, bool) {
    unsafe {
        let h = GetForegroundWindow();
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY);
        let mut a = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let mut r = RECT::default();
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        GetMonitorInfoW(m, &mut a);
        GetWindowRect(h, &mut r);
        let s = a.rcMonitor;
        let mut name = [0; 64];
        let n = GetClassNameW(h, name.as_mut_ptr(), 64);
        let valid = pid != std::process::id()
            && !matches!(
                String::from_utf16_lossy(&name[..n as usize]).as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd"
            );
        (
            m as _,
            valid
                && r.left <= s.left
                && r.top <= s.top
                && r.right >= s.right
                && r.bottom >= s.bottom,
            valid && IsZoomed(h) != 0,
        )
    }
}
pub fn place(id: isize, b: [i32; 4], top: bool) {
    unsafe {
        SetWindowPos(
            id as HWND,
            if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
            b[0],
            b[1],
            b[2],
            b[3],
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}
pub fn clip(id: isize, points: &[[i32; 2]]) {
    unsafe {
        let v: Vec<_> = points.iter().map(|p| POINT { x: p[0], y: p[1] }).collect();
        let region = if v.is_empty() {
            CreateRectRgn(0, 0, 0, 0)
        } else {
            CreatePolygonRgn(v.as_ptr(), v.len() as _, WINDING)
        };
        if SetWindowRgn(id as HWND, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}
pub fn outside(id: isize) -> bool {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        WindowFromPoint(p) != id as HWND && (GetAsyncKeyState(1) < 0 || GetAsyncKeyState(2) < 0)
    }
}
pub fn escape() -> bool {
    unsafe { GetAsyncKeyState(27) < 0 }
}
pub fn sound() {
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            None,
            windows::core::w!("open"),
            windows::core::w!("ms-settings:sound"),
            None,
            None,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
        );
    }
}
pub fn battery() -> Option<(u8, bool)> {
    unsafe {
        let mut v = SYSTEM_POWER_STATUS::default();
        (GetSystemPowerStatus(&mut v) != 0
            && v.BatteryLifePercent <= 100
            && v.BatteryFlag & 128 == 0)
            .then_some((v.BatteryLifePercent, v.ACLineStatus == 1))
    }
}
pub static DISMISS: AtomicBool = AtomicBool::new(false);
static KEY_STATE: AtomicU32 = AtomicU32::new(0);
pub static EDGE: AtomicBool = AtomicBool::new(false);
static WATCH: AtomicU32 = AtomicU32::new(0);
pub fn watch(id: isize, open: bool, keys: bool, edge: bool) {
    let state = open as u32 + 2 * keys as u32 + 4 * edge as u32;
    let prev = WATCH.swap(state, Ordering::Relaxed);
    if state == prev {
        return;
    }
    unsafe {
        for (bit, timer, ms) in [(1, 0x4e21, 24), (2, 0x4e22, 400), (4, 0x4e23, 80)] {
            if (state ^ prev) & bit == 0 {
                continue;
            }
            if state & bit != 0 {
                SetTimer(id as HWND, timer, ms, None);
            } else {
                KillTimer(id as HWND, timer);
            }
        }
    }
    if !open {
        DISMISS.store(false, Ordering::Relaxed);
    }
}
pub fn locks() -> [bool; 2] {
    unsafe { [GetKeyState(20) & 1 != 0, GetKeyState(144) & 1 != 0] }
}
pub static CLIP: AtomicBool = AtomicBool::new(false);
pub fn clipboard() -> Option<String> {
    use clipboard_win::*;
    let _guard = Clipboard::new().ok()?;
    for name in [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
        "Clipboard Viewer Ignore",
        "DisableClipboardHistory",
    ] {
        if is_format_avail(register_format(name)?.get()) {
            return None;
        }
    }
    if size(13)?.get() > 8192 {
        return None;
    }
    let s: String = get(Unicode).ok()?;
    (!s.trim().is_empty()).then_some(s)
}

pub fn monitor_clipboard(id: isize, on: bool) {
    use windows_sys::Win32::System::DataExchange::*;
    unsafe {
        if on {
            AddClipboardFormatListener(id as HWND);
        } else {
            RemoveClipboardFormatListener(id as HWND);
        }
    }
}

fn overlay_style(index: i32, bits: u32) -> u32 {
    match index {
        GWL_STYLE => {
            bits & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MAXIMIZEBOX | WS_MINIMIZEBOX)
        }
        GWL_EXSTYLE => {
            (bits | WS_EX_TOOLWINDOW)
                & !(WS_EX_APPWINDOW | WS_EX_CLIENTEDGE | WS_EX_WINDOWEDGE | WS_EX_STATICEDGE)
        }
        _ => bits,
    }
}
unsafe fn clear_frame(h: f::HWND) {
    use windows::Win32::{Graphics::Dwm::*, UI::Controls::MARGINS};
    let _ = DwmExtendFrameIntoClientArea(h, &MARGINS::default());
    for (attr, value) in [
        (DWMWA_BORDER_COLOR, 0xffff_fffeu32),
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32),
        (DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE.0 as u32),
    ] {
        let _ = DwmSetWindowAttribute(h, attr, (&value as *const u32).cast(), 4);
    }
}
pub fn settings_title(p: &motion_ui::style::Palette, bg: egui::Color32) {
    unsafe {
        unsafe extern "system" fn find(h: HWND, ptr: LPARAM) -> i32 {
            let mut text = [0; 64];
            let n = GetWindowTextW(h, text.as_mut_ptr(), 64);
            if text[..n as usize]
                .iter()
                .copied()
                .eq("MotionNotch Settings".encode_utf16())
            {
                *(ptr as *mut HWND) = h;
                return 0;
            }
            1
        }
        let mut h: HWND = std::ptr::null_mut();
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(find),
            &mut h as *mut HWND as LPARAM,
        );
        if !h.is_null() {
            motion_ui::win::style_title_bar(
                h as isize,
                p.dark,
                [bg.r(), bg.g(), bg.b()],
                [p.text.r(), p.text.g(), p.text.b()],
            );
        }
    }
}
#[test]
fn frame_stays_off() {
    let s = overlay_style(
        GWL_STYLE,
        WS_POPUP | WS_VISIBLE | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU,
    );
    assert_eq!(s, WS_POPUP | WS_VISIBLE);
    let ex = overlay_style(
        GWL_EXSTYLE,
        WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_TOPMOST,
    );
    assert_eq!(ex, WS_EX_TOPMOST | WS_EX_TOOLWINDOW);
}
