//! What Windows shows of the program: its icon, name and version, and the current look of the
//! system dialogs it opens. And the page MCS serves to browsers, put into the program.

#![allow(clippy::expect_used, clippy::panic)] // a build that fails says why

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/icons/icon.ico");
    web_page();
    // Media Foundation's DLLs are loaded when the first video opens: not at every start, and
    // Windows "N" editions, which have none, still run MCS (src/video/mf.rs asks before a call).
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        for dll in ["mf", "mfplat", "mfreadwrite"] {
            println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}.dll");
        }
        println!("cargo:rustc-link-arg=delayimp.lib");
        // Test programs that use none of them are fine too.
        println!("cargo:rustc-link-arg=/IGNORE:4199");
    }
    // The host's own `cfg(windows)` first: the resource compiler is a Windows program.
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/icons/icon.ico")
            .set("ProductName", "MCS")
            .set("FileDescription", "MCS")
            .set("CompanyName", "mcs")
            .set_manifest(MANIFEST);
        res.compile().expect("the Windows resources (needs rc.exe, of the Windows SDK)");
    }
}

/// `PAGE` of src/web_page.rs: the gzipped files in MCS_WEB_PAGE, a folder from here; without it, none.
fn web_page() {
    use std::path::{Path, PathBuf};
    println!("cargo:rerun-if-env-changed=MCS_WEB_PAGE");
    let mut files = Vec::new();
    if let Some(dir) = std::env::var_os("MCS_WEB_PAGE").filter(|d| !d.is_empty()) {
        let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets it"));
        let dir = root.join(dir);
        println!("cargo:rerun-if-changed={}", dir.display());
        for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("MCS_WEB_PAGE, {}: {e}", dir.display())) {
            let path = e.expect("a file of the page").path();
            let name = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".gz")).map(String::from);
            files.extend(name.map(|n| (n, path)));
        }
        files.sort();
        assert!(
            files.iter().any(|f| f.0 == "index.html"),
            "MCS_WEB_PAGE, {}: no page there (node scripts/build-web.mjs remote)",
            dir.display()
        );
    }
    let list: String = files
        .iter()
        .map(|(n, p)| format!("PageFile {{ name: {n:?}, gz: include_bytes!({p:?}) }},"))
        .collect();
    let out = std::env::var_os("OUT_DIR").expect("Cargo sets it");
    std::fs::write(Path::new(&out).join("web_page.rs"), format!("pub static PAGE: &[PageFile] = &[{list}];")).expect("the page's list");
}

/// Common Controls 6: message boxes and file dialogs in the current style. `asInvoker`: never an
/// administrator prompt. The screen scaling is declared at run time, by winit.
#[cfg(windows)]
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*" />
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
</assembly>
"#;
