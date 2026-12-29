//! The terminal window of this computer, for `punch shell`.

use std::io::Read;
use tokio::sync::mpsc;

/// Every key goes to the other computer instead of having a meaning here, until
/// this is dropped.
pub struct RawMode(system::Saved);

impl RawMode {
    pub fn start() -> anyhow::Result<Self> {
        Ok(Self(system::start()?))
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        system::restore(&self.0);
    }
}

#[cfg(unix)]
pub fn ignores_hangup() -> bool {
    let mut now = std::mem::MaybeUninit::<libc::sigaction>::uninit();
    // SAFETY: only asks, and fills the buffer unless it fails.
    unsafe {
        libc::sigaction(libc::SIGHUP, std::ptr::null(), now.as_mut_ptr()) == 0
            && now.assume_init().sa_sigaction == libc::SIG_IGN
    }
}

/// Drop what was typed and not read yet. On Windows, a line that is half typed
/// may survive this.
pub fn forget_typed() {
    system::forget_typed();
}

/// Columns and rows.
pub fn size() -> Option<(u16, u16)> {
    system::size().filter(|(columns, rows)| *columns > 0 && *rows > 0)
}

/// Ctrl+]
const LEAVE: u8 = 0x1d;

/// What is typed, until Ctrl+] or the end of the input.
pub fn keys() -> mpsc::Receiver<Vec<u8>> {
    let (sender, keys) = mpsc::channel(64);
    std::thread::spawn(move || {
        let mut input = std::io::stdin();
        let mut buffer = [0; 4096];
        while let Ok(count) = input.read(&mut buffer) {
            let mut typed = &buffer[..count];
            if count == 0 {
                if !cfg!(windows) {
                    return;
                }
                typed = b"\x1a"; // How Rust reports Ctrl+Z on Windows.
            }
            let left = typed.iter().position(|key| *key == LEAVE);
            let typed = typed[..left.unwrap_or(typed.len())].to_vec();
            if sender.blocking_send(typed).is_err() || left.is_some() {
                return;
            }
        }
    });
    keys
}

#[cfg(unix)]
mod system {
    use std::io::Error;
    use std::mem::MaybeUninit;

    pub type Saved = libc::termios;

    pub fn start() -> anyhow::Result<Saved> {
        let mut now = MaybeUninit::uninit();
        // SAFETY: tcgetattr fills the structure if it succeeds, and the other
        // calls only read or change it.
        unsafe {
            if libc::tcgetattr(libc::STDIN_FILENO, now.as_mut_ptr()) != 0 {
                return Err(Error::last_os_error().into());
            }
            let saved = now.assume_init();
            let mut raw = saved;
            libc::cfmakeraw(&mut raw);
            if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &raw) != 0 {
                return Err(Error::last_os_error().into());
            }
            Ok(saved)
        }
    }

    pub fn restore(saved: &Saved) {
        // SAFETY: only reads the structure.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, saved) };
    }

    pub fn forget_typed() {
        // SAFETY: only takes numbers. It fails if this is not a terminal.
        unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) };
    }

    pub fn size() -> Option<(u16, u16)> {
        let mut size = MaybeUninit::<libc::winsize>::zeroed();
        // SAFETY: TIOCGWINSZ writes a winsize, for which all zeroes are valid.
        let size = unsafe {
            if libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, size.as_mut_ptr()) != 0 {
                return None;
            }
            size.assume_init()
        };
        Some((size.ws_col, size.ws_row))
    }
}

#[cfg(windows)]
mod system {
    use std::io::Error;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Console::{
        FlushConsoleInputBuffer, GetConsoleMode, GetConsoleScreenBufferInfo, SetConsoleMode,
        CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT,
        ENABLE_PROCESSED_INPUT, ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT,
        ENABLE_VIRTUAL_TERMINAL_PROCESSING,
    };

    pub struct Saved {
        input: CONSOLE_MODE,
        output: CONSOLE_MODE,
    }

    fn input() -> HANDLE {
        std::io::stdin().as_raw_handle()
    }

    fn output() -> HANDLE {
        std::io::stdout().as_raw_handle()
    }

    fn mode(console: HANDLE) -> anyhow::Result<CONSOLE_MODE> {
        let mut mode = 0;
        // SAFETY: the handle is one of the standard ones, which stay open.
        match unsafe { GetConsoleMode(console, &mut mode) } {
            0 => Err(Error::last_os_error().into()),
            _ => Ok(mode),
        }
    }

    fn set(console: HANDLE, mode: CONSOLE_MODE) -> anyhow::Result<()> {
        // SAFETY: as above.
        match unsafe { SetConsoleMode(console, mode) } {
            0 => Err(Error::last_os_error().into()),
            _ => Ok(()),
        }
    }

    pub fn start() -> anyhow::Result<Saved> {
        let saved = Saved {
            input: mode(input())?,
            output: mode(output())?,
        };
        let meanings = ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT;
        let codes = ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
        let started = set(output(), saved.output | codes).and_then(|()| {
            set(
                input(),
                saved.input & !meanings | ENABLE_VIRTUAL_TERMINAL_INPUT,
            )
        });
        if started.is_err() {
            restore(&saved);
        }
        started.map(|()| saved)
    }

    pub fn restore(saved: &Saved) {
        let _ = set(input(), saved.input);
        let _ = set(output(), saved.output);
    }

    pub fn forget_typed() {
        // SAFETY: the handle is a standard one. It fails if this is no console.
        unsafe { FlushConsoleInputBuffer(input()) };
    }

    pub fn size() -> Option<(u16, u16)> {
        let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
        // SAFETY: writes the structure, whose handle is a standard one.
        if unsafe { GetConsoleScreenBufferInfo(output(), &mut info) } == 0 {
            return None;
        }
        let window = info.srWindow;
        let columns = window.Right.checked_sub(window.Left)?.checked_add(1)?;
        let rows = window.Bottom.checked_sub(window.Top)?.checked_add(1)?;
        Some((columns.try_into().ok()?, rows.try_into().ok()?))
    }
}
