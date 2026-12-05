//! Windows reads an executable's icon from its PE resource section, not from a
//! runtime call, so the icon is compiled into a `.res` here and handed to the
//! linker as one extra argument. Linux has no such section and its build must
//! stay untouched, so the script returns before doing anything unless the
//! target is Windows.

use std::env;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest =
        env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR for build scripts");
    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR for build scripts");
    let target = env::var("TARGET").expect("cargo sets TARGET for build scripts");

    let icon = Path::new(&manifest).join("../../assets/logo/favicon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    assert!(
        icon.exists(),
        "the icon is missing at {}: the exe would build with no icon",
        icon.display()
    );

    let script = Path::new(&out).join("bionichat.rc");
    let resource = Path::new(&out).join("bionichat.res");
    std::fs::write(&script, format!("1 ICON \"{}\"\n", rc_escape(&icon)))
        .expect("write the icon resource script");

    compile(&compilers(&target), &script, &resource);
    println!("cargo:rustc-link-arg={}", resource.display());
}

/// An RC string literal uses C escapes, so a Windows path's `\\U` is read as an
/// escape: `C:\\Users\\...` became `C:Users...` and the resource compiler
/// looked for a file that does not exist. Doubling the separator is the fix.
fn rc_escape(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"")
}

/// The configured compiler wins, then the host's LLVM one, then a real Windows
/// SDK's. `RC_<target>` is what a cross toolchain (cargo-xwin) exports; the
/// name is matched in both the lowercase and uppercase spellings because the
/// two ecosystems disagree on case.
fn compilers(target: &str) -> Vec<OsString> {
    let name = format!("RC_{}", target.replace('-', "_"));
    if let Some(configured) = env::var_os(&name).or_else(|| env::var_os(name.to_uppercase())) {
        return vec![configured];
    }
    vec![OsString::from("llvm-rc"), OsString::from("rc")]
}

/// Runs the first compiler that exists. A compiler that runs and fails is a
/// build error, not a reason to try the next one: the diagnosis belongs to the
/// tool that produced it.
fn compile(compilers: &[OsString], script: &Path, resource: &Path) {
    let mut missing = Vec::new();
    for compiler in compilers {
        let status = Command::new(compiler)
            .arg("/fo")
            .arg(resource)
            .arg(script)
            .status();
        match status {
            Ok(status) if status.success() => return,
            Ok(status) => panic!("{} failed with {status}", compiler.to_string_lossy()),
            Err(error) if error.kind() == ErrorKind::NotFound => missing.push(compiler.clone()),
            Err(error) => panic!("could not run {}: {error}", compiler.to_string_lossy()),
        }
    }
    let tried: Vec<String> = missing
        .iter()
        .map(|compiler| compiler.to_string_lossy().into_owned())
        .collect();
    panic!("no resource compiler found; tried {}", tried.join(", "));
}
