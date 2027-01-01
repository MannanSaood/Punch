//! The commands for paired devices, typed into real terminal windows of two
//! "devices". Needs the real server, so it only runs with PUNCH_TEST_SERVER.

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Window {
    shown: Arc<Mutex<String>>,
    keyboard: Box<dyn Write + Send>,
    program: Box<dyn Child + Send + Sync>,
    /// How much of what was shown has been looked at.
    read: usize,
    _master: Box<dyn MasterPty + Send>,
}

impl Window {
    fn open(home: &Path, server: &str, arguments: &[&str]) -> Self {
        let size = PtySize {
            rows: 50,
            cols: 250,
            ..Default::default()
        };
        let pair = portable_pty::native_pty_system().openpty(size).unwrap();
        let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_punch"));
        command.args(["--server", server]);
        command.args(arguments);
        command.cwd(home.parent().unwrap());
        command.env("PUNCH_HOME", home);
        command.env("PUNCH_KEY_STORE", "file");
        command.env("PUNCH_RELAY", "disabled");
        let program = pair.slave.spawn_command(command).unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut keyboard = pair.master.take_writer().unwrap();
        if cfg!(windows) {
            keyboard.write_all(b"\x1b[1;1R").unwrap();
        }
        let shown = Arc::new(Mutex::new(String::new()));
        let screen = Arc::clone(&shown);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count @ 1..) = reader.read(&mut buffer) {
                let text = String::from_utf8_lossy(&buffer[..count]).into_owned();
                screen.lock().unwrap().push_str(&text);
            }
        });
        Self {
            shown,
            keyboard,
            program,
            read: 0,
            _master: pair.master,
        }
    }

    /// Wait until this appears after everything that was waited for before.
    /// Returns what came in between.
    fn see(&mut self, text: &str) -> String {
        let began = Instant::now();
        loop {
            let shown = self.shown.lock().unwrap().clone();
            if let Some(at) = shown[self.read..].find(text) {
                let between = shown[self.read..self.read + at].to_string();
                self.read += at + text.len();
                return between;
            }
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "waited for {text:?} in: {shown}"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn type_line(&mut self, text: &str) {
        self.keyboard.write_all(text.as_bytes()).unwrap();
        self.keyboard.write_all(b"\r").unwrap();
        self.keyboard.flush().unwrap();
    }

    fn answer(&mut self, text: &str) {
        self.see("(yes/no):");
        // An answer that comes faster than anybody can read does not count.
        std::thread::sleep(Duration::from_millis(1200));
        self.type_line(text);
    }

    /// Type the number that a question for a terminal shows.
    fn approve(&mut self) {
        self.see("type ");
        let number = self.see(" to give it a terminal");
        self.see("means no:");
        std::thread::sleep(Duration::from_millis(1200));
        self.type_line(&number);
    }

    fn ends(&mut self) -> bool {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            if let Some(status) = self.program.try_wait().unwrap() {
                return status.success();
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("still running: {}", self.shown.lock().unwrap());
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.program.kill();
    }
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn two_devices_pair_and_one_controls_the_other() {
    let Ok(server) = std::env::var("PUNCH_TEST_SERVER") else {
        return;
    };
    // Some shells tell what they start to ignore Ctrl+C, which is passed on.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 0);
    }
    let folder = std::env::temp_dir().join(format!("punch-commands-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let folder = Folder(folder);
    let (computer, phone) = (folder.0.join("computer"), folder.0.join("phone"));
    let on = |home: &Path, arguments: &[&str]| Window::open(home, &server, arguments);

    for (home, name) in [(&computer, "computer"), (&phone, "phone")] {
        let mut naming = on(home, &["devices", "name", name]);
        naming.see("now called");
        assert!(naming.ends());
    }
    let mut host = on(&computer, &["pair"]);
    host.see("Code: ");
    let code = host.see("On the other device");
    let code: String = code.chars().take_while(|it| !it.is_whitespace()).collect();
    let code = code.split('\u{1b}').next().unwrap().to_string();
    let mut guest = on(&phone, &["pair", &code]);
    host.see("The other device calls itself \"phone\"");
    guest.see("The other device calls itself \"computer\"");
    host.answer("yes");
    guest.answer("yes");
    host.see("Paired with");
    guest.see("Paired with");
    assert!(host.ends() && guest.ends());

    // Terminals need both switches.
    let mut allowing = on(
        &computer,
        &["devices", "allow", "phone", "terminal", "files"],
    );
    allowing.answer("yes");
    allowing.see("phone may use here: files, terminal");
    assert!(allowing.ends());
    let mut switching = on(&computer, &["devices", "terminals", "on"]);
    let special = shows_special_rights(&mut switching);
    if special {
        assert!(!switching.ends());
    } else {
        switching.answer("yes");
        switching.see("On.");
        assert!(switching.ends());
    }

    let mut listening = on(&computer, &["listen"]);
    listening.see("Ready.");
    std::fs::write(phone.join("photo.txt"), b"a photo").unwrap();
    let photo = phone.join("photo.txt");
    let mut sending = on(
        &phone,
        &["send", photo.to_str().unwrap(), "--to", "computer"],
    );
    listening.see("phone wants to send:");
    listening.answer("yes");
    sending.see("Sent.");
    assert!(sending.ends());
    listening.see("Saved and verified");
    assert_eq!(
        std::fs::read(folder.0.join("photo.txt")).unwrap(),
        b"a photo"
    );

    let trip = phone.join("trip");
    std::fs::create_dir_all(trip.join("day 1")).unwrap();
    std::fs::write(trip.join("day 1/a.txt"), b"a note").unwrap();
    std::fs::write(trip.join("tool.exe"), b"a program").unwrap();
    let trip = trip.to_str().unwrap();
    let mut sending = on(&phone, &["send", trip, "--to", "computer"]);
    listening.see("2 files");
    listening.see("tool.exe");
    listening.see("WARNING");
    listening.answer("yes");
    sending.see("Sent.");
    assert!(sending.ends());
    listening.see("Saved and verified");
    assert_eq!(
        std::fs::read(folder.0.join("trip/day 1/a.txt")).unwrap(),
        b"a note"
    );

    let mut shell = on(&phone, &["shell", "computer"]);
    if special {
        shell.see("does not allow that");
        assert!(!shell.ends());
        return;
    }
    listening.see("phone wants a TERMINAL");
    listening.approve();
    listening.see("phone HAS A TERMINAL");
    shell.see("To leave");
    // What is typed is echoed, so the answer has to look different.
    shell.type_line(match cfg!(windows) {
        true => "echo punch$(1+1)works",
        false => "echo punch$((1+1))works",
    });
    shell.see("punch2works");
    shell.keyboard.write_all(b"\x1d").unwrap();
    shell.see("Back on this computer");
    assert!(shell.ends());
    listening.see("The terminal is closed");

    let mut stopped = on(&phone, &["shell", "computer"]);
    listening.approve();
    stopped.see("To leave");
    listening.see("HAS A TERMINAL");
    let mut stop = on(&computer, &["stop"]);
    assert!(stop.ends());
    stopped.see("Back on this computer: it was stopped on the computer");
    assert!(stopped.ends());

    let mut history = on(&computer, &["devices", "history"]);
    history.see("phone  (terminal; approved here;");
    history.see("phone  (terminal; approved here;");
    let mut renaming = on(&computer, &["devices", "rename", "phone", "My phone"]);
    renaming.see("phone is now called My phone on this device");
    assert!(renaming.ends());
    let mut removing = on(&computer, &["devices", "remove", "my phone"]);
    removing.see("My phone is removed");
    assert!(removing.ends());
    let mut sending = on(
        &phone,
        &["send", photo.to_str().unwrap(), "--to", "computer"],
    );
    // Either it still got through to be told no, or not even that.
    sending.see("Error: the other device ");
    let reason = sending.see("\n");
    assert!(
        reason.contains("cannot be reached") || reason.contains("does not allow that"),
        "{reason}"
    );
    assert!(!sending.ends());
    listening.see("No device is paired with this one any more.");
    listening.keyboard.write_all(b"\x03").unwrap();
    listening.see("Stopped.");
    assert!(listening.ends());
}

/// Whether Punch refuses because whoever runs this test is an administrator.
fn shows_special_rights(window: &mut Window) -> bool {
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(20) {
        let shown = window.shown.lock().unwrap().clone();
        if shown.contains("(yes/no)") {
            return false;
        }
        if shown.contains("special rights now") {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("no answer: {}", window.shown.lock().unwrap());
}
