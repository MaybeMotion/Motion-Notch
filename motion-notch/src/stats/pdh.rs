// Copied from MotionMonitor (src/monitoring/pdh.rs), minus what the bar doesn't use.
//! A small, safe wrapper around Windows' Performance Data Helper (PDH): the
//! same performance counters Task Manager and Performance Monitor read.
//!
//! Counters are added by their English names (`PdhAddEnglishCounterW`), so
//! they work on every Windows display language. Rates (bytes/s, % busy) need
//! two collections; the first `collect` after adding a counter only primes it.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA,
};

const OK: u32 = 0;
/// Don't cap percentages at 100 (Processor Utility can go over; we clamp ourselves).
const FORMAT: PDH_FMT = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x0000_8000);
/// PDH_CSTATUS_VALID_DATA / PDH_CSTATUS_NEW_DATA
fn status_ok(s: u32) -> bool {
    s == 0 || s == 1
}

pub struct Query {
    handle: PDH_HQUERY,
}

// The query handle is only ever used by the thread that owns the Query.
unsafe impl Send for Query {}

#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

impl Query {
    pub fn new() -> Option<Query> {
        let mut handle = PDH_HQUERY::default();
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) };
        (status == OK).then_some(Query { handle })
    }

    /// Adds a counter such as `\Processor Information(_Total)\% Processor Utility`
    /// (instances may be `*`). None if this PC doesn't have it.
    pub fn add(&mut self, path: &str) -> Option<Counter> {
        let mut c = PDH_HCOUNTER::default();
        let status = unsafe { PdhAddEnglishCounterW(self.handle, &HSTRING::from(path), 0, &mut c) };
        (status == OK).then_some(Counter(c))
    }

    /// Takes a new sample of every counter in the query.
    pub fn collect(&mut self) -> bool {
        unsafe { PdhCollectQueryData(self.handle) == OK }
    }

    /// Every instance of a wildcard counter: (instance name, value).
    pub fn values(&self, c: Counter, out: &mut Vec<(String, f64)>) {
        out.clear();
        let mut size: u32 = 0;
        let mut count: u32 = 0;
        let status =
            unsafe { PdhGetFormattedCounterArrayW(c.0, FORMAT, &mut size, &mut count, None) };
        if status != PDH_MORE_DATA || size == 0 {
            return;
        }
        // The buffer holds the item structs followed by their name strings.
        let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8) + 1];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let status = unsafe {
            PdhGetFormattedCounterArrayW(c.0, FORMAT, &mut size, &mut count, Some(items))
        };
        if status != OK {
            return;
        }
        debug_assert!(count as usize * item_size <= size as usize);
        for i in 0..count as usize {
            let item = unsafe { &*items.add(i) };
            if !status_ok(item.FmtValue.CStatus) {
                continue;
            }
            let name = unsafe { item.szName.to_string() }.unwrap_or_default();
            let v = unsafe { item.FmtValue.Anonymous.doubleValue };
            if v.is_finite() {
                out.push((name, v));
            }
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            let _ = PdhCloseQuery(self.handle);
        }
    }
}
