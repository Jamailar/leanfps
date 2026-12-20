//! One short-lived Windows policy owner per game. No persistent policy or remote probe.
#[derive(Default)]
pub struct Guard {
    pub state: &'static str,
    worker: Option<std::process::Child>,
    events: Option<std::sync::mpsc::Receiver<String>>,
}
impl Guard {
    pub fn start(mbps: u32) -> Self {
        if !matches!(mbps, 1 | 2 | 5 | 10) {
            return Self::default();
        }
        #[cfg(windows)]
        if let Ok((child, rx)) = spawn(mbps) {
            return Self {
                state: "Preparing cloud upload limits…",
                worker: Some(child),
                events: Some(rx),
            };
        }
        Self {
            state: "Windows QoS unavailable. Uploads unchanged.",
            ..Default::default()
        }
    }
    pub fn poll(&mut self) {
        if let Some(rx) = &self.events {
            while let Ok(event) = rx.try_recv() {
                self.state = match event.as_str() {
                    "ready" => "Cloud upload policies active · OneDrive, Dropbox, Google Drive",
                    "cleanup-failed" => "Cloud limits may remain until Windows restarts",
                    _ => continue,
                };
            }
            if self.worker.as_mut().is_some_and(|w| matches!(w.try_wait(), Ok(Some(_)))) && !self.state.contains("remain") {
                self.state = "Windows QoS unavailable. Check Windows network policies.";
            }
        }
    }
    pub fn finish(&mut self) -> Result<(), String> {
        if let Some(mut worker) = self.worker.take() {
            drop(worker.stdin.take());
            for _ in 0..100 {
                if let Ok(Some(status)) = worker.try_wait() {
                    let active = self.state.contains("active") || self.state.contains("remain");
                    if let Some(rx) = self.events.take() {
                        for event in rx.try_iter() {
                            if event == "cleanup-failed" {
                                return Err("Cloud upload policy removal failed. Restart Windows to clear temporary limits.".into());
                            }
                        }
                    }
                    if self.state.contains("remain") || (active && !status.success()) {
                        return Err("Could not confirm cloud policy removal. Restart Windows to clear temporary limits.".into());
                    }
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            std::thread::spawn(move || {
                let _ = worker.wait();
            });
            return Err("Cloud policy cleanup is taking longer than expected. Restart Windows if limits persist.".into());
        }
        Ok(())
    }
}
#[cfg(windows)]
fn spawn(mbps: u32) -> std::io::Result<(std::process::Child, std::sync::mpsc::Receiver<String>)> {
    use std::{
        io::{BufRead, BufReader},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut dir = [0u16; 512];
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut dir)) } as usize;
    if n == 0 || n >= dir.len() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let exe = std::path::PathBuf::from(String::from_utf16_lossy(&dir[..n])).join(r"WindowsPowerShell\v1.0\powershell.exe");
    let script = format!("$limit={}\n{}", mbps * 1_000_000, include_str!("network.ps1"));
    #[cfg(test)]
    let script = script
        .replace("OneDrive.exe", "LeanFPSTest1.exe")
        .replace("Dropbox.exe", "LeanFPSTest2.exe")
        .replace("GoogleDriveFS.exe", "LeanFPSTest3.exe");
    let mut child = Command::new(exe)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if cfg!(test) { Stdio::inherit() } else { Stdio::null() })
        .spawn()?;
    let out = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    Ok((child, rx))
}
#[cfg(all(windows, test))]
#[test]
fn windows_qos_policy_lifecycle() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        return;
    }
    let mut g = Guard::start(2);
    for _ in 0..150 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        g.poll();
        if !g.state.starts_with("Preparing") {
            break;
        }
    }
    let ready = g.state.contains("policies active");
    g.finish().unwrap();
    assert!(ready, "QoS status {}", g.state);
}
#[test]
fn disabled_or_invalid_limits_start_no_worker() {
    for v in [0, 3, u32::MAX] {
        assert!(Guard::start(v).worker.is_none())
    }
}
