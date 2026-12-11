/// The User's Guide files the app bundles (tauri.conf.json resources).
/// They are built, not committed (#83): an empty one stands in when
/// missing, so a fresh clone and CI build, and the app says the guide
/// is not in this build.
const GUIDE_FILES: [&str; 2] = ["help/kansha-guide.pdf", "help/kansha-guide.json"];

fn main() {
    for file in GUIDE_FILES {
        let path = std::path::Path::new(file);
        if !path.exists() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, b"");
        }
    }
    let windows_msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");

    if windows_msvc {
        // Tauri embeds its manifest for bins only, so the lib's unit-test
        // exe binds the old comctl32 and fails to start
        // (STATUS_ENTRYPOINT_NOT_FOUND). Embed our own manifest (common
        // controls v6) for every target instead.
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        println!("cargo:rerun-if-changed=windows-app.manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{dir}\\windows-app.manifest");
        tauri_build::try_build(
            tauri_build::Attributes::new()
                .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest()),
        )
        .expect("failed to run tauri-build");
    } else {
        tauri_build::build();
    }
}
