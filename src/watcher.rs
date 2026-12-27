//! Background thread: watches the foreground window, starts a session when a game shows up
//! and ends it when the game exits. Cheap: one foreground check every 2 seconds.

use crate::catalog::Catalog;
use crate::config::Config;
use crate::games::library::Installed;
use crate::games::{classify, GameDb, GameInfo, SteamGenres, Verdict};
use crate::platform::{Icon, Platform};
use crate::session::{self, Applied, Session};
use crate::store::Store;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const TICK: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct SessionView {
    pub game: GameInfo,
    pub icon: Option<Icon>,
    pub applied: Vec<Applied>,
    pub started: Instant,
    pub link: crate::link::Report,
    pub network: &'static str,
    pub game_profile: bool,
    pub bursts: u32,
    pub purges: u32,
    pub trial: bool,
    pub sample: crate::performance::Sample,
    /// Frame counter: None when unavailable (not admin, unsupported API).
    pub fps: Option<Fps>,
    /// Earlier sessions of this game: (avg FPS, 1% low, sessions).
    pub usual: Option<(f64, f64, usize)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Fps {
    pub live: f64,
    pub avg: f64,
    pub low1: f64,
    pub low01: f64,
    pub stutters: u64,
    pub frames: u64,
}

/// What the last finished session measured, for the "last game" line.
#[derive(Debug, Clone)]
pub struct LastGame {
    pub preserved: bool,
    pub record: crate::frames::Record,
    pub before: Option<crate::frames::Record>,
    pub trial_number: Option<u32>,
    pub usual: Option<(f64, f64, usize)>,
}

#[derive(Default)]
pub struct Shared {
    pub session: Option<SessionView>,
    pub installed: Vec<Installed>,
    pub hardware: Option<crate::platform::HardwareInfo>,
    /// A windowed 3D app that may be a game; the UI asks the user.
    pub candidate: Option<GameInfo>,
    pub last_game: Option<LastGame>,
    pub report_id: u64,
    pub history: Vec<crate::frames::Record>,
    pub reconcile: bool,
    pub restore_result: Option<Vec<String>>,
    pub recap: Option<crate::recap::Recap>,
    /// Problems the user should see (e.g. leftovers that could not be restored).
    pub notices: Vec<String>,
    /// Bumped whenever something changes, so the UI knows to redraw.
    pub version: u64,
}

pub enum Command {
    /// Settings changed: end the current session; the next tick starts it again with the new settings.
    Restart,
    Restore(Vec<String>),
    /// App is closing: revert and stop.
    Stop,
}

pub struct Watcher {
    pub pf: Arc<dyn Platform>,
    pub catalog: Catalog,
    pub db: GameDb,
    pub tags: Arc<SteamGenres>,
    pub config: Arc<Mutex<Config>>,
    pub shared: Arc<Mutex<Shared>>,
    pub store: Store,
    pub per_game: Arc<Mutex<crate::pergame::PerGame>>,
    pub on_change: Box<dyn Fn() + Send>,
}

impl Watcher {
    pub fn run(self, rx: Receiver<Command>) {
        let history: Vec<crate::frames::Record> = self.store.load(HISTORY).unwrap_or_default();
        let mut errs = session::recover(&*self.pf, &self.store);
        let cfg = self.config.lock().unwrap().clone();
        if !cfg.enabled() || cfg.tier() == crate::config::Tier::Free {
            errs.extend(crate::profiles::restore(&*self.pf, &self.store));
            errs.extend(self.per_game.lock().unwrap().revert_all(&*self.pf));
        }
        self.update(|s| {
            s.reconcile = true;
            s.recap=self.store.load(crate::recap::FILE);
            if let Some(r)=history.last(){
                if s.recap.as_ref().is_none_or(|x|x.started<r.started){
                    s.recap=None;
                    s.last_game=Some(LastGame{preserved:false,record:r.clone(),before:r.reference(&history).cloned(),trial_number:None,usual:None});
                }
            }
            s.history = history;
            s.notices
                .extend(errs.into_iter().map(|e| format!("Could not restore after last crash: {e}")));
        });
        let mut current: Option<Session> = None;
        let mut capture: Option<Capture> = None;
        let mut monitor = None;
        // Foreground process already judged not to be a game, and when: skip re-checking it
        // every tick (re-check every 10 s in case it went fullscreen).
        let mut judged: Option<(u32, Instant)> = None;
        loop {
            let command = match rx.recv_timeout(TICK) {
                Ok(cmd) => Some(cmd),
                Err(RecvTimeoutError::Disconnected) => Some(Command::Stop),
                Err(RecvTimeoutError::Timeout) => None,
            };
            if let Some(cmd) = command {
                judged = None;
                // A settings restart is not a completed game or a valid benchmark.
                if let Some(s)=current.as_ref(){
                    let interrupted=s.alive(&*self.pf).then_some(if matches!(cmd,Command::Stop){"session-quit"}else{"session-reset"});
                    self.finish_capture(s,capture.take(),interrupted);
                }
                monitor = None;
                let mut errs = if let Some(s) = current.take() {
                    s.end(&*self.pf, &self.store)
                } else {
                    session::recover(&*self.pf, &self.store)
                };
                if matches!(cmd, Command::Stop) {
                    for err in &errs {
                        crate::log_line(&format!("Restore pending: {err}"));
                    }
                    self.update(|sh| sh.session = None);
                    return;
                }
                let cfg = self.config.lock().unwrap().clone();
                let mut pg = self.per_game.lock().unwrap();
                if !cfg.enabled() || cfg.tier() == crate::config::Tier::Free {
                    errs.extend(crate::profiles::restore(&*self.pf, &self.store));
                    errs.extend(pg.revert_all(&*self.pf));
                } else {
                    for t in &self.catalog.tweak {
                        if !cfg.active(t) && pg.entries.iter().any(|e| e.tweak == t.id) {
                            errs.extend(pg.revert_tweak(&*self.pf, &t.id));
                        }
                    }
                }
                drop(pg);
                self.update(|sh| {
                    sh.session = None;
                    if let Command::Restore(mut earlier) = cmd {
                        earlier.extend(errs);
                        sh.restore_result = Some(earlier);
                    } else {
                        sh.notices.extend(errs);
                    }
                });
            }
            self.tick(&mut current, &mut capture, &mut monitor, &mut judged);
        }
    }

    fn update(&self, f: impl FnOnce(&mut Shared)) {
        {
            let mut s = self.shared.lock().unwrap();
            f(&mut s);
            s.version += 1;
        }
        (self.on_change)();
    }

    fn tick(
        &self,
        current: &mut Option<Session>,
        capture: &mut Option<Capture>,
        monitor: &mut Option<crate::performance::Monitor>,
        judged: &mut Option<(u32, Instant)>,
    ) {
        if let Some(s) = current.as_mut() {
            if s.alive(&*self.pf) {
                s.tick(&*self.pf);
                let sample = monitor.get_or_insert_with(crate::performance::Monitor::new).read(&*self.pf, s.pid);
                s.summary.add(sample);
                s.ram_end=sample.available_mb;
                let elapsed=s.started.elapsed().as_secs();
                if elapsed>=s.checkpoint {
                    s.checkpoint=elapsed+60;
                    #[cfg(windows)]
                    let stats=capture.as_ref().map(|c|c.stats()).unwrap_or_default();
                    #[cfg(not(windows))]
                    let stats=crate::frames::FrameStats::default();
                    let snap=crate::recap::Recap::build(s,&stats,"checkpoint");
                    if let Err(e)=self.store.save(crate::recap::FILE,&snap){crate::log_line(&e);}
                    self.update(|sh|sh.recap=Some(snap));
                }
                #[cfg(windows)]
                let flows = capture.as_ref().map(|c| c.take_flows()).unwrap_or_default();
                #[cfg(not(windows))]
                let flows = Default::default();
                s.link.update(&*self.pf, s.pid, sample, flows);
                let n = s.purges;
                let fps = capture.as_ref().map(capture_fps);
                let issue = s.observe(&*self.pf, &self.store, sample, fps.map_or(0, |f| f.stutters)).err();
                self.update(|sh| {
                    if let Some(e) = issue {
                        sh.notices.push(e);
                    }
                    if let Some(v) = sh.session.as_mut() {
                        v.link = s.link.report;
                        v.network = s.network.state;
                        v.bursts = s.bursts;
                        v.applied = s.applied.clone();
                        v.sample = sample;
                        v.purges = n;
                        v.fps = fps;
                    }
                });
                return;
            }
            let s = current.take().unwrap();
            *monitor = None;
            self.finish_capture(&s, capture.take(),None);
            let mut errs = s.end(&*self.pf, &self.store);
            let cfg = self.config.lock().unwrap().clone();
            if !cfg.enabled() || cfg.tier() == crate::config::Tier::Free {
                errs.extend(crate::profiles::restore(&*self.pf, &self.store));
            }
            self.update(|sh| {
                sh.session = None;
                sh.notices.extend(errs);
            });
            return;
        }

        let Some(fg) = self.pf.foreground() else { return };
        if judged.is_some_and(|(pid, at)| pid == fg.pid && at.elapsed() < Duration::from_secs(10)) {
            return;
        }
        let verdict = {
            let cfg = self.config.lock().unwrap();
            let shared = self.shared.lock().unwrap();
            let pf = &self.pf;
            let pid = fg.pid;
            let v = classify(
                &fg.exe_path,
                fg.fullscreen,
                fg.coverage,
                &|| pf.uses_graphics_api(pid),
                &self.db,
                &self.tags,
                &shared.installed,
                &cfg.prefs(),
            );
            v
        };
        let game = match verdict {
            Verdict::Game(g) => g,
            Verdict::Ask(g) => {
                *judged = Some((fg.pid, Instant::now()));
                let changed = self.shared.lock().unwrap().candidate.as_ref().map(|c| &c.exe_path) != Some(&g.exe_path);
                if changed {
                    self.update(|sh| sh.candidate = Some(g));
                }
                return;
            }
            Verdict::NotGame => {
                *judged = Some((fg.pid, Instant::now()));
                return;
            }
        };
        if self.shared.lock().unwrap().candidate.is_some() {
            self.update(|sh| sh.candidate = None);
        }
        let cfg_snapshot = self.config.lock().unwrap().clone();
        let trial = cfg_snapshot.counts_for_trial();
        let mut s = Session::start(
            &*self.pf,
            &self.catalog,
            &cfg_snapshot,
            &self.store,
            &mut self.per_game.lock().unwrap(),
            game.clone(),
            fg.pid,
        );
        if cfg_snapshot.enabled() && cfg_snapshot.tier() != crate::config::Tier::Free {
            if !cfg_snapshot.adaptive {
                s.network = crate::network::Guard::start(cfg_snapshot.cloud_mbps);
            }
        }
        s.game_profile = crate::profiles::active(&self.store, &crate::platform::file_name_lower(&game.exe_path));
        if trial {
            s.trial_number = Some(cfg_snapshot.sessions_played + 1);
            cfg_snapshot.event("trial-start");
        }
        let gpu = self
            .shared
            .lock()
            .unwrap()
            .hardware
            .as_ref()
            .map(|h| h.gpu_name.clone())
            .unwrap_or_default();
        s.context = crate::performance::context(&game.exe_path, &gpu);
        let icon = self.pf.exe_icon(&game.exe_path, 64);
        *capture = start_capture(fg.pid);
        cfg_snapshot.event(if capture.is_some(){"capture-started"}else{"capture-start-failed"});
        let history: Vec<crate::frames::Record> = self.store.load(HISTORY).unwrap_or_default();
        let usual = crate::frames::usual(&history, &crate::platform::file_name_lower(&game.exe_path));
        let fps = capture.as_ref().map(capture_fps);
        let view = SessionView {
            sample: Default::default(),
            game,
            icon,
            applied: s.applied.clone(),
            started: s.started,
            link: s.link.report,
            network: s.network.state,
            game_profile: s.game_profile,
            bursts: 0,
            purges: 0,
            trial,
            fps,
            usual,
        };
        *current = Some(s);
        self.update(|sh| sh.session = Some(view));
    }
}

const HISTORY: &str = "history.json";
const HISTORY_MAX: usize = 500;

#[cfg(windows)]
type Capture = crate::frames::PresentCapture;
#[cfg(not(windows))]
type Capture = ();

#[cfg(windows)]
fn start_capture(pid: u32) -> Option<Capture> {
    crate::frames::PresentCapture::start(pid).map_err(|e|crate::log_line(&e)).ok()
}
#[cfg(not(windows))]
fn start_capture(_pid: u32) -> Option<Capture> {
    // UI work off Windows: LEANFPS_DEMO_FPS=1 shows made-up frame numbers.
    std::env::var_os("LEANFPS_DEMO_FPS").map(|_| ())
}

#[cfg(windows)]
fn capture_fps(c: &Capture) -> Fps {
    let st = c.stats();
    Fps {
        live: c.live_fps(),
        avg: st.avg_fps(),
        low1: st.low_fps(1.0),
        low01: st.low_fps(0.1),
        stutters: st.stutters,
        frames: st.frames,
    }
}
#[cfg(not(windows))]
fn capture_fps(_c: &Capture) -> Fps {
    Fps {
        live: 241.0,
        avg: 236.0,
        low1: 168.0,
        low01: 132.0,
        stutters: 1,
        frames: 4000,
    }
}

impl Watcher {
    fn finish_capture(&self,s:&Session,capture:Option<Capture>,interrupted:Option<&'static str>){
        let available=capture.is_some();
        #[cfg(windows)]
        let stats=capture.map(|c|c.finish()).unwrap_or_default();
        #[cfg(not(windows))]
        let stats=crate::frames::FrameStats::default();
        self.record_result(s, &stats, available,interrupted);
    }

    fn record_result(&self,s:&Session,stats:&crate::frames::FrameStats,available:bool,interrupted:Option<&'static str>){
        let partial=|reason:&'static str|{
            let snap=crate::recap::Recap::build(s,stats,reason);
            let err=self.store.save(crate::recap::FILE,&snap).err();
            let cfg=self.config.lock().unwrap().clone();
            cfg.event(reason);
            cfg.event(if err.is_some(){"recap-write-error"}else{"recap-ready"});
            self.update(|sh|{
                if let Some(e)=err{sh.notices.push(e);}
                sh.recap=Some(snap);sh.last_game=None;sh.report_id+=1;
            });
        };
        if let Some(reason)=crate::recap::cause(interrupted,available.then_some(stats.frames)){return partial(reason)}
        let exe = crate::platform::file_name_lower(&s.game.exe_path);
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
            .saturating_sub(s.started.elapsed().as_secs());
        let ok = s.applied.iter().filter(|a| a.active).count()
            + usize::from(s.game_profile)
            + usize::from(s.network.state.contains("policies active"));
        let mut record = crate::frames::Record::from_stats(&exe, &s.game.name, started, &stats, ok);
        let mut history: Vec<crate::frames::Record> = self.store.load(HISTORY).unwrap_or_default();
        let usual = crate::frames::usual(&history, &exe);
        record.baseline = s.baseline;
        record.preset = s.preset.clone();
        record.link = s.link.report;
        record.summary = s.summary;
        record.bursts = s.bursts;
        record.quieted = s.quieted;
        record.purges = s.purges;
        record.game_profile = s.game_profile;
        if s.network.state.contains("policies active") {
            record.upload_limit = if s.link.report.pressure_caps {
                1
            } else {
                self.config.lock().unwrap().cloud_mbps
            };
        }
        let gpu = self
            .shared
            .lock()
            .unwrap()
            .hardware
            .as_ref()
            .map(|h| h.gpu_name.clone())
            .unwrap_or_default();
        if !(s.baseline && s.game_profile) && s.context == crate::performance::context(&s.game.exe_path, &gpu) {
            record.context = s.context.clone();
        }
        let before = record.reference(&history).cloned();
        history.push(record.clone());
        if history.len() > HISTORY_MAX {
            let extra = history.len() - HISTORY_MAX;
            history.drain(..extra);
        }
        if let Err(err) = self.store.save(HISTORY, &history) {
            self.update(|sh| sh.notices.push(format!("Could not save report. Trial preserved. {err}")));
            return partial("report-write-error");
        }
        self.store.remove(crate::recap::FILE);
        let tracking=self.config.lock().unwrap().clone();
        tracking.event("report-ready");
        if record.minutes>=1. && !record.context.is_empty(){tracking.event(if record.baseline{"baseline-ready"}else{"measured-run"});}
        if before.is_some(){tracking.event("comparison-ready");}
        let mut charged = None;
        let mut errors = vec![];
        if qualifies(s.trial_number, record.minutes, record.frames, s.pro_applied(&self.catalog)) {
            let mut cfg = self.config.lock().unwrap();
            if cfg.counts_for_trial() && Some(cfg.sessions_played + 1) == s.trial_number {
                let previous=(cfg.trial_minutes,cfg.trial_actions,cfg.trial_last);
                cfg.trial_minutes+=record.minutes;
                cfg.trial_actions+=record.optimizations as u32;
                cfg.trial_last=record.started;
                cfg.sessions_played += 1;
                if let Err(err) = self.store.save("config.json", &*cfg) {
                    (cfg.trial_minutes,cfg.trial_actions,cfg.trial_last)=previous;
                    cfg.sessions_played -= 1;
                    errors.push(err);
                } else {
                    charged = s.trial_number;
                    cfg.event(if cfg.tier() == crate::config::Tier::Free {
                        "trial-third-end"
                    } else {
                        "trial-end"
                    });
                }
            }
        }
        let expired = charged == Some(crate::config::TRIAL_SESSIONS);
        if expired {
            errors.extend(crate::profiles::restore(&*self.pf, &self.store));
            errors.extend(self.per_game.lock().unwrap().revert_all(&*self.pf));
        }
        self.update(|sh| {
            sh.notices.extend(errors);
            sh.recap=None;
            sh.history = history;
            sh.report_id += 1;
            sh.reconcile |= expired;
            sh.last_game = Some(LastGame {
                preserved: s.trial_number.is_some() && charged.is_none(),
                record,
                usual,
                before,
                trial_number: charged,
            });
        });
    }
}

/// Installed games on this PC: Steam, Epic, GOG, Battle.net, Ubisoft, Rockstar.
pub fn scan_installed() -> Vec<Installed> {
    #[cfg(windows)]
    {
        use crate::platform::{uninstall_entries, win, Platform};
        let pf = win::WinPlatform::new();
        let uninstall = uninstall_entries(&pf);
        let ubi_root = "HKLM\\SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs";
        let ubisoft: Vec<String> = pf
            .reg_subkeys(ubi_root)
            .iter()
            .filter_map(|id| match pf.reg_get(&format!("{ubi_root}\\{id}"), "InstallDir") {
                Ok(Some(crate::catalog::RegData::Sz(d))) => Some(d),
                _ => None,
            })
            .collect();
        let mut rockstar = Vec::new();
        for root in ["HKLM\\SOFTWARE\\WOW6432Node\\Rockstar Games", "HKLM\\SOFTWARE\\Rockstar Games"] {
            for sub in pf.reg_subkeys(root) {
                if let Ok(Some(crate::catalog::RegData::Sz(d))) = pf.reg_get(&format!("{root}\\{sub}"), "InstallFolder") {
                    rockstar.push((sub, d));
                }
            }
        }
        crate::games::library::scan(
            win::steam_root().as_deref(),
            win::epic_manifests().as_deref(),
            &uninstall,
            &ubisoft,
            &rockstar,
        )
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn qualifies(trial: Option<u32>, minutes: f64, frames: u64, applied: bool) -> bool {
    trial.is_some() && minutes >= 5.0 && frames >= 600 && applied
}

#[test]
fn charges_only_measured_pro_runs() {
    assert!(!qualifies(None, 10., 2000, true));
    assert!(!qualifies(Some(1), 4.99, 50000, true));
    assert!(!qualifies(Some(2), 10., 599, true));
    assert!(!qualifies(Some(3), 10., 50000, false));
    assert!(qualifies(Some(3), 5., 600, true));
}

#[test]
fn report_pipeline_without_window() {
    let store=Store::temp();
    let pf=Arc::new(crate::platform::mock::MockPlatform::new());
    let cfg=Config::default();
    let w=Watcher{
        pf:pf.clone(),catalog:Catalog::builtin(),db:GameDb::builtin(),tags:Arc::new(SteamGenres::default()),
        config:Arc::new(Mutex::new(cfg.clone())),shared:Default::default(),
        per_game:Arc::new(Mutex::new(crate::pergame::PerGame::load(&store))),
        store:store.clone(),on_change:Box::new(||{}),
    };
    let game=GameInfo{name:"CS2".into(),genre:None,exe_path:"cs2.exe".into(),source:crate::games::Source::Known};
    let mut s=Session::start(&*pf,&w.catalog,&cfg,&store,&mut w.per_game.lock().unwrap(),game,2);
    s.trial_number=Some(1);
    let mut frames=crate::frames::FrameStats::default();
    w.record_result(&s,&frames,false,None);
    assert_eq!(store.load::<crate::recap::Recap>(crate::recap::FILE).unwrap().reason,"capture-unavailable");
    w.record_result(&s,&frames,true,None);
    assert_eq!(w.shared.lock().unwrap().recap.as_ref().unwrap().reason,"capture-empty");
    for _ in 0..599{frames.add(16.);}
    w.record_result(&s,&frames,true,None);
    assert_eq!(store.load::<crate::recap::Recap>(crate::recap::FILE).unwrap().frames,599);
    for _ in 0..19000{frames.add(16.);}
    w.record_result(&s,&frames,true,Some("session-quit"));
    assert!(!store.path(HISTORY).exists());
    assert_eq!(w.config.lock().unwrap().sessions_played,0);
    w.record_result(&s,&frames,true,None);
    assert_eq!(store.load::<Vec<crate::frames::Record>>(HISTORY).unwrap().len(),1);
    assert!(!store.path(crate::recap::FILE).exists());
    assert_eq!(w.shared.lock().unwrap().report_id,5);
    let _=s.end(&*pf,&store);
}
