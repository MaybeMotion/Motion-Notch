//! GPU load. NVIDIA cards: NVML (nvml.dll, installed with the driver; cheap,
//! and it also gives temperature and VRAM). Everything else (AMD, Intel, or
//! builds without the `nvml` feature): Windows' own "GPU Engine" performance
//! counters, added up the way Task Manager does.

use std::collections::HashMap;

use super::pdh::{Counter, Query};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuSample {
    /// Load, 0..100 (the busiest GPU).
    pub util: f32,
    /// °C, when the driver says.
    pub temp: Option<f32>,
    /// VRAM (used, total) in bytes, when the driver says.
    pub vram: Option<(u64, u64)>,
}

enum Source {
    #[cfg(feature = "nvml")]
    Nvml(Box<nvml_wrapper::Nvml>, u32),
    Counters {
        query: Query,
        engine: Counter,
        buf: Vec<(String, f64)>,
        sums: HashMap<String, f64>,
    },
}

pub struct Gpu {
    source: Option<Source>,
}

impl Gpu {
    pub fn new(use_nvml: bool) -> Gpu {
        #[cfg(feature = "nvml")]
        if use_nvml {
            if let Ok(nvml) = nvml_wrapper::Nvml::init() {
                let count = nvml.device_count().unwrap_or(0);
                if count > 0 {
                    tracing::info!("GPU stats from NVML ({count} device(s))");
                    return Gpu {
                        source: Some(Source::Nvml(Box::new(nvml), count)),
                    };
                }
            }
        }
        #[cfg(not(feature = "nvml"))]
        let _ = use_nvml;
        let source = Query::new().and_then(|mut query| {
            let engine = query.add("\\GPU Engine(*)\\Utilization Percentage")?;
            query.collect(); // primes the rates
            Some(Source::Counters {
                query,
                engine,
                buf: Vec::new(),
                sums: HashMap::new(),
            })
        });
        if source.is_some() {
            tracing::info!("GPU stats from Windows' GPU counters");
        } else {
            tracing::info!("no GPU stats on this PC");
        }
        Gpu { source }
    }

    pub fn sample(&mut self) -> Option<GpuSample> {
        match self.source.as_mut()? {
            #[cfg(feature = "nvml")]
            Source::Nvml(nvml, count) => {
                use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
                let mut best: Option<GpuSample> = None;
                for i in 0..*count {
                    let Ok(d) = nvml.device_by_index(i) else {
                        continue;
                    };
                    let Ok(u) = d.utilization_rates() else {
                        continue;
                    };
                    let s = GpuSample {
                        util: u.gpu as f32,
                        temp: d.temperature(TemperatureSensor::Gpu).ok().map(|t| t as f32),
                        vram: d.memory_info().ok().map(|m| (m.used, m.total)),
                    };
                    if best.is_none_or(|b| s.util > b.util) {
                        best = Some(s);
                    }
                }
                best
            }
            Source::Counters {
                query,
                engine,
                buf,
                sums,
            } => {
                if !query.collect() {
                    return None;
                }
                query.values(*engine, buf);
                // Task Manager's load: add each engine type up over every
                // process, per adapter; the busiest engine type is the load.
                sums.clear();
                for (name, v) in buf.iter() {
                    if let Some(key) = engine_key(name) {
                        *sums.entry(key).or_insert(0.0) += v;
                    }
                }
                let util = sums
                    .values()
                    .fold(0.0f64, |m, v| m.max(*v))
                    .clamp(0.0, 100.0);
                Some(GpuSample {
                    util: util as f32,
                    temp: None,
                    vram: None,
                })
            }
        }
    }
}

/// "pid_1234_luid_0x0_0xD1B7_phys_0_eng_3_engtype_3D" -> "0x0_0xD1B7|3D".
fn engine_key(instance: &str) -> Option<String> {
    let luid = instance.split_once("luid_")?.1;
    let luid = luid.split("_phys").next()?;
    let engine = instance.rsplit_once("engtype_")?.1;
    Some(format!("{luid}|{engine}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn engine_keys() {
        assert_eq!(
            super::engine_key("pid_1234_luid_0x00000000_0x0000D1B7_phys_0_eng_3_engtype_3D")
                .as_deref(),
            Some("0x00000000_0x0000D1B7|3D")
        );
        assert_eq!(super::engine_key("garbage"), None);
    }
}
