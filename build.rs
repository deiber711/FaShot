use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=fashot.ico");
    println!("cargo:rerun-if-changed=fashot.rc");
    println!("cargo:rerun-if-env-changed=RC");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icon.res");
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            let root = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
            root.read_dir()
                .ok()?
                .flatten()
                .map(|e| e.path().join("x64/rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| "rc.exe".into());
    assert!(
        Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&out)
            .arg("fashot.rc")
            .status()
            .expect("Se requiere Windows SDK")
            .success()
    );
    println!("cargo:rustc-link-arg={}", out.display());
}
