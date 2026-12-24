//! Lists the recordings in `assets/sound`, so that all of them are built into
//! the game without being named one by one, and gives the exe its icon.

use std::path::Path;
use std::{env, fs};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let mut out = String::from("static SOUNDS: &[(&str, &[u8])] = &[\n");
    for folder in ["effects", "notes"] {
        println!("cargo::rerun-if-changed=assets/sound/{folder}");
        let dir = Path::new(&root).join("assets/sound").join(folder);
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".ogg"))
            .collect();
        names.sort();
        for n in names {
            let path = dir.join(&n);
            out += &format!(
                "    ({:?}, include_bytes!({path:?})),\n",
                format!("{folder}/{n}")
            );
        }
    }
    out += "];\n";
    let to = Path::new(&env::var("OUT_DIR").unwrap()).join("sounds.rs");
    fs::write(to, out).unwrap();
    icon();
}

/// Explorer, the taskbar and Steam all show the icon found inside the exe.
/// `main.rs` loads it by its number, 1, for the window.
fn icon() {
    println!("cargo::rerun-if-changed=assets/icon.ico");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon_with_id("assets/icon.ico", "1")
        // What Task Manager and the taskbar call it.
        .set("FileDescription", "REVOLVE")
        .set("ProductName", "REVOLVE")
        .compile()
        .expect("could not put the icon into the exe");
}
