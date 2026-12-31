use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=shaders/quad_vs.hlsl");
    println!("cargo:rerun-if-changed=shaders/image_ps.hlsl");
    println!("cargo:rerun-if-changed=shaders/ambient_ps.hlsl");
    println!("cargo:rerun-if-changed=shaders/liquid_glass_ps.hlsl");
    println!("cargo:rerun-if-changed=shaders/corner_mask_ps.hlsl");
    println!("cargo:rerun-if-changed=shaders/wallpaper_ps.hlsl");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ZERO_EMBED_THUMB_DLL");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR missing"));

    // Embed built ZeroThumb.dll when ZERO_EMBED_THUMB_DLL is supplied (e.g. by build_dist.ps1),
    // or create an empty placeholder so single-pass `cargo test` always compiles cleanly.
    let embedded_thumb_dst = out_dir.join("ZeroThumb.dll");
    let mut embedded_ok = false;
    if let Ok(dll_src) = env::var("ZERO_EMBED_THUMB_DLL") {
        let src_path = PathBuf::from(dll_src.trim());
        if src_path.is_file() {
            println!("cargo:rerun-if-changed={}", src_path.display());
            fs::copy(&src_path, &embedded_thumb_dst).expect("copy ZeroThumb.dll into OUT_DIR");
            embedded_ok = true;
        }
    }
    if !embedded_ok {
        fs::write(&embedded_thumb_dst, &[]).expect("write placeholder ZeroThumb.dll");
    }

    let sdk_bin = find_windows_sdk_x64_bin().expect("Windows 10/11 SDK x64 bin not found");
    let fxc = sdk_bin.join("fxc.exe");
    let rc = sdk_bin.join("rc.exe");

    // 1. Pre-compile HLSL shaders into binary .cso (0.0 ms runtime compile cost)
    compile_shader(
        &fxc,
        &manifest_dir.join("shaders/quad_vs.hlsl"),
        &out_dir.join("quad_vs.cso"),
        "vs_5_0",
    );
    compile_shader(
        &fxc,
        &manifest_dir.join("shaders/image_ps.hlsl"),
        &out_dir.join("image_ps.cso"),
        "ps_5_0",
    );
    compile_shader(
        &fxc,
        &manifest_dir.join("shaders/ambient_ps.hlsl"),
        &out_dir.join("ambient_ps.cso"),
        "ps_5_0",
    );
    compile_shader(
        &fxc,
        &manifest_dir.join("shaders/liquid_glass_ps.hlsl"),
        &out_dir.join("liquid_glass_ps.cso"),
        "ps_5_0",
    );
    compile_shader(
        &fxc,
        &manifest_dir.join("shaders/corner_mask_ps.hlsl"),
        &out_dir.join("corner_mask_ps.cso"),
        "ps_5_0",
    );
    compile_shader(
        &fxc,
        &manifest_dir.join("shaders/wallpaper_ps.hlsl"),
        &out_dir.join("wallpaper_ps.cso"),
        "ps_5_0",
    );

    // 2. Generate crisp multi-resolution geometric 'Zero' icon (.ico)
    let ico_path = out_dir.join("zero.ico");
    write_zero_ico(&ico_path);

    // 3. Generate PerMonitorV2 DPI + UTF-8 manifest
    let app_manifest_path = out_dir.join("Zero.manifest");
    fs::write(
        &app_manifest_path,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="1.2.10.0" processorArchitecture="amd64" name="Zero.Viewer" type="win32"/>
  <description>Zero (零)</description>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>
"#,
    )
    .expect("write Zero.manifest");

    // 4. Compile Windows resource (.rc -> .res) with explicit UTF-8 code page (65001) and link into Zero.exe
    let rc_path = out_dir.join("zero.rc");
    let res_path = out_dir.join("zero.res");
    fs::write(
        &rc_path,
        r#"#pragma code_page(65001)
1 ICON "zero.ico"
1 24 "Zero.manifest"
1 VERSIONINFO
FILEVERSION 1,2,10,0
PRODUCTVERSION 1,2,10,0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Zero Open Source"
      VALUE "FileDescription", "Zero (零)"
      VALUE "FileVersion", "1.2.10.0"
      VALUE "InternalName", "Zero"
      VALUE "OriginalFilename", "Zero.exe"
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
    .expect("write zero.rc");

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
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bin=Zero={}", res_path.display());
}

fn compile_shader(fxc: &Path, src: &Path, dst: &Path, profile: &str) {
    let output = Command::new(fxc)
        .args([
            "/nologo",
            "/T",
            profile,
            "/E",
            "main",
            "/O3",
            "/Fo",
            dst.to_str().unwrap(),
            src.to_str().unwrap(),
        ])
        .output()
        .expect("invoke fxc.exe");
    if !output.status.success() {
        panic!(
            "fxc.exe failed for {}:\n{}\n{}",
            src.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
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
        .filter(|p| p.join("x64/fxc.exe").exists() && p.join("x64/rc.exe").exists())
        .collect();
    versions.sort();
    versions.pop().map(|v| v.join("x64"))
}

/// Generate a crisp anti-aliased multi-size ICO (obsidian squircle + luminous geometric '0' ring).
fn write_zero_ico(path: &Path) {
    let sizes: &[u32] = &[16, 32, 48, 256];
    let mut images: Vec<(u32, Vec<u8>)> = Vec::new();
    for &sz in sizes {
        images.push((sz, build_ico_bmp_frame(sz)));
    }

    let mut out = Vec::new();
    // ICONDIR
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = 6 + images.len() * 16;
    for (sz, data) in &images {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in images {
        out.extend_from_slice(&data);
    }
    fs::write(path, out).expect("write zero.ico");
}

fn build_ico_bmp_frame(size: u32) -> Vec<u8> {
    let s = size as usize;
    let mask_stride = ((s + 31) / 32) * 4;
    let mut buf = Vec::with_capacity(40 + s * s * 4 + mask_stride * s);

    // BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(size as i32).to_le_bytes());
    buf.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // XOR + AND height
    buf.extend_from_slice(&1u16.to_le_bytes()); // planes
    buf.extend_from_slice(&32u16.to_le_bytes()); // bit count
    buf.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    buf.extend_from_slice(&((s * s * 4) as u32).to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up BGRA pixels
    let half = size as f32 * 0.5;
    for y in (0..size).rev() {
        for x in 0..size {
            let nx = (x as f32 + 0.5 - half) / half;
            let ny = (y as f32 + 0.5 - half) / half;
            // Superellipse squircle background
            let sq = (nx.abs().powf(4.2) + ny.abs().powf(4.2)).powf(1.0 / 4.2);
            let aa = 2.0 / size as f32;
            let bg_alpha = smoothstep(0.96, 0.96 - aa * 1.5, sq);

            // Clean obsidian gradient
            let t = ((ny + 1.0) * 0.5).clamp(0.0, 1.0);
            let mut r = 20.0 + 18.0 * (1.0 - t);
            let mut g = 22.0 + 20.0 * (1.0 - t);
            let mut b = 28.0 + 26.0 * (1.0 - t);

            // Geometric "0" ring (pure white-ice accent)
            let ex = nx / 0.44;
            let ey = ny / 0.56;
            let er = (ex * ex + ey * ey).sqrt();
            let ring_dist = (er - 1.0).abs();
            let ring_cov = smoothstep(0.24, 0.24 - aa * 2.5, ring_dist);

            // Subtle inner specular rim
            let rim = smoothstep(0.95, 0.89, sq) * (1.0 - smoothstep(0.90, 0.84, sq)) * 0.16;
            r = r * (1.0 - rim) + 210.0 * rim;
            g = g * (1.0 - rim) + 225.0 * rim;
            b = b * (1.0 - rim) + 255.0 * rim;

            r = r * (1.0 - ring_cov) + 245.0 * ring_cov;
            g = g * (1.0 - ring_cov) + 248.0 * ring_cov;
            b = b * (1.0 - ring_cov) + 255.0 * ring_cov;

            buf.push(b.clamp(0.0, 255.0) as u8);
            buf.push(g.clamp(0.0, 255.0) as u8);
            buf.push(r.clamp(0.0, 255.0) as u8);
            buf.push((bg_alpha * 255.0).clamp(0.0, 255.0) as u8);
        }
    }

    // AND mask (all 0 -> alpha channel drives transparency)
    buf.resize(buf.len() + mask_stride * s, 0u8);
    buf
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
