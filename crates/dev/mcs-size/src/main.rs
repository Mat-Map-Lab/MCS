//! `cargo run -p mcs-size`: what makes MCS as large as it is. Builds the Windows program and the browser
//! version as they are shipped, and opens a page with every crate, module and function in them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use mcs_size::report::{self, Program, mb};
use mcs_size::{embedded, map, wasm};
use serde_json::Value;

const USAGE: &str = "\
mcs-size: what the MCS program and its browser version are made of, by crate, module and function

Usage:
  cargo run -p mcs-size [-- exe | web] [options]

  exe           only the program (Windows only: it reads the map of Microsoft's linker)
  web           only the browser version (needs what scripts/build-web.mjs needs)
  (neither)     both, and side by side

Options:
  --no-build    report on the last builds made for it
  --no-open     only write the page, don't open it

It builds as a release does, in target/size/, so other builds stay as they are: minutes for each.
With both, the program holds the browser version, as in a package; `exe` alone leaves it out
(unless MCS_WEB_PAGE names a folder with it).";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mcs-size: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let (mut exe, mut web, mut build, mut open) = (false, false, true, true);
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "exe" => exe = true,
            "web" => web = true,
            "--no-build" => build = false,
            "--no-open" => open = false,
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("{other}? See --help")),
        }
    }
    if exe && !cfg!(windows) {
        return Err("`exe` works on Windows only: it reads the map of Microsoft's linker".into());
    }
    if !exe && !web {
        (exe, web) = (cfg!(windows), true);
    }

    let place = Place::find()?;
    let mut programs = Vec::new();
    // First: the program holds it.
    let browser = if web { Some(place.web(build)?) } else { None };
    if exe {
        programs.push(place.exe(build, web)?);
    }
    programs.extend(browser);
    for p in &programs {
        println!("\n{}\n{}", p.summary(), p.note);
    }
    let page = place.out.join("report.html");
    write(&page, report::page(&programs).as_bytes())?;
    println!("\n{}", page.display());
    if open {
        show(&page);
    }
    Ok(())
}

/// The checkout, and where this program's builds go.
struct Place {
    root: PathBuf,
    /// target/size/
    out: PathBuf,
    /// target/tools/bin/, where scripts/dev.mjs puts wasm-bindgen.
    tools: PathBuf,
    /// MCS's crates, as in symbol names.
    ours: BTreeSet<String>,
}

impl Place {
    fn find() -> Result<Self, String> {
        let out = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1", "--locked"])
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| format!("cargo: {e}"))?;
        let meta: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
        let folder = |key: &str| {
            meta.get(key)
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .ok_or(format!("cargo metadata: no {key}"))
        };
        let target = folder("target_directory")?;
        let list = |v: &Value, key: &str| v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let ours = list(&meta, "packages")
            .iter()
            .flat_map(|p| list(p, "targets"))
            // Not tests and examples: "flash" could be somebody else's crate too.
            .filter(|t| list(t, "kind").iter().any(|k| k == "lib" || k == "bin"))
            .filter_map(|t| Some(t.get("name")?.as_str()?.replace('-', "_")))
            .collect();
        Ok(Place {
            root: folder("workspace_root")?,
            out: target.join("size"),
            tools: target.join("tools").join("bin"),
            ours,
        })
    }

    /// mcs.exe. `with_page`: with the browser version just built in it.
    fn exe(&self, build: bool, with_page: bool) -> Result<Program, String> {
        let map_file = self.out.join("mcs.map");
        if build {
            fs::create_dir_all(&self.out).map_err(|e| format!("{}: {e}", self.out.display()))?;
            // Cargo doesn't know of the map: without it, the program has to be linked again.
            let exe = self.out.join("dist").join("mcs.exe");
            if !map_file.exists() && exe.exists() {
                fs::remove_file(&exe).map_err(|e| format!("{}: {e}", exe.display()))?;
            }
            let mut cargo = Command::new("cargo");
            cargo.args(["rustc", "--locked", "--profile", "dist", "-p", "mcs", "--bin", "mcs", "--"]);
            cargo.arg(format!("-Clink-arg=/MAP:{}", map_file.display()));
            if with_page {
                self.keep_page()?;
                cargo.env("MCS_WEB_PAGE", self.packed());
            }
            self.run(&mut cargo)?;
        }
        let program = read(&self.out.join("dist").join("mcs.exe"))?;
        let map = map::read(&String::from_utf8_lossy(&read(&map_file)?)).map_err(|e| format!("{}: {e}", map_file.display()))?;
        // The browser version's files by a name that says what they are.
        let packed = self.packed();
        let packed = packed.strip_prefix(&self.root).unwrap_or(&packed).to_string_lossy().replace('\\', "/");
        let candidates = embedded::candidates(&self.out.join("dist"), &self.root)
            .into_iter()
            .map(|(name, bytes)| (name.strip_prefix(&packed).map_or(name.clone(), |file| format!("{PAGE}{file}")), bytes))
            .collect();
        let files = embedded::find(&program, &candidates);
        let page = match files.iter().filter(|(name, _)| name.starts_with(PAGE)).map(|(_, bytes)| bytes).sum() {
            0 => "without the browser version, which a package has in it".to_string(),
            bytes => format!("{} of it the browser version, compressed (Brotli)", mb(bytes)),
        };
        let total = program.len() as u64;
        let constants = map.constants.saturating_sub(files.values().sum());
        let rest = total.saturating_sub(map.code.bytes + map.constants + map.unwind);
        let data = [
            ("Constants: text, lookup tables", constants),
            ("Panic clean-up tables", map.unwind),
            ("Icon, imports, relocations and the rest", rest),
        ];
        let note = format!("mcs.exe is {}, {page}. {CODE_NOTE}", mb(total));
        Ok(Program::new("mcs.exe".into(), note, map.code, &self.ours, &files, &data))
    }

    /// The browser version as put into mcs.exe: a copy, as the next build of it alone replaces the original.
    fn packed(&self) -> PathBuf {
        self.out.join("page")
    }

    fn keep_page(&self) -> Result<(), String> {
        let (from, to) = (self.out.join("web").join("remote-br"), self.packed());
        if to.exists() {
            fs::remove_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        }
        fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        for entry in fs::read_dir(&from).map_err(|e| not_built(&from, &e))?.flatten() {
            write(&to.join(entry.file_name()), &read(&entry.path())?)?;
        }
        Ok(())
    }

    /// The browser version: one program for the planner, the demo and the page MCS serves.
    fn web(&self, build: bool) -> Result<Program, String> {
        if build {
            let mut node = Command::new("node");
            node.args(["scripts/build-web.mjs", "remote", "--names"]);
            let bindgen = self.tools.join(format!("wasm-bindgen{}", std::env::consts::EXE_SUFFIX));
            if std::env::var_os("WASM_BINDGEN").is_none() && bindgen.exists() {
                node.env("WASM_BINDGEN", bindgen);
            }
            self.run(&mut node)?;
        }
        let pages = self.out.join("web");
        let of_page = |folder: &str, extension: &str| -> Result<Vec<u8>, String> {
            let page = pages.join(folder);
            let entries = fs::read_dir(&page).map_err(|e| not_built(&page, &e))?;
            let file = entries.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(extension));
            read(&file.ok_or(format!("no {extension} file in {}", page.display()))?)
        };
        let glue = of_page("remote", ".js")?;
        let program = of_page("remote", ".wasm")?;
        let wasm = wasm::read(&of_page("named", ".wasm")?)?;
        let build = self.out.join("wasm32-unknown-unknown").join("dist");
        let files = embedded::find(&program, &embedded::candidates(&build, &self.root));
        let shipped = program.len() as u64;
        let data = [
            ("Constants: text, lookup tables", wasm.data.saturating_sub(files.values().sum())),
            ("JavaScript that starts it and calls the browser", glue.len() as u64),
            ("Types, tables and the rest", shipped.saturating_sub(wasm.code.bytes + wasm.data)),
        ];
        let note = format!(
            "The browser version is {}, or {} as MCS serves it (Brotli): the WebAssembly program and its JavaScript. {CODE_NOTE}",
            mb(shipped + glue.len() as u64),
            mb((of_page("remote-br", ".wasm.br")?.len() + of_page("remote-br", ".js.br")?.len()) as u64),
        );
        Ok(Program::new("Browser version".into(), note, wasm.code, &self.ours, &files, &data))
    }

    fn run(&self, command: &mut Command) -> Result<(), String> {
        command.current_dir(&self.root).env("CARGO_TARGET_DIR", &self.out);
        let name = command.get_program().to_string_lossy().into_owned();
        let status = command.status().map_err(|e| format!("{name}: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("{name} failed ({status})")) }
    }
}

/// The folder its files are shown in.
const PAGE: &str = "browser version";

const CODE_NOTE: &str =
    "A function built into its callers counts for them. \"std for this crate\" is generic code of Rust's library made for that crate's types.";

fn not_built(path: &Path, e: &std::io::Error) -> String {
    format!("{}: {e}. Run it without --no-build", path.display())
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| not_built(path, &e))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// In the browser. Its path is printed too, so not opening isn't an error.
fn show(page: &Path) {
    let opener = match std::env::consts::OS {
        "windows" => "explorer.exe",
        "macos" => "open",
        _ => "xdg-open",
    };
    let _ = Command::new(opener)
        .arg(page)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}
