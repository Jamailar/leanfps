//! A game session: session tweaks applied when a game starts and reverted when it exits.
//! Each prior is saved to `session.json` before its change runs (record first, then modify),
//! so a crash or power cut is repaired on the next start ([`recover`]). Anything that could
//! not be restored stays in the file and is retried.

use crate::catalog::Priority;
use crate::catalog::{Action, Catalog, Scope};
use crate::config::Config;
use crate::engine::{apply_action_recorded, revert_prior, undo_failed, Entry, GameCtx, Prior};
use crate::games::GameInfo;
use crate::pergame::PerGame;
use crate::platform::{MemoryInfo, Platform};
use crate::store::Store;
use std::time::{Duration, Instant};

const SESSION_FILE: &str = "session.json";
const PURGE_COOLDOWN: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub active: bool,
    pub tweak: String,
    pub title: String,
    pub genre_specific: bool,
    pub result: Result<(), String>,
    /// True when blocked by kernel anti-cheat (e.g. BattlEye), shown calmly rather than as an error.
    pub protected: bool,
    /// Extra context, e.g. "applies from the next launch".
    pub note: Option<String>,
}

fn is_access_denied(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("access is denied") || lower.contains("denied") || lower.contains("(5)") || lower.contains("0x80070005")
}

pub struct Session {
    pub ram_start:Option<f64>,pub ram_end:Option<f64>,pub checkpoint:u64,pub birth:Option<u64>,
    pub link: crate::link::Tracker,
    pub network: crate::network::Guard,
    background: Option<Action>,
    pub quieted: u32,
    heat: u8,
    calm: u8,
    pressure: u8,
    last_stutters: u64,
    pub bursts: u32,
    pub game_profile: bool,
    pub game: GameInfo,
    pub baseline: bool,
    pub trial_number: Option<u32>,
    pub summary: crate::performance::Summary,
    pub context: String,
    pub preset: String,
    pub pid: u32,
    pub started: Instant,
    pub applied: Vec<Applied>,
    priors: Vec<Entry>,
    purge_below_mb: Option<u64>,
    purge_min_standby_mb: u64,
    last_purge: Option<Instant>,
    pub purges: u32,
}

pub fn should_purge_standby(mem: MemoryInfo, below_free_mb: u64, min_standby_mb: u64) -> bool {
    if let (Some(free), Some(standby)) = (mem.free_mb, mem.standby_mb) {
        free < below_free_mb && standby >= min_standby_mb
    } else {
        mem.avail_mb < below_free_mb
    }
}

impl Session {
    pub fn start(
        pf: &dyn Platform,
        catalog: &Catalog,
        cfg: &Config,
        store: &Store,
        per_game: &mut PerGame,
        game: GameInfo,
        pid: u32,
    ) -> Session {
        let mut s = Session {
            link: Default::default(),
            network: Default::default(),
            background: None,
            quieted: 0,
            heat: 0,
            calm: 0,
            pressure: 0,
            last_stutters: 0,
            bursts: 0,
            game_profile: false,
            ram_start:pf.memory_info().ok().map(|m|m.avail_mb as f64),ram_end:None,checkpoint:10,birth:pf.birth(pid).ok(),
            baseline: !cfg.enabled(),
            summary: Default::default(),
            context: String::new(),
            preset: if cfg.is_custom() { "custom".into() } else { cfg.preset.clone() },
            trial_number: None,
            game,
            pid,
            started: Instant::now(),
            applied: Vec::new(),
            // Leftovers a previous recover could not restore: keep them so they are retried.
            priors: store.load(SESSION_FILE).unwrap_or_default(),
            purge_below_mb: None,
            purge_min_standby_mb: 1024,
            last_purge: None,
            purges: 0,
        };
        let machine = pf.machine();
        let allowed = cfg.enabled() && cfg.tier() != crate::config::Tier::Free;
        s.link = crate::link::Tracker::new(
            crate::link::target(&cfg.probe_ip),
            allowed && cfg.adaptive,
            allowed && cfg.cool,
            machine.laptop,
        );
        let eligible = |t: &&crate::catalog::Tweak| {
            t.scope == Scope::Session && cfg.active(t) && t.applies_to_genre(s.game.genre) && t.fits(&machine)
        };
        // One priority write per game. Prefer the highest class and the genre-specific rule on ties.
        let priority = catalog
            .tweak
            .iter()
            .filter(eligible)
            .filter_map(|t| {
                t.actions.iter().find_map(|a| match a {
                    Action::GamePriority { class } => Some((*class, t.is_genre_specific(), t.id.as_str())),
                    _ => None,
                })
            })
            .max()
            .map(|(_, _, id)| id);
        for t in catalog.tweak.iter().filter(eligible) {
            if t.actions.iter().any(|a| matches!(a, Action::GamePriority { .. })) && priority != Some(t.id.as_str()) {
                continue;
            }
            let mut active = false;
            let mut result = Ok(());
            let mut protected = false;
            let mut note = None;
            let exe = s.game.exe_path.clone();
            let ctx = GameCtx { pid, exe_path: &exe };
            for a in &t.actions {
                if matches!(a, Action::BackgroundPriority { .. }) {
                    s.background = Some(a.clone());
                    note = Some("Watching for sustained load or stutter bursts".into());
                    continue;
                }
                if let Action::StandbyPurge {
                    below_free_mb,
                    min_standby_mb,
                } = a
                {
                    s.purge_below_mb = Some(*below_free_mb);
                    s.purge_min_standby_mb = if *min_standby_mb == 0 { 1024 } else { *min_standby_mb };
                }
                if a.is_sticky() {
                    if per_game.has(&t.id, &exe) {
                        note = Some("Launch preference already configured".into());
                        continue;
                    }
                    let mut record = |p: &Prior| per_game.record(&t.id, &exe, p.clone());
                    match apply_action_recorded(pf, a, Some(ctx), &mut record) {
                        Ok(_) => note = Some("Takes effect the next time the game starts".to_string()),
                        Err(e) => {
                            per_game.forget_failed(pf, &t.id, &exe);
                            result = Err(e);
                            break;
                        }
                    }
                    continue;
                }
                match a {
                    Action::GamePriority { class } if pf.priority(pid).ok() == Some(*class) => {
                        note = Some("Already at the requested priority".into());
                        continue;
                    }
                    Action::MouseAcceleration { enabled } if pf.mouse_params().is_ok_and(|p| (p[2] != 0) == *enabled) => {
                        note = Some("Already configured".into());
                        continue;
                    }
                    Action::StandbyPurge { .. } => {
                        note = Some("Monitoring memory pressure".into());
                        continue;
                    }
                    _ => {}
                }
                let before = s.priors.len();
                let priors = &mut s.priors;
                let mut record = |p: &Prior| {
                    priors.push(Entry {
                        tweak: t.id.clone(),
                        prior: p.clone(),
                    });
                    let r = store.save(SESSION_FILE, &*priors);
                    if r.is_err() {
                        priors.pop();
                    }
                    r
                };
                let outcome = apply_action_recorded(pf, a, Some(ctx), &mut record);
                if outcome.is_err() && s.priors.len() > before {
                    // Recorded but the change failed: undo whatever part of it happened.
                    if undo_failed(pf, &s.priors[before].prior) {
                        s.priors.truncate(before);
                        let _ = store.save(SESSION_FILE, &s.priors);
                    }
                }
                match outcome {
                    Ok(Prior::PriorityMany { items }) if items.is_empty() => note = Some("No matching background tasks".into()),
                    Ok(Prior::Nothing) => note = Some("No change needed".into()),
                    Ok(_) => active = true,
                    // Anti-cheat protected games refuse priority changes while running; Windows
                    // can still apply a launch priority to them.
                    Err(e) if matches!(a, Action::GamePriority { class } if *class >= Priority::AboveNormal) => {
                        let Action::GamePriority { class } = a else { unreachable!() };
                        match per_game.launch_priority(pf, &t.id, &exe, *class) {
                            Ok(true) => note = Some("Protected game: set for its next launch".to_string()),
                            Ok(false) => note = Some("Protected game: Windows sets this at launch".to_string()),
                            Err(_) => {
                                result = Err(e);
                                break;
                            }
                        }
                    }
                    Err(e) if matches!(a, Action::GamePowerThrottlingOff | Action::GameCpuSets { .. }) && is_access_denied(&e) => {
                        protected = true;
                        note = Some("Protected by anti-cheat: left to Windows".to_string());
                        result = Err(e);
                        break;
                    }
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            s.applied.push(Applied {
                active: active && result.is_ok(),
                tweak: t.id.clone(),
                title: t.title.clone(),
                genre_specific: t.is_genre_specific(),
                result,
                protected,
                note,
            });
        }
        s
    }

    pub fn pro_applied(&self, cat: &Catalog) -> bool {
        (self.link.report.capped && self.link.report.traffic[4].up > 0)
            || self.game_profile
            || self.quieted > 0
            || self.purges > 0
            || self.applied.iter().any(|a| a.active && cat.get(&a.tweak).is_some_and(|t| t.pro))
    }

    pub fn observe(
        &mut self,
        pf: &dyn Platform,
        store: &Store,
        sample: crate::performance::Sample,
        stutters: u64,
    ) -> Result<(), String> {
        if self.link.needs_cap() {
            self.network = crate::network::Guard::start(1);
            self.link.report.pressure_caps = true;
        }
        self.network.poll();
        self.link.report.capped = self.network.state.contains("policies active");
        if self.link.protect
            && self.link.report.laptop
            && (self.link.report.sustained || self.link.report.battery)
            && self.priors.iter().any(|e| matches!(e.prior, Prior::Overlay { .. }))
        {
            self.link.protect = false;
            if pf.power_overlay()?.eq_ignore_ascii_case("ded574b5-45a0-4f42-8737-46345c09c238") {
                pf.set_power_overlay("00000000-0000-0000-0000-000000000000")?;
                self.link.report.balanced = true;
            }
        }
        let burst = stutters.saturating_sub(self.last_stutters) >= 2;
        self.last_stutters = stutters;
        if burst {
            self.bursts += 1;
        }
        let Some(action) = &self.background else { return Ok(()) };
        let foreground = pf.foreground().map(|f| f.pid);
        let busy = sample.cpu.unwrap_or_default() >= 80.
            || sample.ram.unwrap_or_default() >= 90.
            || (sample.core.unwrap_or_default() >= 94. && stutters > 0);
        self.heat = if burst {
            3
        } else if busy {
            if self.heat >= 7 {
                3
            } else {
                self.heat + 1
            }
        } else {
            0
        };
        self.calm = if busy || burst { 0 } else { self.calm.saturating_add(1) };
        let game_visible = foreground == Some(self.pid);
        if !game_visible || self.calm >= 15 {
            let mut changed = false;
            for i in (0..self.priors.len()).rev() {
                if matches!(self.priors[i].prior, Prior::Quiet { .. }) {
                    revert_prior(pf, &self.priors[i].prior)?;
                    self.priors.remove(i);
                    changed = true;
                }
            }
            if changed {
                store.save(SESSION_FILE, &self.priors)?;
            }
        } else if self.heat >= 3 && (self.heat - 3) % 5 == 0 {
            let ctx = GameCtx {
                pid: self.pid,
                exe_path: &self.game.exe_path,
            };
            if let Prior::PriorityMany { items } = crate::engine::capture_prior(pf, action, Some(ctx))? {
                let begin = self.priors.len();
                for (pid, class) in items {
                    if class != Priority::Normal {
                        continue;
                    }
                    if let Ok(birth) = pf.birth(pid) {
                        if self
                            .priors
                            .iter()
                            .any(|e| matches!(e.prior,Prior::Quiet{pid:p,birth:b,..} if p==pid && b==birth))
                        {
                            continue;
                        }
                        self.priors.push(Entry {
                            tweak: "background_apps_lower".into(),
                            prior: Prior::Quiet { pid, birth, class },
                        });
                    }
                }
                if self.priors.len() > begin {
                    if let Err(e) = store.save(SESSION_FILE, &self.priors) {
                        self.priors.truncate(begin);
                        return Err(e);
                    }
                    let mut i = begin;
                    while i < self.priors.len() {
                        let Prior::Quiet { pid, birth, .. } = self.priors[i].prior else {
                            unreachable!()
                        };
                        if pf.birth(pid) == Ok(birth) && pf.set_priority(pid, Priority::BelowNormal).is_ok() {
                            self.quieted += 1;
                            i += 1;
                        } else {
                            self.priors.remove(i);
                        }
                    }
                }
            }
        }
        let n = self.priors.iter().filter(|e| matches!(e.prior, Prior::Quiet { .. })).count();
        if let Some(a) = self.applied.iter_mut().find(|a| a.tweak == "background_apps_lower") {
            a.active = n > 0;
            a.note = Some(if n > 0 {
                format!("{n} background processes at lower priority")
            } else {
                "Watching for sustained load or stutter bursts".into()
            });
        }
        Ok(())
    }

    /// Called every couple of seconds while the game runs.
    pub fn tick(&mut self, pf: &dyn Platform) {
        let Some(limit) = self.purge_below_mb else { return };
        if self.last_purge.is_some_and(|t| t.elapsed() < PURGE_COOLDOWN) {
            return;
        }
        let pressured = pf.memory_info().is_ok_and(|mem| {
            mem.avail_mb < limit * 2 && mem.standby_mb.is_some() && should_purge_standby(mem, limit, self.purge_min_standby_mb)
        });
        self.pressure = if pressured { self.pressure.saturating_add(1) } else { 0 };
        if self.pressure >= 3 {
            self.pressure = 0;
            self.last_purge = Some(Instant::now());
            if pf.purge_standby_list().is_err() {
                return;
            }
            self.purges += 1;
        }
    }

    pub fn alive(&self, pf: &dyn Platform) -> bool {
        if pf.is_alive(self.pid){
            return !matches!((self.birth,pf.birth(self.pid)),(Some(a),Ok(b)) if a!=b);
        }
        // Protected games can deny a process query even when still running.
        let exe=crate::platform::file_name_lower(&self.game.exe_path);
        pf.processes().is_ok_and(|ps|ps.iter().any(|p|p.pid==self.pid && p.exe_name.eq_ignore_ascii_case(&exe)))
    }

    /// Revert everything, newest first. Returns errors (already logged nowhere else).
    pub fn end(mut self, pf: &dyn Platform, store: &Store) -> Vec<String> {
        let mut errors = revert_and_keep_failures(pf, store, self.priors);
        if let Err(e) = self.network.finish() {
            errors.push(e)
        }
        errors
    }
}

/// Revert `priors` newest first. What could not be restored stays in `session.json` so the
/// next start (or Restore all) retries it instead of forgetting the user's original value.
fn revert_and_keep_failures(pf: &dyn Platform, store: &Store, priors: Vec<Entry>) -> Vec<String> {
    let mut errs = Vec::new();
    let mut left = Vec::new();
    for e in priors.into_iter().rev() {
        if let Err(err) = revert_prior(pf, &e.prior) {
            errs.push(format!("{}: {err}", e.tweak));
            left.push(e);
        }
    }
    if left.is_empty() {
        store.remove(SESSION_FILE);
    } else {
        left.reverse();
        if let Err(e) = store.save(SESSION_FILE, &left) {
            errs.push(e);
        }
    }
    errs
}

/// Undo a session left behind by a crash. Safe to call when there is none.
pub fn recover(pf: &dyn Platform, store: &Store) -> Vec<String> {
    let Some(priors) = store.load::<Vec<Entry>>(SESSION_FILE) else {
        return Vec::new();
    };
    revert_and_keep_failures(pf, store, priors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Genre, Priority};
    use crate::games::Source;
    use crate::platform::mock::MockPlatform;
    use crate::platform::{Platform, ProcInfo};

    fn setup() -> (MockPlatform, Catalog, Config, Store) {
        let pf = MockPlatform::new();
        pf.with(|s| {
            s.procs = vec![
                (
                    ProcInfo {
                        pid: 1,
                        exe_name: "chrome.exe".into(),
                    },
                    Priority::Normal,
                ),
                (
                    ProcInfo {
                        pid: 2,
                        exe_name: "cs2.exe".into(),
                    },
                    Priority::Normal,
                ),
                (
                    ProcInfo {
                        pid: 3,
                        exe_name: "Discord.exe".into(),
                    },
                    Priority::Normal,
                ),
            ];
        });
        (
            pf,
            Catalog::builtin(),
            Config {
                first_run_done: true,
                ..Config::default()
            },
            Store::temp(),
        )
    }

    fn game(genre: Option<Genre>) -> GameInfo {
        GameInfo {
            name: "CS2".into(),
            genre,
            exe_path: "cs2.exe".into(),
            source: Source::Known,
        }
    }

    #[test]
    fn observe_first_and_restore_preserve_trial() {
        let (pf, cat, mut cfg, store) = setup();
        cfg.set_preset("none");
        for c in [Config::default(), cfg] {
            let s = Session::start(&pf, &cat, &c, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
            assert!(s.applied.is_empty() && s.baseline && !c.counts_for_trial());
            assert!(s.end(&pf, &store).is_empty());
        }
    }

    #[test]
    fn shooter_session_applies_and_reverts() {
        let (pf, cat, cfg, store) = setup();
        let mut s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
        assert_eq!(pf.priority(1).unwrap(), Priority::Normal);
        pf.with(|st| {
            st.foreground = Some(crate::platform::Foreground {
                pid: 2,
                exe_path: "cs2.exe".into(),
                fullscreen: true,
                coverage: 1.,
            })
        });
        s.observe(&pf, &store, Default::default(), 2).unwrap();
        assert_eq!(pf.priority(1).unwrap(), Priority::BelowNormal);
        for _ in 0..15 {
            s.observe(&pf, &store, Default::default(), 2).unwrap();
        }
        assert_eq!(pf.priority(1).unwrap(), Priority::Normal);
        for _ in 0..3 {
            s.observe(
                &pf,
                &store,
                crate::performance::Sample {
                    cpu: Some(93.),
                    ..Default::default()
                },
                2,
            )
            .unwrap();
        }
        assert!(s.applied.iter().all(|a| a.result.is_ok()), "{:?}", s.applied);
        assert_eq!(s.applied.iter().filter(|a| a.tweak.contains("priority") && a.active).count(), 1);
        assert!(s.applied.iter().any(|a| a.tweak == "shooter_mouse_accel_off" && a.genre_specific));
        assert!(
            !s.applied.iter().any(|a| a.tweak == "standby_purge"),
            "open-world tweak not for shooters"
        );
        pf.with(|st| {
            assert_eq!(st.procs[1].1, Priority::High);
            assert_eq!(st.procs[0].1, Priority::BelowNormal, "browser lowered");
            assert_eq!(st.procs[2].1, Priority::Normal, "voice chat untouched");
            assert_eq!(st.mouse, [0, 0, 0]);
            assert!(st.keep_awake);
        });
        assert!(store.path("session.json").exists());
        let errs = s.end(&pf, &store);
        assert!(errs.is_empty(), "{errs:?}");
        pf.with(|st| {
            assert!(st.procs.iter().all(|p| p.1 == Priority::Normal));
            assert_eq!(st.mouse, [6, 10, 1]);
            assert!(!st.keep_awake);
        });
        assert!(!store.path("session.json").exists());
    }

    #[test]
    fn laptop_only_tweaks_skip_desktops() {
        let (pf, cat, cfg, store) = setup();
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
        assert!(!s
            .applied
            .iter()
            .any(|a| a.tweak == "power_mode_best" || a.tweak == "laptop_fast_gpu"));
        s.end(&pf, &store);
    }

    #[test]
    fn crash_recovery_reverts_left_over_session() {
        let (pf, cat, cfg, store) = setup();
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
        std::mem::forget(s); // simulate a crash: end() never runs
        assert_eq!(pf.with(|st| st.mouse), [0, 0, 0]);
        assert!(recover(&pf, &store).is_empty());
        pf.with(|st| {
            assert_eq!(st.mouse, [6, 10, 1]);
            assert!(!st.keep_awake);
        });
        assert!(recover(&pf, &store).is_empty(), "second call is a no-op");
    }

    #[test]
    fn free_tier_only_runs_free_session_tweaks() {
        let (pf, cat, mut cfg, store) = setup();
        cfg.sessions_played = 10;
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
        let ids: Vec<_> = s.applied.iter().map(|a| a.tweak.as_str()).collect();
        assert_eq!(ids, vec!["keep_awake"]);
        s.end(&pf, &store);
    }

    #[test]
    fn protected_game_gets_launch_priority_instead() {
        let (pf, cat, cfg, store) = setup();
        pf.with(|st| st.fail.push("set_priority:2".into()));
        let mut pg = PerGame::load(&store);
        let s = Session::start(&pf, &cat, &cfg, &store, &mut pg, game(Some(Genre::Shooter)), 2);
        let prio = s.applied.iter().find(|a| a.tweak == "competitive_priority_high").unwrap();
        assert!(prio.result.is_ok() && !prio.active && prio.note.is_some(), "{prio:?}");
        let key = crate::engine::ifeo_key("cs2.exe");
        assert_eq!(
            pf.reg_get(&key, "CpuPriorityClass").unwrap(),
            Some(crate::catalog::RegData::Dword(3))
        );
        assert!(s.applied.iter().any(|a| a.tweak == "keep_awake" && a.result.is_ok()));
        assert!(s.end(&pf, &store).is_empty());
        // Launch priority stays after the session; Restore all removes it.
        assert!(pf.reg_get(&key, "CpuPriorityClass").unwrap().is_some());
        assert!(PerGame::load(&store).revert_all(&pf).is_empty());
        assert_eq!(pf.reg_get(&key, "CpuPriorityClass").unwrap(), None);
    }

    #[test]
    fn laptop_balance_requires_opt_in_and_restores() {
        let (pf, cat, mut cfg, store) = setup();
        pf.with(|st| st.machine.laptop = true);
        for enabled in [false, true] {
            cfg.cool = enabled;
            let mut s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::OpenWorld)), 2);
            s.link.report.battery = true;
            s.observe(&pf, &store, Default::default(), 0).unwrap();
            assert_eq!(s.link.report.balanced, enabled);
            assert!(s.end(&pf, &store).is_empty());
            assert_eq!(pf.power_overlay().unwrap(), "00000000-0000-0000-0000-000000000000");
        }
    }
    #[test]
    fn laptop_session_sets_power_mode_and_gpu_preference() {
        let (pf, cat, cfg, store) = setup();
        pf.with(|st| st.machine.laptop = true);
        let mut pg = PerGame::load(&store);
        let g = GameInfo {
            name: "X".into(),
            genre: Some(Genre::OpenWorld),
            exe_path: r"C:\\Games\\x.exe".into(),
            source: Source::Known,
        };
        let s = Session::start(&pf, &cat, &cfg, &store, &mut pg, g.clone(), 2);
        assert!(s.applied.iter().all(|a| a.result.is_ok()), "{:?}", s.applied);
        assert_eq!(pf.power_overlay().unwrap(), "ded574b5-45a0-4f42-8737-46345c09c238");
        let pref = pf.reg_get(crate::engine::GPU_PREFS_KEY, r"C:\\Games\\x.exe").unwrap();
        assert_eq!(pref, Some(crate::catalog::RegData::Sz("GpuPreference=2;".into())));
        s.end(&pf, &store);
        assert_eq!(
            pf.power_overlay().unwrap(),
            "00000000-0000-0000-0000-000000000000",
            "power mode restored"
        );
        // Second session: GPU preference already in place, not recorded twice.
        let s = Session::start(&pf, &cat, &cfg, &store, &mut pg, g, 2);
        s.end(&pf, &store);
        assert_eq!(pg.entries.len(), 1);
        assert!(pg.revert_all(&pf).is_empty());
        assert_eq!(pf.reg_get(crate::engine::GPU_PREFS_KEY, r"C:\\Games\\x.exe").unwrap(), None);
    }

    #[test]
    fn x3d_game_runs_on_the_vcache_die_and_is_released() {
        let (pf, cat, cfg, store) = setup();
        let sets: Vec<crate::platform::CpuSet> = (0..32)
            .map(|i| crate::platform::CpuSet {
                id: 256 + i,
                llc: (i / 16) as u8,
                l3_kb: if i < 16 { 98304 } else { 32768 },
                efficiency: 0,
            })
            .collect();
        pf.with(|st| st.cpu_sets = sets);
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::OpenWorld)), 2);
        let a = s.applied.iter().find(|a| a.tweak == "game_on_vcache").expect("applies on X3D");
        assert!(a.result.is_ok(), "{a:?}");
        assert!(
            !s.applied.iter().any(|a| a.tweak == "game_on_pcores"),
            "not hybrid, and off by default"
        );
        assert_eq!(pf.with(|st| st.proc_cpu_sets.get(&2).cloned()), Some((256..272).collect()));
        // A crash is repaired like everything else.
        std::mem::forget(s);
        assert!(recover(&pf, &store).is_empty());
        assert_eq!(pf.with(|st| st.proc_cpu_sets.get(&2).cloned()), Some(vec![]));

        // The user already pinned the game: left alone.
        pf.with(|st| st.proc_cpu_sets.insert(2, vec![270, 271, 272, 273]));
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::OpenWorld)), 2);
        assert_eq!(pf.with(|st| st.proc_cpu_sets.get(&2).cloned()), Some(vec![270, 271, 272, 273]));
        assert!(s.end(&pf, &store).is_empty());
        assert_eq!(pf.with(|st| st.proc_cpu_sets.get(&2).cloned()), Some(vec![270, 271, 272, 273]));
    }

    #[test]
    fn cpu_tweaks_skip_ordinary_cpus() {
        let (pf, cat, cfg, store) = setup();
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
        assert!(!s.applied.iter().any(|a| a.tweak.starts_with("game_on_")));
        assert!(pf.with(|st| st.proc_cpu_sets.is_empty()));
        s.end(&pf, &store);
    }

    #[test]
    fn open_world_purges_standby_when_memory_low() {
        let (pf, cat, cfg, store) = setup();
        let mut s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::OpenWorld)), 2);
        s.tick(&pf);
        assert_eq!(s.purges, 0);
        // Plenty of reusable cache is not a memory emergency.
        pf.with(|st| {
            st.free_mb = 500;
            st.standby_mb = Some(8000);
        });
        s.tick(&pf);
        s.tick(&pf);
        s.tick(&pf);
        assert_eq!(s.purges, 0);
        pf.with(|st| st.standby_mb = Some(1200));
        for _ in 0..7 {
            s.tick(&pf);
        }
        assert_eq!(s.purges, 1, "cooldown between purges");
        s.end(&pf, &store);
    }

    #[test]
    fn standby_purge_skips_when_standby_is_small() {
        let (pf, cat, cfg, store) = setup();
        let mut s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::OpenWorld)), 2);
        pf.with(|st| {
            st.free_mb = 500;
            st.standby_mb = Some(256);
        });
        s.tick(&pf);
        assert_eq!(s.purges, 0, "do not purge when standby cache is small");
        // Fallback when OS list query is unavailable: uses avail_mb.
        assert!(should_purge_standby(
            MemoryInfo {
                total_mb: 16384,
                avail_mb: 800,
                free_mb: None,
                standby_mb: None
            },
            1024,
            1024
        ));
        assert!(!should_purge_standby(
            MemoryInfo {
                total_mb: 16384,
                avail_mb: 8500,
                free_mb: None,
                standby_mb: None
            },
            1024,
            1024
        ));
        s.end(&pf, &store);
    }

    #[test]
    fn no_session_change_without_saved_undo_info() {
        let (pf, cat, cfg, _) = setup();
        let blocker = std::env::temp_dir().join(format!("leanfps-blocker-session-{}", std::process::id()));
        std::fs::write(&blocker, b"x").unwrap();
        let store = Store::new(blocker.join("data"));
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
        assert!(
            s.applied
                .iter()
                .all(|a| !a.active && (a.result.is_err() || a.tweak == "background_apps_lower")),
            "{:?}",
            s.applied
        );
        pf.with(|st| {
            assert!(st.procs.iter().all(|p| p.1 == Priority::Normal));
            assert_eq!(st.mouse, [6, 10, 1]);
            assert!(!st.keep_awake);
        });
    }

    #[test]
    fn failed_restore_is_kept_and_retried() {
        let (pf, cat, cfg, store) = setup();
        pf.with(|st| st.machine.laptop = true);
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::Shooter)), 2);
        pf.with(|st| st.fail.push("set_power_overlay".into()));
        let errs = s.end(&pf, &store);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(store.path("session.json").exists(), "unrestored power mode must not be forgotten");
        pf.with(|st| st.fail.clear());
        assert!(recover(&pf, &store).is_empty());
        assert_eq!(pf.power_overlay().unwrap(), "00000000-0000-0000-0000-000000000000");
        assert!(!store.path("session.json").exists());
    }

    #[test]
    fn anticheat_access_denied_marks_protected_and_keeps_honest_result() {
        let (pf, cat, cfg, store) = setup();
        pf.with(|st| {
            st.fail
                .push("set_power_throttling:2=cannot change power throttling: Access is denied. (5)".into());
        });
        let s = Session::start(&pf, &cat, &cfg, &store, &mut PerGame::load(&store), game(Some(Genre::OpenWorld)), 2);
        let throttle = s.applied.iter().find(|a| a.tweak == "game_throttling_off").unwrap();
        assert!(throttle.result.is_err());
        assert!(throttle.protected);
        assert_eq!(throttle.note.as_deref(), Some("Protected by anti-cheat: left to Windows"));
        s.end(&pf, &store);
    }
}
