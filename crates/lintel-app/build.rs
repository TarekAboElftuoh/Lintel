//! Compiles the UI and puts the app icon into the exe. Fonts built into `design/fonts` are embedded; with none
//! there, the UI uses system fonts instead of failing the build.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out = PathBuf::from(env::var("OUT_DIR").expect("out dir"));
    let fonts = dir.join("../../design/fonts");
    println!("cargo:rerun-if-changed={}", fonts.display());

    let mut ttf: Vec<PathBuf> = fs::read_dir(&fonts)
        .expect("design/fonts")
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "ttf"))
        .collect();
    ttf.sort();

    let slash = |path: &PathBuf| path.display().to_string().replace('\\', "/");
    let ui = slash(&dir.join("ui/app.slint"));
    let mut entry: String = ttf
        .iter()
        .map(|font| format!("import \"{}\";\n", slash(font)))
        .collect();
    entry.push_str(&format!(
        "import {{ MainWindow, MiniTarget, Theme, Tr, AppState, Browse }} from \"{ui}\";\n\
         export {{ MainWindow, MiniTarget, Theme, Browse }}\n\
         export * from \"{}\";\n",
        slash(&dir.join("ui/model.slint"))
    ));
    let entry_path = out.join("entry.slint");
    fs::write(&entry_path, entry).expect("write entry.slint");

    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config(entry_path, config).expect("compile Slint UI");

    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        embed_icon(&dir.join("../../design/logo/lintel.ico"), &out);
    }
}

/// Explorer and the taskbar show the first icon resource of the exe. `windres`
/// comes with the MinGW tools that the GNU target already needs.
fn embed_icon(icon: &Path, out: &Path) {
    println!("cargo:rerun-if-changed={}", icon.display());
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        println!("cargo:warning=the app icon is only embedded for the GNU target");
        return;
    }
    fs::copy(icon, out.join("lintel.ico")).expect("copy lintel.ico");
    fs::write(out.join("lintel.rc"), "1 ICON \"lintel.ico\"\n").expect("write lintel.rc");
    let object = out.join("lintel_icon.o");
    let status = Command::new("windres")
        .current_dir(out)
        .args(["--input=lintel.rc", "--output-format=coff", "--output"])
        .arg(&object)
        .status()
        .expect("windres not found: add the MinGW bin folder to PATH");
    assert!(status.success(), "windres failed");
    // Linked straight into the program: an archive member would be dropped.
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
