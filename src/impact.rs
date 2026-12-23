//! Local measured differences. Never infer a saving from a tweak count.
use crate::frames::Record;

pub struct Row {
    pub name: &'static str,
    pub values: String,
    pub change: String,
    pub direction: i8,
    pub pair: [f64; 2],
}
impl Row {
    fn new(name: &'static str, a: f64, z: f64, unit: &str, better: i8) -> Self {
        let absolute = (z - a) * 10.;
        let direction = if absolute.round() == 0. {
            0
        } else if z > a {
            better
        } else {
            -better
        };
        let change = if absolute.round() == 0. {
            "~0".into()
        } else if unit == "%" {
            format!("{:+.1} pp", z - a)
        } else if a > 0. {
            format!("{:+.1}%", 100. * (z - a) / a)
        } else {
            format!("{:+.1}", z - a)
        };
        Self {
            name,
            values: format!("{a:.1} → {z:.1} {unit}"),
            change,
            direction,
            pair: [a, z],
        }
    }
}

pub fn rows(b: &Record, r: &Record) -> Vec<Row> {
    let mut out = vec![
        Row::new("1% low", b.low1_fps, r.low1_fps, "FPS", 1),
        Row::new("Stutters/min", b.stutters_per_min(), r.stutters_per_min(), "", -1),
        Row::new("Average", b.avg_fps, r.avg_fps, "FPS", 1),
        Row::new("0.1% low", b.low01_fps, r.low01_fps, "FPS", 1),
    ];
    let mut pair = |name, a: Option<f64>, z: Option<f64>, unit, better| {
        if let (Some(x), Some(y)) = (a, z) {
            out.push(Row::new(name, x, y, unit, better))
        }
    };
    let p99 = |x: &Record| (x.low1_fps > 1000. / 249.95).then(|| 1000. / x.low1_fps);
    pair("P99 frame", p99(b), p99(r), "ms", -1);
    let (a, z) = (b.summary.average(), r.summary.average());
    pair("Free RAM", a.available_mb, z.available_mb, "MB", 0);
    pair("PC CPU", a.cpu, z.cpu, "%", 0);
    pair("PC RAM", a.ram, z.ram, "%", 0);
    pair("TCP retries/s", a.retry, z.retry, "", 0);
    if [b, r]
        .iter()
        .all(|x| x.link.reference && x.link.attempts.saturating_sub(x.link.missed) >= 5)
    {
        pair("Probe RTT", b.link.avg(), r.link.avg(), "ms", -1);
        pair("Probe jitter", b.link.jitter(), r.link.jitter(), "ms", -1);
        pair("No reply", b.link.loss(), r.link.loss(), "%", -1);
    }
    out
}
pub fn headline(rows: &[Row]) -> &'static str {
    let core = &rows[..4];
    match (core.iter().any(|r| r.direction > 0), core.iter().any(|r| r.direction < 0)) {
        (true, false) => "Frame metrics improved",
        (false, true) => "Frame metrics worsened",
        (true, true) => "Mixed frame results",
        _ => "Similar frame results",
    }
}
pub const NOTE:&str="Compare the same scene, cap and graphics settings. PC load includes all apps. Probe = 1.1.1.1, not game traffic. Other changes can affect results.";
pub fn text(b: &Record, r: &Record) -> String {
    let data = rows(b, r);
    let mut s = format!(
        "{} · {}\nOff {:.1} min → On {:.1} min",
        r.name,
        headline(&data),
        b.minutes,
        r.minutes
    );
    for x in data {
        s.push_str(&format!("\n{}  {}  {}", x.name, x.values, x.change));
    }
    format!("{s}\n{NOTE}")
}
#[test]
fn deltas_are_directional_and_optional() {
    let mut b = Record::from_stats("game", "Game", 1, &Default::default(), 0);
    b.low1_fps = 50.;
    b.minutes = 1.;
    b.stutters = 4;
    let mut r = b.clone();
    r.minutes = 2.;
    r.low1_fps = 40.;
    let d = rows(&b, &r);
    assert_eq!(headline(&d), "Mixed frame results");
    assert_eq!(d[1].change, "-50.0%");
    assert_eq!(d[4].values, "20.0 → 25.0 ms");
    assert_eq!(d.len(), 5);
    b.stutters = 0;
    assert_eq!(rows(&b, &r)[1].change, "+2.0");
    assert_eq!(headline(&rows(&b, &r)), "Frame metrics worsened");
    assert_eq!(headline(&rows(&r, &b)), "Frame metrics improved");
    assert_eq!(headline(&rows(&r, &r)), "Similar frame results");
}

#[test]
fn resources_only_when_both_sessions_sampled() {
    let mut b = Record::from_stats("game", "Game", 1, &Default::default(), 0);
    let mut r = b.clone();
    let mut sample = crate::performance::Sample {
        available_mb: Some(1000.),
        ..Default::default()
    };
    b.summary.add(sample);
    assert!(!text(&b, &r).contains("Free RAM"));
    sample.available_mb = Some(1200.);
    r.summary.add(sample);
    assert!(text(&b, &r).contains("1000.0 → 1200.0 MB"));
    assert!(!text(&b, &r).contains("Probe RTT"));
}
