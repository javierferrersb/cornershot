use std::path::{Path, PathBuf};

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/cornershot.ico");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\app.manifest");
    // Loaded at the first recording: some editions of Windows do not have the media parts,
    // and a program that asks for them at its start would not start there.
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    for dll in ["mfplat", "mfreadwrite", "d3dcompiler_47"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    match resources(Path::new(&dir)) {
        Some(res) => println!("cargo:rustc-link-arg-bins={}", res.display()),
        None => println!("cargo:warning=no rc.exe of the Windows SDK: the program has no icon"),
    }
}

/// The icon, and the version that Windows shows in the properties of the file.
fn resources(dir: &Path) -> Option<PathBuf> {
    let var = |n: &str| std::env::var(n).unwrap();
    let out = PathBuf::from(var("OUT_DIR"));
    let [a, b, c] = ["MAJOR", "MINOR", "PATCH"].map(|p| var(&format!("CARGO_PKG_VERSION_{p}")));
    let icon = dir.join("assets/cornershot.ico");
    let icon = icon.display().to_string().replace('\\', "/");
    let version = var("CARGO_PKG_VERSION");
    let text = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Cornershot"
      VALUE "ProductName", "Cornershot"
      VALUE "OriginalFilename", "cornershot.exe"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let (rc, res) = (out.join("app.rc"), out.join("app.res"));
    std::fs::write(&rc, text).ok()?;
    let done = std::process::Command::new(compiler()?)
        .args(["/nologo", "/fo"])
        .args([&res, &rc])
        .status()
        .ok()?;
    done.success().then_some(res)
}

/// The newest resource compiler of the Windows SDK.
fn compiler() -> Option<PathBuf> {
    let kits = PathBuf::from(std::env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
    let mut all: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .filter_map(|d| Some(d.ok()?.path().join("x64/rc.exe")))
        .filter(|p| p.exists())
        .collect();
    all.sort();
    all.pop()
}
