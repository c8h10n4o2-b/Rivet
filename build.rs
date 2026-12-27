use std::{env, fs, path::PathBuf, process::Command};
fn icon() -> Vec<u8> {
    let mut b = vec![0, 0, 1, 0, 4, 0];
    let mut pixels = vec![];
    for n in [16u32, 32, 48, 128] {
        let len = 40 + n * n * 4 + n * n.div_ceil(32) * 4;
        b.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        b.extend(len.to_le_bytes());
        b.extend((70 + pixels.len() as u32).to_le_bytes());
        for v in [40, n, 2 * n, 0x200001, 0, 0, 0, 0, 0, 0] {
            pixels.extend(v.to_le_bytes())
        }
        for j in 0..n {
            for i in 0..n {
                let x = (i as f32 + 0.5) * 2. / n as f32 - 1.;
                let y = (j as f32 + 0.5) * 2. / n as f32 - 1.;
                let r = x.hypot(y);
                let hex = y.abs().max(0.866 * x.abs() + 0.5 * y.abs());
                let brass = if y > x {
                    [126, 201, 238, 255]
                } else {
                    [54, 136, 187, 255]
                };
                pixels.extend(if hex > 0.85 {
                    [0, 0, 0, 0]
                } else if hex > 0.74 || (r < 0.53 && r > 0.39) || r < 0.22 {
                    brass
                } else {
                    [30, 26, 23, 255]
                });
            }
        }
        pixels.resize(pixels.len() + (n * n.div_ceil(32) * 4) as usize, 0);
    }
    b.extend(pixels);
    b
}
fn main() {
    println!("cargo:rerun-if-changed=rivet.manifest");
    println!("cargo:rerun-if-changed=preferences.rc");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("rivet.ico"), icon()).unwrap();
    fs::copy("rivet.manifest", out.join("rivet.manifest")).unwrap();
    fs::write(
        out.join("rivet.rc"),
        concat!(
            "1 24 \"rivet.manifest\"\n101 ICON \"rivet.ico\"\n",
            include_str!("preferences.rc")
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
