//! Network speed from the adapters' own byte counters (IP Helper
//! `GetIfTable2`), as MotionMonitor does. Only real, connected adapters
//! count: loopback, filter layers and virtual switches (Hyper-V, WSL, VPNs)
//! would count the same traffic twice, which sysinfo's adapter list does.

use std::collections::HashMap;
use std::time::Instant;

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;

#[derive(Default)]
pub struct Net {
    last: HashMap<u64, (u64, u64)>,
    last_at: Option<Instant>,
}

impl Net {
    /// (download, upload) in bytes per second since the last call; None the first time.
    pub fn sample(&mut self) -> Option<(f64, f64)> {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
            return None;
        }
        let now = Instant::now();
        let dt = self
            .last_at
            .map(|t| now.duration_since(t).as_secs_f64())
            .filter(|&d| d > 0.05);
        let mut seen = HashMap::new();
        let (mut down, mut up) = (0u64, 0u64);
        unsafe {
            let t = &*table;
            let rows = std::slice::from_raw_parts(t.Table.as_ptr(), t.NumEntries as usize);
            for row in rows {
                let flags = row.InterfaceAndOperStatusFlags._bitfield;
                let hardware = flags & 0x01 != 0;
                let filter = flags & 0x02 != 0;
                if !hardware
                    || filter
                    || row.Type == IF_TYPE_SOFTWARE_LOOPBACK
                    || row.OperStatus != IfOperStatusUp
                {
                    continue;
                }
                let key = row.InterfaceLuid.Value;
                let (rx, tx) = (row.InOctets, row.OutOctets);
                if let Some(&(prx, ptx)) = self.last.get(&key) {
                    // Counters restart when an adapter reconnects: count that as no traffic.
                    down += rx.saturating_sub(prx);
                    up += tx.saturating_sub(ptx);
                }
                seen.insert(key, (rx, tx));
            }
            FreeMibTable(table as *const _);
        }
        self.last = seen;
        self.last_at = Some(now);
        dt.map(|dt| (down as f64 / dt, up as f64 / dt))
    }
}
