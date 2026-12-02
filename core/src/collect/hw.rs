//! Hardware identity: the machine, the board, the firmware, the CPU, the kernel, the memory, the graphics, USB devices, sound cards and screens, each fact with
//! where it was read. **Serial numbers are never read**: the identity is for the person to recognise their machine, not for a report to leak. What a person may
//! not read without root is said per field.

use crate::metric::{Fs, State};

#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub section: &'static str,
    pub key: String,
    pub value: Option<String>,
    pub source: String,
    pub state: State,
}

fn fact(section: &'static str, key: &str, fs: &Fs, rel: &str) -> Fact {
    match fs.read(rel) {
        Ok(v) if !v.is_empty() => Fact { section, key: key.into(), value: Some(v), source: rel.into(), state: State::Ok },
        Ok(_) => Fact { section, key: key.into(), value: None, source: rel.into(), state: State::Unavailable("the firmware leaves it empty".into()) },
        Err(st) => Fact { section, key: key.into(), value: None, source: rel.into(), state: st },
    }
}

/// the maker and the model name of a monitor from its EDID (the 128-byte base block): three letters of the maker, and the name descriptor (tag 0xFC)
pub fn parse_edid(b: &[u8]) -> Option<(String, String)> {
    if b.len() < 128 || b[0..8] != [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0] {
        return None;
    }
    let m = ((b[8] as u16) << 8) | b[9] as u16;
    let maker: String = [(m >> 10) & 31, (m >> 5) & 31, m & 31].iter().map(|c| (b'A' + (*c as u8).saturating_sub(1)) as char).collect();
    let mut name = String::new();
    for i in 0..4 {
        let d = &b[54 + 18 * i..54 + 18 * (i + 1)];
        if d[0] == 0 && d[1] == 0 && d[3] == 0xfc {
            name = String::from_utf8_lossy(&d[5..18]).split('\n').next().unwrap_or("").trim().to_string();
        }
    }
    Some((maker, name))
}

/// the name of a PCI vendor and device from pci.ids text (the hwdata file), by hex ids; None when it does not know them
pub fn pci_name(ids: &str, vendor: &str, device: &str) -> Option<(String, Option<String>)> {
    let (v, d) = (vendor.trim_start_matches("0x").to_lowercase(), device.trim_start_matches("0x").to_lowercase());
    let mut vname: Option<String> = None;
    for l in ids.lines() {
        if l.starts_with('#') || l.trim().is_empty() {
            continue;
        }
        if !l.starts_with('\t') {
            if vname.is_some() {
                break; // the vendor's block ended without the device
            }
            if let Some(rest) = l.strip_prefix(&v) {
                if rest.starts_with("  ") {
                    vname = Some(rest.trim().to_string());
                }
            }
        } else if vname.is_some() && !l.starts_with("\t\t") {
            if let Some(rest) = l.trim_start_matches('\t').strip_prefix(&d) {
                if rest.starts_with("  ") {
                    return Some((vname?, Some(rest.trim().to_string())));
                }
            }
        }
    }
    vname.map(|n| (n, None))
}

pub fn collect(fs: &Fs) -> Vec<Fact> {
    let mut v = vec![];
    for (k, f) in [("Maker", "sys_vendor"), ("Model", "product_name"), ("Version", "product_version"), ("Board", "board_name"), ("Firmware", "bios_version"), ("Firmware date", "bios_date")] {
        v.push(fact("Machine", k, fs, &format!("sys/class/dmi/id/{f}")));
    }
    // the CPU, the kernel, the memory
    if let Ok(t) = fs.read("proc/cpuinfo") {
        let name = t.lines().find_map(|l| l.strip_prefix("model name").and_then(|r| r.split_once(':')).map(|(_, x)| x.trim().to_string()));
        v.push(Fact { section: "Processor", key: "Model".into(), value: name.clone(), source: "proc/cpuinfo".into(), state: if name.is_some() { State::Ok } else { State::Unavailable("not listed".into()) } });
        let threads = t.lines().filter(|l| l.starts_with("processor")).count();
        v.push(Fact { section: "Processor", key: "Threads".into(), value: Some(threads.to_string()), source: "proc/cpuinfo".into(), state: State::Ok });
    }
    v.push(fact("System", "Kernel", fs, "proc/sys/kernel/osrelease"));
    if let Ok(t) = fs.read("etc/os-release") {
        let name = t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|x| x.trim_matches('"').to_string());
        v.push(Fact { section: "System", key: "Operating system".into(), value: name, source: "etc/os-release".into(), state: State::Ok });
    }
    // graphics, by pci.ids names when the file is there
    let ids = fs.read("usr/share/hwdata/pci.ids").or_else(|_| fs.read("usr/share/misc/pci.ids")).unwrap_or_default();
    for g in super::gpu::scan(fs) {
        let base = format!("sys/bus/pci/devices/{}", g.pci);
        let (vid, did) = (fs.read(&format!("{base}/vendor")).unwrap_or_default(), fs.read(&format!("{base}/device")).unwrap_or_default());
        let nm = pci_name(&ids, &vid, &did).map(|(a, b)| format!("{a} {}", b.unwrap_or_default()).trim().to_string()).unwrap_or_else(|| format!("{vid}:{did}"));
        v.push(Fact { section: "Graphics", key: g.pci.clone(), value: Some(format!("{nm} · driver {}", g.driver.as_deref().unwrap_or("none"))), source: base, state: State::Ok });
    }
    // USB devices that are not hubs
    for d in fs.list("sys/bus/usb/devices") {
        let base = format!("sys/bus/usb/devices/{d}");
        if fs.read(&format!("{base}/bDeviceClass")).is_ok_and(|c| c == "09") {
            continue;
        }
        if let Ok(p) = fs.read(&format!("{base}/product")) {
            let m = fs.read(&format!("{base}/manufacturer")).unwrap_or_default();
            v.push(Fact { section: "USB", key: d.clone(), value: Some(format!("{m} {p}").trim().to_string()), source: base, state: State::Ok });
        }
    }
    // sound cards
    if let Ok(t) = fs.read("proc/asound/cards") {
        for l in t.lines().filter(|l| l.trim_start().chars().next().is_some_and(|c| c.is_ascii_digit())) {
            v.push(Fact { section: "Sound", key: l.split_whitespace().next().unwrap_or("").to_string(), value: l.split_once(" - ").map(|x| x.1.trim().to_string()), source: "proc/asound/cards".into(), state: State::Ok });
        }
    }
    // screens
    for c in fs.list("sys/class/drm").into_iter().filter(|c| c.starts_with("card") && c.contains('-')) {
        if fs.read(&format!("sys/class/drm/{c}/status")).is_ok_and(|s| s == "connected") {
            let edid = std::fs::read(fs.path(&format!("sys/class/drm/{c}/edid"))).ok().and_then(|b| parse_edid(&b));
            let mode = fs.read(&format!("sys/class/drm/{c}/modes")).ok().and_then(|m| m.lines().next().map(str::to_string));
            let what = match edid {
                Some((m, n)) => format!("{m} {n} · {}", mode.unwrap_or_default()),
                None => mode.unwrap_or_else(|| "connected".into()),
            };
            v.push(Fact { section: "Screens", key: c.splitn(2, '-').nth(1).unwrap_or(&c).to_string(), value: Some(what.trim().to_string()), source: format!("sys/class/drm/{c}"), state: State::Ok });
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tree;

    fn edid(maker: [u8; 2], name: &str) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[0..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        b[8] = maker[0];
        b[9] = maker[1];
        let d = &mut b[54..72];
        d[3] = 0xfc;
        let n = format!("{name}\n");
        d[5..5 + n.len()].copy_from_slice(n.as_bytes());
        for x in &mut d[5 + n.len()..18] {
            *x = b' ';
        }
        b
    }

    #[test]
    fn an_edid_gives_the_maker_and_the_model_name() {
        // maker "AUO" = A(1) U(21) O(15): 00001 10101 01111 = 0x06AF
        let (m, n) = parse_edid(&edid([0x06, 0xaf], "B156HAN")).unwrap();
        assert_eq!((m.as_str(), n.as_str()), ("AUO", "B156HAN"));
        assert!(parse_edid(&[0u8; 128]).is_none(), "not an EDID");
        assert!(parse_edid(&[1, 2, 3]).is_none());
    }

    #[test]
    fn pci_ids_are_looked_up_by_vendor_and_device_and_a_missing_device_still_gives_the_vendor() {
        let ids = "# comment\n8086  Intel Corporation\n\t46a6  Alder Lake-P GT2 [Iris Xe Graphics]\n\t\t1028 0a3d  subsystem\n\ta7a0  Raptor Lake-P [UHD Graphics]\n10de  NVIDIA Corporation\n\t28a0  AD107M [GeForce RTX 4060 Max-Q / Mobile]\n";
        assert_eq!(pci_name(ids, "0x8086", "0xa7a0"), Some(("Intel Corporation".into(), Some("Raptor Lake-P [UHD Graphics]".into()))));
        assert_eq!(pci_name(ids, "10de", "28a0").unwrap().1.as_deref(), Some("AD107M [GeForce RTX 4060 Max-Q / Mobile]"));
        assert_eq!(pci_name(ids, "8086", "ffff"), Some(("Intel Corporation".into(), None)));
        assert_eq!(pci_name(ids, "dead", "beef"), None);
    }

    #[test]
    fn the_machines_identity_is_read_without_serial_numbers() {
        let fs = tree(
            "hw1",
            &[
                ("sys/class/dmi/id/sys_vendor", "ASUSTeK COMPUTER INC.\n"),
                ("sys/class/dmi/id/product_name", "ASUS TUF Gaming F15 FX507VV_FX507VV\n"),
                ("sys/class/dmi/id/product_serial", "SECRET123\n"),
                ("sys/class/dmi/id/board_serial", "SECRET456\n"),
                ("sys/class/dmi/id/bios_version", "FX507VV.322\n"),
                ("proc/cpuinfo", "processor\t: 0\nmodel name\t: 13th Gen Intel(R) Core(TM) i7-13620H\nprocessor\t: 1\nmodel name\t: 13th Gen Intel(R) Core(TM) i7-13620H\n"),
                ("proc/sys/kernel/osrelease", "7.3.4-300.fc45.x86_64\n"),
                ("etc/os-release", "NAME=Fedora\nPRETTY_NAME=\"Fedora Linux 45\"\n"),
                ("proc/asound/cards", " 0 [sofhdadsp     ]: sof-hda-dsp - sof-hda-dsp\n                      ASUSTeK COMPUTER INC.-FX507VV\n"),
                ("sys/bus/usb/devices/1-1/product", "USB Receiver\n"),
                ("sys/bus/usb/devices/1-1/manufacturer", "Logitech\n"),
                ("sys/bus/usb/devices/usb1/product", "xHCI Host Controller\n"),
                ("sys/bus/usb/devices/usb1/bDeviceClass", "09\n"),
            ],
        );
        let v = collect(&fs);
        let get = |sec: &str, key: &str| v.iter().find(|f| f.section == sec && f.key == key).and_then(|f| f.value.clone());
        assert_eq!(get("Machine", "Model").as_deref(), Some("ASUS TUF Gaming F15 FX507VV_FX507VV"));
        assert_eq!(get("Processor", "Threads").as_deref(), Some("2"));
        assert_eq!(get("System", "Operating system").as_deref(), Some("Fedora Linux 45"));
        assert_eq!(get("USB", "1-1").as_deref(), Some("Logitech USB Receiver"));
        assert!(v.iter().all(|f| f.value.as_deref().is_none_or(|x| !x.contains("SECRET"))), "serial numbers are never read");
        assert!(v.iter().all(|f| !f.source.contains("serial")), "not even their files");
        assert!(!v.iter().any(|f| f.section == "USB" && f.key == "usb1"), "hubs are left out");
        let missing = v.iter().find(|f| f.section == "Machine" && f.key == "Board").unwrap();
        assert!(missing.value.is_none() && matches!(missing.state, State::Unavailable(_)), "a field the machine lacks is unavailable, not empty text");
    }
}
