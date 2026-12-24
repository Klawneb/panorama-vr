//! Turns Valve's C header into slot indices and version strings, and puts the files SteamVR needs next to the exe.
use std::{env, fmt::Write, fs, path::Path};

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
