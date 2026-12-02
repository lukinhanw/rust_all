use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=payload.txt");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();

    // payload.txt -> `const PAYLOAD: [(&str, &[u8]); N]` with every listed exe from payload\ embedded.
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let list = fs::read_to_string(Path::new(&root).join("payload.txt")).expect("payload.txt");
    let names: Vec<&str> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split('=').next().unwrap().trim()).collect();
    let mut code = format!("pub(crate) const PAYLOAD: [(&str, &[u8]); {}] = [\n", names.len());
    for n in &names {
        let p = Path::new(&root).join("payload").join(n);
        assert!(p.is_file(), r"payload\{n} is missing: run scripts\build-all.ps1 (or scripts\build-plugins.ps1) first");
        println!("cargo:rerun-if-changed={}", p.display());
        code += &format!("    ({n:?}, include_bytes!({:?})),\n", p.display().to_string());
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("payload.rs"), code + "];\n").unwrap();

    // assets\icons\whitesur -> `const ICONS: [(&str, &[u8]); N]`: the icon pack (its PNGs and its licence), installed with
    // topbar and rust-explorer to %ProgramData%\WinRust\icons (see install::put_icons)
    let pack = Path::new(&root).join(r"assets\icons\whitesur");
    println!("cargo:rerun-if-changed={}", pack.display());
    let mut files = vec![];
    for kind in ["folders", "types", "apps"] {
        for e in fs::read_dir(pack.join(kind)).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == "png") {
                files.push((format!("{kind}/{}", e.file_name().to_string_lossy()), e.path()));
            }
        }
    }
    for f in ["COPYING", "README.md"] {
        files.push((f.to_string(), pack.join(f)));
    }
    files.sort();
    let mut code = format!("pub(crate) const ICONS: [(&str, &[u8]); {}] = [\n", files.len());
    for (name, p) in &files {
        code += &format!("    ({name:?}, include_bytes!({:?})),\n", p.display().to_string());
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("icons.rs"), code + "];\n").unwrap();
}
