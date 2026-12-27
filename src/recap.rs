//! Latest local snapshot is deliberately outside comparison and trial history.
use crate::{frames::FrameStats, session::Session};
use serde::{Deserialize, Serialize};
pub const FILE: &str = "latest-session.json";
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recap {
    pub name: String,
    pub started: u64,
    pub seconds: u64,
    pub reason: String,
    pub frames: u64,
    pub fps: Option<f64>,
    pub low: Option<f64>,
    pub hitches: u64,
    pub actions: usize,
    pub quiet: u32,
    pub purges: u32,
    pub bursts: u32,
    pub summary: crate::performance::Summary,
    pub link: crate::link::Report,
    pub ram_start: Option<f64>,
    pub ram_end: Option<f64>,
    pub trial: bool,
}
pub fn cause(interrupted: Option<&'static str>, frames: Option<u64>) -> Option<&'static str> {
    interrupted.or(match frames {
        None => Some("capture-unavailable"),
        Some(0) => Some("capture-empty"),
        Some(1..=599) => Some("capture-short"),
        _ => None,
    })
}
impl Recap {
    pub fn build(s: &Session, stats: &FrameStats, reason: &str) -> Self {
        let seconds = s.started.elapsed().as_secs();
        Self {
            name: s.game.name.clone(),
            started: crate::license::now_secs().saturating_sub(seconds),
            seconds,
            reason: reason.into(),
            frames: stats.frames,
            fps: (stats.frames >= 60).then(|| stats.avg_fps()),
            low: (stats.frames >= 600).then(|| stats.low_fps(1.)),
            hitches: stats.stutters,
            actions: s.applied.iter().filter(|a| a.active).count()
                + usize::from(s.game_profile)
                + usize::from(s.network.state.contains("policies active")),
            quiet: s.quieted,
            purges: s.purges,
            bursts: s.bursts,
            summary: s.summary,
            link: s.link.report,
            ram_start: s.ram_start,
            ram_end: s.ram_end,
            trial: s.trial_number.is_some(),
        }
    }
    pub fn help(&self) -> &'static str {
        match self.reason.as_str() {
            "capture-unavailable" => "Windows frame capture could not start. Close other trace tools and restart LeanFPS.",
            "capture-empty" => {
                "No frame events for this process. Check that the game itself was detected. Try another renderer if supported."
            }
            "capture-short" => "Below 600 frames. Play longer and exit the game to save a benchmark.",
            "session-quit" => "LeanFPS closed during play. Keep it in the tray until the game exits.",
            "session-reset" => "Settings changed during play. Keep the same settings throughout your test.",
            "report-write-error" => "Could not save history. Check free space and folder permissions.",
            _ => "Saved while the game was open. Exit the game to finalize a benchmark.",
        }
    }
}
#[test]
fn partial_never_qualifies() {
    assert_eq!(cause(None, None), Some("capture-unavailable"));
    assert_eq!(cause(None, Some(0)), Some("capture-empty"));
    assert_eq!(cause(None, Some(599)), Some("capture-short"));
    assert_eq!(cause(None, Some(600)), None);
    assert_eq!(cause(Some("session-quit"), Some(60000)), Some("session-quit"));
}
