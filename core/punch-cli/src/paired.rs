//! Commands for devices that know each other.

use crate::cli::{describe, finish, open_sources, progress_context, session_context, show_files};
use crate::console;
use punch_core::devices::mirror::Notification;
use punch_core::devices::pair::{self, Introduction, PairingHost};
use punch_core::devices::reach::{self, Caller, Incoming, Reachable, Shares, QUESTION_TIMEOUT};
use punch_core::devices::screen::RESTORE;
use punch_core::devices::shell::{self, Access, ApprovedBy, Availability};
use punch_core::devices::terminal::{End, TerminalInput};
use punch_core::devices::{DeviceInfo, Devices, KeyProtection, Permission};
use punch_core::safety::explain;
use punch_core::transfer::OnConflict;
use punch_core::{ForwardProtocol, OperationContext, SessionEvent};
use std::collections::VecDeque;
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::{broadcast::error::RecvError, mpsc};
use tokio::task::JoinSet;

/// Nobody reads a question faster than this.
const READING: Duration = Duration::from_secs(1);

const NONE_PAIRED: &str = "No devices are paired yet. Run `punch pair` on one device, and \
                           `punch pair <code>` on the other.";

const FULL_CONTROL: &str = "\
A terminal is full control of your account on this computer: every file, every
saved password, and programs that keep running afterwards. Punch cannot limit
what is done with it.";

const FULL_CONTROL_BY_POINTER: &str = "\
The pointer and the keyboard are full control of your account on this computer,
like sitting in front of it. Punch cannot limit what is done with them.";

const ADMINISTRATOR: &str = "\
This account is an administrator. Whoever has a terminal can also take over the
whole computer, without anybody at the screen noticing. A standard account
avoids that.";

/// Lines from the keyboard. Only one place may read it, or answers would go to
/// questions that are over.
struct Keyboard(mpsc::Receiver<String>);

impl Keyboard {
    fn new() -> Self {
        let (sender, lines) = mpsc::channel(16);
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { return };
                if sender.blocking_send(line).is_err() {
                    return;
                }
            }
        });
        Self(lines)
    }

    /// Only exactly `yes` means yes. No answer in time, or no keyboard, means
    /// no. `None` means that `gone` came first. For questions that another device causes: it chooses the
    /// moment, so that somebody could be typing something else.
    async fn ask(
        &mut self,
        question: &str,
        yes: &str,
        limit: Duration,
        gone: impl std::future::Future<Output = ()>,
    ) -> Option<bool> {
        console::forget_typed();
        while self.0.try_recv().is_ok() {}
        let show = || {
            print!("{question}: ");
            let _ = std::io::stdout().flush();
        };
        show();
        let shown = tokio::time::Instant::now();
        let limit = tokio::time::sleep(limit);
        tokio::pin!(gone, limit);
        loop {
            tokio::select! {
                line = self.0.recv() => match line {
                    Some(_) if shown.elapsed() < READING => {
                        println!("That came too fast to be an answer. Please read this first.");
                        show();
                    }
                    line => {
                        return Some(line.is_some_and(|it| it.trim().eq_ignore_ascii_case(yes)))
                    }
                },
                () = &mut limit => {
                    println!("\nNo answer in time, which means no.");
                    return Some(false);
                }
                () = &mut gone => {
                    println!(
                        "\nThe question is over: the other device left, or may no longer ask."
                    );
                    return None;
                }
            }
        }
    }

    /// For what the person here has just started.
    async fn confirm(&mut self, question: &str) -> bool {
        // Nothing that was typed before the question can be an answer to it.
        while self.0.try_recv().is_ok() {}
        print!("{question} (yes/no): ");
        let _ = std::io::stdout().flush();
        match tokio::time::timeout(pair::APPROVAL_TIMEOUT, self.0.recv()).await {
            Ok(line) => line.is_some_and(|line| line.trim().eq_ignore_ascii_case("yes")),
            Err(_) => {
                println!("\nNo answer in time, which means no.");
                false
            }
        }
    }
}

/// Handle `punch pair [code]`
pub async fn pair(server: String, code: Option<String>) -> anyhow::Result<()> {
    let devices = Devices::open().await?;
    let (context, messages) = session_context();
    let result = meet(&server, code, &devices, &context).await;
    finish(context, messages, result).await
}

async fn meet(
    server: &str,
    code: Option<String>,
    devices: &Devices,
    context: &OperationContext,
) -> anyhow::Result<()> {
    println!("This device is called {:?}.", devices.settings()?.name);
    let introduction = match code {
        Some(code) => {
            println!("Connecting...\n");
            pair::join(server, &code, devices.clone(), None, context.clone()).await?
        }
        None => {
            let host = PairingHost::open(server, devices.clone(), None, context.clone()).await?;
            println!("\nCode: {}", *host.code().reveal());
            println!("On the other device, run: punch pair <code>\n");
            println!("Waiting for the other device...\n");
            host.wait().await?
        }
    };
    show_introduction(&introduction);
    let mut keyboard = Keyboard::new();
    let question = "Did you start this, and are the four words the same on both devices? (yes/no)";
    let gone = introduction.gone();
    let limit = pair::APPROVAL_TIMEOUT;
    let asking =
        context.cancellable(async { Ok(keyboard.ask(question, "yes", limit, gone).await) });
    match asking.await? {
        Some(true) => {
            println!("Waiting for the other person to agree...");
            let device = introduction.approve().await?;
            println!(
                "\nPaired with {:?}. It may not do anything here yet.",
                device.name
            );
            println!(
                "To allow something: punch devices allow {:?} files",
                device.name
            );
            println!("To be reachable for it: punch listen");
        }
        Some(false) => {
            introduction.reject().await;
            println!("Not paired.");
        }
        None => anyhow::bail!("the other device left"),
    }
    Ok(())
}

fn show_introduction(introduction: &Introduction) {
    println!(
        "The other device calls itself {:?} ({}).\n",
        introduction.name(),
        introduction.platform()
    );
    println!("    {}\n", introduction.words().join("  "));
    if let Some(old) = introduction.replaces() {
        println!(
            "It is paired already, as {:?}. Pairing again turns off all it may do here.\n",
            old.name
        );
    }
    println!("Compare these words with the other screen, or read them out on a call.");
    println!("If somebody asked you to do this and you do not know why, say no.\n");
}

async fn known() -> anyhow::Result<Devices> {
    anyhow::ensure!(Devices::exist()?, NONE_PAIRED);
    Devices::open().await
}

/// Handle `punch devices`
pub async fn list(server: String) -> anyhow::Result<()> {
    let devices = known().await?;
    let settings = devices.settings()?;
    println!("This device: {}", settings.name);
    println!(
        "Terminals here: {}",
        match settings.hosting {
            true => format!(
                "allowed for devices with that permission, for at most {} minutes",
                settings.max_minutes
            ),
            false => "off".into(),
        }
    );
    if devices.protection() == KeyProtection::File {
        println!("Its key is kept in a file, because this system offers no better place.");
    }
    let all = devices.list()?;
    if all.is_empty() {
        println!("\n{NONE_PAIRED}");
        return Ok(());
    }
    // Knowing who can be reached is nice to have, not a reason to fail.
    let online = reach::online(&server, &devices).await.ok();
    for device in &all {
        let state = match &online {
            Some(online) if online.contains(&device.id) => "can be reached now",
            Some(_) => "not reachable",
            None => "unknown whether it can be reached",
        };
        println!("\n{}  ({}, {state})", device.name, device.platform);
        println!("    Paired on {}", device.paired_at.format("%Y-%m-%d"));
        println!(
            "    May use here: {}",
            show_permissions(&device.permissions)
        );
        if device.unasked_files {
            println!("    The app saves its pictures and the like WITHOUT asking");
        }
        if device.unasked_text {
            println!("    The app shares the clipboard with it, both ways, WITHOUT asking");
        }
        if device.notified {
            println!("    Gets the notifications of this device");
        }
        if let Some(until) = device.unattended_until {
            println!(
                "    Opens terminals WITHOUT asking until {}",
                until.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
            );
        }
    }
    Ok(())
}

fn show_permissions(permissions: &[Permission]) -> String {
    match permissions {
        [] => "nothing".into(),
        all => {
            let names: Vec<_> = all.iter().map(ToString::to_string).collect();
            names.join(", ")
        }
    }
}

/// Handle `punch devices show <device>`
pub async fn show(server: String, name: String) -> anyhow::Result<()> {
    let caller = caller(server, OperationContext::default()).await?;
    let device = caller.devices.find(&name)?;
    let view = caller.look(&device.id).await?;
    println!(
        "On {}, this device may use: {}",
        device.name,
        show_permissions(&view.permissions)
    );
    for port in view.ports {
        println!("    Port {} ({}): {}", port.port, port.protocol, port.name);
    }
    if let Some(battery) = view.battery {
        let charging = if battery.charging { ", charging" } else { "" };
        println!("    Battery: {} %{charging}", battery.percent);
    }
    Ok(())
}

/// Handle `punch devices ring <device>`
pub async fn ring(server: String, name: String) -> anyhow::Result<()> {
    let caller = caller(server, OperationContext::default()).await?;
    let device = caller.devices.find(&name)?;
    caller.ring(&device.id).await?;
    println!("{} rings for half a minute.", device.name);
    Ok(())
}

/// Handle `punch devices allow <device> <permission>...`
pub async fn allow(name: String, permissions: Vec<Permission>) -> anyhow::Result<()> {
    let devices = known().await?;
    let device = devices.find(&name)?;
    if permissions.contains(&Permission::Terminal) {
        warn_about_terminals()?;
        let question = format!("Allow {:?} to ask for a terminal?", device.name);
        if !Keyboard::new().confirm(&question).await {
            println!("Nothing was changed.");
            return Ok(());
        }
    }
    if permissions.contains(&Permission::Control) {
        println!("{FULL_CONTROL_BY_POINTER}\n");
        let question = format!("Allow {:?} to ask for the pointer?", device.name);
        if !Keyboard::new().confirm(&question).await {
            println!("Nothing was changed.");
            return Ok(());
        }
    }
    for permission in permissions {
        devices.allow(&device.id, permission).await?;
    }
    let device = devices.find(&device.id)?;
    println!(
        "{} may use here: {}",
        device.name,
        show_permissions(&device.permissions)
    );
    if device.permissions.contains(&Permission::Terminal) && !devices.settings()?.hosting {
        println!("Terminals are off on this computer. To turn them on: punch devices terminals on");
    }
    Ok(())
}

fn warn_about_terminals() -> anyhow::Result<()> {
    println!("{FULL_CONTROL}\n");
    match shell::availability()? {
        Availability::Yes => {}
        Availability::Administrator => println!("{ADMINISTRATOR}\n"),
        Availability::No => println!(
            "Right now Punch runs with special rights, and never offers terminals like that.\n"
        ),
    }
    Ok(())
}

/// Handle `punch devices deny <device> <permission>...`
pub async fn deny(name: String, permissions: Vec<Permission>) -> anyhow::Result<()> {
    let devices = known().await?;
    let device = devices.find(&name)?;
    for permission in permissions {
        devices.deny(&device.id, permission).await?;
    }
    let device = devices.find(&device.id)?;
    println!(
        "{} may use here: {}",
        device.name,
        show_permissions(&device.permissions)
    );
    Ok(())
}

/// Handle `punch devices rename <device> <name>`
pub async fn rename(name: String, new: String) -> anyhow::Result<()> {
    let devices = known().await?;
    let device = devices.find(&name)?;
    let renamed = devices.rename(&device.id, &new).await?;
    println!(
        "{} is now called {} on this device.",
        device.name, renamed.name
    );
    Ok(())
}

/// Handle `punch devices remove <device>`
pub async fn remove(name: String) -> anyhow::Result<()> {
    let devices = known().await?;
    let device = devices.find(&name)?;
    devices.remove(&device.id).await?;
    println!(
        "{} is removed and can no longer connect to this device.",
        device.name
    );
    println!("What it did before is not undone. To come back, it has to be paired again.");
    Ok(())
}

/// Handle `punch devices unattended <device>`
pub async fn unattended(name: String, hours: Option<u32>) -> anyhow::Result<()> {
    let devices = known().await?;
    let device = devices.find(&name)?;
    let Some(hours) = hours else {
        devices.deny_unattended(&device.id).await?;
        println!(
            "Somebody here has to approve every terminal for {}.",
            device.name
        );
        return Ok(());
    };
    warn_about_terminals()?;
    if !device.has_unlock {
        println!(
            "{} cannot prove that a person is there. Whoever has it gets a terminal.\n",
            device.name
        );
    }
    let question = format!(
        "Let {:?} open terminals for {hours} hours without asking anybody?",
        device.name
    );
    if !Keyboard::new().confirm(&question).await {
        println!("Nothing was changed.");
        return Ok(());
    }
    let time = Duration::from_secs(u64::from(hours) * 3600);
    devices.allow_unattended(&device.id, time).await?;
    println!(
        "To end it early: punch devices unattended {:?} --off",
        device.name
    );
    Ok(())
}

/// Handle `punch devices terminals on|off`
pub async fn terminals(
    on: bool,
    idle_minutes: Option<u32>,
    max_minutes: Option<u32>,
) -> anyhow::Result<()> {
    let devices = known().await?;
    let settings = devices.settings()?;
    if on {
        anyhow::ensure!(
            shell::availability()? != Availability::No,
            "Punch runs with special rights now, and never offers terminals like that"
        );
        if !settings.hosting {
            warn_about_terminals()?;
            let question = "Let paired devices with that permission ask for a terminal here?";
            if !Keyboard::new().confirm(question).await {
                println!("Nothing was changed.");
                return Ok(());
            }
        }
        let max = max_minutes.unwrap_or(settings.max_minutes);
        let idle = idle_minutes.unwrap_or(settings.idle_minutes.min(max));
        devices.set_terminal_limits(idle, max).await?;
    }
    devices.set_hosting(on).await?;
    match on {
        true => println!("On. Every terminal is asked about in `punch listen`."),
        false => println!("Off. No device can get a terminal here, and open ones were ended."),
    }
    Ok(())
}

/// Handle `punch devices name <name>`
pub async fn set_name(name: String) -> anyhow::Result<()> {
    let devices = Devices::open().await?;
    devices.set_name(&name).await?;
    println!("This device is now called {:?}.", devices.settings()?.name);
    println!("Devices that are paired already keep the name they know.");
    Ok(())
}

/// Handle `punch devices reset`
pub async fn reset() -> anyhow::Result<()> {
    println!("This forgets every paired device, and gives this one a new identity.");
    if !Keyboard::new().confirm("Forget all of them?").await {
        println!("Nothing was changed.");
        return Ok(());
    }
    Devices::reset().await?;
    println!("Done. All devices have to be paired again.");
    Ok(())
}

/// Handle `punch devices history`
pub async fn history() -> anyhow::Result<()> {
    let records = shell::history().await?;
    let ended: Vec<_> = records
        .iter()
        .filter_map(|it| it.ended.map(|end| (it, end)))
        .collect();
    if records.is_empty() {
        println!("No device ever controlled this computer.");
    }
    for start in records.iter().filter(|it| it.ended.is_none()) {
        let time = start
            .time
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M");
        let how = match start.approved_by {
            ApprovedBy::Person => "approved here",
            ApprovedBy::Unattended => "without asking",
        };
        let end = match ended.iter().find(|(it, _)| it.id == start.id) {
            Some((it, end)) => format!("{} seconds, {end}", it.seconds),
            None => "end unknown".into(),
        };
        let what = match start.access {
            Access::Terminal => "terminal",
            Access::Pointer => "pointer and keyboard",
        };
        println!("{time}  {}  ({what}; {how}; {end})", start.device);
    }
    Ok(())
}

/// Handle `punch stop`
pub async fn stop() -> anyhow::Result<()> {
    if Devices::exist()? {
        Devices::open().await?.stop_terminals().await?;
    }
    println!("No paired device controls this computer any more.");
    Ok(())
}

async fn caller(server: String, context: OperationContext) -> anyhow::Result<Caller> {
    Ok(Caller {
        server,
        devices: known().await?,
        context,
    })
}

/// Handle `punch send --to <device> <file>...`
pub async fn send(server: String, name: String, files: Vec<PathBuf>) -> anyhow::Result<()> {
    let (context, progress) = progress_context();
    let sources = open_sources(&files).await?;
    let caller = caller(server, context.clone()).await?;
    println!("Calling {name}, where somebody has to accept...\n");
    let result = caller.send_files(&name, sources).await;
    drop((context, caller));
    let _ = progress.await;
    result?;
    println!("Sent. The other device confirmed that everything it wanted arrived intact.");
    Ok(())
}

/// Handle `punch chat <device>`
pub async fn chat(server: String, name: String, log: bool) -> anyhow::Result<()> {
    let (context, messages) = session_context();
    let caller = caller(server, context.clone()).await?;
    println!("Calling {name}, where somebody has to accept...\n");
    let input = BufReader::new(tokio::io::stdin());
    let result = caller.chat(&name, log, input, tokio::io::stdout()).await;
    drop(caller);
    finish(context, messages, result.map(drop)).await
}

/// Handle `punch forward use <device> <port>`
pub async fn use_port(
    server: String,
    name: String,
    port: u16,
    local: Option<u16>,
) -> anyhow::Result<()> {
    let (context, messages) = session_context();
    let caller = caller(server, context.clone()).await?;
    let result = caller.use_port(&name, port, local).await;
    drop(caller);
    finish(context, messages, result).await
}

/// Handle `punch shell <device>`
pub async fn shell(server: String, name: String) -> anyhow::Result<()> {
    anyhow::ensure!(
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
        "`punch shell` has to run in a terminal window"
    );
    let context = OperationContext::default();
    let caller = caller(server, context.clone()).await?;
    let mut size = console::size().unwrap_or((80, 24));
    println!("Calling {name}, where somebody has to approve this...");
    let asking = caller.terminal(&name, size.0, size.1, None);
    let terminal = tokio::select! {
        terminal = asking => terminal?,
        _ = tokio::signal::ctrl_c() => {
            println!("Stopped.");
            return Ok(());
        }
    };
    println!("This is {name}. To leave, type exit or press Ctrl+].\n");

    // First this, which also drops what was typed while waiting: that was not
    // meant for the other computer.
    let raw = console::RawMode::start()?;
    console::forget_typed();
    let (sender, input) = mpsc::channel(64);
    let typing = tokio::spawn(async move {
        let mut keys = console::keys();
        let mut check = tokio::time::interval(Duration::from_millis(300));
        loop {
            let input = tokio::select! {
                typed = keys.recv() => match typed {
                    Some(typed) => TerminalInput::Keys(typed),
                    None => return,
                },
                _ = check.tick() => match console::size() {
                    Some(now) if now != size => {
                        size = now;
                        TerminalInput::Resize { columns: now.0, rows: now.1 }
                    }
                    _ => continue,
                }
            };
            if sender.send(input).await.is_err() {
                return;
            }
        }
    });
    let ended = terminal.run(input, tokio::io::stdout()).await;
    typing.abort();
    print!("{RESTORE}");
    let _ = std::io::stdout().flush();
    drop(raw);
    println!("\nBack on this computer: {}.", ended?);
    Ok(())
}

/// What `punch listen --share` takes: a port and the only device that may use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareArgument {
    port: u16,
    device: String,
}

impl std::str::FromStr for ShareArgument {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let hint = "write it as <port>=<device>, for example 3000=phone";
        let (port, device) = text.split_once('=').ok_or(hint)?;
        let port: u16 = port.trim().parse().map_err(|_| hint)?;
        match (port, device.trim()) {
            (0, _) | (_, "") => Err(hint.into()),
            (port, device) => Ok(Self {
                port,
                device: device.into(),
            }),
        }
    }
}

/// Handle `punch listen`
pub async fn listen(
    server: String,
    shared: Vec<ShareArgument>,
    udp: bool,
    folder: PathBuf,
    log: bool,
) -> anyhow::Result<()> {
    let devices = known().await?;
    anyhow::ensure!(!devices.list()?.is_empty(), NONE_PAIRED);
    let shares = Shares::default();
    for share in shared {
        let device = devices.find(&share.device)?;
        let protocol = match udp {
            true => ForwardProtocol::Both,
            false => ForwardProtocol::Tcp,
        };
        shares.add(&device, share.port, protocol, "")?;
        println!("Port {} is shared with {}.", share.port, device.name);
        if !device.permissions.contains(&Permission::Ports) {
            println!(
                "It may not use it yet: punch devices allow {:?} ports",
                device.name
            );
        }
    }

    let context = OperationContext::default();
    let stopping = context.cancellation_token();
    tokio::spawn(async move {
        asked_to_stop().await;
        stopping.cancel();
    });
    let messages = tokio::spawn(show_events(context.clone()));
    let (reachable, mut questions) =
        Reachable::start(&server, devices.clone(), shares, context.clone());
    let watching = tokio::spawn(show_state(reachable.online(), devices.clone()));
    println!("Paired devices can reach this one while this runs. Press Ctrl+C to stop.\n");

    let mut keyboard = Keyboard::new();
    let mut sessions = JoinSet::new();
    let mut waiting = VecDeque::new();
    let stopped = context.cancellation_token();
    loop {
        let question = tokio::select! {
            () = stopped.cancelled() => break,
            Some(ended) = sessions.join_next() => {
                if let Ok(Err(error)) = ended {
                    println!("{}", explain(&error));
                }
                continue;
            }
            question = next(&mut waiting, &mut questions) => match question {
                Some(question) => question,
                None => break,
            },
        };
        let answering = answer(
            question,
            &mut keyboard,
            &mut sessions,
            (&mut waiting, &mut questions),
            &folder,
            log,
            &context,
        );
        tokio::select! {
            () = stopped.cancelled() => break,
            answered = answering => if let Err(error) = answered {
                println!("{}", explain(&error));
            }
        }
    }
    drop((waiting, questions));
    // Each of them ends what it runs, and writes that down.
    let ending = async {
        while sessions.join_next().await.is_some() {}
        reachable.finish().await;
    };
    let _ = tokio::time::timeout(Duration::from_secs(8), ending).await;
    watching.abort();
    messages.abort();
    println!("Stopped. This device can no longer be reached.");
    Ok(())
}

type Waiting<'a> = (&'a mut VecDeque<Incoming>, &'a mut mpsc::Receiver<Incoming>);

/// The next question that somebody still wants an answer to.
async fn next(
    waiting: &mut VecDeque<Incoming>,
    questions: &mut mpsc::Receiver<Incoming>,
) -> Option<Incoming> {
    loop {
        let question = match waiting.pop_front() {
            Some(question) => question,
            None => questions.recv().await?,
        };
        if question.is_open() {
            return Some(question);
        }
    }
}

/// Ctrl+C, or whatever else ends programs politely.
async fn asked_to_stop() {
    let interrupted = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        () = interrupted => {}
        () = told_by_the_system() => {}
    }
}

#[cfg(unix)]
async fn told_by_the_system() {
    use tokio::signal::unix::{signal, SignalKind};
    async fn heard(kind: SignalKind) {
        if let Ok(mut signal) = signal(kind) {
            signal.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    }
    // `nohup` ignores it on purpose, which listening to it would undo.
    let closing = async {
        if console::ignores_hangup() {
            std::future::pending::<()>().await;
        }
        heard(SignalKind::hangup()).await;
    };
    tokio::select! {
        () = heard(SignalKind::terminate()) => {}
        () = closing => {}
    }
}

/// The window was closed, or the person logs off. Windows waits a few seconds.
#[cfg(windows)]
async fn told_by_the_system() {
    use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_logoff, ctrl_shutdown};
    let all = (ctrl_break(), ctrl_close(), ctrl_logoff(), ctrl_shutdown());
    let (Ok(mut stop), Ok(mut close), Ok(mut logoff), Ok(mut shutdown)) = all else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = stop.recv() => {}
        _ = close.recv() => {}
        _ = logoff.recv() => {}
        _ = shutdown.recv() => {}
    }
}

async fn answer(
    question: Incoming,
    keyboard: &mut Keyboard,
    sessions: &mut JoinSet<anyhow::Result<()>>,
    (waiting, questions): Waiting<'_>,
    folder: &std::path::Path,
    log: bool,
    context: &OperationContext,
) -> anyhow::Result<()> {
    let context = context.clone();
    match question {
        Incoming::Files(request) => {
            println!("\n{} wants to send:", request.device().name);
            show_files(request.files());
            let accepted =
                keyboard.ask("Accept? (yes/no)", "yes", QUESTION_TIMEOUT, request.gone());
            if accepted.await != Some(true) {
                return request.decline().await;
            }
            let folder = folder.to_path_buf();
            sessions.spawn(async move {
                let all: Vec<_> = (0..request.files().len()).collect();
                let saved = request
                    .accept(&folder, &all, OnConflict::KeepBoth, &context)
                    .await?;
                for path in saved {
                    println!("Saved and verified: {}", path.display());
                }
                Ok(())
            });
        }
        // For phones
        Incoming::Ring(request) => request.turn_away().await,
        Incoming::Tv(request) => request.turn_away().await,
        Incoming::Phone(request) => request.turn_away().await,
        Incoming::Notify(request) => {
            let name = request.device().name;
            sessions.spawn(async move {
                let show = |all: Vec<Notification>| async move {
                    for it in all {
                        let line = [it.app(), it.title(), it.text()].join(" | ");
                        println!("  {name} | {}", punch_core::safety::visible_line(&line));
                    }
                    Ok(())
                };
                request.accept(show, &context).await
            });
        }
        // Only the app can press keys here.
        Incoming::Control(request) => request.turn_away().await,
        // It was only copied there, and this command has no clipboard.
        Incoming::Clipboard(request) if request.is_copied() => request.turn_away().await,
        Incoming::Clipboard(request) => {
            let (name, about) = (request.device().name, request.about());
            println!(
                "\n{name} wants to send you text: {} lines, {} bytes.",
                about.lines, about.bytes
            );
            if let Some(link) = &about.link {
                println!("It is a link: {link}");
            }
            println!("It is shown here, because this command has no clipboard. It then stays in this window.");
            let accepted =
                keyboard.ask("Accept? (yes/no)", "yes", QUESTION_TIMEOUT, request.gone());
            if accepted.await != Some(true) {
                request.decline().await;
                return Ok(());
            }
            let show = |text: punch_core::devices::clipboard::Text| async move {
                // Nobody should take a line of it for one of Punch.
                for line in text.reveal().lines() {
                    println!("  | {}", punch_core::safety::visible_line(line));
                }
                Ok(())
            };
            sessions.spawn(async move { request.accept(show, &context).await });
        }
        Incoming::Chat(request) => {
            let name = request.device().name;
            println!("\n{name} wants to chat.");
            let accepted =
                keyboard.ask("Accept? (yes/no)", "yes", QUESTION_TIMEOUT, request.gone());
            if accepted.await != Some(true) {
                request.decline().await;
                return Ok(());
            }
            println!("Chatting with {name}. Other questions wait until one of you leaves.");
            println!("To leave, type /leave\n");
            // The keyboard belongs to the chat until then.
            let (mut lines, input) = tokio::io::duplex(64 * 1024);
            let input = BufReader::new(input);
            let chatting = request.accept(log, input, tokio::io::stdout(), &context);
            tokio::pin!(chatting);
            let mut typing = true;
            let mut check = tokio::time::interval(Duration::from_secs(1));
            let result = loop {
                tokio::select! {
                    result = &mut chatting => break result,
                    Some(question) = questions.recv() => {
                        println!("({} wants something, which waits.)", question.device().name);
                        waiting.push_back(question);
                    }
                    // Whoever has given up does not keep others from asking.
                    _ = check.tick() => waiting.retain(Incoming::is_open),
                    line = keyboard.0.recv(), if typing => match line {
                        Some(line) if line.trim() != "/leave" => {
                            let _ = lines.write_all(format!("{line}\n").as_bytes()).await;
                        }
                        _ => {
                            typing = false;
                            let _ = lines.shutdown().await;
                        }
                    }
                }
            };
            println!("The chat with {name} is over.\n");
            result?;
        }
        Incoming::Terminal(request) => {
            show_terminal_request(&request.device(), request.is_unlocked());
            if request.is_administrator() {
                println!("{ADMINISTRATOR}\n");
            }
            println!(
                "It would end after {} minutes at the latest.",
                request.max_minutes()?
            );
            // Not a yes: that could be the answer to something else, such as
            // the last message of a chat that has just ended.
            let number = rand::random_range(1000..10_000).to_string();
            let question = format!(
                "If you started this, type {number} to give it a terminal. Anything else means no"
            );
            if keyboard
                .ask(&question, &number, QUESTION_TIMEOUT, request.gone())
                .await
                != Some(true)
            {
                request.decline().await;
                return Ok(());
            }
            sessions.spawn(async move { request.accept(&context).await.map(drop) });
        }
    }
    Ok(())
}

fn show_terminal_request(device: &DeviceInfo, unlocked: bool) {
    println!("\n{} wants a TERMINAL on this computer.", device.name);
    println!(
        "You paired it on {}.\n",
        device
            .paired_at
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d")
    );
    println!("{FULL_CONTROL}\n");
    println!(
        "{}",
        match unlocked {
            true => "The person there confirmed it with their fingerprint, face or screen lock.",
            false => "Not confirmed by an unlock: whoever holds that device could be asking.",
        }
    );
}

async fn show_state(mut online: tokio::sync::watch::Receiver<bool>, devices: Devices) {
    let mut before = false;
    while online.changed().await.is_ok() {
        let now = *online.borrow_and_update();
        if now != before {
            println!(
                "{}",
                match now {
                    true => "Ready.",
                    false if devices.list().is_ok_and(|all| all.is_empty()) => {
                        "No device is paired with this one any more."
                    }
                    false => "The server cannot be reached. Trying again...",
                }
            );
        }
        before = now;
    }
}

async fn show_events(context: OperationContext) {
    let mut events = context.subscribe();
    drop(context);
    loop {
        match events.recv().await {
            Ok(SessionEvent::TerminalOpened {
                device, minutes, ..
            }) => println!(
                "\n*** {device} HAS A TERMINAL on this computer, for at most {minutes} minutes. ***\n\
                 To end it: press Ctrl+C here, or run `punch stop`.\n"
            ),
            Ok(SessionEvent::TerminalClosed { end, .. }) => {
                println!("\n*** The terminal is closed: {end}. ***\n");
                if end == End::Exited {
                    println!("Programs that were started to keep running may still run.\n");
                }
            }
            Ok(SessionEvent::ConnectionEstablished { connection }) => {
                println!("{}", describe(connection));
            }
            Ok(SessionEvent::Warning { message }) => eprintln!("{message}"),
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_names_a_port_and_a_device() {
        let share: ShareArgument = "3000=My phone".parse().unwrap();
        assert_eq!((share.port, share.device.as_str()), (3000, "My phone"));
        for wrong in [
            "3000",
            "=phone",
            "3000=",
            "0=phone",
            "70000=phone",
            "x=phone",
        ] {
            assert!(wrong.parse::<ShareArgument>().is_err(), "{wrong}");
        }
    }

    #[tokio::test]
    async fn only_a_yes_after_the_question_counts() {
        let (sender, lines) = mpsc::channel(4);
        let mut keyboard = Keyboard(lines);
        let limit = Duration::from_millis(50);
        sender.send("yes".into()).await.unwrap();
        let never = std::future::pending;
        assert_eq!(keyboard.ask("?", "yes", limit, never()).await, Some(false));
        for (typed, meaning) in [(" YES ", true), ("y", false), ("4821", false)] {
            let answer = keyboard.ask("?", "yes", Duration::from_secs(5), never());
            let typing = async {
                tokio::task::yield_now().await;
                // Too fast for an answer, whatever it says.
                sender.send("yes".into()).await.unwrap();
                tokio::time::sleep(READING).await;
                sender.send(typed.into()).await.unwrap();
            };
            assert_eq!(tokio::join!(answer, typing).0, Some(meaning), "{typed:?}");
        }
        let over = std::future::ready(());
        assert_eq!(keyboard.ask("?", "yes", limit, over).await, None);
        drop(sender);
        assert_eq!(keyboard.ask("?", "yes", limit, never()).await, Some(false));
    }
}
