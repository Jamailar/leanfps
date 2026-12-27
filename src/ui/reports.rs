use super::*;
use crate::{frames::Record, performance::Sample};
use std::sync::mpsc::Receiver;

#[derive(Default)]
pub(super) struct Reports {
    pub ip: Option<String>,
    pub launcher: Option<Receiver<Result<(), String>>>,
    pub launcher_status: String,
    pub preview: Option<(usize, bool, String)>,
    pub tab: usize,
    pub last: u64,
    pub target: u32,
    pub selected: Option<u64>,
    pub filter: String,
    pub test: Test,
    pub issue: Option<String>,
    pub(super) update: Option<Receiver<Result<String, String>>>,
    pub(super) latest: Option<Result<String, String>>,
}

#[derive(Default)]
pub(super) enum Test {
    #[default]
    Idle,
    Restoring,
    Baseline,
    Repeat(Record),
}

pub(super) fn metrics(ui: &mut Ui, s: Sample) {
    let pct = |v: Option<f64>| v.map(|n| format!("{n:.0}%")).unwrap_or_else(|| "—".into());
    let memory = s.vram.map(|v| format!("{:.1} GB", v / 1024.)).unwrap_or_else(|| "—".into());
    ui.label(format!(
        "CPU {}   ·   Busiest core {}   ·   RAM {}",
        pct(s.cpu),
        pct(s.core),
        pct(s.ram)
    ));
    ui.label(format!("Game 3D {}   ·   Dedicated VRAM {memory}", pct(s.gpu)));
    let rate = |n: Option<f64>| n.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
    ui.label(format!(
        "PC network · ↓ {}   ↑ {} Mbps · TCPv4 retries/s {}",
        rate(s.down),
        rate(s.up),
        rate(s.retry)
    ));
    ui.small("Busiest adapters. Retries are system-wide, not game ping or UDP loss.");
}

fn chart(ui: &mut Ui, records: &[Record], exe: &str) {
    let mut recent: Vec<_> = records.iter().rev().filter(|r| r.exe == exe).take(12).collect();
    if recent.len() < 2 {
        return;
    }
    recent.reverse();
    let p = pal(ui);
    ui.small(format!("Last {} runs  ·  Average / 1% low  ·  newest right", recent.len()));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 80.), Sense::hover());
    ui.painter().rect_filled(rect, 8, p.well);
    let area = rect.shrink(10.);
    let top = recent.iter().map(|r| r.avg_fps.max(r.low1_fps)).fold(1., f64::max);
    for (low, color) in [(false, p.accent_text), (true, p.pro)] {
        let mut last = None;
        for (i, r) in recent.iter().enumerate() {
            let fps = if low { r.low1_fps } else { r.avg_fps };
            let point = pos2(
                area.left() + area.width() * i as f32 / (recent.len() - 1) as f32,
                area.bottom() - area.height() * (fps / top) as f32,
            );
            if let Some(a) = last {
                ui.painter().line_segment([a, point], Stroke::new(1.7, color));
            }
            ui.painter().circle_filled(point, 2.7, color);
            last = Some(point);
        }
    }
}

pub(super) fn compare_runs(ui: &mut Ui, b: &Record, r: &Record) {
    let rows = crate::impact::rows(b,r);
    let p=pal(ui);
    ui.heading(crate::impact::headline(&rows));
    ui.small(format!("Top: OFF {:.1} min ({}) · Bottom: ON {:.1} min", b.minutes,elapsed(b.started),r.minutes));
    for (index,row) in rows.into_iter().enumerate() {
        let color=match row.direction {1=>p.accent_text,-1=>p.warn,_=>p.muted};
        ui.horizontal_wrapped(|ui|{
            ui.strong(row.name);
            ui.label(row.values);
            ui.colored_label(color,egui::RichText::new(row.change).strong());
        });
        if index < 3 {
            let max=row.pair[0].max(row.pair[1]);
            if max > 0. {
                let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width(),12.),Sense::hover());
                for (i,value) in row.pair.iter().enumerate(){
                    let bar=egui::Rect::from_min_size(rect.min+Vec2::new(0.,6.*i as f32),Vec2::new(rect.width()*(*value/max) as f32,4.));
                    if *value>0. {ui.painter().rect_filled(bar,2,if i==0 {p.faint} else {color});}
                }
            }
        }
    }
    ui.small("Higher FPS and fewer stutters are better. P99 is the slow-frame threshold. pp = percentage points.");
    ui.small(crate::impact::NOTE);
    if ui.button("Copy comparison").clicked(){ui.ctx().copy_text(crate::impact::text(b,r));}
}

fn elapsed(t: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mins = now.saturating_sub(t) / 60;
    match mins {
        0 => "Just now".into(),
        1..=59 => format!("{mins}m ago"),
        60..=1439 => format!("{}h ago", mins / 60),
        _ => format!("{}d ago", mins / 1440),
    }
}

impl App {
    pub(super) fn navigation(&mut self, ui: &mut Ui) {
        let tabs = ["Home", "Performance", "Games", "Settings"].map(|title| (title.to_string(), title.to_string(), title.to_string()));
        if let Some(tab) = segmented(ui, &tabs, &tabs[self.reports.tab].0) {
            self.reports.tab = tabs.iter().position(|t| t.0 == tab).unwrap_or(0);
        }
        ui.add_space(10.);
    }

    pub(super) fn report_ready(&mut self) {
        let report = {
            let sh = self.shared.lock().unwrap();
            if sh.report_id == self.reports.last {
                return;
            }
            self.reports.last = sh.report_id;
            sh.last_game.clone()
        };
        let Some(game) = report else {
            let snap=self.shared.lock().unwrap().recap.clone();
            if let Some(x)=snap{
                if !matches!(x.reason.as_str(),"session-reset"|"session-quit") && self.config.lock().unwrap().report_notifications{
                    self.tray.report(&format!("{} · Session snapshot. {}",x.name,x.help()));
                }
            }
            return
        };
        let r=game.record;


        self.shop.report=Some(Instant::now());
        self.reports.selected = None;
        self.reports.filter.clear();
        let mut message = format!(
            "{} · {:.0} FPS · {:.0} in 1% lows. Open Performance.",
            r.name, r.avg_fps, r.low1_fps
        );
        match &self.reports.test {
            Test::Baseline if r.baseline && r.minutes >= 1. && !r.context.is_empty() => {
                self.reports.test = Test::Repeat(r.clone());
                self.set_paused(false);
                message = format!("{} baseline saved. Replay the same scene with optimization on.", r.name);
            }
            Test::Repeat(b) if r.reference(std::slice::from_ref(b)).is_some() => {
                self.reports.test = Test::Idle;
                message = format!("{} comparison ready. Open Performance.", r.name);
            }
            _ => {}
        }
        if let Some(b)=game.before {
            let rows=crate::impact::rows(&b,&r);
            message=format!("{} · 1% low {} · Stutters/min {}. Open Performance.",r.name,rows[0].change,rows[1].change);

        }
        if self.config.lock().unwrap().report_notifications {
            self.tray.report(&message);
        }
    }

    pub(super) fn test_panel(&mut self, ui: &mut Ui, playing: bool) {
        if matches!(self.reports.test, Test::Idle) {
            if !self.config.lock().unwrap().enabled() || playing {
                return;
            }
            ui.small("Guided test · Pause for one run, then automatically re-enable your preset. Use the same scene twice.");
            if crate::profiles::GAMES.iter().any(|g| g.saved(&self.store)) {
                ui.small("Starting restores game settings. Reapply the desired profile in Games after the baseline.");
            }
            if primary_button(ui, "Start performance test").clicked() {
                self.track("comparison-start");
                self.reports.test = Test::Restoring;
                self.set_paused(true);
            }
            return;
        }
        card(ui, |ui| {
            match &self.reports.test {
                Test::Restoring => {
                    ui.label("Preparing baseline…");
                }
                Test::Baseline => {
                    ui.strong("1 / 2   Play with optimization off");
                }
                Test::Repeat(b) => {
                    ui.strong(format!("2 / 2   Replay {} with optimization on", b.name));
                }
                _ => {}
            }
            ui.label("Play for 60+ seconds and at least 600 frames. Exit the game. Use the same PC, power source, desktop resolution and game settings within 24 hours.");
            ui.small("Do not change settings mid-run. A reboot-dependent change needs a separate test.");
            if ghost_button(ui, "Cancel test").clicked() {
                let resume = matches!(self.reports.test, Test::Baseline | Test::Restoring);
                self.reports.test = Test::Idle;
                if resume {
                    self.set_paused(false);
                }
            }
        });
    }

    pub(super) fn performance_page(&mut self, ui: &mut Ui, playing: bool) {
        let current = self.shared.lock().unwrap().session.as_ref().map(|v| (v.link, v.bursts));
        if let Some((link, bursts)) = current {
            card(ui, |ui| {
                link_panel(ui, &link, bursts, true);
            });
            if link.rates[1..4].iter().any(|r| r[0] >= 1.) {
                self.launchers(ui);
            }
        }
        let (hw, live, history) = {
            let sh = self.shared.lock().unwrap();
            (sh.hardware.clone(), sh.session.as_ref().map(|v| v.sample), sh.history.clone())
        };
        if let Some(hw) = hw.as_ref() {
            card(ui, |ui| {
                ui.strong(if hw.gpu_name.is_empty() {
                    "Graphics adapter unavailable"
                } else {
                    &hw.gpu_name
                });
                ui.label(format!(
                    "{:.1} GB dedicated · {:.1} GB RAM",
                    hw.gpu_vram_mb as f64 / 1024.,
                    hw.total_ram_mb as f64 / 1024.
                ));
                if let Some(x) = live {
                    metrics(ui, x);
                }
                ui.small("Largest dedicated adapter shown. Live 3D and VRAM are for the game process. — means unavailable.");
            });
        }
        ui.add_space(10.);
        self.test_panel(ui, playing);
        self.compatibility.show(ui, hw.as_ref(), &self.store);
        let snap=self.shared.lock().unwrap().recap.clone();
        if let Some(x)=&snap{recap(ui,x);}
        if history.is_empty() {
            if snap.is_some(){return}
            ui.label("Play a detected game and exit to see a report. Short captures stay separate from benchmarks.");
            return;
        }
        let matches =
            |r: &&Record| self.reports.filter.is_empty() || r.name.to_lowercase().contains(&self.reports.filter.to_lowercase());
        let recent = history.iter().rev().filter(matches);
        let Some(r) = recent
            .clone()
            .find(|r| Some(r.started) == self.reports.selected)
            .or_else(|| recent.clone().next())
        else {
            if ghost_button(ui, "Show all games").clicked() {
                self.reports.filter.clear();
            }
            return;
        };
        let free={let c=self.config.lock().unwrap();c.tier()==Tier::Free&&!c.no_prompts};
        if free&&!playing{
            let hint=if r.link.poor()&&r.link.traffic[4].up>0{Some(("Try adaptive cloud upload limits","from-network"))}
                else if r.bursts>0{Some(("Review Pro background controls","from-stutters"))}
                else if r.link.sustained{Some(("Review laptop protection","from-heat"))}else{None};
            if let Some((label,source))=hint{if ui.button(label).clicked(){self.plans(source);}}
        }
        let target = &mut self.reports.target;
        card(ui, |ui| {
            ui.heading(&r.name);
            ui.small(format!(
                "{} · {:.1} min · {} · {} session changes",
                elapsed(r.started),
                r.minutes,
                if r.baseline {
                    "Off"
                } else if r.preset.is_empty() {
                    "Legacy"
                } else {
                    &r.preset
                },
                r.optimizations
            ));
            stats(
                ui,
                &[
                    (format!("{:.0}", r.avg_fps), "FPS average"),
                    (format!("{:.0}", r.low1_fps), "1% low"),
                    (format!("{:.0}", r.low01_fps), "0.1% low"),
                ],
            );
            ui.label(format!("{} stutters · {:.1} per minute", r.stutters, r.stutters_per_min()));
            chart(ui, &history, &r.exe);
            ui.add_space(6.);
            ui.strong("Average load");
            link_panel(ui, &r.link, r.bursts, false);
            let avg = r.summary.average();
            metrics(ui, avg);
            if let (Some(up), Some(down)) = (r.summary.peak_up, r.summary.peak_down) {
                ui.small(format!("Peak samples · ↓ {down:.1}   ↑ {up:.1} Mbps"));
            }
            if r.summary.busy_retries > 0 {
                ui.label(format!(
                    "{} samples with upload ≥1 Mbps and TCP retries ≥1/s. Compare under the same network load.",
                    r.summary.busy_retries
                ));
            }
            if avg.retry.is_some_and(|n| n >= 1.) {
                ui.label(
                    "Repeated TCP retries. Compare with downloads paused and a wired connection. Check in-game latency separately.",
                );
            }
            if avg.up.is_some_and(|n| n > 1.) && r.upload_limit == 0 {
                ui.small("If lag coincides with cloud uploads, try a lower cloud cap in Settings and compare in-game ping.");
            }
            if r.upload_limit > 0 {
                ui.label(format!("Cloud upload policy · {} Mbps per app", r.upload_limit));
            }
            if r.summary.paging_pressure >= 3 {
                ui.label(
                    "High memory use and disk page reads. Close unused tabs and repeat the same area before lowering texture quality.",
                );
            }
            if r.game_profile {
                ui.label("Game settings profile detected");
            }
            ui.small(format!(
                "Stutter bursts {} · Background priority reductions {} · Standby releases {}",
                r.bursts, r.quieted, r.purges
            ));
            ui.add_space(8.);
            ui.add(egui::Slider::new(target, 30..=360).text("Target FPS"));
            let (title, body) = r.summary.advice(r.avg_fps, r.low1_fps, *target as f64);
            ui.strong(title);
            ui.label(body);
            if r.avg_fps > 0. && r.avg_fps < *target as f64 {
                ui.small(format!(
                    "Target needs {:.0}% more FPS. Estimates are screening hints.",
                    100. * (*target as f64 / r.avg_fps - 1.)
                ));
            }
            if let Some(b) = r.reference(&history) {
                compare_runs(ui, b, r);
            } else if !r.baseline {
                ui.small("No matching baseline. Run a guided test to compare.");
            }
            if ghost_button(ui, "Copy performance report").clicked() {
                ui.ctx().copy_text(format!(
                    "LeanFPS · {} · {:.1} min\nAverage {:.1} FPS · 1% low {:.1} · 0.1% low {:.1}\n{:.1} stutters/min\n{} — {}",
                    r.name,
                    r.minutes,
                    r.avg_fps,
                    r.low1_fps,
                    r.low01_fps,
                    r.stutters_per_min(),
                    title,
                    body
                ));
            }
        });
        if !playing && free && r.reference(&history).is_some() && ui.link("Compare Pro features and plans").clicked(){
            self.plans("from-summary");
        }
        ui.add_space(10.);
        ui.heading("Game history");
        ui.add(egui::TextEdit::singleline(&mut self.reports.filter).hint_text("Filter games"));
        for r in history
            .iter()
            .rev()
            .filter(|r| r.name.to_lowercase().contains(&self.reports.filter.to_lowercase()))
        {
            let text = format!("{}  ·  {:.0} FPS  ·  {}", r.name, r.avg_fps, elapsed(r.started));
            if ui.selectable_label(self.reports.selected == Some(r.started), text).clicked() {
                self.reports.selected = Some(r.started);
                ui.scroll_to_rect(egui::Rect::from_min_size(ui.min_rect().min, Vec2::splat(1.)), Some(Align::TOP));
            }
        }
    }

    pub(super) fn games_page(&mut self, ui: &mut Ui, cat: &Catalog, cfg: &Config) {
        self.profile_panel(ui, cfg);
        ui.heading("Game library");
        self.candidate(ui);
        self.readiness_section(ui, cat, cfg);
        let games = self.shared.lock().unwrap().installed.clone();
        if games.is_empty() {
            ui.label("No launcher titles found. Run a game to use automatic detection.");
        }
        for g in games {
            let known = self
                .db
                .by_name(&g.name)
                .or_else(|| g.steam_appid.and_then(|id| self.db.by_steam(id)));
            ui.strong(&g.name);
            ui.small(known.and_then(|k| k.genre.map(|g| g.label())).unwrap_or("Classified on launch"));
            ui.add_space(5.);
        }
    }

    pub(super) fn updates(&mut self, ui: &mut Ui) {
        ui.strong(concat!("LeanFPS ", env!("CARGO_PKG_VERSION")));
        if let Some(rx) = &self.reports.update {
            match rx.try_recv() {
                Ok(r) => {
                    self.reports.latest = Some(r);
                    self.reports.update = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.reports.latest = Some(Err("Check unavailable".into()));
                    self.reports.update = None;
                }
                _ => {
                    ui.label("Checking…");
                    ui.ctx().request_repaint_after(Duration::from_millis(200));
                }
            }
        } else if ghost_button(ui, "Check for updates").clicked() {
            let (tx, rx) = std::sync::mpsc::channel();
            self.reports.update = Some(rx);
            self.reports.latest = None;
            std::thread::spawn(move || {
                let _ = tx.send(check_version());
            });
            ui.ctx().request_repaint();
        }
        if let Some(r) = &self.reports.latest {
            match r {
                Ok(v) if version(v) > version(env!("CARGO_PKG_VERSION")) => {
                    if primary_button(ui, &format!("Download {v} ↗")).clicked() {
                        open_url("https://leanfps.com/download/");
                    }
                }
                Ok(_) => {
                    ui.label("Up to date.");
                }
                Err(e) => {
                    ui.label(e);
                }
            }
        }
        ui.small("Manual check. Connects to leanfps.com. No automatic installation.");
    }
}

fn version(v: &str) -> Option<[u32; 3]> {
    v.split('.').map(str::parse).collect::<Result<Vec<_>, _>>().ok()?.try_into().ok()
}

#[cfg(windows)]
fn check_version() -> Result<String, String> {
    let (status, body) = crate::platform::win::get_version().map_err(|_| "Could not reach leanfps.com")?;
    let v = body.trim();
    if status != 200 || v.len() > 32 || version(v).is_none() {
        return Err("Version unavailable. Try again later.".into());
    }
    Ok(v.into())
}
#[cfg(not(windows))]
fn check_version() -> Result<String, String> {
    Err("Check updates on Windows.".into())
}

#[test]
fn semantic_version_order() {
    assert!(version("0.10.1") > version("0.2.9"));
    assert!(version("latest").is_none());
}

impl App {
    fn profile_panel(&mut self, ui: &mut Ui, cfg: &Config) {
        ui.heading("Game settings · Pro");
        if cfg.tier()==Tier::Free&&ui.link("Unlock profile application").clicked(){self.plans("from-game");}
        ui.small("Close the game first. Compare a lighter preset without raising any existing setting. Restore before changing presets. Turning optimization off also restores these settings.");
        let allowed = cfg.enabled() && cfg.tier() != Tier::Free;
        if !allowed {
            ui.label("Preview for free. Applying requires optimization on and a trial or Pro.");
        }
        for (i, g) in crate::profiles::GAMES.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.strong(g.title);
                if g.saved(&self.store) {
                    if ghost_button(ui, "Restore original settings").clicked() {
                        match g.change(&*self.engine.pf, &self.store, false, true, "") {
                            Ok(()) => self.notify("Restored matching values. Kept any later edits.", true),
                            Err(e) => self.notify(e, false),
                        }
                    }
                    return;
                }
                ui.horizontal(|ui| {
                    for (name, fast) in [("Preview balanced", false), ("Preview FPS", true)] {
                        if ghost_button(ui, name).clicked() {
                            self.reports.preview = None;
                            match g.preview(fast) {
                                Ok(changes) => self.reports.preview = Some((i, fast, changes)),
                                Err(e) => self.notify(e, false),
                            }
                        }
                    }
                });
                if let Some((index, fast, text)) = self.reports.preview.clone() {
                    if index == i {
                        ui.label(&text);
                        if allowed && primary_button(ui, "Back up and apply").clicked() {
                            self.reports.preview = None;
                            match g.change(&*self.engine.pf, &self.store, fast, false, &text) {
                                Ok(()) => self.notify("Profile saved. Launch the game to test it.", true),
                                Err(e) => self.notify(e, false),
                            }
                        }
                    }
                }
            });
        }
        ui.separator();
    }
    pub(super) fn network_panel(&mut self, ui: &mut Ui, cfg: &Config, playing: bool) {
        let allowed = cfg.enabled() && cfg.tier() != Tier::Free;
        ui.heading("Connection test");
        ui.small("Optional. Sends one ICMP echo about every 2 seconds during play, including baseline runs. Enter a server IPv4 or use Cloudflare 1.1.1.1. The destination sees your public IP. Saved locally.");
        ui.add_enabled_ui(!playing, |ui| {
            let ip = self.reports.ip.get_or_insert_with(|| cfg.probe_ip.clone());
            ui.add(egui::TextEdit::singleline(ip).hint_text("Server IPv4").char_limit(15));
            let mut value = None;
            ui.horizontal_wrapped(|ui| {
                if ui.button("Use 1.1.1.1").clicked() {
                    value = Some("1.1.1.1".to_string());
                }
                if ui
                    .add_enabled(crate::link::target(ip).is_some(), egui::Button::new("Enable IPv4"))
                    .clicked()
                {
                    value = Some(ip.trim().to_owned());
                }
                if ui.button("Off").clicked() {
                    value = Some(String::new());
                }
            });
            if let Some(v) = value {
                *ip = v.clone();
                let mut c = self.config.lock().unwrap();
                c.probe_ip = v;
                if c.probe_ip.is_empty() {
                    c.adaptive = false;
                }
                drop(c);
                self.save_config();
            }
        });
        ui.small(if cfg.probe_ip.is_empty() {
            "Probes off".into()
        } else {
            format!("Enabled · {}", cfg.probe_ip)
        });
        self.launchers(ui);
        ui.heading("Cloud uploads · Pro");
        if cfg.tier()==Tier::Free&&ui.link("Unlock upload controls").clicked(){self.plans("from-network");}
        ui.label("Cap each sync app during play");
        ui.small("OneDrive, Dropbox and Google Drive on this PC. Pick a rate below your available upload speed. Sync may take longer. Downloads and game traffic are not capped.");
        ui.horizontal_wrapped(|ui| {
            for n in [0, 1, 2, 5, 10] {
                let label = if n == 0 { "Off".into() } else { format!("{n} Mbps") };
                if ui
                    .add_enabled(
                        !playing && (allowed || n == 0),
                        egui::Button::new(label).selected(!cfg.adaptive && cfg.cloud_mbps == n),
                    )
                    .clicked()
                {
                    let mut c = self.config.lock().unwrap();
                    c.cloud_mbps = n;
                    c.adaptive = false;
                    let result = self.store.save("config.json", &*c);
                    if result.is_err() {
                        c.cloud_mbps = cfg.cloud_mbps;
                        c.adaptive = cfg.adaptive;
                    }
                    drop(c);
                    if let Err(e) = result {
                        self.notify(e, false);
                    }
                }
            }
        });
        if ui
            .add_enabled(
                !playing && allowed && crate::link::target(&cfg.probe_ip).is_some(),
                egui::Button::new("Adaptive · 1 Mbps").selected(cfg.adaptive),
            )
            .clicked()
        {
            let mut c = self.config.lock().unwrap();
            c.cloud_mbps = 0;
            c.adaptive = true;
            drop(c);
            self.save_config();
        }
        ui.small("Adaptive needs probes. It caps each sync app for the rest of this session only after repeated cloud uploads and poor probe results.");
        let mut cool = cfg.cool;
        if ui
            .add_enabled(
                !playing && (allowed || cool),
                egui::Checkbox::new(&mut cool, "Laptop · protect sustained play"),
            )
            .changed()
        {
            self.config.lock().unwrap().cool = cool;
            self.save_config();
        }
        ui.small("If LeanFPS applied Best performance, switch to Balanced on battery or after sustained heat and a clock drop. May reduce peak FPS. Requires Pro or trial.");
        ui.small(if playing {
            "Change limits between games. Turning optimization off ends the current policy."
        } else if !allowed {
            "Requires optimization on and a trial or Pro."
        } else {
            "Uses temporary Windows QoS policies. No DNS changes."
        });
        ui.separator();
    }
}

fn link_panel(ui: &mut Ui, r: &crate::link::Report, bursts: u32, live: bool) {
    ui.strong("Connection & frame pacing");
    if r.enabled {
        ui.small(if r.reference {
            "Cloudflare 1.1.1.1 · reference path"
        } else {
            "Selected IPv4 · ICMP path"
        });
        let show = |v: Option<f64>| v.map(|x| format!("{x:.1}")).unwrap_or_else(|| "—".into());
        ui.label(format!(
            "RTT {} ms · Jitter {} ms · Probe loss {}%",
            show(r.avg()),
            show(r.jitter()),
            show(r.loss())
        ));
        ui.small(format!(
            "{} probes · {} timeouts · {} local or route errors",
            r.attempts, r.missed, r.errors
        ));
        if live {
            ui.small(format!(
                "Latest {} ms · Peak {} ms",
                show(r.last.map(f64::from)),
                show(r.avg().map(|_| r.peak as f64))
            ));
        }
        if let Some((a, b)) = r.change() {
            ui.label(format!("Average RTT before and during cloud cap · {a:.1} → {b:.1} ms"));
            ui.small("Transfer load and server conditions may have changed.");
        }
        if r.avg().is_none() {
            ui.small("No reply yet. ICMP may be blocked.");
        }
        if let Some(diff) = r.queue() {
            ui.label(format!("Loaded vs quiet RTT {diff:+.1} ms"));
            if diff >= 25. {
                ui.small("Possible queueing delay (bufferbloat). Pause downloads or cap uploads and compare again.");
            }
        } else {
            ui.small("For a queue check, compare 5 quiet and 5 busy samples during normal transfers.");
        }
        ui.small("ICMP loss and timing can differ from the game’s UDP traffic.");
    } else {
        ui.small("Enable a latency test in Settings for jitter and probe loss.");
    }
    ui.label(r.diagnosis(bursts));
    for (i, row) in r.traffic.iter().enumerate() {
        if row.down + row.up + row.retries == 0 {
            continue;
        }
        let name = crate::link::GROUPS[i];
        if live {
            ui.label(format!("{name}   ↓ {:.2}   ↑ {:.2} Mbps", r.rates[i][0], r.rates[i][1]));
        } else {
            ui.label(format!(
                "{name}   ↓ {:.1}   ↑ {:.1} MB · Peak ↓ {:.1} Mbps",
                row.down as f64 / 1e6,
                row.up as f64 / 1e6,
                r.peak_down[i]
            ));
        }
        if i == 0 && row.retries > 0 {
            ui.small(format!("Game TCP retransmission events · {}", row.retries));
        }
        if (1..=3).contains(&i) && r.peak_down[i] >= 1. {
            ui.small("Check this launcher’s Downloads window. Controls in Settings.");
        }
    }
    if r.traffic.iter().all(|v| v.down == 0 && v.up == 0) {
        ui.small("Waiting for attributable traffic. Some drivers or sessions may not expose it.");
    }
    if r.laptop {
        let val = |v: Option<f64>| v.map(|x| format!("{x:.0}")).unwrap_or_else(|| "—".into());
        ui.label(format!("Laptop · Peak ACPI zone {} °C · Last CPU {} MHz", val(r.hot), val(r.mhz)));
        ui.small("Firmware zone readings may differ from CPU temperature. — means unavailable.");
        if r.sustained {
            ui.label("Sustained high zone temperature and lower CPU frequency. Check cooling and test a stable FPS limit.");
        }
        if r.balanced {
            ui.label("Balanced power mode applied for sustained play.");
        }
    }
    ui.separator();
}
impl App {
    fn launchers(&mut self, ui: &mut Ui) {
        ui.collapsing("Manage launcher downloads",|ui|{
        ui.small("Open the launcher's Downloads view. Click once to request its visible Pause or Resume downloads button. Check the queue. Resume manually after play.");
        if let Some(rx)=&self.reports.launcher{
            match rx.try_recv(){
                Ok(result)=>{self.reports.launcher_status=result.err().unwrap_or_else(||"Request sent. Verify the queue and watch the download rate.".into());self.reports.launcher=None;}
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.reports.launcher=None;self.reports.launcher_status="Check the queue manually.".into();}
                _=>ui.ctx().request_repaint_after(std::time::Duration::from_millis(250))
            }
        }
        for i in 1..=3{
            ui.horizontal_wrapped(|ui|{
                ui.label(crate::link::GROUPS[i]);
                for (label,resume) in [("Pause",false),("Resume",true)]{
                    if ui.add_enabled(self.reports.launcher.is_none(),egui::Button::new(label)).clicked(){
                        let (tx,rx)=std::sync::mpsc::channel();
                        self.reports.launcher=Some(rx);
                        self.reports.launcher_status="Checking the visible download controls…".into();
                        std::thread::spawn(move||{let _=tx.send(crate::network::launcher(i,resume));});
                    }
                }
            });
        }
        ui.label(&self.reports.launcher_status);
        ui.small("If unavailable, use Steam → Downloads, Epic → Download Settings, or Battle.net → Settings → Downloads. Limit updates below your measured download speed.");
    });
    }
}

pub(super) fn recap(ui:&mut Ui,s:&crate::recap::Recap){
    card(ui,|ui|{
        ui.heading(format!("{} · Session snapshot",s.name));
        ui.small(format!("{}m {}s · {} frames · {}",s.seconds/60,s.seconds%60,s.frames,elapsed(s.started)));
        if let Some(f)=s.fps{ui.strong(format!("{f:.1} average FPS · {} stutters",s.hitches));}
        if let Some(f)=s.low{ui.label(format!("{f:.1} FPS in 1% lows"));}
        ui.label(format!("{} active changes · {} background actions · {} memory trims",s.actions,s.quiet,s.purges));
        let a=s.summary.average();
        if let Some(cpu)=a.cpu{ui.label(format!("Average PC CPU {cpu:.1}%"));}
        if let (Some(x),Some(y))=(s.ram_start,s.ram_end){
            ui.label(format!("Available RAM {x:.0} → {y:.0} MB · whole PC"));
        }
        if let Some(ping)=s.link.avg(){ui.label(format!("Probe {ping:.1} ms · {} missed of {} attempts",s.link.missed,s.link.attempts));}
        ui.small(s.help());
        if s.trial{ui.small("Trial preserved. This snapshot does not count as a benchmark.");}
    });
}
