//! Starting with the system. It is off until the person turns it on, and only
//! ever for this account.

use std::io;
use std::path::PathBuf;

/// Starts Punch without a window in front of whatever the person does.
pub const HIDDEN: &str = "--hidden";

/// The program that has to start.
fn program() -> io::Result<PathBuf> {
    // An AppImage runs from a folder that is gone afterwards.
    match std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
        Some(image) => Ok(image.into()),
        None => std::env::current_exe(),
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use windows_registry::{Result, CURRENT_USER};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// The task manager notes there what the person turned off in it.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const NAME: &str = "Punch";

    /// In quotes, or Windows would try `C:\Users\Some.exe` for `C:\Users\Some One\...`.
    pub fn entry(program: &str) -> String {
        format!("\"{program}\" {HIDDEN}")
    }

    fn turned_off() -> bool {
        let noted = CURRENT_USER
            .open(APPROVED)
            .and_then(|it| it.get_value(NAME));
        noted.is_ok_and(|it| it.first().is_some_and(|it| it & 1 == 1))
    }

    pub fn is_on(program: &str) -> bool {
        let found = CURRENT_USER.open(RUN).and_then(|it| it.get_string(NAME));
        found.is_ok_and(|it| it == entry(program)) && !turned_off()
    }

    pub fn set(program: &str, on: bool) -> io::Result<()> {
        let change = || -> Result<()> {
            let run = CURRENT_USER.create(RUN)?;
            if turned_off() {
                CURRENT_USER.create(APPROVED)?.remove_value(NAME)?;
            }
            match on {
                true => run.set_string(NAME, entry(program)),
                false if run.get_type(NAME).is_err() => Ok(()),
                false => run.remove_value(NAME),
            }
        };
        change().map_err(io::Error::other)
    }
}

#[cfg(unix)]
mod system {
    use super::*;

    #[cfg(target_os = "macos")]
    fn file() -> Option<PathBuf> {
        let name = "Library/LaunchAgents/io.github.mannansaood.punch.plist";
        dirs::home_dir().map(|it| it.join(name))
    }

    #[cfg(not(target_os = "macos"))]
    fn file() -> Option<PathBuf> {
        dirs::config_dir().map(|it| it.join("autostart/io.github.mannansaood.punch.desktop"))
    }

    #[cfg(target_os = "macos")]
    pub fn entry(program: &str) -> String {
        let program = program
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>io.github.mannansaood.punch</string>
  <key>ProgramArguments</key><array><string>{program}</string><string>{HIDDEN}</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
        )
    }

    #[cfg(not(target_os = "macos"))]
    pub fn entry(program: &str) -> String {
        // Two rules, one after the other: quoting in `Exec`, and then escaping
        // in the values of these files.
        let mut quoted = String::new();
        for letter in program.chars() {
            match letter {
                '"' | '`' | '$' | '\\' => quoted.extend(['\\', letter]),
                '%' => quoted.push_str("%%"),
                letter => quoted.push(letter),
            }
        }
        let quoted = quoted.replace('\\', r"\\");
        format!(
            "[Desktop Entry]\nType=Application\nName=Punch\nExec=\"{quoted}\" {HIDDEN}\n\
             Icon=punch-app\nTerminal=false\n"
        )
    }

    pub fn is_on(program: &str) -> bool {
        let found = file().and_then(|it| std::fs::read_to_string(it).ok());
        found.is_some_and(|it| it == entry(program))
    }

    pub fn set(program: &str, on: bool) -> io::Result<()> {
        let file = file().ok_or_else(|| io::Error::other("this account has no home folder"))?;
        if on {
            std::fs::create_dir_all(file.parent().expect("it is in a folder"))?;
            return std::fs::write(file, entry(program));
        }
        match std::fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

pub fn is_on() -> bool {
    program().is_ok_and(|it| it.to_str().is_some_and(system::is_on))
}

pub fn set(on: bool) -> io::Result<()> {
    let program = program()?;
    let program = program
        .to_str()
        .filter(|it| !it.contains(['\n', '\r']))
        .ok_or_else(|| io::Error::other("Punch is in a folder with a name that cannot be used"))?;
    system::set(program, on)
}

#[cfg(test)]
mod tests {
    use super::system::entry;

    #[test]
    #[cfg(windows)]
    fn spaces_do_not_start_another_program() {
        let entry = entry(r"C:\Users\Some One\Punch\punch-app.exe");
        assert_eq!(entry, r#""C:\Users\Some One\Punch\punch-app.exe" --hidden"#);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_folder_cannot_add_to_the_file() {
        let entry = entry("/Users/a/<b>&c/punch-app");
        assert!(entry.contains("<string>/Users/a/&lt;b&gt;&amp;c/punch-app</string>"));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_folder_cannot_add_to_the_command() {
        let entry = entry("/home/a b/$(x)\"%f/punch");
        assert!(
            entry.contains("\nExec=\"/home/a b/\\\\$(x)\\\\\"%%f/punch\" --hidden\n"),
            "{entry}"
        );
    }
}
