use punch_core::chat::{self, ChatHost};
use punch_core::forward::{ForwardGuest, ForwardHost};
use punch_core::safety::{self, RiskLevel};
use punch_core::transfer::{FileReceiver, FileSender, OnConflict, Source, TransferMeta};
use punch_core::{ConnectionKind, ForwardProtocol, OperationContext, SessionEvent};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::BufReader;
use tokio::task::JoinHandle;

const KEEP_RUNNING: &str = "The code works while this command is running.";

/// Handle `punch generate`
pub async fn generate(server: String, uses: u32, log: bool) -> anyhow::Result<()> {
    let (context, messages) = session_context();
    let host = ChatHost::open(&server, context.clone()).await?;
    show_code(&host.code().reveal(), "punch connect", uses);
    println!("Waiting for the other device...\n");
    let result = host
        .run(
            uses,
            log,
            BufReader::new(tokio::io::stdin()),
            tokio::io::stdout(),
        )
        .await;
    finish(context, messages, result.map(drop)).await
}

/// Handle `punch connect <code>`
pub async fn connect(server: String, code: String, log: bool) -> anyhow::Result<()> {
    println!("Connecting...\n");
    let (context, messages) = session_context();
    let result = chat::join(
        &server,
        &code,
        log,
        BufReader::new(tokio::io::stdin()),
        tokio::io::stdout(),
        context.clone(),
    )
    .await;
    finish(context, messages, result.map(drop)).await
}

fn show_code(code: &str, command: &str, uses: u32) {
    println!("\nCode: {code}");
    println!("On the other device, run: {command} <code>\n");
    if uses > 1 {
        println!("The code works for {uses} sessions, one after another.");
    }
    println!("{KEEP_RUNNING} Press Ctrl+C to stop.");
}

/// Stopping with Ctrl+C is how these sessions normally end.
pub async fn finish(
    context: OperationContext,
    messages: JoinHandle<()>,
    result: anyhow::Result<()>,
) -> anyhow::Result<()> {
    let stopped = context.cancellation_token().is_cancelled();
    drop(context);
    let _ = messages.await;
    if stopped {
        println!("Stopped.");
        return Ok(());
    }
    result
}

/// Handle `punch dashboard`
pub async fn dashboard() -> anyhow::Result<()> {
    // Open browser automatically
    open_browser("http://localhost:7777");
    punch_core::dashboard_server::serve().await
}

fn open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/c", "start", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Handle `punch send <file>...`
pub async fn send(server: String, files: Vec<PathBuf>, uses: u32) -> anyhow::Result<()> {
    let (context, progress) = progress_context();
    let sources = open_sources(&files).await?;
    let sender = FileSender::open_all(&server, sources, context.clone()).await?;
    println!("\nSending:");
    show_files(sender.files());
    println!("Code: {}", *sender.code().reveal());
    println!("On the other device, run: punch receive <code>\n");
    if uses > 1 {
        println!("The code works for {uses} receivers.");
    }
    println!("Keep this running until the transfer is done. Waiting for receiver...\n");

    let result = sender.send(uses).await;
    drop(context);
    let _ = progress.await;
    result?;
    println!("Sent. The receiver confirmed that everything arrived intact.");
    Ok(())
}

pub async fn open_sources(files: &[PathBuf]) -> anyhow::Result<Vec<Source>> {
    let mut sources = Vec::new();
    for file in files {
        let source = Source::open(file).await?;
        if source.left_out() > 0 {
            println!(
                "  Not sent from {}: {} links or special files",
                file.display(),
                source.left_out()
            );
        }
        sources.push(source);
    }
    Ok(sources)
}

/// Handle `punch receive <code> --dest <path>`
pub async fn receive(
    server: String,
    code: String,
    dest: String,
    keep_both: bool,
) -> anyhow::Result<()> {
    let dest_dir = PathBuf::from(&dest);
    let (context, progress) = progress_context();
    println!("Connecting...\n");

    let receiver = FileReceiver::open(&server, &code, context.clone()).await?;
    println!("The other device wants to send:");
    show_files(receiver.files());
    let accepted = ask("Accept? (yes/no): ", CONSENT_TIMEOUT).await?;
    for meta in receiver.files() {
        let consent = safety::TransferConsent::of(meta, &receiver.sender_id());
        safety::log_acceptance(&consent, meta.total_size, accepted, &dest).await?;
    }
    if !accepted {
        if let Err(error) = receiver.decline().await {
            eprintln!("Could not tell the sender: {}", safety::explain(&error));
        }
        println!("Transfer rejected.");
        return Ok(());
    }

    tokio::fs::create_dir_all(&dest_dir).await?;
    let all: Vec<_> = (0..receiver.files().len()).collect();
    let conflict = match keep_both {
        true => OnConflict::KeepBoth,
        false => OnConflict::Refuse,
    };
    let result = receiver.accept_some(&dest_dir, &all, conflict).await;
    drop(context);
    let _ = progress.await;
    for path in result? {
        println!("Saved and verified: {}", path.display());
    }
    Ok(())
}

/// What is about to be sent or received, with what a person should know.
pub fn show_files(files: &[TransferMeta]) {
    let rule = "─".repeat(50);
    println!("{rule}");
    let mut worst = RiskLevel::Low;
    for meta in files {
        let risk = meta.risk();
        let size = show_size(meta.total_size);
        match &meta.folder {
            None => println!("  {}  ({size})", meta.filename),
            Some(folder) => {
                let (files, folders) = (folder.files, folder.folders);
                println!(
                    "  {}/  ({files} files, {folders} folders, {size})",
                    meta.filename
                );
                for path in &folder.riskiest {
                    let risk = safety::classify_path(path);
                    if risk != RiskLevel::Low {
                        println!("      {} {}", risk.icon(), safety::visible(path));
                    }
                }
            }
        }
        println!(
            "      {} {}   Fingerprint: {}",
            risk.icon(),
            risk.label(),
            safety::session_fingerprint(&meta.file_checksum)
        );
        worst = worst.max(risk);
    }
    println!("{rule}");
    match worst {
        RiskLevel::High => println!(
            "  ⚠️  WARNING: this can run programs on the device that opens it.\n  \
             Only accept it from people you fully trust. Punch does not check what is inside."
        ),
        RiskLevel::Medium => println!("  ⚠️  This may contain programs. Scan it before opening."),
        RiskLevel::Low => {}
    }
    println!();
}

fn show_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["bytes", "KB", "MB"] {
        if size < 1024.0 {
            return match unit {
                "bytes" => format!("{bytes} bytes"),
                _ => format!("{size:.1} {unit}"),
            };
        }
        size /= 1024.0;
    }
    format!("{size:.1} GB")
}

pub const CONSENT_TIMEOUT: Duration = Duration::from_secs(120);

/// Ask a yes-or-no question. No answer in time means no.
pub async fn ask(question: &str, limit: Duration) -> anyhow::Result<bool> {
    use std::io::Write;
    print!("{question}");
    std::io::stdout().flush()?;
    let answer = tokio::task::spawn_blocking(|| {
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        std::io::Result::Ok(answer)
    });
    match tokio::time::timeout(limit, answer).await {
        Ok(answer) => Ok(answer??.trim().eq_ignore_ascii_case("yes")),
        Err(_) => {
            println!("\nNo answer in time, which means no.");
            Ok(false)
        }
    }
}

/// Handle `punch forward expose <port>`
pub async fn forward_expose(server: String, port: u16, udp: bool, uses: u32) -> anyhow::Result<()> {
    let protocol = if udp {
        ForwardProtocol::Both
    } else {
        ForwardProtocol::Tcp
    };
    let (context, messages) = session_context();
    let host = ForwardHost::open(&server, port, protocol, uses, context.clone()).await?;
    show_code(&host.code().reveal(), "punch forward connect", uses);
    println!("Sharing port {port} ({protocol}) of this device, and nothing else.");
    println!("Waiting for the other device...\n");
    let result = host.run().await;
    finish(context, messages, result).await
}

/// Handle `punch forward connect <code>`
pub async fn forward_connect(
    server: String,
    code: String,
    local_port: Option<u16>,
) -> anyhow::Result<()> {
    use std::io::Write;

    println!("Connecting...\n");
    let (context, messages) = session_context();
    let guest = ForwardGuest::open(&server, &code, context.clone()).await?;
    let offer = *guest.offer();
    println!(
        "The other device offers its port {} ({}).",
        offer.port, offer.protocol
    );
    println!("Programs on this device will be able to use it.");
    print!("Connect? (yes/no): ");
    std::io::stdout().flush()?;
    let answer = context
        .cancellable(async {
            tokio::task::spawn_blocking(|| {
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer)?;
                anyhow::Ok(answer)
            })
            .await?
        })
        .await;
    let accepted = matches!(&answer, Ok(answer) if answer.trim().eq_ignore_ascii_case("yes"));
    if !accepted {
        if answer.is_ok() {
            guest.decline().await?;
        }
        println!("Not connected.");
        return Ok(());
    }
    let result = guest.bind(local_port).await?.run().await;
    finish(context, messages, result).await
}

fn ctrl_c_context() -> OperationContext {
    let context = OperationContext::default();
    let cancellation = context.cancellation_token();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancellation.cancel();
        }
    });
    context
}

pub fn progress_context() -> (OperationContext, JoinHandle<()>) {
    let context = OperationContext::default();
    let mut events = context.subscribe();
    let cancellation = context.cancellation_token();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancellation.cancel();
        }
    });
    let task = tokio::spawn(async move {
        use std::io::Write;
        let mut last_percent = None;
        while let Ok(event) = events.recv().await {
            if let SessionEvent::Warning { message } = &event {
                eprintln!("\n{message}");
            }
            if let SessionEvent::ConnectionEstablished { connection } = &event {
                eprintln!("\r{}", describe(*connection));
            }
            if let SessionEvent::SeekingDirectPath = &event {
                eprintln!("{SEEKING}");
            }
            if let SessionEvent::TransferProgress(progress) = event {
                let percent = progress
                    .transferred
                    .saturating_mul(100)
                    .checked_div(progress.total)
                    .unwrap_or(100);
                if last_percent != Some(percent) {
                    eprint!("\rProgress: {:>3}%", percent);
                    let _ = std::io::stderr().flush();
                    last_percent = Some(percent);
                }
            }
        }
        if last_percent.is_some() {
            eprintln!();
        }
    });
    (context, task)
}

/// Ctrl+C ends the session, and what happens to the connection is printed.
pub fn session_context() -> (OperationContext, JoinHandle<()>) {
    let context = ctrl_c_context();
    let mut events = context.subscribe();
    let messages = tokio::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match events.recv().await {
                Ok(SessionEvent::ConnectionEstablished { connection }) => {
                    println!("{}", describe(connection));
                }
                Ok(SessionEvent::SeekingDirectPath) => println!("{SEEKING}"),
                Ok(SessionEvent::ForwardReady {
                    local_port,
                    remote_port,
                    protocol,
                }) => {
                    println!("Ready: 127.0.0.1:{local_port} is the other device's port {remote_port} ({protocol}).");
                    if protocol != ForwardProtocol::Udp {
                        println!("For a website, open http://127.0.0.1:{local_port}");
                    }
                    println!("Press Ctrl+C to stop.\n");
                }
                Ok(SessionEvent::State { state }) if state == "peer_left" => {
                    println!("The other device left.");
                }
                Ok(SessionEvent::Warning { message }) => eprintln!("{message}"),
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            }
        }
    });
    (context, messages)
}

const SEEKING: &str = "Trying a direct connection...";

pub fn describe(connection: ConnectionKind) -> &'static str {
    match connection {
        ConnectionKind::Direct => "Connected directly.",
        ConnectionKind::Relay => "Connected through an encrypted relay.",
    }
}

/// Handle `punch pipe send` — sender side (reads from stdin)
pub async fn pipe_send(server: String) -> anyhow::Result<()> {
    let context = ctrl_c_context();
    let sender = punch_core::pipe::PipeSender::open(&server, context).await?;
    println!("\nCode: {}", *sender.code().reveal());
    println!("On the other device, run: punch pipe receive <code>\n");
    let copied = sender.send(tokio::io::stdin()).await?;
    eprintln!("Sent {copied} bytes. The receiver confirmed all of them.");
    Ok(())
}

/// Handle `punch pipe receive <code>` — receiver side (writes to stdout)
pub async fn pipe_recv(server: String, code: String) -> anyhow::Result<()> {
    punch_core::pipe::receive(&server, &code, tokio::io::stdout(), ctrl_c_context()).await?;
    Ok(())
}
