use std::path::PathBuf;
use std::process::Command;

fn newest_modified(path: &std::path::Path) -> Option<std::time::SystemTime> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.is_file() {
        return metadata.modified().ok();
    }
    std::fs::read_dir(path)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| newest_modified(&entry.path()))
        .max()
}

fn main() {
    // Tell Cargo to re-run if dashboard source changes
    println!("cargo:rerun-if-changed=../../dashboard/src");
    println!("cargo:rerun-if-changed=../../dashboard/package.json");
    println!("cargo:rerun-if-changed=../../dashboard/vite.config.js");
    println!("cargo:rerun-if-changed=../../dashboard/index.html");
    println!("cargo:rerun-if-changed=../../dashboard/package-lock.json");

    let dashboard_dir = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo must provide CARGO_MANIFEST_DIR"),
    )
    .join("../../dashboard");

    // Only build if dashboard source exists
    if !dashboard_dir.join("package.json").exists() {
        return;
    }

    let dashboard_dir = dashboard_dir
        .canonicalize()
        .expect("dashboard directory should be readable");
    // `cmd.exe` treats Windows' verbatim `\\?\C:\...` paths as UNC paths and
    // silently changes its working directory to C:\Windows. npm then cannot
    // find package.json. Convert only that prefix back to a normal drive path.
    #[cfg(windows)]
    let dashboard_dir = {
        let path = dashboard_dir.to_string_lossy().into_owned();
        PathBuf::from(path.strip_prefix(r"\\?\").unwrap_or(&path))
    };

    let output = dashboard_dir.join("dist/index.html");
    let newest_input = [
        dashboard_dir.join("src"),
        dashboard_dir.join("public"),
        dashboard_dir.join("package.json"),
        dashboard_dir.join("vite.config.js"),
        dashboard_dir.join("index.html"),
        dashboard_dir.join("package-lock.json"),
    ]
    .iter()
    .filter_map(|path| newest_modified(path))
    .max();
    if output.exists()
        && newest_input.is_some_and(|input| {
            output
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|built| built >= input)
        })
    {
        return;
    }

    // Check if Node is available
    let node_check = Command::new("node").arg("--version").output();
    if node_check.is_err() {
        println!("cargo:warning=Node.js not found — dashboard will not be built.");
        println!(
            "cargo:warning=Install Node.js and run: cd dashboard && npm install && npm run build"
        );
        return;
    }

    // Dependency installation is intentionally not a Cargo build side effect.
    if !dashboard_dir.join("node_modules").exists() {
        println!("cargo:warning=Dashboard dependencies are missing; run npm install in dashboard");
        return;
    }

    // Cargo may give build scripts a verbatim Windows cwd (`\\?\C:\...`).
    // cmd.exe rejects that as a UNC working directory, so explicitly change to
    // the normalized drive path before invoking npm.
    #[cfg(windows)]
    let status = {
        use std::os::windows::process::CommandExt;
        Command::new("cmd.exe")
            .raw_arg(r#"/d /s /c "cd /d "%PUNCH_DASHBOARD_DIR%" && npm.cmd run build""#)
            .env("PUNCH_DASHBOARD_DIR", &dashboard_dir)
            .output()
    };
    #[cfg(not(windows))]
    let status = Command::new("npm")
        .args(["run", "build"])
        .current_dir(&dashboard_dir)
        .output();

    match status {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            println!(
                "cargo:warning=Dashboard build exited with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Err(error) => {
            println!(
                "cargo:warning=Could not start dashboard build: {}. Run manually: cd dashboard && npm run build",
                error
            );
        }
    }
}
