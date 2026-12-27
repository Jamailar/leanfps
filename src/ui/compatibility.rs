//! Local, opt-in comparison of published requirements. Never infer a board from a driver name.
use super::*;
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Deserialize, Default)]
#[serde(default)]
struct Part {
    model: String,
    chip: String,
    brand: String,
    socket: u8,
    direct: bool,
    native: bool,
    angled: bool,
    fixed: bool,
    shift: bool,
    side: u32,
    length: u32,
    front: u32,
    name: String,
    url: String,
    guide: String,
    watts: u32,
    family: u8,
    dim: [u32; 4],
    pin: u32,
    cpu: String,
    warning: String,
    note: String,
}
type Parts = BTreeMap<String, Part>;
#[derive(Deserialize)]
struct CatalogData {
    checked: String,
    gpu: Parts,
    psu: Parts,
    cable: Parts,
    cases: Parts,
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
#[derive(Default, Deserialize, serde::Serialize)]
#[serde(default)]
pub(super) struct Checker {
    #[serde(skip)]
    notice: String,
    #[serde(skip)]
    saved: Option<bool>,
    gpu: String,
    psu: String,
    cable: String,
    case: String,
    #[serde(skip)]
    front: bool,
    extra: String,
    #[serde(skip)]
    cpu: bool,
    #[serde(skip)]
    ports: bool,
    #[serde(skip)]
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

use crate::platform::HardwareInfo;
fn gpu_rank(g: &Part, h: &HardwareInfo) -> u8 {
    let mut best = 0;
    for (label, mb, vendor) in &h.inventory.adapters {
        let label = label.to_ascii_uppercase();
        if label.contains("LAPTOP") || label.contains("MAX-Q") {
            continue;
        }
        let Some((_, suffix)) = label.split_once("RTX ") else {
            continue;
        };
        let mut words = suffix.split_whitespace();
        let Some(base) = words.next() else { continue };
        let mut chip = base.to_string();
        for word in words.take_while(|v| matches!(*v, "TI" | "SUPER")) {
            chip.push(' ');
            chip.push_str(word);
        }
        if chip != g.chip.to_ascii_uppercase() {
            continue;
        }
        let brand = matches!(
            (*vendor, g.brand.as_str()),
            (0x1462, "MSI") | (0x1458, "Gigabyte")
        );
        let memory = g.name.split_whitespace().any(|v| {
            v.strip_suffix('G')
                .and_then(|x| x.parse::<u64>().ok())
                .is_some_and(|x| x == (*mb + 512) / 1024)
        });
        best = best.max(1 + 2 * u8::from(brand) + u8::from(memory));
    }
    best
}
fn pick(
    ui: &mut Ui,
    title: &str,
    parts: &Parts,
    id: &mut String,
    rank: impl Fn(&Part) -> u8,
) -> bool {
    ui.small(title);
    let before = id.clone();
    let blank = if title == "Accessory" {
        "None"
    } else if title == "Case" {
        "Manual measurements"
    } else {
        "Choose exact model"
    };
    let label = parts
        .get(id)
        .map(|p| p.name.as_str())
        .unwrap_or(if id == "other" {
            "Other / unsure"
        } else {
            blank
        });
    egui::ComboBox::from_id_salt(title)
        .width(ui.available_width())
        .truncate()
        .selected_text(label)
        .show_ui(ui, |ui| {
            ui.set_max_width(360.);
            let mut query = ui
                .data(|d| d.get_temp::<String>(ui.id().with(title)))
                .unwrap_or_default();
            let input = ui.add(
                egui::TextEdit::singleline(&mut query).hint_text("Filter by model or part number"),
            );
            if input.changed() {
                let q = ui.id().with(title);
                ui.data_mut(|d| d.insert_temp(q, query.clone()));
            }
            ui.selectable_value(id, String::new(), blank);
            let filter = query.to_ascii_lowercase();
            let mut options: Vec<_> = parts
                .iter()
                .filter(|(_, p)| {
                    format!("{} {}", p.name, p.model)
                        .to_ascii_lowercase()
                        .contains(&filter)
                })
                .map(|(k, p)| (std::cmp::Reverse(rank(p)), &p.name, k, p))
                .collect();
            options.sort_by_key(|o| (o.0, o.1));
            let mut last = None;
            for (std::cmp::Reverse(score), name, k, p) in options {
                let suggested = score > 0;
                if last != Some(suggested) {
                    ui.small(if suggested {
                        "Detected candidates · verify the label"
                    } else {
                        "All other models"
                    });
                    last = Some(suggested);
                }
                ui.selectable_value(id, k.clone(), name)
                    .on_hover_text(&p.model);
            }
            ui.selectable_value(id, "other".into(), "Other / unsure");
        });
    before != *id
}
fn cpu_matches(cpu: &str, target: &str) -> bool {
    !target.is_empty()
        && cpu
            .to_ascii_uppercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .windows(3)
            .any(|v| v == ["RYZEN", "9", target])
}
fn cable_state(p: &Part, c: &Part) -> State {
    if p.fixed {
        return Miss;
    }
    if c.native {
        return Check;
    }
    match (p.family, c.family) {
        (4, 5) | (5, 4) => Miss,
        (4, 4) | (5, 5) | (6, 6) => Match,
        _ => Check,
    }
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
            (Some(p), Some(c)) if !d.family.is_empty() => {
                let st = cable_state(p, c);
                let msg = if p.fixed {
                    "Fixed leads. This modular replacement cannot attach.".to_owned()
                } else if c.native {
                    "Verify a native PSU port and the exact cable with its maker.".to_owned()
                } else if p.family == 6 && c.family == 6 {
                    "Seasonic VERTEX and specified dual 8-pin 90° cable. Verify orientation."
                        .to_owned()
                } else if st == Check {
                    "No verified family pairing. Do not mix modular cables.".to_owned()
                } else {
                    format!("Corsair Type {} PSU / Type {} cable.", p.family, c.family)
                };
                (st, msg)
            }
            _ => (Check, "Check both part numbers on the labels.".into()),
        };
        let plug = match (gpu, cable) {
            (Some(g), Some(_)) if g.socket == 8 => (
                Miss,
                "This board takes an 8-pin input. The selected cable ends in 16 pins.".into(),
            ),
            _ if family.0 == Miss => (Miss, "PSU end does not fit.".into()),
            (Some(g), _) if !g.warning.is_empty() => {
                (Check, format!("{}-pin input. {}", g.socket, g.warning))
            }
            (Some(g), Some(c))
                if family.0 == Match
                    && c.direct
                    && !c.angled
                    && c.watts > 0
                    && self.extra.is_empty()
                    && self.ports
                    && g.pin > 0 =>
            {
                (
                    if c.watts >= g.pin { Match } else { Miss },
                    format!(
                        "Two PSU outputs to 16-pin. {} W cable / {} W minimum.",
                        c.watts, g.pin
                    ),
                )
            }
            (Some(g), _) => (
                Check,
                format!(
                    "{}-pin input. Confirm the PSU outputs, rating and cable path.",
                    g.socket
                ),
            ),
            _ => (Check, "Select the exact board and direct cable.".into()),
        };
        let fit = if let Some(g) = gpu {
            let [l, w, h, gap] = g.dim;

            let case = d.cases.get(&self.case).filter(|p| !p.url.is_empty());
            let side = psu.map_or(0, |p| p.side);
            let max = case.map(|p| {
                if self.front && p.front > 0 {
                    p.front
                } else {
                    p.length
                }
            });
            let mut complete = gap > 0
                && psu.is_some_and(|p| !p.shift || p.side > 0 && !d.shift.is_empty())
                && self.extra.is_empty()
                && cable.is_some_and(|c| c.direct && !c.angled && !c.native)
                && self.case != "other";
            let mut short = max.is_some_and(|n| l > n);
            for (s, n) in self.space.iter().zip([l, w, h, gap, side]) {
                if n == 0 {
                    continue;
                }
                match s.parse::<u32>() {
                    Ok(x) if x < 100000 && s.bytes().all(|b| b.is_ascii_digit()) => short |= x < n,
                    _ => complete = false,
                }
            }
            let mut msg = format!("Allow {l} × {w} × {h} mm. ");
            if let Some(limit) = max {
                msg.push_str(&format!(
                    "Case limit {limit} mm. Confirm usable length after fans and radiators. "
                ));
            }
            if let Some(p) = case {
                msg.push_str(&p.note);
            }
            if gap > 0 {
                msg.push_str(&format!(" Plus {gap} mm for cable."));
            } else {
                msg.push_str(" Confirm cable clearance.");
            }
            if side > 0 {
                msg.push_str(" SHIFT needs 30 mm side space.");
            } else if psu.is_some_and(|p| p.shift) {
                msg.push_str(" Confirm SHIFT side space.");
            }
            if cable.is_some_and(|c| c.angled) {
                msg.push_str(" Verify plug orientation.");
            }
            if short {
                msg.push_str(" Clearance below requirement.");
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

    pub(super) fn show(&mut self, ui: &mut Ui, hw: Option<&HardwareInfo>, store: &Store) {
        ui.collapsing("GPU, PSU & cable compatibility", |ui| {
            self.controls(ui, hw, store)
        });
    }
    fn controls(&mut self, ui: &mut Ui, hw: Option<&HardwareInfo>, store: &Store) {
        let d = catalog();
        ui.small("Local only. Detected candidates come first. Confirm the exact board and printed labels, or choose an upgrade.");
        let inv = hw.map(|h| &h.inventory);
        if let Some(i) = inv {
            if !i.cpu.is_empty() {
                ui.label(&i.cpu);
            }
            for (name, mb, _) in &i.adapters {
                ui.small(format!("{name} · {mb} MB dedicated"));
            }
            for s in [&i.system, &i.board, &i.chassis] {
                if !s.is_empty() {
                    ui.small(s);
                }
            }
            if i.supplies.is_empty() {
                ui.small("No PSU model from firmware. Check the PSU label.");
            }
            for (s, w) in &i.supplies {
                ui.small(format!(
                    "Firmware PSU hint: {s} {}",
                    if *w > 0 {
                        format!("{w} W")
                    } else {
                        String::new()
                    }
                ));
            }
        }
        const FILE: &str = "compatibility-parts.json";
        if *self.saved.get_or_insert_with(|| store.path(FILE).is_file()) {
            ui.horizontal(|ui| {
                if ui.button("Use saved parts").clicked() {
                    if let Some(saved) = store.load::<Checker>(FILE) {
                        *self = saved;
                        self.notice =
                            "Saved selections loaded. Confirm labels and measurements again."
                                .into();
                    } else {
                        self.notice = "Saved parts could not be read.".into();
                    }
                }
                if ui.button("Forget saved parts").clicked() {
                    store.remove(FILE);
                    self.saved = None;
                    self.notice = if store.path(FILE).exists() {
                        "Could not remove saved parts."
                    } else {
                        "Saved parts removed."
                    }
                    .into();
                }
            });
        }
        if let Some(i) = inv {
            if self.psu.is_empty() && i.supplies.len() == 1 {
                let (s, w) = &i.supplies[0];
                if let Some((k, p)) = d.psu.iter().find(|(_, p)| {
                    !p.model.is_empty()
                        && p.model.eq_ignore_ascii_case(s)
                        && (*w == 0 || p.watts == *w as u32)
                }) {
                    if ui.button(format!("Confirm {}", p.name)).clicked() {
                        self.psu = k.clone();
                        self.ports = false;
                        self.space[4].clear();
                    }
                }
            }
            if self.case.is_empty() {
                if let Some((k, p)) = d
                    .cases
                    .iter()
                    .find(|(_, p)| !p.model.is_empty() && p.model.eq_ignore_ascii_case(&i.chassis))
                {
                    if ui.button(format!("Confirm {}", p.name)).clicked() {
                        self.case = k.clone();
                        self.front = false;
                        self.space = Default::default();
                    }
                }
            }
        }
        let old_gpu = self.gpu.clone();
        let gpu_changed = pick(ui, "Graphics card", &d.gpu, &mut self.gpu, |g| {
            hw.map_or(0, |h| gpu_rank(g, h))
        });
        let psu_changed = pick(ui, "Power supply", &d.psu, &mut self.psu, |p| {
            u8::from(
                !p.model.is_empty()
                    && inv.is_some_and(|i| {
                        i.supplies
                            .iter()
                            .any(|(s, _)| s.eq_ignore_ascii_case(&p.model))
                    }),
            )
        });
        let psu = d.psu.get(&self.psu);
        let cable_changed = pick(ui, "Direct cable", &d.cable, &mut self.cable, |_| 0);
        let case_changed = pick(ui, "Case", &d.cases, &mut self.case, |p| {
            u8::from(
                !p.model.is_empty()
                    && inv.is_some_and(|i| i.chassis.eq_ignore_ascii_case(&p.model)),
            )
        });
        if case_changed {
            self.front = false;
            self.space = Default::default();
        }
        if psu_changed {
            self.space[4].clear();
        }
        if gpu_changed || psu_changed || cable_changed {
            self.ports = false;
        }
        if gpu_changed {
            self.cpu = false;
            if !old_gpu.is_empty() {
                self.space[3].clear();
            }
        }
        if let Some(p) = d.cases.get(&self.case) {
            ui.small(format!("{} · up to {} mm", p.model, p.length));
            if p.front > 0
                && ui
                    .checkbox(
                        &mut self.front,
                        format!("Front radiator · {} mm limit", p.front),
                    )
                    .changed()
            {
                self.space[0].clear();
            }
        }
        pick(ui, "Accessory", &d.extra, &mut self.extra, |_| 0);
        if let Some(g) = d.gpu.get(&self.gpu).filter(|g| !g.cpu.is_empty()) {
            let detected = inv.is_some_and(|i| cpu_matches(&i.cpu, &g.cpu));
            ui.checkbox(
                &mut self.cpu,
                if detected {
                    "Reference CPU detected. Confirm remaining system load matches.".to_owned()
                } else {
                    format!("Matches Ryzen 9 {} reference system", g.cpu)
                },
            );
        }
        if d.cable.get(&self.cable).is_some_and(|c| c.direct) {
            ui.checkbox(&mut self.ports, "Two specified 8-pin PSU outputs available");
        }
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
                if i == 4 && !psu.is_some_and(|p| p.side > 0) {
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
                d.cases.get(&self.case),
            ]
            .into_iter()
            .flatten()
            {
                if ui.link(&part.name).clicked() {
                    open_url(&part.url);
                }
                if !part.guide.is_empty() && ui.link("Additional manufacturer notes").clicked() {
                    open_url(&part.guide);
                }
            }
            if ui.link("Corsair cable families").clicked() {
                open_url(&d.family);
            }
            if psu.is_some_and(|p| p.side > 0) && ui.link("SHIFT clearance").clicked() {
                open_url(&d.shift);
            }
        });
        ui.small("Only listed direct cables are checked. Adapters and third-party assemblies need manufacturer review.");
        if ui.link("Open web checker").clicked() {
            open_url("https://leanfps.com/gpu-psu-compatibility-checker/");
        }
        if ui.button("Save selected parts on this PC").clicked() {
            self.notice = if store.save(FILE, &*self).is_ok() {
                "Saved part selections only. Measurements and confirmations stay temporary."
            } else {
                "Could not save parts."
            }
            .into();
            self.saved = None;
        }
        if !self.notice.is_empty() {
            ui.small(&self.notice);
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
    fn hardware_and_catalog() {
        let d = catalog();
        assert!(
            d.psu.len() >= 50 && d.cable.len() >= 20 && d.gpu.len() >= 50 && d.cases.len() >= 30
        );
        let mut h = HardwareInfo::default();
        h.inventory
            .adapters
            .push(("NVIDIA GeForce RTX 5070 Ti".into(), 16384, 0x1462));
        assert_eq!(gpu_rank(&d.gpu["5070"], &h), 0);
        assert_eq!(gpu_rank(&d.gpu["5070-ti-16g-ventus-3x-oc"], &h), 4);
        h.inventory.adapters[0].0.push_str(" Laptop GPU");
        assert_eq!(gpu_rank(&d.gpu["5070-ti-16g-ventus-3x-oc"], &h), 0);
        assert!(!cpu_matches("AMD Ryzen 9 9950X3D", "9950X"));
        assert!(cpu_matches("AMD Ryzen 9 9950X 16-Core Processor", "9950X"));
        let mut c = Checker {
            gpu: "5090-32g-suprim-soc".into(),
            case: "north".into(),
            ..Default::default()
        };
        assert_eq!(c.evaluate(d)[3].0, Miss);
        c.gpu = "5060-8g-ventus-2x-oc".into();
        c.cable = "0284".into();
        assert_eq!(c.evaluate(d)[1].0, Miss);
        for p in d.psu.values() {
            for c in d.cable.values() {
                if p.fixed || p.family != c.family || p.family == 0 {
                    assert_ne!(cable_state(p, c), Match);
                }
            }
        }
    }
    #[test]
    fn selections_only() {
        let s = Checker {
            gpu: "5080".into(),
            psu: "0200".into(),
            cpu: true,
            ports: true,
            space: ["304", "137", "61", "36", ""].map(String::from),
            ..Default::default()
        };
        let bytes = serde_json::to_string(&s).unwrap();
        let restored: Checker = serde_json::from_str(&bytes).unwrap();
        assert!(restored.space[0].is_empty() && !restored.ports && !restored.cpu);
        assert_eq!(restored.psu, "0200");
    }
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
