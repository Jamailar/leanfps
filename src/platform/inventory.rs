//! Read only product descriptions from SMBIOS. Serial, asset tag and UUID fields
//! are deliberately never decoded. Optional firmware hints are not compatibility evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub cpu: String,
    pub adapters: Vec<(String, u64, u16)>,
    pub system: String,
    pub board: String,
    pub chassis: String,
    pub supplies: Vec<(String, u16)>,
}

#[cfg(windows)]
pub fn read() -> Inventory {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemFirmwareTable(provider: u32, id: u32, buffer: *mut u8, size: u32) -> u32;
    }
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    // SAFETY: first query asks only for a size. The second receives a writable
    // allocation of exactly that many bytes and does not retain the pointer.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if !(8..=4_194_304).contains(&size) {
        return Inventory::default();
    }
    let mut bytes = vec![0; size as usize];
    if unsafe { GetSystemFirmwareTable(RSMB, 0, bytes.as_mut_ptr(), size) } != size {
        return Inventory::default();
    }
    let n = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if n != bytes.len() - 8 {
        return Inventory::default();
    }
    parse(&bytes[8..])
}
#[cfg(any(test, windows))]
fn parse(mut bytes: &[u8]) -> Inventory {
    let mut info = Inventory::default();
    while bytes.len() >= 4 && bytes[0] != 127 {
        let n = bytes[1] as usize;
        if n < 4 || n > bytes.len() {
            break;
        }
        let Some(end) = bytes[n..]
            .windows(2)
            .position(|w| w == [0, 0])
            .map(|i| n + i)
        else {
            break;
        };
        let string = |offset: usize| -> String {
            let Some(i) = bytes[..n].get(offset).and_then(|i| i.checked_sub(1)) else {
                return String::new();
            };
            let value = bytes[n..end]
                .split(|b| *b == 0)
                .nth(i as usize)
                .unwrap_or_default();
            let s = std::str::from_utf8(value).unwrap_or("").trim();
            if s.len() > 96
                || s.chars().any(char::is_control)
                || matches!(
                    s.to_ascii_lowercase().as_str(),
                    "default string"
                        | "system product name"
                        | "system version"
                        | "to be filled by o.e.m."
                        | "none"
                        | "unknown"
                        | "not specified"
                        | "not applicable"
                        | "oem"
                        | "n/a"
                )
            {
                String::new()
            } else {
                s.to_owned()
            }
        };
        match bytes[0] {
            1 => info.system = string(5),
            2 => info.board = string(5),
            // Chassis SKU follows the variable-length contained-element list.
            3 if n >= 22 => info.chassis = string(21 + bytes[19] as usize * bytes[20] as usize),
            39 if n >= 16 && info.supplies.len() < 8 => {
                let model = string(10);
                let watts = u16::from_le_bytes([bytes[12], bytes[13]]);
                let present = bytes[14] & 2 != 0;
                if present {
                    let label = if model.is_empty() { string(6) } else { model };
                    let w = if (1..=10000).contains(&watts) {
                        watts
                    } else {
                        0
                    };
                    if !label.is_empty() || w > 0 {
                        info.supplies.push((label, w));
                    }
                }
            }
            _ => {}
        }
        bytes = &bytes[end + 2..];
    }
    info
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_firmware() {
        let mut b = vec![1, 8, 0, 0, 0, 1, 0, 2];
        b.extend_from_slice(b"Tower\0Private serial\0\0");
        b.extend_from_slice(&[39, 16, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 82, 3, 2, 0]);
        b.extend_from_slice(b"CP-9020200-NA\0Other serial\0\0");
        let i = parse(&b);
        assert_eq!(i.system, "Tower");
        assert_eq!(i.supplies, vec![("CP-9020200-NA".into(), 850)]);
        assert!(!format!("{i:?}").contains("serial"));
        for n in 0..b.len() {
            let _ = parse(&b[..n]);
        }
        let mut c = vec![
            3, 25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 3, 0, 0, 0, 1,
        ];
        c.extend_from_slice(b"FD-C-EPO1A-01\0\0");
        assert_eq!(parse(&c).chassis, "FD-C-EPO1A-01");
        assert!(parse(&[39, 0, 0, 0, 1, 2]).supplies.is_empty());
    }
}

#[cfg(all(test, windows))]
#[test]
fn live_windows_inventory() {
    use super::{win::WinPlatform, Platform};
    let h = WinPlatform::new().hardware_info();
    assert!(!h.inventory.cpu.is_empty());
    assert!(h.total_ram_mb > 0);
    assert!(h.gpu_name.is_empty() || h.inventory.adapters.iter().any(|a| a.0 == h.gpu_name));
}
