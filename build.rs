// SPDX-License-Identifier: MPL-2.0
use std::{env, fs, path::PathBuf, process::Command};

#[path = "src/preview_types.rs"]
mod preview_types;

// Generate the native checkbox grid from the same catalogue as the decoder.
fn preview_controls() -> String {
    use preview_types::*;
    use std::fmt::Write;
    let mut rc = String::new();
    let mut y = 19;
    for (group, types) in GROUPS.iter().enumerate() {
        let name = [
            "Microsoft Office",
            "Images and PDF",
            "Text and data",
            "Code and scripts",
            "Video",
            "Audio",
        ][group];
        if group >= 4 {
            y = 279;
        }
        let start = if types == &VIDEO { 18 } else { 278 };
        writeln!(
            rc,
            r#"    CONTROL "{name}", {}, "Button", 0x50010005, {start}, {y}, 195, 12"#,
            heading(group)
        )
        .unwrap();
        y += 15;
        let office = types == &OFFICE;
        let cols = if office { 2 } else { 5 };
        for (i, ext) in types.iter().enumerate() {
            let row = y + 14 * (i / cols);
            let x = if office {
                if i % 2 == 0 {
                    let app = ["Word", "Excel", "PowerPoint"][i / 2];
                    writeln!(rc, r#"    LTEXT "{app}", -1, 289, {}, 71, 12"#, row + 1).unwrap();
                }
                364 + 68 * (i % 2)
            } else {
                start + 11 + 45 * (i % cols)
            };
            let width = if office { 66 } else { 45 };
            writeln!(
                rc,
                r#"    CONTROL "{ext}", {}, "Button", 0x50010003, {x}, {row}, {width}, 12"#,
                item(group, i)
            )
            .unwrap();
        }
        y += types.len().div_ceil(cols) * 14 + 7;
        assert!(
            y <= if group < 4 { 270 } else { 330 },
            "Preview options exceed dialog bounds"
        );
    }
    rc
}

// 256 is encoded as zero in an ICO directory entry. Include common fractional
// DPI sizes so the title bar doesn't need a resampled 32px icon.
const SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

fn sample(x: f64, y: f64) -> Option<[u32; 3]> {
    let hex = y.abs().max(0.866 * x.abs() + 0.5 * y.abs());
    if hex > 0.85 {
        return None;
    }
    let r = x.hypot(y);
    // DIB rows run bottom-up, and the byte order is BGR.
    Some(if (r > 0.47 && r < 0.70) || r < 0.29 {
        if y > x {
            [126, 201, 238]
        } else {
            [54, 136, 187]
        }
    } else {
        [61, 58, 55]
    })
}

fn pixel(i: u32, j: u32, n: u32) -> [u8; 4] {
    const GRID: u32 = 8;
    let coord = |k: u32| (2 * k + 1) as f64 / (GRID * n) as f64 - 1.;
    let mut sum = [0u32; 3];
    let mut covered = 0;
    for dy in 0..GRID {
        for dx in 0..GRID {
            if let Some(bgr) = sample(coord(i * GRID + dx), coord(j * GRID + dy)) {
                for (s, value) in sum.iter_mut().zip(bgr) {
                    *s += value;
                }
                covered += 1;
            }
        }
    }
    if covered == 0 {
        return [0; 4];
    }
    // Straight alpha: never mix transparent black into edge colours.
    let [b, g, r] = sum.map(|v| ((v + covered / 2) / covered) as u8);
    let alpha = (covered * 255 + GRID * GRID / 2) / (GRID * GRID);
    [b, g, r, alpha as u8]
}

fn icon() -> Vec<u8> {
    let mut b = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let directory = 6 + 16 * SIZES.len() as u32;
    let mut pixels = vec![];
    for n in SIZES {
        let stride = n.div_ceil(32) * 4;
        let mut mask = vec![0u8; (n * stride) as usize];
        let len = 40 + n * n * 4 + n * stride;
        b.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        b.extend(len.to_le_bytes());
        b.extend((directory + pixels.len() as u32).to_le_bytes());
        for v in [40, n, 2 * n, 0x200001, 0, 0, 0, 0, 0, 0] {
            pixels.extend(v.to_le_bytes())
        }
        for j in 0..n {
            for i in 0..n {
                let bgra = pixel(i, j, n);
                if bgra[3] == 0 {
                    mask[(j * stride + i / 8) as usize] |= 0x80 >> (i % 8);
                }
                pixels.extend(bgra);
            }
        }
        pixels.extend(mask);
    }
    b.extend(pixels);
    b
}
// English (Australia), Unicode. The numeric fields and the manifest use
// four 16-bit components. ProductVersion retains Cargo's release string.
fn version_resource(version: &str) -> String {
    let numbers = version.replace('.', ",");
    let product = env!("CARGO_PKG_VERSION");
    format!(
        r#"
LANGUAGE 9, 3
1 VERSIONINFO
 FILEVERSION {numbers}
 PRODUCTVERSION {numbers}
 FILEFLAGSMASK 0x3fL
 FILEFLAGS 0x0L
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "0C0904B0"
        BEGIN
            VALUE "CompanyName", "Project Rivet\0"
            VALUE "FileDescription", "Rivet File Manager\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "Rivet\0"
            VALUE "LegalCopyright", L"Copyright \x00A9 2026 Project Rivet\0"
            VALUE "OriginalFilename", "Rivet.exe\0"
            VALUE "ProductName", "Rivet\0"
            VALUE "ProductVersion", "{product}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0C09, 1200
    END
END
"#
    )
}
fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=rivet.manifest.in");
    println!("cargo:rerun-if-changed=preferences.rc");
    println!("cargo:rerun-if-changed=src/preview_types.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("rivet.ico"), icon()).unwrap();
    let version = format!(
        "{}.{}.{}.0",
        env!("CARGO_PKG_VERSION_MAJOR").parse::<u16>().unwrap(),
        env!("CARGO_PKG_VERSION_MINOR").parse::<u16>().unwrap(),
        env!("CARGO_PKG_VERSION_PATCH").parse::<u16>().unwrap()
    );
    fs::write(
        out.join("rivet.manifest"),
        include_str!("rivet.manifest.in").replace("@FILE_VERSION@", &version),
    )
    .unwrap();
    fs::write(
        out.join("rivet.rc"),
        format!(
            "1 24 \"rivet.manifest\"\n101 ICON \"rivet.ico\"\n{}\n{}",
            include_str!("preferences.rc").replace("// PREVIEW_EXTENSIONS", &preview_controls()),
            version_resource(&version)
        ),
    )
    .unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let (tool, args) = if msvc {
        ("rc.exe", vec!["/nologo", "rivet.rc"])
    } else {
        ("windres", vec!["rivet.rc", "-O", "coff", "-o", "rivet.o"])
    };
    assert!(
        Command::new(tool)
            .args(args)
            .current_dir(&out)
            .status()
            .unwrap()
            .success()
    );
    println!(
        "cargo:rustc-link-arg={}",
        out.join(if msvc { "rivet.res" } else { "rivet.o" })
            .display()
    );
}
