//! User settings and license tier.

use crate::catalog::{Genre, Tweak};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const TRIAL_SESSIONS: u32 = 3;
pub const PRICE: &str = "$19";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub probe_ip:String,
    pub adaptive:bool,
    pub cool:bool,
    pub cloud_mbps: u32,
    pub usage_events: bool,
    pub report_notifications: bool,
    pub preset: String,
    /// Tweaks the user switched away from the preset.
    pub overrides: BTreeMap<String, bool>,
    /// Genre the user picked for a game, by lower-case exe file name.
    pub user_genres: HashMap<String, Genre>,
    /// Apps the user confirmed are / are not games, by lower-case exe file name.
    pub confirmed_games: HashSet<String>,
    pub not_games: HashSet<String>,
    /// Settled trial runs, including credits used in earlier versions.
    pub trial_seen:u32,
    pub trial_minutes:f64,
    pub trial_actions:u32,
    pub trial_last:u64,
    pub no_prompts:bool,
    pub weekly_seen:u64,
    pub sessions_played: u32,
    /// A verified Pro license is on this PC (`license.json`, checked in `license`). Never
    /// saved: it is worked out again from the signed file on every start.
    #[serde(skip)]
    pub pro: bool,
    pub first_run_done: bool,
    pub always_on_top: bool,
    /// Closing the window keeps LeanFPS running in the tray.
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    /// "system", "light" or "dark".
    pub theme: String,
    /// The main window lists every optimization, not just the preset picker.
    pub show_all_settings: bool,
    /// The main switch is off: nothing is applied and every change is undone, but the preset
    /// and the user's own choices are kept for when it goes back on.
    pub paused: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            probe_ip:String::new(),
            adaptive:false,
            cool:false,
            cloud_mbps: 0,
            usage_events: false,
            report_notifications: false,
            preset: "recommended".into(),
            overrides: BTreeMap::new(),
            user_genres: HashMap::new(),
            confirmed_games: HashSet::new(),
            not_games: HashSet::new(),
            trial_seen:0,trial_minutes:0.,trial_actions:0,trial_last:0,no_prompts:false,weekly_seen:0,
            sessions_played: 0,
            pro: false,
            first_run_done: false,
            always_on_top: false,
            close_to_tray: true,
            start_with_windows: false,
            theme: "system".into(),
            show_all_settings: false,
            paused: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Free,
    Trial { left: u32 },
    Pro,
}

impl Config {
    pub fn wants(&self, t: &Tweak) -> bool {
        self.overrides.get(&t.id).copied().unwrap_or_else(|| t.in_preset(&self.preset))
    }

    pub fn is_custom(&self) -> bool {
        !self.overrides.is_empty()
    }

    pub fn set_preset(&mut self, preset: &str) {
        self.preset = preset.into();
        self.overrides.clear();
    }

    pub fn set_wanted(&mut self, t: &Tweak, on: bool) {
        if t.in_preset(&self.preset) == on {
            self.overrides.remove(&t.id);
        } else {
            self.overrides.insert(t.id.clone(), on);
        }
    }

    pub fn prefs(&self) -> crate::games::Prefs {
        crate::games::Prefs { genres: self.user_genres.clone(), confirmed: self.confirmed_games.clone(), rejected: self.not_games.clone() }
    }

    pub fn enabled(&self) -> bool {
        self.first_run_done && !self.paused && (self.preset != "none" || self.overrides.values().any(|v| *v))
    }

    pub fn counts_for_trial(&self) -> bool {
        self.enabled() && matches!(self.tier(), Tier::Trial { .. })
    }

    pub fn tier(&self) -> Tier {
        if self.pro {
            Tier::Pro
        } else if self.sessions_played < TRIAL_SESSIONS {
            Tier::Trial { left: TRIAL_SESSIONS - self.sessions_played }
        } else {
            Tier::Free
        }
    }

    /// Wanted, allowed by the current tier, and the main switch is on.
    pub fn active(&self, t: &Tweak) -> bool {
        self.enabled() && self.wants(t) && (!t.pro || self.tier() != Tier::Free)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    #[test]
    fn overrides_and_tiers() {
        let cat = Catalog::builtin();
        let mut c = Config { first_run_done: true, ..Config::default() };
        let dvr = cat.get("game_dvr_off").unwrap();
        let hags = cat.get("hags_on").unwrap();
        assert!(c.wants(dvr) && !c.wants(hags));
        c.set_wanted(hags, true);
        c.set_wanted(dvr, true);
        assert!(c.is_custom());
        assert_eq!(c.overrides.len(), 1, "matching the preset is not an override");
        assert_eq!(c.tier(), Tier::Trial { left: 3 });
        assert!(c.active(hags));
        c.sessions_played = 3;
        assert_eq!(c.tier(), Tier::Free);
        assert!(!c.active(hags), "pro tweak inactive on free tier");
        assert!(c.active(dvr));
        c.pro = true;
        assert_eq!(c.tier(), Tier::Pro);
        assert!(c.active(hags));
        let saved = serde_json::to_string(&c).unwrap();
        assert!(!serde_json::from_str::<Config>(&saved).unwrap().pro, "Pro is never read from the settings file");
        c.set_preset("competitive");
        assert!(!c.is_custom());
        c.set_wanted(hags, true);
        c.paused = true;
        assert!(!c.active(dvr) && !c.active(hags), "main switch off: nothing is active");
        assert!(c.wants(dvr) && c.wants(hags), "but the choices are kept");
        c.paused = false;
        assert!(c.active(hags) && c.is_custom());
    }
}

impl Config {
    #[cfg(windows)]
    pub fn event(&self, name: &'static str) {
        if !self.usage_events {
            return;
        }
        static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else { return };
        let sid = RUN.get_or_init(|| format!("desktop-{}", now.as_nanos()));
        let body = serde_json::json!({"sid": sid, "events": [{
            "type":"event", "name": name, "path":"/desktop/", "t":now.as_millis()
        }]}).to_string();
        let _ = std::thread::Builder::new().spawn(move || {
            let _ = crate::platform::win::https_post_json(
                &format!("{}/analytics/collect", crate::license::API_BASE), &body);
        });
    }

    #[cfg(not(windows))]
    pub fn event(&self, _: &'static str) {}
}

#[test]
fn paused_run_preserves_the_last_trial() {
    let mut cfg = Config { first_run_done: true, paused: true, sessions_played: TRIAL_SESSIONS - 1, ..Config::default() };
    assert!(!cfg.counts_for_trial());
    assert!(!cfg.usage_events);
    cfg.paused = false;
    assert!(cfg.counts_for_trial());
    cfg.sessions_played += 1;
    assert!(!cfg.counts_for_trial());
}
