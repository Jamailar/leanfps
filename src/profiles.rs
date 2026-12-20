//! Fixed paths and existing numeric keys only. Never replace unrelated game settings.
use crate::{platform::Platform, store::Store};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
type Changes = BTreeMap<String, (String, String)>;
pub struct Profile {
    pub title: &'static str,
    id: &'static str,
    exe: &'static str,
    relative: &'static str,
    keys: &'static [(&'static str, u8, u8)],
}
pub const GAMES: &[Profile] = &[
    Profile {
        title: "Fortnite",
        id: "fortnite",
        exe: "fortniteclient-win64-shipping.exe",
        relative: "FortniteGame/Saved/Config/WindowsClient/GameUserSettings.ini",
        keys: &[
            ("sg.ShadowQuality", 1, 0),
            ("sg.EffectsQuality", 2, 1),
            ("sg.PostProcessQuality", 1, 0),
            ("sg.FoliageQuality", 1, 0),
        ],
    },
    Profile {
        title: "PUBG",
        id: "pubg",
        exe: "tslgame.exe",
        relative: "TslGame/Saved/Config/WindowsNoEditor/GameUserSettings.ini",
        keys: &[
            ("sg.ShadowQuality", 1, 0),
            ("sg.EffectsQuality", 1, 0),
            ("sg.PostProcessQuality", 1, 0),
        ],
    },
    Profile {
        title: "Marvel Rivals",
        id: "marvel",
        exe: "marvel-win64-shipping.exe",
        relative: "Marvel/Saved/Config/Windows/GameUserSettings.ini",
        keys: &[
            ("sg.ShadowQuality", 1, 0),
            ("sg.EffectsQuality", 2, 1),
            ("sg.ReflectionQuality", 1, 0),
            ("sg.GlobalIlluminationQuality", 1, 0),
        ],
    },
    Profile {
        title: "Dead by Daylight",
        id: "dbd",
        exe: "deadbydaylight-win64-shipping.exe",
        relative: "DeadByDaylight/Saved/Config/WindowsClient/GameUserSettings.ini",
        keys: &[("sg.ShadowQuality", 1, 0), ("sg.EffectsQuality", 1, 0), ("sg.FoliageQuality", 1, 0)],
    },
    Profile {
        title: "Minecraft Java · default installation",
        id: "minecraft",
        exe: "javaw.exe",
        relative: ".minecraft/options.txt",
        keys: &[("renderDistance", 12, 8), ("simulationDistance", 8, 5)],
    },
];
impl Profile {
    fn path(&self) -> Result<PathBuf, String> {
        let key = if self.id == "minecraft" { "APPDATA" } else { "LOCALAPPDATA" };
        let base = PathBuf::from(std::env::var_os(key).ok_or("Missing application data folder")?);
        if !base.is_absolute() {
            return Err("Expected an absolute game path".into());
        }
        let mut p = base;
        for part in self.relative.split('/') {
            p.push(part);
            let meta = p.symlink_metadata().map_err(|_| "Run the game once, then close it")?;
            if meta.is_symlink() {
                return Err("Linked settings are unsupported".into());
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err("Linked settings are unsupported".into());
                }
            }
        }
        Ok(p)
    }
    fn journal(&self) -> String {
        use sha2::{Digest, Sha256};
        let root = std::env::var_os(if self.id == "minecraft" { "APPDATA" } else { "LOCALAPPDATA" }).unwrap_or_default();
        let hash = format!("{:x}", Sha256::digest(root.as_encoded_bytes()));
        format!("profile-{}-{}.json", self.id, &hash[..20])
    }
    pub fn saved(&self, store: &Store) -> bool {
        store.path(&self.journal()).exists()
    }
    fn matches(&self, exe: &str) -> bool {
        exe.eq_ignore_ascii_case(self.exe)
            || (self.id == "dbd" && exe.eq_ignore_ascii_case("DeadByDaylight-WinGDK-Shipping.exe"))
            || (self.id == "minecraft" && exe.eq_ignore_ascii_case("java.exe"))
    }
    fn read(&self, p: &Path) -> Result<String, String> {
        let m = p.metadata().map_err(|e| e.to_string())?;
        if !m.is_file() || m.len() > 1024 * 1024 || m.permissions().readonly() {
            return Err("Requires a writable settings file under 1 MB".into());
        }
        fs::read_to_string(p).map_err(|e| e.to_string())
    }
    fn edit(&self, input: &str, fast: bool, undo: Option<&Changes>) -> Result<(String, Changes), String> {
        let java = self.id == "minecraft";
        let sep = if java { ':' } else { '=' };
        let mut section = java;
        let mut changes = Changes::new();
        let mut seen = std::collections::HashSet::new();
        let mut out = String::new();
        for line in input.split_inclusive('\n') {
            let clean = line.trim_start_matches('\u{feff}').trim();
            if !java && clean.starts_with('[') {
                section = clean.eq_ignore_ascii_case("[ScalabilityGroups]");
            }
            if section {
                if let Some((key, value)) = clean.split_once(sep) {
                    let key = key.trim();
                    let v = value.trim();
                    if let Some(&(_, balanced, performance)) = self.keys.iter().find(|t| t.0 == key) {
                        if !seen.insert(key) {
                            return Err(format!("Duplicate setting {key}"));
                        }
                        let target = if let Some(saved) = undo {
                            saved
                                .get(key)
                                .and_then(|(old, new)| (v == new && old.parse::<u16>().is_ok()).then(|| old.clone()))
                        } else {
                            let limit = if fast { performance } else { balanced };
                            v.parse::<u8>()
                                .ok()
                                .filter(|n| *n > limit && (java || *n <= 4))
                                .map(|_| limit.to_string())
                        };
                        if let Some(next) = target {
                            let start = line.rfind(v).ok_or("Unexpected setting")?;
                            out.push_str(&line[..start]);
                            out.push_str(&next);
                            out.push_str(&line[start + v.len()..]);
                            changes.insert(key.into(), (v.into(), next));
                            continue;
                        }
                    }
                }
            }
            out.push_str(line);
        }
        Ok((out, changes))
    }
    pub fn preview(&self, fast: bool) -> Result<String, String> {
        let (_, edits) = self.edit(&self.read(&self.path()?)?, fast, None)?;
        if edits.is_empty() {
            return Err("No supported settings above these limits".into());
        }
        Ok(edits
            .iter()
            .map(|(k, (a, b))| format!("{} {a} → {b}", k.trim_start_matches("sg.")))
            .collect::<Vec<_>>()
            .join(" · "))
    }
    pub fn change(&self, pf: &dyn Platform, store: &Store, fast: bool, restore: bool, expected: &str) -> Result<(), String> {
        if pf.processes()?.iter().any(|p| self.matches(&p.exe_name)) {
            return Err(format!("Close {} before changing its settings", self.title));
        }
        let path = self.path()?;
        let old = self.read(&path)?;
        let name = self.journal();
        let prior = if restore {
            Some(
                serde_json::from_slice::<Changes>(&fs::read(store.path(&name)).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?,
            )
        } else {
            if self.saved(store) || self.preview(fast)? != expected || self.read(&path)? != old {
                return Err("Settings changed. Preview again.".into());
            }
            None
        };
        let (new, changes) = self.edit(&old, fast, prior.as_ref())?;
        if let Some(saved) = prior.as_ref() {
            if saved.keys().any(|k| {
                !old.lines().any(|l| {
                    l.trim()
                        .split_once(if self.id == "minecraft" { ':' } else { '=' })
                        .is_some_and(|(a, _)| a.trim() == k)
                })
            }) {
                return Err("Settings format changed. Saved values kept for recovery.".into());
            }
        }
        if new != old {
            if !restore {
                store.save(&name, &changes)?;
            }
            replace(&path, &old, &new)?;
        }
        if restore {
            fs::remove_file(store.path(&name)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
fn replace(path: &Path, old: &str, new: &str) -> Result<(), String> {
    let temp = path.with_extension(format!("leanfps-{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = (|| {
        f.write_all(new.as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
        drop(f);
        if fs::read_to_string(path).map_err(|e| e.to_string())? != old {
            return Err("Game changed settings. Retry after closing it.".into());
        }
        fs::rename(&temp, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn restore(pf: &dyn Platform, store: &Store) -> Vec<String> {
    GAMES
        .iter()
        .filter(|g| g.saved(store))
        .filter_map(|g| g.change(pf, store, false, true, "").err().map(|e| format!("{}: {e}", g.title)))
        .collect()
}
pub fn active(store: &Store, exe: &str) -> bool {
    GAMES.iter().any(|g| {
        g.matches(exe)
            && g.saved(store)
            && g.path().and_then(|p| g.read(&p)).ok().is_some_and(|s| {
                let Some(prior) = store.load::<Changes>(&g.journal()) else {
                    return false;
                };
                g.edit(&s, false, Some(&prior)).is_ok_and(|(_, e)| !e.is_empty())
            })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_current_section_and_unchanged_values_revert() {
        let s = "\u{feff}[ScalabilityGroups]\r\nsg.ShadowQuality=3\r\nsg.EffectsQuality=3\r\n[Other]\r\nsg.ShadowQuality=4";
        for g in &GAMES[..4] {
            let (new, edits) = g.edit(s, true, None).unwrap();
            assert_eq!(edits.len(), 2);
            assert!(new.ends_with("Quality=4"));
            assert_eq!(g.edit(&new, false, Some(&edits)).unwrap().0, s);
            let modified = new.replace(&format!("EffectsQuality={}", edits["sg.EffectsQuality"].1), "EffectsQuality=2");
            assert!(g.edit(&modified, false, Some(&edits)).unwrap().0.contains("EffectsQuality=2"));
            assert!(g
                .edit("[ScalabilityGroups]\nsg.ShadowQuality=2\nsg.ShadowQuality=3", false, None)
                .is_err());
        }
    }
    #[test]
    fn minecraft_preserves_lower_settings() {
        let g = &GAMES[4];
        let s = "renderDistance:18\nsimulationDistance:4\nother:8";
        let (new, e) = g.edit(s, true, None).unwrap();
        assert_eq!(new, "renderDistance:8\nsimulationDistance:4\nother:8");
        assert_eq!(g.edit(&new, false, Some(&e)).unwrap().0, s);
    }
    #[test]
    fn concurrent_write_wins() {
        let d = Store::temp();
        let p = d.path("test.ini");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "current").unwrap();
        assert!(replace(&p, "previous", "bad").is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "current");
        replace(&p, "current", "ok").unwrap();
        assert_eq!(fs::read_to_string(p).unwrap(), "ok");
    }
}
