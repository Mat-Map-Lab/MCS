//! What Windows shows of the program: its icon, name and version, and the current look of the
//! system dialogs it opens.

#![allow(clippy::expect_used)] // a build that fails says why

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/icons/icon.ico");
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
