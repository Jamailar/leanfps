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
    let exe = powershell()?;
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

pub fn launcher(index: usize, resume: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::{
            os::windows::process::CommandExt,
            process::{Command, Stdio},
        };
        let name = match index {
            1 => "steam",
            2 => "EpicGamesLauncher",
            3 => "Battle.net",
            _ => return Err("Unknown launcher".into()),
        };
        let script = format!("$launcher='{name}'\n$resume=${resume}\n{}", include_str!("launcher.ps1"));
        let mut child = Command::new(powershell().map_err(|e| e.to_string())?)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        for _ in 0..100 {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return if status.success() {
                    Ok(())
                } else {
                    Err("No unique accessible download button found. Use the launcher’s own download controls.".into())
                };
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let _ = child.kill();
        let _ = child.wait();
        Err("Launcher did not respond. Check its download queue.".into())
    }
    #[cfg(not(windows))]
    {
        let _ = (index, resume);
        Err("Available on Windows only".into())
    }
}

#[cfg(windows)]
fn powershell() -> std::io::Result<std::path::PathBuf> {
    let mut dir = [0u16; 512];
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut dir)) } as usize;
    if n == 0 || n >= dir.len() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let exe = std::path::PathBuf::from(String::from_utf16_lossy(&dir[..n])).join(r"WindowsPowerShell\v1.0\powershell.exe");
    Ok(exe)
}

#[cfg(all(test, windows))]
#[test]
fn temporary_launcher_window() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        return;
    }
    use std::{
        io::{BufRead, BufReader, Read},
        process::{Command, Stdio},
    };
    let form = r#"
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$w=New-Object Windows.Window
$w.Title='LeanFPS download controls test'
$w.Width=360
$w.Height=190
$b=New-Object Windows.Controls.Button
$b.Content='Pause all downloads'
$b.add_Click({[Console]::WriteLine($b.Content);if ($b.Content -like 'Pause*'){$b.Content='Resume all downloads'}else{$w.Close()}})
$w.Content=$b
$w.add_ContentRendered({[Console]::WriteLine('ready')})
$timer=New-Object Windows.Threading.DispatcherTimer
$timer.Interval=[TimeSpan]::FromSeconds(20)
$timer.add_Tick({$w.Close()})
$timer.Start()
[void]$w.ShowDialog()
"#;
    let mut window = Command::new(powershell().unwrap())
        .args(["-STA", "-NoProfile", "-NonInteractive", "-Command", form])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(window.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    assert_eq!(first.trim(), "ready");
    for resume in [false, true] {
        let script = format!(
            "$resume=${resume}\n{}",
            include_str!("launcher.ps1").replace("Get-Process -Name $launcher", &format!("Get-Process -Id {}", window.id()))
        );
        let status = Command::new(powershell().unwrap())
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
            .unwrap();
        assert!(status.success(), "{status:?}");
    }
    let mut result = String::new();
    out.read_to_string(&mut result).unwrap();
    let _ = window.wait();
    assert_eq!(result.lines().collect::<Vec<_>>(), ["Pause all downloads", "Resume all downloads"]);
}
