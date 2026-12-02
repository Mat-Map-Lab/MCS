fn main() {
    // The exe's icon (icons/icon.ico) is compiled in by tauri_build, but Cargo doesn't
    // re-run this script when only the icons change: make it.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
