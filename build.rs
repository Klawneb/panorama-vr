//! Turns Valve's C header into slot indices and version strings, puts the files SteamVR needs next to the exe, and gives it an icon.
use std::{env, fmt::Write, fs, path::Path};

/// Wraps an .ico file as a compiled Windows resource, which the linker puts in the exe. The icon's ID is 1.
fn icon_resource(ico: &[u8]) -> Vec<u8> {
    fn add(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
        res.extend((data.len() as u32).to_le_bytes());
        res.extend(32u32.to_le_bytes()); // Size of this header.
        for v in [0xffff, kind, 0xffff, id, 0, 0, 0, 0, 0, 0, 0, 0] {
            res.extend(v.to_le_bytes());
        }
        res.extend(data);
        res.resize(res.len().next_multiple_of(4), 0);
    }
    const ICON: u16 = 3;
    const GROUP: u16 = 14;
    let mut res = Vec::new();
    add(&mut res, 0, 0, &[]); // Every resource file starts with an empty one.
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for (entry, id) in ico[6..].chunks(16).zip(1..=count) {
        let at = |i: usize| u32::from_le_bytes(entry[i..i + 4].try_into().unwrap()) as usize;
        add(&mut res, ICON, id, &ico[at(12)..at(12) + at(8)]);
        // The same as in the file, but with an ID in place of the offset.
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    add(&mut res, GROUP, 1, &group);
    res
}

fn main() {
    println!("cargo:rerun-if-changed=vendor/openvr");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=build.rs");
    let header = fs::read_to_string("vendor/openvr/openvr_capi.h").unwrap();
    let mut out = String::new();
    for iface in ["IVRSystem", "IVROverlay", "IVRInput", "IVRApplications"] {
        let version = header
            .lines()
            .find_map(|l| l.strip_prefix(&format!("static const char * {iface}_Version = \"")))
            .and_then(|l| l.split('"').next())
            .unwrap();
        let body = header.split(&format!("struct VR_{iface}_FnTable\n")).nth(1)
            .or_else(|| header.split(&format!("struct VR_{iface}_FnTable\r\n")).nth(1))
            .unwrap();
        let body = &body[..body.find("};").unwrap()];
        writeln!(out, "#[allow(dead_code, non_upper_case_globals)] pub mod {} {{", iface.to_lowercase()).unwrap();
        writeln!(out, "pub const VERSION: &std::ffi::CStr = c\"FnTable:{version}\";").unwrap();
        for (i, line) in body.lines().filter(|l| l.contains("OPENVR_FNTABLE_CALLTYPE *")).enumerate() {
            let name = line.split("OPENVR_FNTABLE_CALLTYPE *").nth(1).unwrap().split(')').next().unwrap();
            writeln!(out, "pub const {name}: usize = {i};").unwrap();
        }
        out.push_str("}\n");
    }
    let out_dir = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&out_dir).join("slots.rs"), out).unwrap();
    let res = Path::new(&out_dir).join("icon.res");
    fs::write(&res, icon_resource(&fs::read("assets/panorama.ico").unwrap())).unwrap();
    println!("cargo:rustc-link-arg-bins={}", res.display());
    let bin = Path::new(&out_dir).ancestors().find(|p| p.ends_with("build")).and_then(Path::parent).unwrap();
    for dir in [bin.to_path_buf(), bin.join("examples")] {
        fs::create_dir_all(&dir).unwrap();
        // Fails harmlessly when a running copy holds the file open.
        let _ = fs::copy("vendor/openvr/openvr_api.dll", dir.join("openvr_api.dll"));
        fs::create_dir_all(dir.join("input")).unwrap();
        for file in ["panorama.vrmanifest", "input/actions.json", "input/oculus_touch.json"] {
            fs::copy(Path::new("assets").join(file), dir.join(file)).unwrap();
        }
    }
}
