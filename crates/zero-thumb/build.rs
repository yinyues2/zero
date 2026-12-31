use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=ZeroThumb.def");
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR missing"));
    let def_path = manifest_dir.join("ZeroThumb.def");
    println!("cargo:rustc-cdylib-link-arg=/DEF:{}", def_path.display());

    if let Some(sdk_bin) = find_windows_sdk_x64_bin() {
        let rc = sdk_bin.join("rc.exe");
        let rc_path = out_dir.join("zero_thumb.rc");
        let res_path = out_dir.join("zero_thumb.res");
        fs::write(
            &rc_path,
            r#"#pragma code_page(65001)
1 VERSIONINFO
FILEVERSION 1,2,10,0
PRODUCTVERSION 1,2,10,0
FILEOS 0x40004
FILETYPE 0x2
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Zero Open Source"
      VALUE "FileDescription", "Zero Thumbnail Provider"
      VALUE "FileVersion", "1.2.10.0"
      VALUE "InternalName", "ZeroThumb"
      VALUE "OriginalFilename", "ZeroThumb.dll"
      VALUE "ProductName", "Zero (零)"
      VALUE "ProductVersion", "1.2.10.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#,
        )
        .expect("write zero_thumb.rc");

        let status = Command::new(&rc)
            .current_dir(&out_dir)
            .args([
                "/nologo",
                "/c65001",
                "/fo",
                res_path.to_str().unwrap(),
                rc_path.to_str().unwrap(),
            ])
            .status()
            .expect("invoke rc.exe");
        assert!(status.success(), "rc.exe failed for ZeroThumb");
        println!("cargo:rustc-cdylib-link-arg={}", res_path.display());
    }
}

fn find_windows_sdk_x64_bin() -> Option<PathBuf> {
    let base = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if !base.exists() {
        return None;
    }
    let mut versions: Vec<PathBuf> = fs::read_dir(base)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("x64/rc.exe").exists())
        .collect();
    versions.sort();
    versions.pop().map(|v| v.join("x64"))
}
