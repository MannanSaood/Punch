//! Puts the dashboard where the library can embed it.
//!
//! The dashboard is optional: without Node.js, Punch still builds and shows a
//! page that explains how to add it. Releases set PUNCH_REQUIRE_DASHBOARD so
//! that they can never ship without it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;
use std::{env, fs, io};

const REQUIRE_VARIABLE: &str = "PUNCH_REQUIRE_DASHBOARD";
const SOURCES: [&str; 6] = [
    "src",
    "public",
    "package.json",
    "package-lock.json",
    "vite.config.js",
    "index.html",
];
const MISSING_PAGE: &str = "<!DOCTYPE html>
<html lang=\"en\">
<head><meta charset=\"UTF-8\"><title>PUNCH</title></head>
<body style=\"font-family:system-ui,sans-serif\">
<h1>This copy of Punch was built without its dashboard</h1>
<p>Install Node.js, run <code>npm ci</code> in the <code>dashboard</code> folder, then build Punch again.</p>
</body>
</html>
";

fn main() {
    let dashboard = Path::new(&variable("CARGO_MANIFEST_DIR")).join("../../dashboard");
    let embedded = PathBuf::from(variable("OUT_DIR")).join("dashboard");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed={REQUIRE_VARIABLE}");
    // Cargo reruns this script on every build if a path here does not exist.
    for path in SOURCES.map(|name| dashboard.join(name)) {
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }

    let result = built(&dashboard).and_then(|dist| {
        embed(&embedded, |folder| copy_folder(&dist, folder))
            .map_err(|error| format!("could not copy the dashboard: {error}"))
    });
    if let Err(reason) = result {
        assert!(
            env::var_os(REQUIRE_VARIABLE).is_none(),
            "{REQUIRE_VARIABLE} is set, but {reason}"
        );
        println!("cargo:warning=building without the dashboard: {reason}");
        embed(&embedded, |folder| {
            fs::write(folder.join("index.html"), MISSING_PAGE)
        })
        .expect("OUT_DIR should be writable");
    }
}

fn variable(name: &str) -> std::ffi::OsString {
    env::var_os(name).unwrap_or_else(|| panic!("Cargo sets {name}"))
}

/// The folder with the finished dashboard, built first if it is out of date.
fn built(dashboard: &Path) -> Result<PathBuf, String> {
    let dist = dashboard.join("dist");
    let finished = fs::metadata(dist.join("index.html")).and_then(|file| file.modified());
    let changed = SOURCES
        .iter()
        .filter_map(|name| newest_change(&dashboard.join(name)))
        .max()
        .ok_or("its source code is not here")?;
    if finished.is_ok_and(|finished| finished >= changed) {
        return Ok(dist);
    }

    // Installing packages from the internet is left to the person building.
    let vite = dashboard.join("node_modules/vite/bin/vite.js");
    if !vite.exists() {
        return Err("its packages are not installed (run `npm ci` in dashboard)".into());
    }
    // Starting Vite directly avoids npm, which is a batch file on Windows.
    let output = Command::new("node")
        .args(["node_modules/vite/bin/vite.js", "build"])
        .current_dir(dashboard)
        .output()
        .map_err(|error| format!("Node.js could not be started: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "its build failed: {}",
            String::from_utf8_lossy(&output.stderr)
                .trim()
                .replace('\n', " ")
        ));
    }
    Ok(dist)
}

fn newest_change(path: &Path) -> Option<SystemTime> {
    let metadata = fs::metadata(path).ok()?;
    let own = metadata.modified().ok();
    if metadata.is_file() {
        return own;
    }
    // A folder's own time changes when something in it is deleted.
    fs::read_dir(path)
        .ok()?
        .flatten()
        .filter_map(|entry| newest_change(&entry.path()))
        .chain(own)
        .max()
}

fn embed(folder: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)?;
    fill(folder)
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
