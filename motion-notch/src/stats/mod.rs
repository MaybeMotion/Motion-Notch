//! System stats for the bar: CPU, memory, GPU and network, with a short
//! history for the sparklines.
//!
//! One background thread samples every `[stats] interval` seconds, but only
//! while a stats module is actually on screen: each module tells it so
//! whenever it's drawn ([`Stats::keep_alive`]). When none has been drawn for
//! a couple of intervals (auto-hidden, or no stats modules) the thread parks
//! and costs nothing until one is drawn again.

mod gpu;
mod net;
mod pdh;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

pub use gpu::GpuSample;

/// Samples kept for the sparklines.
pub const HISTORY: usize = 60;

/// Which stats a module wants (bit flags for `keep_alive`).
pub const CPU: u8 = 1;
pub const RAM: u8 = 2;
pub const GPU: u8 = 4;
pub const NET: u8 = 8;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// 0..100
    pub cpu: Option<f32>,
    /// Bytes.
    pub ram_used: u64,
    pub ram_total: u64,
    pub gpu: Option<GpuSample>,
    /// Bytes per second.
    pub down: Option<f64>,
    pub up: Option<f64>,
    pub cpu_hist: VecDeque<f32>,
    pub ram_hist: VecDeque<f32>,
    pub gpu_hist: VecDeque<f32>,
    pub down_hist: VecDeque<f32>,
    pub up_hist: VecDeque<f32>,
    /// False until the GPU has been asked once (the module waits instead of hiding).
    pub gpu_checked: bool,
}

impl Snapshot {
    pub fn ram_pct(&self) -> Option<f32> {
        (self.ram_total > 0).then(|| self.ram_used as f32 / self.ram_total as f32 * 100.0)
    }
}

fn push(h: &mut VecDeque<f32>, v: f32) {
    if h.len() == HISTORY {
        h.pop_front();
    }
    h.push_back(v);
}

struct Shared {
    snap: Mutex<Snapshot>,
    /// Stats drawn since the thread last looked (CPU | RAM | ...).
    wanted: AtomicU8,
    sleeping: AtomicBool,
    interval_ms: AtomicU32,
    nvml: AtomicBool,
}

pub struct Stats {
    shared: Arc<Shared>,
    thread: Option<std::thread::Thread>,
}

impl Stats {
    pub fn start(ctx: egui::Context, interval: f32, nvml: bool) -> Stats {
        let shared = Arc::new(Shared {
            snap: Mutex::new(Snapshot::default()),
            wanted: AtomicU8::new(0),
            sleeping: AtomicBool::new(true),
            interval_ms: AtomicU32::new((interval * 1000.0) as u32),
            nvml: AtomicBool::new(nvml),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("stats".into())
            .spawn(move || run(s, ctx))
            .map(|h| h.thread().clone())
            .map_err(|e| tracing::warn!("couldn't start the stats thread: {e}"))
            .ok();
        Stats { shared, thread }
    }

    pub fn set_interval(&self, secs: f32) {
        self.shared
            .interval_ms
            .store((secs * 1000.0) as u32, Ordering::Relaxed);
    }

    /// A module showing `what` was just drawn: keep sampling (and wake up if parked).
    pub fn keep_alive(&self, what: u8) {
        self.shared.wanted.fetch_or(what, Ordering::SeqCst);
        if self.shared.sleeping.swap(false, Ordering::SeqCst) {
            if let Some(t) = &self.thread {
                t.unpark();
            }
        }
    }

    pub fn snapshot(&self) -> std::sync::MutexGuard<'_, Snapshot> {
        self.shared.snap.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn run(shared: Arc<Shared>, ctx: egui::Context) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    // Only what we read: CPU usage and memory (no processes, disks, etc.).
    let mut sys = match System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_usage())
            .with_memory(MemoryRefreshKind::nothing().with_ram()),
    ) {
        Ok(s) => Some(s),
        Err(e) => {
            tracing::warn!("CPU and memory stats unavailable: {e}");
            None
        }
    };
    let mut net = net::Net::default();
    let mut gpu: Option<gpu::Gpu> = None;
    let mut idle_rounds = 0;
    let mut fresh = true;
    loop {
        let wanted = shared.wanted.swap(0, Ordering::SeqCst);
        if wanted == 0 {
            idle_rounds += 1;
            // Nothing has been on screen for two rounds (or ever, at start-up).
            if idle_rounds >= 2 || fresh {
                // Nothing on screen wants stats: park until a module is drawn.
                shared.sleeping.store(true, Ordering::SeqCst);
                if shared.wanted.load(Ordering::SeqCst) == 0 {
                    tracing::debug!("stats: paused");
                    std::thread::park();
                }
                shared.sleeping.store(false, Ordering::SeqCst);
                tracing::debug!("stats: resumed");
                idle_rounds = 0;
                fresh = true;
                continue;
            }
        } else {
            idle_rounds = 0;
        }
        let what = wanted | shared.wanted.load(Ordering::SeqCst);

        if fresh {
            // Rates need two readings: take one now and the real one a moment later,
            // so stats show up quickly after waking rather than one interval late.
            if let Some(s) = sys.as_mut() {
                s.refresh_cpu_usage();
            }
            net.sample();
            if what & GPU != 0 && gpu.is_none() {
                gpu = Some(gpu::Gpu::new(shared.nvml.load(Ordering::Relaxed)));
            }
            if let Some(g) = &mut gpu {
                g.sample();
            }
            std::thread::sleep(Duration::from_millis(400));
            fresh = false;
        }

        let mut snap = shared
            .snap
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let (true, Some(sys)) = (what & CPU != 0, sys.as_mut()) {
            sys.refresh_cpu_usage();
            let v = sys.global_cpu_usage().clamp(0.0, 100.0);
            snap.cpu = Some(v);
            push(&mut snap.cpu_hist, v);
        }
        if let (true, Some(sys)) = (what & RAM != 0, sys.as_mut()) {
            sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
            snap.ram_used = sys.used_memory();
            snap.ram_total = sys.total_memory();
            if let Some(p) = snap.ram_pct() {
                push(&mut snap.ram_hist, p);
            }
        }
        if what & GPU != 0 {
            if gpu.is_none() {
                gpu = Some(gpu::Gpu::new(shared.nvml.load(Ordering::Relaxed)));
            }
            snap.gpu = gpu.as_mut().and_then(|g| g.sample());
            snap.gpu_checked = true;
            if let Some(g) = snap.gpu {
                push(&mut snap.gpu_hist, g.util);
            }
        }
        if what & NET != 0 {
            if let Some((d, u)) = net.sample() {
                snap.down = Some(d);
                snap.up = Some(u);
                push(&mut snap.down_hist, d as f32);
                push(&mut snap.up_hist, u as f32);
            }
        }
        *shared.snap.lock().unwrap_or_else(|e| e.into_inner()) = snap;
        ctx.request_repaint();

        let ms = shared
            .interval_ms
            .load(Ordering::Relaxed)
            .clamp(500, 10_000);
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
}

/// 1_234_567 B/s -> "1.2 MB/s".
pub fn format_rate(bps: f64) -> String {
    let (v, unit) = if bps >= 1e9 {
        (bps / 1e9, "GB/s")
    } else if bps >= 1e6 {
        (bps / 1e6, "MB/s")
    } else if bps >= 1e3 {
        (bps / 1e3, "KB/s")
    } else {
        (bps, "B/s")
    };
    if v >= 100.0 || unit == "B/s" {
        format!("{v:.0} {unit}")
    } else {
        format!("{v:.1} {unit}")
    }
}

/// Bytes -> "13.8 GB".
pub fn format_gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1u64 << 30) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates() {
        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(950.0), "950 B/s");
        assert_eq!(format_rate(1_234.0), "1.2 KB/s");
        assert_eq!(format_rate(1_234_567.0), "1.2 MB/s");
        assert_eq!(format_rate(123_456_789.0), "123 MB/s");
        assert_eq!(format_gb(16 << 30), "16.0");
    }

    #[test]
    fn history_is_capped() {
        let mut h = VecDeque::new();
        for i in 0..HISTORY + 10 {
            push(&mut h, i as f32);
        }
        assert_eq!(h.len(), HISTORY);
        assert_eq!(*h.back().unwrap(), (HISTORY + 9) as f32);
    }
}
