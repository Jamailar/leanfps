//! Local, opt-in comparison of published requirements. Never infer a board from a driver name.
use super::*;
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Deserialize)]
struct Part {
    name: String,
    url: String,
    #[serde(default)]
    guide: String,
    #[serde(default)]
    watts: u32,
    #[serde(default)]
    family: u8,
    #[serde(default)]
    dim: [u32; 4],
    #[serde(default)]
    pin: u32,
    #[serde(default)]
    cpu: String,
    #[serde(default)]
    warning: String,
    #[serde(default)]
    note: String,
}
type Parts = BTreeMap<String, Part>;
#[derive(Deserialize)]
struct CatalogData {
    checked: String,
    gpu: Parts,
    psu: Parts,
    cable: Parts,
    extra: Parts,
    family: String,
    shift: String,
}
fn catalog() -> &'static CatalogData {
    static DATA: OnceLock<CatalogData> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/compatibility.json"))
            .expect("tested hardware catalog")
    })
}
#[derive(Default)]
pub(super) struct Checker {
    gpu: String,
    psu: String,
    cable: String,
    extra: String,
    cpu: bool,
    ports: bool,
    space: [String; 5],
}
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
enum State {
    Match,
    Check,
    Miss,
}
use State::*;
type Finding = (State, String);
fn overall(rows: &[Finding]) -> State {
    if rows.iter().any(|r| r.0 == Miss) {
        Miss
    } else if rows.iter().all(|r| r.0 == Match) {
        Match
    } else {
        Check
    }
}
fn pick(ui: &mut Ui, title: &str, parts: &Parts, id: &mut String) -> bool {
    ui.small(title);
    let before = id.clone();
    let label = parts
        .get(id)
        .map(|p| p.name.as_str())
        .unwrap_or(if id == "other" {
            "Other / unsure"
        } else if title == "Accessory" {
            "None"
        } else {
            "Choose exact model"
        });
    egui::ComboBox::from_id_salt(title)
        .width(ui.available_width())
        .selected_text(label)
        .show_ui(ui, |ui| {
            if title == "Accessory" {
                ui.selectable_value(id, String::new(), "None");
            }
            for (key, p) in parts {
                ui.selectable_value(id, key.clone(), &p.name);
            }
            ui.selectable_value(id, "other".into(), "Other / unsure");
        });
    before != *id
}
impl Checker {
    fn evaluate(&self, d: &CatalogData) -> [Finding; 4] {
        let gpu = d
            .gpu
            .get(&self.gpu)
            .filter(|g| !g.url.is_empty() && (g.cpu.is_empty() || !g.guide.is_empty()));
        let psu = d.psu.get(&self.psu).filter(|p| !p.url.is_empty());
        let cable = d.cable.get(&self.cable).filter(|c| !c.url.is_empty());
        let power = match (gpu, psu) {
            (Some(g), _) if self.gpu == "5090" => (
                if psu.is_some_and(|p| p.watts < 850) {
                    Miss
                } else {
                    Check
                },
                g.warning.clone(),
            ),
            (Some(g), Some(p)) => {
                let msg = format!("{} W supply / {} W recommendation.", p.watts, g.watts);
                if p.watts < g.watts {
                    (Miss, msg)
                } else if !self.cpu || g.cpu.is_empty() {
                    (
                        Check,
                        format!("{msg} Confirm your system load with the manufacturer."),
                    )
                } else {
                    (Match, msg)
                }
            }
            (Some(g), None) => (
                Check,
                format!("{} W reference. Check the PSU label.", g.watts),
            ),
            _ => (Check, "Choose the exact board, including edition.".into()),
        };
        let family = match (psu, cable) {
            (Some(p), Some(c))
                if !d.family.is_empty()
                    && [4, 5].contains(&p.family)
                    && [4, 5].contains(&c.family) =>
            {
                let msg = format!("Corsair Type {} PSU / Type {} cable.", p.family, c.family);
                if p.family == c.family {
                    (Match, msg)
                } else {
                    (Miss, format!("{msg} Do not mix families."))
                }
            }
            _ => (
                Check,
                "Verify both part numbers. Do not assume modular cables interchange.".into(),
            ),
        };
        let plug = match (gpu, cable) {
            _ if family.0 == Miss => (Miss, "PSU end does not fit.".into()),
            (Some(g), _) if !g.warning.is_empty() => (Check, g.warning.clone()),
            (Some(g), Some(c))
                if family.0 == Match && self.extra.is_empty() && self.ports && g.pin > 0 =>
            {
                (
                    if c.watts >= g.pin { Match } else { Miss },
                    format!(
                        "2 PSU outputs to one 16-pin. {} W cable / {} W required.",
                        c.watts, g.pin
                    ),
                )
            }
            _ => (
                Check,
                "Confirm both PSU outputs and a documented direct cable path.".into(),
            ),
        };
        let fit = if let Some(g) = gpu {
            let [l, w, h, gap] = g.dim;
            let shift = psu.is_some_and(|p| p.family == 5);
            let req = [l, w, h, gap, if shift { 30 } else { 0 }];
            let mut complete = gap > 0
                && psu.is_some()
                && self.extra.is_empty()
                && (!shift || !d.shift.is_empty());
            let mut short = false;
            for (s, n) in self.space.iter().zip(req) {
                if n > 0 {
                    match s.trim().parse::<u32>() {
                        Ok(x) if x > 0 => short |= x < n,
                        _ => complete = false,
                    }
                }
            }
            let mut msg = format!("Allow {l} × {w} × {h} mm.");
            if gap > 0 {
                msg.push_str(&format!(" Plus {gap} mm for cable."));
            } else {
                msg.push_str(" Confirm cable clearance.");
            }
            if shift {
                msg.push_str(" SHIFT needs 30 mm side space.");
            }
            if !self.extra.is_empty() {
                msg.push(' ');
                msg.push_str(
                    d.extra
                        .get(&self.extra)
                        .map(|p| p.note.as_str())
                        .unwrap_or("Verify accessory dimensions."),
                );
            }
            (
                if short {
                    Miss
                } else if complete {
                    Match
                } else {
                    Check
                },
                msg,
            )
        } else {
            (Check, "Check the card drawing and case limits.".into())
        };
        [power, plug, family, fit]
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.collapsing("GPU, PSU & cable compatibility", |ui| self.controls(ui));
    }
    fn controls(&mut self, ui: &mut Ui) {
        let d = catalog();
        ui.small("Local check only. Match printed part numbers. Unknown parts stay unverified.");
        let mut changed = pick(ui, "Graphics card", &d.gpu, &mut self.gpu);
        changed |= pick(ui, "Corsair power supply", &d.psu, &mut self.psu);
        changed |= pick(ui, "Direct cable", &d.cable, &mut self.cable);
        changed |= pick(ui, "Accessory", &d.extra, &mut self.extra);
        if changed {
            self.cpu = false;
            self.ports = false;
            self.space = Default::default();
        }
        if let Some(g) = d.gpu.get(&self.gpu).filter(|g| !g.cpu.is_empty()) {
            ui.checkbox(
                &mut self.cpu,
                format!("Matches Ryzen 9 {} reference system", g.cpu),
            );
        }
        ui.checkbox(&mut self.ports, "Two specified 8-pin PSU outputs available");
        ui.collapsing("Available clearance in mm", |ui| {
            for (i, label) in [
                "Card length",
                "Card width",
                "Card thickness",
                "Extra cable room",
                "SHIFT side gap",
            ]
            .iter()
            .enumerate()
            {
                if i == 4 && self.psu != "0252" {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.space[i]).desired_width(60.));
                    ui.label(*label);
                });
            }
        });
        let rows = self.evaluate(d);
        let p = pal(ui);
        let status = |s| match s {
            Match => ("Meets checked conditions", p.accent),
            Miss => ("Mismatch", p.bad),
            Check => ("Confirm", p.warn),
        };
        let (title, color) = status(overall(&rows));
        ui.colored_label(color, RichText::new(title).strong());
        for (label, (s, msg)) in ["Power", "Connector", "Cable", "Fit"].iter().zip(rows) {
            let (name, c) = status(s);
            ui.colored_label(c, format!("{label} · {name}"));
            ui.small(msg);
        }
        ui.small("Published limits only. Verify actual fit and system load before use. No safety guarantee.");
        ui.collapsing(format!("Manufacturer sources · {}", d.checked), |ui| {
            for part in [
                d.gpu.get(&self.gpu),
                d.psu.get(&self.psu),
                d.cable.get(&self.cable),
                d.extra.get(&self.extra),
            ]
            .into_iter()
            .flatten()
            {
                if ui.link(&part.name).clicked() {
                    open_url(&part.url);
                }
                if !part.guide.is_empty() && ui.link("NVIDIA user guide").clicked() {
                    open_url(&part.guide);
                }
            }
            if ui.link("Corsair cable families").clicked() {
                open_url(&d.family);
            }
            if self.psu == "0252" && ui.link("SHIFT clearance").clicked() {
                open_url(&d.shift);
            }
        });
        ui.small("Only listed direct cables are checked. Adapters and third-party assemblies need manufacturer review.");
        if ui.link("Open web checker").clicked() {
            open_url("https://leanfps.com/gpu-psu-compatibility-checker/");
        }
        if ui.button("Reset parts").clicked() {
            *self = Self::default();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parts() {
        let d = catalog();
        let mut c = Checker {
            gpu: "5080".into(),
            psu: "0200".into(),
            cable: "0284".into(),
            ports: true,
            cpu: true,
            space: ["304", "137", "61", "36", ""].map(String::from),
            ..Default::default()
        };
        assert_eq!(overall(&c.evaluate(d)), Match);
        c.cable = "0427".into();
        assert_eq!(overall(&c.evaluate(d)), Miss);
        c.psu = "0252".into();
        assert_eq!(overall(&c.evaluate(d)), Check);
        c.space[4] = "30".into();
        assert_eq!(overall(&c.evaluate(d)), Match);
        c.extra = "normal".into();
        assert_eq!(overall(&c.evaluate(d)), Check);
        c.space[0] = "303".into();
        assert_eq!(overall(&c.evaluate(d)), Miss);
        c.gpu = "5090".into();
        assert_eq!(c.evaluate(d)[0].0, Check);
        c.gpu = "5070".into();
        assert_eq!(c.evaluate(d)[1].0, Check);
        c.gpu = "other".into();
        assert_eq!(overall(&c.evaluate(d)), Check);
    }
}
