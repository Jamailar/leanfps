//! Local traffic accounting. ETW payloads are reduced to PID, direction and size.
use crate::{performance::Sample, platform::Platform};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, net::Ipv4Addr, sync::mpsc, time::Instant};

pub const GROUPS: [&str; 6] = ["Game", "Steam", "Epic", "Battle.net", "Cloud sync", "Browsers"];
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Traffic {
    pub up: u64,
    pub down: u64,
    pub retries: u64,
}
pub type Flows = HashMap<u32, Traffic>;
pub fn account(flows: &mut Flows, id: u16, data: &[u8]) {
    if data.len() < 8 {
        return;
    }
    let pid = u32::from_le_bytes(data[..4].try_into().unwrap());
    let n = u32::from_le_bytes(data[4..8].try_into().unwrap()) as u64;
    if pid == 0 || (flows.len() >= 4096 && !flows.contains_key(&pid)) {
        return;
    }
    let row = flows.entry(pid).or_default();
    match id {
        10 | 26 | 42 | 58 => row.up += n,
        11 | 27 | 43 | 59 => row.down += n,
        14 | 30 => row.retries += 1,
        _ => {}
    }
}
fn group(exe: &str) -> Option<usize> {
    match exe.to_ascii_lowercase().as_str() {
        "steam.exe" | "steamwebhelper.exe" | "steamservice.exe" => Some(1),
        "epicgameslauncher.exe" | "epicwebhelper.exe" => Some(2),
        "battle.net.exe" | "battle.net helper.exe" => Some(3),
        "onedrive.exe" | "dropbox.exe" | "googledrivefs.exe" => Some(4),
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" => Some(5),
        _ => None,
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Echo {
    Reply(u32),
    Timeout,
    Unavailable,
}
pub fn target(text: &str) -> Option<Ipv4Addr> {
    let addr: Ipv4Addr = text.trim().parse().ok()?;
    (!addr.is_multicast() && !addr.is_broadcast() && !addr.is_unspecified() && addr.octets()[0] != 0 && addr.octets()[0] < 224)
        .then_some(addr)
}
#[cfg(windows)]
fn echo(ip: Ipv4Addr) -> Echo {
    use windows::Win32::{Foundation::GetLastError, NetworkManagement::IpHelper::*};
    const TIMEOUT: u32 = 11010;
    unsafe {
        let Ok(h) = IcmpCreateFile() else { return Echo::Unavailable };
        let mut buf = [0u64; 32];
        let bytes = *b"LeanFPS!";
        let count = IcmpSendEcho(
            h,
            u32::from_ne_bytes(ip.octets()),
            bytes.as_ptr().cast(),
            8,
            None,
            buf.as_mut_ptr().cast(),
            256,
            850,
        );
        let err = GetLastError().0;
        let _ = IcmpCloseHandle(h);
        if count == 0 {
            return if err == TIMEOUT { Echo::Timeout } else { Echo::Unavailable };
        }
        let reply = &*buf.as_ptr().cast::<ICMP_ECHO_REPLY>();
        match reply.Status {
            0 => Echo::Reply(reply.RoundTripTime),
            TIMEOUT => Echo::Timeout,
            _ => Echo::Unavailable,
        }
    }
}
#[cfg(not(windows))]
fn echo(_: Ipv4Addr) -> Echo {
    Echo::Unavailable
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
struct Mean {
    sum: f64,
    n: u32,
}
impl Mean {
    fn add(&mut self, v: f64) {
        self.sum += v;
        self.n += 1
    }
    fn value(self) -> Option<f64> {
        (self.n > 0).then(|| self.sum / self.n as f64)
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub enabled: bool,
    pub reference: bool,
    pub attempts: u32,
    pub missed: u32,
    pub errors: u32,
    pub last: Option<u32>,
    before: Mean,
    after: Mean,
    pub capped: bool,
    recent_bad: u8,
    game_samples: u32,
    retry_samples: u32,
    rtt: Mean,
    delta: Mean,
    idle: Mean,
    loaded: Mean,
    pub peak: u32,
    pub traffic: [Traffic; 6],
    pub peak_down: [f64; 6],
    pub rates: [[f64; 2]; 6],
    pub pressure_caps: bool,
    pub hot: Option<f64>,
    pub mhz: Option<f64>,
    pub sustained: bool,
    pub balanced: bool,
    pub laptop: bool,
    pub battery: bool,
}
impl Report {
    pub fn change(&self) -> Option<(f64, f64)> {
        if self.before.n < 5 || self.after.n < 5 {
            return None;
        }
        Some((self.before.value()?, self.after.value()?))
    }
    pub fn avg(&self) -> Option<f64> {
        self.rtt.value()
    }
    pub fn jitter(&self) -> Option<f64> {
        self.delta.value()
    }
    pub fn loss(&self) -> Option<f64> {
        (self.attempts >= 5 && self.rtt.n > 0).then(|| 100. * self.missed as f64 / self.attempts as f64)
    }
    pub fn queue(&self) -> Option<f64> {
        if self.idle.n < 5 || self.loaded.n < 5 {
            return None;
        }
        Some(self.loaded.value()? - self.idle.value()?)
    }
    pub fn poor(&self) -> bool {
        self.queue().is_some_and(|x| x >= 25.)
            || (self.delta.n >= 5 && self.jitter().unwrap_or_default() >= 15.)
            || (self.missed >= 2 && self.loss().is_some_and(|x| x >= 2.))
    }
    pub fn diagnosis(&self, bursts: u32) -> &'static str {
        match (
            self.poor() || (self.retry_samples >= 3 && self.retry_samples as u64 * 10 >= self.game_samples as u64),
            bursts > 0,
        ) {
            (true, true) => "Both connection and frame spikes. Retest with downloads paused, then test a lighter graphics profile.",
            (true, false) => "Connection symptoms. Pause large transfers and compare on Ethernet. Check the game’s own network graph.",
            (false, true) => "Frame spikes detected. Test background load, memory and graphics settings first.",
            _ if self.rtt.n < 5 => "Insufficient network evidence. Verify latency in the game.",
            _ => "No clear pattern of repeated spikes. Compare peak times with the in-game network graph.",
        }
    }
    fn record(&mut self, result: Echo, load: Sample) {
        let poor_now = match result {
            Echo::Reply(ms) => {
                self.last.is_some_and(|v| ms.abs_diff(v) >= 15)
                    || (self.idle.n >= 5 && ms as f64 >= self.idle.value().unwrap_or_default() + 25.)
            }
            Echo::Timeout => true,
            Echo::Unavailable => false,
        };
        self.recent_bad = if poor_now { 3 } else { self.recent_bad.saturating_sub(1) };
        match result {
            Echo::Unavailable => {
                self.errors += 1;
                self.last = None;
            }
            Echo::Timeout => {
                self.missed += 1;
                self.attempts += 1;
                self.last = None;
            }
            Echo::Reply(ms) => {
                self.attempts += 1;
                self.peak = self.peak.max(ms);
                if self.capped {
                    self.after.add(ms as f64)
                } else {
                    self.before.add(ms as f64)
                }
                self.rtt.add(ms as f64);
                if let Some(prev) = self.last {
                    self.delta.add(ms.abs_diff(prev) as f64)
                }
                self.last = Some(ms);
                if let (Some(up), Some(down)) = (load.up, load.down) {
                    if up < 0.35 && down < 2. {
                        self.idle.add(ms as f64)
                    }
                    if up >= 1. || down >= 5. {
                        self.loaded.add(ms as f64)
                    }
                }
            }
        }
    }
}
#[derive(Default)]
pub struct Tracker {
    pub report: Report,
    pipe: Option<(mpsc::SyncSender<(Sample, bool)>, mpsc::Receiver<(Echo, (Sample, bool))>)>,
    at: Option<Instant>,
    ticks: u32,
    processes: HashMap<u32, usize>,
    hot: u8,
    base: Mean,
    pub adapt: bool,
    pub protect: bool,
    pressure: u8,
}
impl Tracker {
    pub fn new(ip: Option<Ipv4Addr>, adapt: bool, protect: bool, laptop: bool) -> Self {
        let mut t = Self {
            adapt,
            protect,
            ..Self::default()
        };
        t.report.laptop = laptop;
        if let Some(ip) = ip {
            let (tx, rx) = mpsc::sync_channel(1);
            let (out, input) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("latency".into())
                .spawn(move || {
                    while let Ok(s) = rx.recv() {
                        if out.send((echo(ip), s)).is_err() {
                            break;
                        }
                    }
                })
                .is_ok()
            {
                t.pipe = Some((tx, input));
                t.report.enabled = true;
                t.report.reference = ip.octets() == [1, 1, 1, 1];
            }
        }
        t.at = Some(Instant::now());
        t
    }
    pub fn update(&mut self, pf: &dyn Platform, pid: u32, s: Sample, flows: Flows) {
        let now = Instant::now();
        let dt = self
            .at
            .replace(now)
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(2.)
            .max(0.25);
        if self.ticks % 4 == 0 {
            self.processes.clear();
            for p in pf.processes().unwrap_or_default() {
                let name = crate::platform::file_name_lower(&p.exe_name);
                let idx = if name == "agent.exe"
                    && pf
                        .process_path(p.pid)
                        .is_some_and(|path| path.to_ascii_lowercase().contains(r"\battle.net\"))
                {
                    Some(3)
                } else {
                    group(&name)
                };
                if let Some(i) = idx {
                    self.processes.insert(p.pid, i);
                }
            }
        }
        self.ticks += 1;
        let r = &mut self.report;
        r.rates = Default::default();
        for (p, row) in flows {
            let i = if p == pid {
                0
            } else if let Some(i) = self.processes.get(&p) {
                *i
            } else {
                continue;
            };
            if i == 0 {
                r.game_samples += 1;
                if row.retries > 0 {
                    r.retry_samples += 1;
                }
            }
            r.traffic[i].down += row.down;
            r.traffic[i].up += row.up;
            r.traffic[i].retries += row.retries;
            r.rates[i][0] += row.down as f64 * 8. / dt / 1e6;
            r.rates[i][1] += row.up as f64 * 8. / dt / 1e6;
            r.peak_down[i] = r.peak_down[i].max(r.rates[i][0]);
        }
        if let Some((tx, rx)) = &self.pipe {
            while let Ok((event, (load, limited))) = rx.try_recv() {
                let current = std::mem::replace(&mut r.capped, limited);
                r.record(event, load);
                r.capped = current;
            }
            let _ = tx.try_send((s, r.capped));
        }
        self.pressure = if r.rates[4][1] >= 1. && r.poor() && r.recent_bad > 0 {
            self.pressure.saturating_add(1)
        } else {
            0
        };
        if let Some(c) = s.zone {
            r.hot = Some(r.hot.unwrap_or(c).max(c));
        }
        if let Some(mhz) = s.mhz {
            r.mhz = Some(mhz);
        }
        r.battery = s.battery == Some(true);
        if r.laptop {
            if let Some(f) = s.mhz.filter(|_| s.cpu.unwrap_or_default() >= 40.) {
                if self.base.n < 15 {
                    self.base.add(f)
                }
                let drop = self.base.n >= 15 && f < self.base.value().unwrap_or(0.) * 0.8;
                self.hot = if drop && s.zone.is_some_and(|z| z >= 80.) {
                    self.hot.saturating_add(1)
                } else {
                    0
                };
                if self.hot >= 10 {
                    r.sustained = true
                }
            } else {
                self.hot = 0
            }
        }
    }
    pub fn needs_cap(&self) -> bool {
        self.adapt && self.pressure >= 2 && !self.report.pressure_caps
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{mock::MockPlatform, ProcInfo};
    #[test]
    fn missing_target_does_not_mean_total_loss() {
        let mut r = Report::default();
        for _ in 0..8 {
            r.record(Echo::Timeout, Sample::default());
        }
        assert_eq!(r.loss(), None);
        assert!(!r.poor());
        assert_eq!(r.queue(), None);
        assert!(!r.diagnosis(2).contains("Both"));
        assert!(target("1.1.1.1").is_some());
        for ip in ["", "bad", "224.1.2.3", "0.0.0.0", "255.255.255.255"] {
            assert!(target(ip).is_none())
        }
    }
    #[test]
    fn show_both_sides_only_after_enough_replies() {
        let mut r = Report::default();
        for _ in 0..5 {
            r.record(Echo::Reply(80), Default::default());
        }
        r.capped = true;
        for _ in 0..4 {
            r.record(Echo::Reply(30), Default::default());
        }
        assert_eq!(r.change(), None);
        r.record(Echo::Reply(30), Default::default());
        assert_eq!(r.change(), Some((80., 30.)));
        assert_eq!(r.recent_bad, 0);
    }
    #[test]
    fn timing_does_not_bridge_timeouts() {
        let mut r = Report::default();
        for v in [
            Echo::Reply(20),
            Echo::Reply(25),
            Echo::Timeout,
            Echo::Reply(90),
            Echo::Reply(100),
            Echo::Unavailable,
        ] {
            r.record(v, Sample::default());
        }
        assert_eq!(r.loss(), Some(20.));
        assert_eq!(r.jitter(), Some(7.5));
        assert_eq!(r.errors, 1);
    }
    #[test]
    fn queue_and_adaptation_require_load() {
        let pf = MockPlatform::new();
        pf.with(|s| {
            s.procs.push((
                ProcInfo {
                    exe_name: "onedrive.exe".into(),
                    pid: 44,
                },
                crate::catalog::Priority::Normal,
            ))
        });
        let mut t = Tracker::new(None, true, false, false);
        for (up, ms) in [(0., 20), (3., 63)] {
            for _ in 0..5 {
                t.report.record(
                    Echo::Reply(ms),
                    Sample {
                        up: Some(up),
                        down: Some(0.),
                        ..Default::default()
                    },
                );
            }
        }
        assert_eq!(t.report.queue(), Some(43.));
        assert!(t.report.diagnosis(2).starts_with("Both"));
        t.update(&pf, 22, Sample::default(), Flows::new());
        assert!(!t.needs_cap());
        let f = Flows::from([(
            44,
            Traffic {
                up: 2_000_000,
                ..Default::default()
            },
        )]);
        t.update(&pf, 22, Sample::default(), f.clone());
        assert!(!t.needs_cap());
        t.update(&pf, 22, Sample::default(), f);
        assert!(t.needs_cap());
        t.adapt = false;
        assert!(!t.needs_cap());
    }
    #[test]
    fn network_event_directions() {
        let mut f = Flows::new();
        for id in [10, 11, 14, 26, 27, 30, 42, 43, 58, 59] {
            account(&mut f, id, &[6, 0, 0, 0, 200, 0, 0, 0]);
        }
        account(&mut f, 10, &[]);
        assert_eq!(
            f[&6],
            Traffic {
                up: 800,
                down: 800,
                retries: 2
            }
        );
        assert_eq!(group("Steam.exe"), Some(1));
        assert_eq!(group("Agent.exe"), None);
        assert_eq!(group("EpicGamesLauncher.exe"), Some(2));
        assert_eq!(group("Battle.net.exe"), Some(3));
    }
    #[test]
    fn needs_sustained_heat_and_lower_clock() {
        let pf = MockPlatform::new();
        let mut t = Tracker::new(None, false, true, true);
        for i in 0..25 {
            assert!(!t.report.sustained);
            t.update(
                &pf,
                22,
                Sample {
                    cpu: Some(85.),
                    mhz: Some(if i < 15 { 3500. } else { 2300. }),
                    zone: Some(83.),
                    ..Default::default()
                },
                Flows::new(),
            );
        }
        assert!(t.report.sustained);
    }
    #[cfg(windows)]
    #[test]
    fn windows_loopback_echo() {
        assert!(matches!(echo(Ipv4Addr::LOCALHOST), Echo::Reply(_)));
    }
    #[cfg(windows)]
    #[test]
    fn windows_traffic_accounting() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return;
        }
        use std::{net::UdpSocket, thread::sleep, time::Duration};
        let pid = std::process::id();
        let capture = crate::frames::PresentCapture::start(pid).unwrap();
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        for _ in 0..10 {
            sleep(Duration::from_millis(180));
            sock.send_to(&[1; 128], sock.local_addr().unwrap()).unwrap();
            sock.recv_from(&mut [0; 256]).unwrap();
        }
        sleep(Duration::from_secs(2));
        let flows = capture.take_flows();
        assert!(flows.get(&pid).is_some_and(|v| v.up >= 128), "{pid} {flows:?}");
    }
}
