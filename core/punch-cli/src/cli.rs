use punch_core::chat::{self, ChatHost};
use punch_core::forward::{ForwardGuest, ForwardHost};
use punch_core::{ConnectionKind, ForwardProtocol, OperationContext, SessionEvent};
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
async fn finish(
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

/// Handle `punch send <file>`
pub async fn send(server: String, file_path: String, uses: u32) -> anyhow::Result<()> {
    let path = std::path::PathBuf::from(&file_path);
    if !path.exists() {
        anyhow::bail!("File not found: {}", file_path);
    }

    let (context, progress) = progress_context();
    let sender = punch_core::transfer::FileSender::open(&server, &path, context.clone()).await?;
    let meta = sender.meta();
    display_sender_info(&meta.filename, meta.total_size, &meta.file_checksum);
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
    println!("Sent. The receiver confirmed that the file arrived intact.");
    Ok(())
}

/// Handle `punch receive <code> --dest <path>`
pub async fn receive(server: String, code: String, dest: String) -> anyhow::Result<()> {
    let dest_dir = std::path::PathBuf::from(&dest);
    let (context, progress) = progress_context();
    println!("Connecting...\n");

    let receiver =
        punch_core::transfer::FileReceiver::open(&server, &code, context.clone()).await?;
    let meta = receiver.meta().clone();
    let consent = punch_core::safety::TransferConsent::build(
        &meta.filename,
        meta.total_size,
        &meta.file_checksum,
        &receiver.sender_id(),
    );
    let accepted = prompt_transfer_consent(&consent).await?;
    punch_core::safety::log_acceptance(
        &consent,
        meta.total_size,
        accepted,
        dest_dir.to_str().unwrap_or("."),
    )
    .await?;
    if !accepted {
        if let Err(error) = receiver.decline().await {
            eprintln!("Could not tell the sender: {error:#}");
        }
        println!("Transfer rejected.");
        return Ok(());
    }

    tokio::fs::create_dir_all(&dest_dir).await?;
    let result = receiver.accept(&dest_dir).await;
    drop(context);
    let _ = progress.await;
    println!("Saved and verified: {}", result?.display());
    Ok(())
}

fn display_sender_info(filename: &str, total_size: u64, checksum: &str) {
    let risk = punch_core::safety::classify(filename);
    let fingerprint = punch_core::safety::session_fingerprint(checksum);
    let size_mb = total_size as f64 / (1024.0 * 1024.0);
    println!("\n{}", "─".repeat(50));
    println!("  📤 Sending file");
    println!("{}", "─".repeat(50));
    println!("  File:        {}", filename);
    println!("  Size:        {:.1} MB", size_mb);
    println!("  Risk level:  {} {}", risk.icon(), risk.label());
    println!("  Fingerprint: {}", fingerprint);
    println!("{}", "─".repeat(50));
    println!("  Share fingerprint with receiver for verification.");
    if risk == punch_core::safety::RiskLevel::High {
        println!("\n  ⚠️  You are sending a HIGH RISK file type.");
        println!("  The receiver will see a strong warning before accepting.");
    }
    println!();
}

async fn prompt_transfer_consent(
    consent: &punch_core::safety::TransferConsent,
) -> anyhow::Result<bool> {
    use std::io::Write;
    println!("\n{}", "─".repeat(50));
    println!("  📦 Incoming file transfer request");
    println!("{}", "─".repeat(50));
    println!("  File:        {}", consent.filename);
    println!("  Size:        {:.1} MB", consent.size_mb);
    println!("  Type:        .{}", consent.extension);
    println!(
        "  Risk:        {} {}",
        consent.risk.icon(),
        consent.risk.label()
    );
    println!("  Info:        {}", consent.risk.description());
    println!(
        "  Checksum:    {}...",
        &consent.checksum[..16.min(consent.checksum.len())]
    );
    println!(
        "  Fingerprint: {} (verify with sender)",
        consent.fingerprint
    );
    println!("{}", "─".repeat(50));
    if consent.risk == punch_core::safety::RiskLevel::High {
        println!("\n  ⚠️  WARNING: This file type can execute code on your system.");
        println!("  Only accept from people you fully trust.");
        println!("  Punch cannot verify the contents of this file.");
    } else if consent.risk == punch_core::safety::RiskLevel::Medium {
        println!("\n  ⚠️  Note: Archives may contain executable files.");
        println!("  Scan with antivirus after receiving.");
    }
    print!(
        "\n  Tip: Ask the sender to confirm fingerprint: {}\n\n  Accept? (yes/no): ",
        consent.fingerprint
    );
    std::io::stdout().flush()?;
    let input = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::task::spawn_blocking(|| {
            let mut input = String::new();
            std::io::stdin().read_line(&mut input)?;
            Ok::<_, std::io::Error>(input)
        })
        .await?
    })
    .await;
    match input {
        Ok(Ok(value)) => Ok(value.trim().eq_ignore_ascii_case("yes")),
        Ok(Err(error)) => Err(error.into()),
        Err(_) => {
            println!("\n  Timed out — transfer rejected.");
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

fn progress_context() -> (OperationContext, JoinHandle<()>) {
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
fn session_context() -> (OperationContext, JoinHandle<()>) {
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

fn describe(connection: ConnectionKind) -> &'static str {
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
