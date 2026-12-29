//! The programs of a hosted terminal, and the account they run in.

use portable_pty::{Child, CommandBuilder, PtyPair, PtySize};
use std::time::Duration;

/// For programs to save their work when their terminal goes away.
const LAST_WORDS: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    Ordinary,
    /// Can become administrator without anybody noticing.
    #[cfg_attr(not(windows), allow(dead_code))]
    Administrator,
    /// Is root, an administrator or a system service right now.
    Elevated,
}

/// Open a terminal. The library that does so looks for a `conpty.dll`, which
/// Windows would also take from the current folder and from that of Punch, where
/// a file from another device may be. So until it is open, only the system's own
/// folder counts, and afterwards never the current one.
pub fn open_pty(size: PtySize) -> anyhow::Result<PtyPair> {
    #[cfg(windows)]
    let search = |folders| {
        // SAFETY: only takes a number.
        let set =
            unsafe { windows_sys::Win32::System::LibraryLoader::SetDefaultDllDirectories(folders) };
        anyhow::ensure!(
            set != 0,
            "the folders for system libraries could not be set"
        );
        Ok(())
    };
    #[cfg(windows)]
    search(windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32)?;
    let pair = portable_pty::native_pty_system().openpty(size);
    #[cfg(windows)]
    search(windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)?;
    pair
}

/// The user's own shell in their home folder. The other device cannot choose
/// any of it.
pub fn shell() -> anyhow::Result<CommandBuilder> {
    let mut command = system::shell();
    if let Some(home) = dirs::home_dir() {
        command.cwd(home);
    }
    let names: Vec<_> = std::env::vars_os()
        .map(|(name, _)| name)
        .filter(|name| {
            let name = name.to_string_lossy().to_uppercase();
            name.starts_with("PUNCH_")
        })
        .collect();
    names.iter().for_each(|name| command.env_remove(name));
    Ok(command)
}

pub fn account() -> anyhow::Result<Account> {
    system::account()
}

/// The shell and what was started from it. Dropping this ends all of it.
pub struct Processes {
    shell: Box<dyn Child + Send + Sync>,
    group: system::Group,
}

impl Processes {
    pub fn new(shell: Box<dyn Child + Send + Sync>) -> anyhow::Result<Self> {
        let mut shell = shell;
        match system::Group::of(&*shell) {
            Ok(group) => Ok(Self { shell, group }),
            Err(error) => {
                // It could not be stopped reliably later, so it must not run.
                let _ = shell.kill();
                Err(error)
            }
        }
    }

    pub fn shell_has_ended(&mut self) -> anyhow::Result<bool> {
        Ok(self.shell.try_wait()?.is_some())
    }

    /// End everything, politely if possible.
    pub async fn end(&mut self) {
        if self.group.hang_up() {
            tokio::time::sleep(LAST_WORDS).await;
        }
        self.group.kill();
        for _ in 0..20 {
            if !matches!(self.shell.try_wait(), Ok(None)) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
}

impl Drop for Processes {
    fn drop(&mut self) {
        self.group.kill();
        let _ = self.shell.try_wait();
    }
}

#[cfg(unix)]
mod system {
    use super::*;
    use anyhow::Context;

    pub fn shell() -> CommandBuilder {
        // A login shell, as the user's account says.
        let mut command = CommandBuilder::new_default_prog();
        command.env("TERM", "xterm-256color");
        command
    }

    pub fn account() -> anyhow::Result<Account> {
        // SAFETY: these cannot fail and touch no memory.
        let (real, effective) = unsafe { (libc::getuid(), libc::geteuid()) };
        Ok(if real == 0 || effective == 0 || has_capabilities() {
            Account::Elevated
        } else {
            Account::Ordinary
        })
    }

    /// Linux can give single rights of root to other accounts, which programs
    /// that they start would inherit. Many desktops give everybody the one to
    /// wake the computer up, which is harmless.
    #[cfg(not(target_os = "macos"))]
    fn has_capabilities() -> bool {
        rights_in(&std::fs::read_to_string("/proc/self/status").unwrap_or_default())
    }

    #[cfg(not(target_os = "macos"))]
    fn rights_in(status: &str) -> bool {
        const WAKE_ALARM: u64 = 1 << 35;
        status
            .lines()
            .filter_map(|line| line.split_once(':'))
            .filter(|(name, _)| ["CapPrm", "CapEff", "CapAmb"].contains(name))
            .any(|(_, rights)| {
                let rights = u64::from_str_radix(rights.trim(), 16);
                rights.map_or(true, |rights| rights & !WAKE_ALARM != 0)
            })
    }

    #[cfg(all(test, not(target_os = "macos")))]
    #[test]
    fn only_rights_that_matter_count() {
        let status = |rights| format!("Name:\tpunch\nCapInh:\tffff\nCapEff:\t{rights}\n");
        assert!(!rights_in(&status("0000000000000000")));
        assert!(!rights_in(&status("0000000800000000")));
        assert!(rights_in(&status("0000000800000002")));
        assert!(rights_in(&status("nonsense")));
    }

    #[cfg(target_os = "macos")]
    fn has_capabilities() -> bool {
        false
    }

    /// Everything in the session that the shell leads. A program can leave it,
    /// as it can with SSH.
    pub struct Group {
        leader: libc::pid_t,
        over: bool,
    }

    impl Group {
        pub fn of(shell: &(dyn Child + Send + Sync)) -> anyhow::Result<Self> {
            let leader = shell.process_id().context("the shell has ended already")?;
            let leader = libc::pid_t::try_from(leader)?;
            anyhow::ensure!(leader > 1, "the shell has no process");
            Ok(Self {
                leader,
                over: false,
            })
        }

        /// Whether anything was told to end, and may need a moment.
        pub fn hang_up(&self) -> bool {
            self.signal(libc::SIGHUP);
            true
        }

        pub fn kill(&mut self) {
            if std::mem::replace(&mut self.over, true) {
                return; // The number may belong to somebody else by now.
            }
            // Twice, for what was being started during the first round.
            self.signal(libc::SIGKILL);
            self.signal(libc::SIGKILL);
        }

        fn signal(&self, signal: libc::c_int) {
            for process in all_processes() {
                // SAFETY: both only take numbers. A process that is gone by now
                // makes them fail, which is fine.
                unsafe {
                    if libc::getsid(process) == self.leader {
                        libc::kill(process, signal);
                    }
                }
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn all_processes() -> Vec<libc::pid_t> {
        let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        entries
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect()
    }

    #[cfg(target_os = "macos")]
    fn all_processes() -> Vec<libc::pid_t> {
        let mut all = vec![0; 32 * 1024];
        let size = std::mem::size_of_val(all.as_slice());
        // SAFETY: the buffer is as long as it is said to be.
        let count = unsafe { libc::proc_listallpids(all.as_mut_ptr().cast(), size as libc::c_int) };
        all.truncate(usize::try_from(count).unwrap_or(0));
        all
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use anyhow::Context;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Security::{
        CheckTokenMembership, CreateWellKnownSid, GetTokenInformation, IsWellKnownSid,
        TokenElevation, TokenElevationType, TokenElevationTypeLimited, TokenUser,
        WinLocalServiceSid, WinLocalSystemSid, WinNetworkServiceSid, WinServiceSid,
        SECURITY_MAX_SID_SIZE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    pub fn shell() -> CommandBuilder {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let powershell =
            std::path::Path::new(&root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        if powershell.is_file() {
            CommandBuilder::new(powershell)
        } else {
            CommandBuilder::new_default_prog()
        }
    }

    pub fn account() -> anyhow::Result<Account> {
        let failed = "this account's rights could not be checked";
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: the handle is written on success, and then owned here.
        let token = unsafe {
            let opened = OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token);
            anyhow::ensure!(opened != 0, failed);
            OwnedHandle::from_raw_handle(token)
        };
        // A TOKEN_USER is followed by the SID it points to, and starts with a
        // pointer, so the buffer has to be aligned like one.
        let user = query(&token, TokenUser, 512).context(failed)?;
        // SAFETY: the system filled the buffer with a TOKEN_USER.
        let service = unsafe {
            let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            [WinLocalSystemSid, WinLocalServiceSid, WinNetworkServiceSid]
                .into_iter()
                .any(|known| IsWellKnownSid(sid, known) != 0)
        };
        let number = |class| {
            let value = query(&token, class, size_of::<i32>()).context(failed)?;
            anyhow::Ok((value[0] & 0xffff_ffff) as i32)
        };
        let service = service || is_service().context(failed)?;
        Ok(if service || number(TokenElevation)? != 0 {
            Account::Elevated
        } else if number(TokenElevationType)? == TokenElevationTypeLimited {
            Account::Administrator
        } else {
            Account::Ordinary
        })
    }

    /// Any account can run a service, and services can often become the system.
    /// They are in a group of their own, and in the session without a screen.
    fn is_service() -> Option<bool> {
        let mut group = [0u64; (SECURITY_MAX_SID_SIZE as usize).div_ceil(8)];
        let mut length = size_of_val(&group) as u32;
        let (mut member, mut session) = (0, 0);
        // SAFETY: the buffer is as long as it is said to be and holds a SID
        // once the first call has succeeded. The numbers are only written.
        let known = unsafe {
            CreateWellKnownSid(
                WinServiceSid,
                std::ptr::null_mut(),
                group.as_mut_ptr().cast(),
                &mut length,
            ) != 0
                && CheckTokenMembership(
                    std::ptr::null_mut(),
                    group.as_mut_ptr().cast(),
                    &mut member,
                ) != 0
                && ProcessIdToSessionId(std::process::id(), &mut session) != 0
        };
        known.then_some(member != 0 || session == 0)
    }

    /// For numbers, `size` has to be exactly theirs.
    fn query(token: &OwnedHandle, class: TOKEN_INFORMATION_CLASS, size: usize) -> Option<Vec<u64>> {
        let mut value = vec![0u64; size.div_ceil(8)];
        let mut length = 0;
        // SAFETY: the buffer is at least as long as it is said to be.
        let done = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                class,
                value.as_mut_ptr().cast(),
                size as u32,
                &mut length,
            )
        };
        (done != 0).then_some(value)
    }

    /// A job object. Windows ends everything in it when it is closed, even if
    /// Punch crashes.
    pub struct Group(OwnedHandle);

    impl Group {
        pub fn of(shell: &(dyn Child + Send + Sync)) -> anyhow::Result<Self> {
            let failed = "the programs of the terminal could not be kept together";
            let shell = shell.as_raw_handle().context(failed)?;
            // SAFETY: all handles are valid, and the structure is as long as it
            // is said to be.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                anyhow::ensure!(!job.is_null(), failed);
                let job = OwnedHandle::from_raw_handle(job);
                let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    size_of_val(&limits) as u32,
                );
                anyhow::ensure!(set != 0, failed);
                let assigned = AssignProcessToJobObject(job.as_raw_handle(), shell.cast());
                anyhow::ensure!(assigned != 0, failed);
                Ok(Self(job))
            }
        }

        /// Windows has nothing like it for programs in a terminal.
        pub fn hang_up(&self) -> bool {
            false
        }

        pub fn kill(&mut self) {
            // SAFETY: the handle is valid as long as `self` exists.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_can_be_checked() {
        // What it is depends on who runs the tests.
        account().unwrap();
    }

    #[test]
    fn the_shell_does_not_inherit_settings_of_punch() {
        std::env::set_var("PUNCH_TEST_SECRET", "1");
        let shell = shell().unwrap();
        assert!(shell.get_env("PUNCH_TEST_SECRET").is_none());
        assert!(shell.get_env("PATH").is_some());
        assert_eq!(shell.get_cwd().map(Into::into), dirs::home_dir());
    }
}
