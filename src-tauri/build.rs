//! Stage the file dual-deck sidecar before Tauri copies `externalBin` binaries.
//!
//! The staged file is `binaries/aloud-file-engine-$TARGET` (plus `.exe` on
//! Windows). `tauri_build` then copies it next to the desktop executable, which
//! is where a packaged app finds it. The sidecar is built into its own target
//! directory so this build script does not deadlock on the parent Cargo lock.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let target = std::env::var("TARGET").expect("TARGET");
    println!("cargo:rustc-env=ALOUD_FILE_ENGINE_TRIPLE={target}");
    println!("cargo:rerun-if-changed=../crates/aloud-file-engine");
    println!("cargo:rerun-if-changed=../Cargo.toml");
    println!("cargo:rerun-if-changed=../Cargo.lock");
    println!("cargo:rerun-if-changed=../.cargo/config.toml");

    if let Err(err) = stage_sidecar(&target) {
        panic!("failed to stage file dual-deck sidecar: {err}");
    }

    tauri_build::build();
}

fn stage_sidecar(target: &str) -> Result<(), String> {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").map_err(|err| err.to_string())?);
    let workspace = manifest_dir
        .parent()
        .ok_or("src-tauri has no parent workspace")?
        .to_path_buf();
    if !workspace.join("Cargo.toml").is_file() {
        return Err(format!(
            "workspace Cargo.toml missing at {}",
            workspace.display()
        ));
    }

    let host = std::env::var("HOST").unwrap_or_else(|_| target.to_string());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let sidecar_target = workspace.join("target").join("file-engine-sidecar");

    let mut cmd = scrubbed_cargo();
    cmd.current_dir(&workspace)
        .arg("build")
        .arg("--manifest-path")
        .arg(workspace.join("Cargo.toml"))
        .arg("-p")
        .arg("aloud-file-engine")
        .arg("--target-dir")
        .arg(&sidecar_target);
    if profile == "release" {
        cmd.arg("--release");
    }
    if host != target {
        cmd.arg("--target").arg(target);
    }

    let status = cmd
        .status()
        .map_err(|err| format!("could not launch cargo for the sidecar: {err}"))?;
    if !status.success() {
        return Err(format!("sidecar cargo build exited with {status}"));
    }

    let built = sidecar_output(&sidecar_target, &host, target, &profile);
    if !built.is_file() {
        return Err(format!("sidecar binary missing at {}", built.display()));
    }

    let dest_dir = manifest_dir.join("binaries");
    std::fs::create_dir_all(&dest_dir).map_err(|err| err.to_string())?;
    let dest = dest_dir.join(staged_name(target));
    copy_if_changed(&built, &dest)?;
    Ok(())
}

fn staged_name(target: &str) -> String {
    let mut name = format!("aloud-file-engine-{target}");
    if target.contains("windows") {
        name.push_str(".exe");
    }
    name
}

fn sidecar_output(target_dir: &Path, host: &str, target: &str, profile: &str) -> PathBuf {
    let profile_dir = if profile == "release" {
        "release"
    } else {
        "debug"
    };
    let exe = if target.contains("windows") {
        "aloud-file-engine.exe"
    } else {
        "aloud-file-engine"
    };
    if host == target {
        target_dir.join(profile_dir).join(exe)
    } else {
        target_dir.join(target).join(profile_dir).join(exe)
    }
}

fn copy_if_changed(src: &Path, dest: &Path) -> Result<(), String> {
    if dest.is_file()
        && std::fs::read(src).map_err(|err| err.to_string())?
            == std::fs::read(dest).map_err(|err| err.to_string())?
    {
        return Ok(());
    }
    std::fs::copy(src, dest).map_err(|err| format!("copy sidecar: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(dest)
            .map_err(|err| err.to_string())?
            .permissions();
        perms.set_mode(perms.mode() | 0o755);
        std::fs::set_permissions(dest, perms).map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn scrubbed_cargo() -> Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cmd = Command::new(cargo);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy();
        let scrub = name == "OUT_DIR"
            || name == "TARGET"
            || name == "HOST"
            || name == "PROFILE"
            || name == "DEBUG"
            || name == "OPT_LEVEL"
            || name == "NUM_JOBS"
            || name == "RUSTC"
            || name == "RUSTDOC"
            || name == "RUSTC_WRAPPER"
            || name == "MAKEFLAGS"
            || name == "MFLAGS"
            || (name.starts_with("CARGO_") && name != "CARGO_HOME")
            || name.starts_with("DEP_");
        if scrub {
            cmd.env_remove(key);
        }
    }
    cmd
}
