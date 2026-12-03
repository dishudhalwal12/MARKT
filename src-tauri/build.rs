use std::{fs, path::Path};

fn copy_dir(src: &Path, dst: &Path) {
    let Ok(entries) = fs::read_dir(src) else { return };
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            let _ = fs::create_dir_all(&to);
            copy_dir(&from, &to);
        } else {
            let _ = fs::copy(&from, &to);
        }
    }
}

/// `generate_context!` needs a frontend dist even for a plain `cargo check`.
/// A real Tauri build runs `beforeBuildCommand` first and stages the API-aware
/// build. This fallback only exists so checks work on a clean checkout.
fn ensure_dist() {
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dist = manifest.join("dist");
    if dist.join("index.html").exists() {
        return;
    }
    let public = manifest.parent().unwrap_or(&manifest).join("public");
    if public.join("index.html").exists() {
        let _ = fs::create_dir_all(&dist);
        copy_dir(&public, &dist);
    }
}

fn main() {
    ensure_dist();
    tauri_build::build()
}
