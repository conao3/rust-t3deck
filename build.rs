//! Checks the generated Lean code and prepares the embedded frontend, so that the crate also builds
//! before the frontend does.

use std::path::{Path, PathBuf};

const PLACEHOLDER: &str = "<!doctype html><title>t3deck</title>\
<p>This build has no frontend. Run <code>vp build</code> in <code>frontend/</code> and build again.</p>";

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            std::fs::write(&target, std::fs::read(entry.path())?)?;
        }
    }
    Ok(())
}

fn main() {
    leanfran_build::Builder::new()
        .compile()
        .expect("the generated Lean code");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=frontend/dist");
    let source =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("frontend/dist");
    let target = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("frontend");
    let _ = std::fs::remove_dir_all(&target);
    if source.join("index.html").exists() {
        copy(&source, &target).expect("copy frontend/dist");
    } else {
        std::fs::create_dir_all(&target).expect("create the frontend directory");
        std::fs::write(target.join("index.html"), PLACEHOLDER).expect("write the placeholder");
    }
    #[cfg(feature = "desktop")]
    tauri_build::build();
}
