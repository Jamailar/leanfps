//! Local samples. Unavailable counters never become zero-valued evidence.
use crate::platform::Platform;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sample {
    pub zone: Option<f64>,
    pub mhz: Option<f64>,
    pub battery: Option<bool>,
    pub cpu: Option<f64>,
    pub core: Option<f64>,
    pub gpu: Option<f64>,
    pub vram: Option<f64>,
    pub up: Option<f64>,
    pub down: Option<f64>,
    pub retry: Option<f64>,
    pub pages: Option<f64>,
    pub ram: Option<f64>,
    pub available_mb: Option<f64>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Mean {
    total: f64,
    count: u32,
}
impl Mean {
    fn add(&mut self, v: Option<f64>) {
        if let Some(x) = v.filter(|x| x.is_finite() && *x >= 0.) {
            self.total += x;
            self.count += 1;
        }
    }
    fn value(self) -> Option<f64> {
        (self.count > 0).then(|| self.total / self.count as f64)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Summary {
    pub peak_up: Option<f64>,
    pub peak_down: Option<f64>,
    pub busy_retries: u32,
    pub paging_pressure: u32,
    cpu: Mean,
    core: Mean,
    gpu: Mean,
    vram: Mean,
    up: Mean,
    down: Mean,
    retry: Mean,
    pages: Mean,
    ram: Mean,
    available_mb: Mean,
}
impl Summary {
    pub fn add(&mut self, s: Sample) {
        for (peak, rate) in [(&mut self.peak_up, s.up), (&mut self.peak_down, s.down)] {
            if let Some(v) = rate.filter(|v| v.is_finite() && *v >= 0.) {
                *peak = Some(peak.unwrap_or_default().max(v));
            }
        }
        if s.up.is_some_and(|x| x >= 1.) && s.retry.is_some_and(|x| x >= 1.) {
            self.busy_retries += 1
        }
        if s.ram.is_some_and(|x| x >= 90.) && s.pages.is_some_and(|x| x >= 50.) {
            self.paging_pressure += 1
        }
        self.cpu.add(s.cpu);
        self.core.add(s.core);
        self.gpu.add(s.gpu);
        self.vram.add(s.vram);
        self.up.add(s.up);
        self.down.add(s.down);
        self.retry.add(s.retry);
        self.pages.add(s.pages);
        self.ram.add(s.ram);
        self.available_mb.add(s.available_mb);
    }
    pub fn average(self) -> Sample {
        Sample {
            zone: None,
            mhz: None,
            battery: None,
            cpu: self.cpu.value(),
            core: self.core.value(),
            gpu: self.gpu.value(),
            vram: self.vram.value(),
            up: self.up.value(),
            down: self.down.value(),
            retry: self.retry.value(),
            pages: self.pages.value(),
            ram: self.ram.value(),
            available_mb: self.available_mb.value(),
        }
    }
    pub fn advice(self, fps: f64, low: f64, target: f64) -> (&'static str, &'static str) {
        let a = self.average();
        if self.ram.count >= 5 && a.ram.unwrap_or_default() >= 90. {
            return (
                "Check memory pressure",
                "Close unused apps and repeat the same route. Compare stalls before considering more RAM.",
            );
        }
        if fps > 0. && low > 0. && low < fps * 0.6 {
            return ("Check frame pacing first","Repeat after shaders warm up. Try lower textures or turn off recording one at a time. A higher average may not fix dips.");
        }
        if fps >= target {
            return (
                "Average meets your goal",
                "Keep your hardware for this target. Confirm the busiest scene before spending.",
            );
        }
        if self.gpu.count < 5 {
            return (
                "Need more GPU evidence",
                "Check frame caps and repeat at 70% render scale. Missing counters do not imply an idle card.",
            );
        }
        if a.gpu.unwrap_or_default() >= 95. {
            return (
                "Rendering may be limiting FPS",
                "Lower render scale alone. If FPS rises repeatedly, compare upscaling and game benchmarks before buying a GPU.",
            );
        }
        if self.core.count >= 5 && a.core.unwrap_or_default() >= 90. && a.gpu.unwrap_or_default() < 85. {
            return (
                "Check CPU or background load",
                "Check the busiest CPU threads and reduce crowd density. Test without recording. Defer a GPU purchase.",
            );
        }
        (
            "No clear hardware limit",
            "Check V-Sync and FPS caps. Compare a lower resolution and a clean desktop before considering an upgrade.",
        )
    }
}
pub struct Monitor {
    #[cfg(windows)]
    query: Option<win::Query>,
}
impl Monitor {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            query: win::Query::new(),
        }
    }
    pub fn read(&self, pf: &dyn Platform, _pid: u32) -> Sample {
        #[cfg(windows)]
        let mut s = self.query.as_ref().map(|q| q.sample(_pid)).unwrap_or_default();
        #[cfg(not(windows))]
        let mut s = Sample::default();
        let memory = pf
            .memory_info()
            .ok()
            .filter(|m| m.total_mb > 0);
        s.available_mb=memory.as_ref().map(|m|m.avail_mb as f64);
        s.ram=memory.map(|m| 100. * m.total_mb.saturating_sub(m.avail_mb) as f64 / m.total_mb as f64);
        s
    }
}
#[cfg(windows)]
mod win {
    use super::Sample;
    use windows::{
        core::{HSTRING, PCWSTR},
        Win32::System::Performance::*,
    };
    pub struct Query {
        handle: PDH_HQUERY,
        counters: [PDH_HCOUNTER; 9],
    }
    impl Drop for Query {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.handle);
            }
        }
    }
    impl Query {
        pub fn new() -> Option<Self> {
            unsafe {
                let mut handle = PDH_HQUERY::default();
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) != 0 {
                    return None;
                }
                let counters = [
                    r"\Processor(*)\% Processor Time",
                    r"\GPU Engine(*)\Utilization Percentage",
                    r"\GPU Process Memory(*)\Dedicated Usage",
                    r"\Network Interface(*)\Bytes Sent/sec",
                    r"\Network Interface(*)\Bytes Received/sec",
                    r"\TCPv4\Segments Retransmitted/sec",
                    r"\Memory\Pages Input/sec",
                    r"\Processor Information(_Total)\Processor Frequency",
                    r"\Thermal Zone Information(*)\Temperature",
                ]
                .map(|path| {
                    let mut c = PDH_HCOUNTER::default();
                    if PdhAddEnglishCounterW(handle, &HSTRING::from(path), 0, &mut c) != 0 {
                        return PDH_HCOUNTER::default();
                    }
                    c
                });
                PdhCollectQueryData(handle);
                Some(Self { handle, counters })
            }
        }
        fn visit(c: PDH_HCOUNTER, mut f: impl FnMut(String, f64)) {
            if c.is_invalid() {
                return;
            }
            // PDH returns an array followed by UTF-16 instance names in one aligned allocation.
            unsafe {
                let (mut bytes, mut n) = (0, 0);
                PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut bytes, &mut n, None);
                if bytes == 0 || bytes > 16 * 1024 * 1024 {
                    return;
                }
                let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
                let ptr = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut bytes, &mut n, Some(ptr)) != 0
                    || n as usize > buf.len() * 8 / std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()
                {
                    return;
                }
                for row in std::slice::from_raw_parts(ptr, n as usize) {
                    if row.FmtValue.CStatus > 1 || row.szName.is_null() {
                        continue;
                    }
                    let x = row.FmtValue.Anonymous.doubleValue;
                    if x.is_finite() && x >= 0. {
                        if let Ok(name) = row.szName.to_string() {
                            f(name, x)
                        }
                    }
                }
            }
        }
        pub fn sample(&self, pid: u32) -> Sample {
            let mut s = Sample::default();
            if unsafe { PdhCollectQueryData(self.handle) } != 0 {
                return s;
            }
            Self::visit(self.counters[0], |name, v| {
                if name == "_Total" {
                    s.cpu = Some(v.min(100.))
                } else if name.parse::<u32>().is_ok() {
                    s.core = Some(s.core.unwrap_or_default().max(v).min(100.))
                }
            });
            let prefix = format!("pid_{pid}_");
            Self::visit(self.counters[1], |name, v| {
                if name.starts_with(&prefix) && name.contains("engtype_3D") {
                    s.gpu = Some(s.gpu.unwrap_or_default().max(v).min(100.));
                }
            });
            Self::visit(self.counters[2], |name, v| {
                if name.starts_with(&prefix) {
                    s.vram = Some(s.vram.unwrap_or_default() + v / 1048576.);
                }
            });
            // Use busiest adapter per direction to avoid summing VPN and physical traffic.
            for (i, dst) in [
                (3, &mut s.up),
                (4, &mut s.down),
                (5, &mut s.retry),
                (6, &mut s.pages),
                (7, &mut s.mhz),
            ] {
                if i >= 5 {
                    let mut value = PDH_FMT_COUNTERVALUE::default();
                    unsafe {
                        if !self.counters[i].is_invalid()
                            && PdhGetFormattedCounterValue(self.counters[i], PDH_FMT_DOUBLE, None, &mut value) == 0
                            && value.CStatus <= 1
                        {
                            *dst = Some(value.Anonymous.doubleValue);
                        }
                    }
                    continue;
                }
                Self::visit(self.counters[i], |_, v| {
                    let rate = if i < 5 { v * 8. / 1_000_000. } else { v };
                    *dst = Some(dst.unwrap_or_default().max(rate));
                });
            }
            Self::visit(self.counters[8], |_, kelvin| {
                let c = kelvin - 273.15;
                if (5.0..=120.).contains(&c) {
                    s.zone = Some(s.zone.unwrap_or(c).max(c));
                }
            });
            unsafe {
                use windows::Win32::System::Power::*;
                let mut p = SYSTEM_POWER_STATUS::default();
                if GetSystemPowerStatus(&mut p).is_ok() && p.ACLineStatus < 2 {
                    s.battery = Some(p.ACLineStatus == 0);
                }
            }
            s
        }
    }
}

pub fn context(exe: &str, gpu: &str) -> String {
    #[cfg(windows)]
    let screen = unsafe {
        use windows::Win32::{System::Power::*, UI::WindowsAndMessaging::*};
        let mut p = SYSTEM_POWER_STATUS::default();
        let ac = if GetSystemPowerStatus(&mut p).is_ok() {
            p.ACLineStatus
        } else {
            255
        };
        format!("{}x{}-{}", GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), ac)
    };
    #[cfg(not(windows))]
    let screen = "test";
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(format!("{}|{gpu}|{screen}", exe.to_lowercase())))
}

#[test]
fn advice_requires_multiple_valid_samples() {
    let mut s = Summary::default();
    let hot = Sample {
        gpu: Some(98.),
        ..Default::default()
    };
    s.add(hot);
    assert_eq!(s.advice(60., 50., 120.).0, "Need more GPU evidence");
    for _ in 0..4 {
        s.add(hot);
    }
    assert_eq!(s.advice(60., 50., 120.).0, "Rendering may be limiting FPS");
    assert_eq!(s.advice(60., 20., 120.).0, "Check frame pacing first");
    assert!(s.average().vram.is_none());
}

#[test]
fn bursts_require_concurrent_evidence() {
    let mut s: Summary = serde_json::from_str("{}").unwrap();
    s.add(Sample {
        up: Some(5.),
        ram: Some(98.),
        ..Default::default()
    });
    s.add(Sample {
        retry: Some(4.),
        pages: Some(80.),
        ..Default::default()
    });
    assert_eq!((s.busy_retries, s.paging_pressure), (0, 0));
    s.add(Sample {
        retry: Some(3.),
        up: Some(2.),
        pages: Some(52.),
        ram: Some(91.),
        ..Default::default()
    });
    assert_eq!((s.busy_retries, s.paging_pressure), (1, 1));
    assert_eq!(s.peak_up, Some(5.));
    assert_eq!(s.peak_down, None);
}

#[cfg(all(windows, test))]
#[test]
fn sample_windows_network_and_memory() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        return;
    }
    let q = win::Query::new().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let s = q.sample(std::process::id());
    assert!(
        s.up.is_some() && s.down.is_some() && s.retry.is_some() && s.pages.is_some(),
        "{s:?}"
    );
}
