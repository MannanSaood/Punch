use crate::punch::PunchEngine;
use crate::signaling::SignalingClient;
use crate::token::{Token, TokenType};
use crate::token_store::{self, StoredTokenType};

/// Handle `punch generate`
pub async fn generate(
    server: String,
    uses: Option<u32>,
    permanent: bool,
    log_enabled: bool,
) -> anyhow::Result<()> {
    let token = Token::generate(uses, permanent);

    if token.token_type == TokenType::PNo {
        println!("⚠️  You are creating a PERMANENT access token.");
        println!("   Anyone with this code will always be able to connect.");
        println!("   You will need to verify it before first use.");
        println!("\n   Are you sure? (yes/no): ");
        let mut input = String::new();
        std::io::stdin().read_line(&mut input)?;
        if input.trim().to_lowercase() != "yes" {
            println!("Cancelled.");
            return Ok(());
        }
    }

    token_store::store_token(&token).await?;

    println!("\n{}: {}", token.display_label(), token.code);
    println!("Type: {}", token.token_type);

    if token.token_type == TokenType::PNo {
        println!("\n⚠️  Run this to verify before first use:");
        println!("   punch verify {}", token.code);
    }

    println!("\nWaiting for peer...\n");

    let (context, events) = session_context();
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &token.code))
        .await?;
    context.cancellable(client.wait_for_peer()).await?;

    match token_store::check_and_consume(&token.code).await {
        Ok(_) => {}
        Err(e) => {
            println!("❌ Connection rejected: {}", e);
            return Ok(());
        }
    }

    let engine = PunchEngine::new();
    let mut reader = tokio::io::BufReader::new(tokio::io::stdin());
    let mut writer = tokio::io::stdout();
    engine
        .run_as_host(
            &mut client,
            &token,
            log_enabled,
            &mut reader,
            &mut writer,
            context.clone(),
        )
        .await?;
    drop(context);
    let _ = events.await;

    Ok(())
}

/// Handle `punch listen <code>` — reconnect on existing token without generating a new one
pub async fn listen(server: String, code: String, log_enabled: bool) -> anyhow::Result<()> {
    let tokens = token_store::list_tokens().await;
    let stored = tokens.iter().find(|t| t.code == code).ok_or_else(|| {
        anyhow::anyhow!(
            "Token {} not found. Generate one first with: punch generate --uses N",
            code
        )
    })?;

    if !stored.is_valid() {
        anyhow::bail!("Token {} has expired and can no longer be used.", code);
    }

    let type_label = match &stored.token_type {
        StoredTokenType::TNo => "T-No",
        StoredTokenType::QNo { .. } => "Q-No",
        StoredTokenType::PNo { .. } => "P-No",
    };

    println!("{}: {}", type_label, code);
    println!("Status: {}\n", stored.status());
    println!("Waiting for peer...\n");

    let (context, events) = session_context();
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &code))
        .await?;
    context.cancellable(client.wait_for_peer()).await?;

    // Only consume the token after peer actually connects
    match token_store::check_and_consume(&code).await {
        Ok(_) => {}
        Err(e) => {
            println!("❌ Connection rejected: {}", e);
            return Ok(());
        }
    }

    let engine = PunchEngine::new();
    let token = Token {
        code: code.clone(),
        token_type: TokenType::TNo,
    };
    let mut reader = tokio::io::BufReader::new(tokio::io::stdin());
    let mut writer = tokio::io::stdout();
    engine
        .run_as_host(
            &mut client,
            &token,
            log_enabled,
            &mut reader,
            &mut writer,
            context.clone(),
        )
        .await?;
    drop(context);
    let _ = events.await;

    Ok(())
}

/// Handle `punch connect <code>`
pub async fn connect(server: String, code: String, log_enabled: bool) -> anyhow::Result<()> {
    println!("Connecting with code: {}\n", code);

    let (context, events) = session_context();
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &code))
        .await?;

    let engine = PunchEngine::new();
    let mut reader = tokio::io::BufReader::new(tokio::io::stdin());
    let mut writer = tokio::io::stdout();
    engine
        .run_as_peer(
            &mut client,
            &code,
            log_enabled,
            &mut reader,
            &mut writer,
            context.clone(),
        )
        .await?;
    drop(context);
    let _ = events.await;

    Ok(())
}

/// Handle `punch verify <code>`
pub async fn verify(code: String) -> anyhow::Result<()> {
    println!("Verifying permanent token: {}", code);
    println!("This will allow permanent access to your device.");
    println!("Confirm? (yes/no): ");

    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;

    if input.trim().to_lowercase() != "yes" {
        println!("Cancelled.");
        return Ok(());
    }

    token_store::verify_pno_token(&code).await?;
    println!("✅ Token {} verified. Permanent access enabled.", code);
    Ok(())
}

/// Handle `punch revoke <code>`
pub async fn revoke(code: String) -> anyhow::Result<()> {
    token_store::revoke_token(&code).await?;
    println!("🗑️  Token {} revoked.", code);
    Ok(())
}

/// Handle `punch tokens`
pub async fn tokens() -> anyhow::Result<()> {
    let tokens = token_store::list_tokens().await;

    if tokens.is_empty() {
        println!("No active tokens. Generate one with: punch generate");
        return Ok(());
    }

    println!("\nActive tokens:\n");
    println!("{:<8} {:<12} {:<30} Created", "Code", "Type", "Status");
    println!("{}", "─".repeat(72));

    for t in tokens {
        let type_label = match &t.token_type {
            StoredTokenType::TNo => "T-No".to_string(),
            StoredTokenType::QNo { .. } => "Q-No".to_string(),
            StoredTokenType::PNo { .. } => "P-No".to_string(),
        };
        println!(
            "{:<8} {:<12} {:<30} {}",
            t.code,
            type_label,
            t.status(),
            t.created_at.format("%Y-%m-%d %H:%M")
        );
    }
    println!();
    Ok(())
}

/// Handle `punch dashboard`
pub async fn dashboard() -> anyhow::Result<()> {
    // Open browser automatically
    open_browser("http://localhost:7777");
    crate::dashboard_server::serve().await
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

/// Handle `punch send <file> <code>`
pub async fn send(server: String, file_path: String, _log_enabled: bool) -> anyhow::Result<()> {
    let path = std::path::PathBuf::from(&file_path);
    if !path.exists() {
        anyhow::bail!("File not found: {}", file_path);
    }

    let (context, progress) = progress_context();

    // Prepare file — creates Iroh endpoint, gets NodeAddr automatically
    // Iroh handles STUN, hole punching, and relay fallback internally
    let (meta, endpoint) =
        crate::transfer::prepare_send_with_context(&path, context.clone()).await?;

    // Show sender-side safety info + fingerprint
    display_sender_info(&meta.filename, meta.total_size, &meta.file_checksum);

    // Warn about resume availability based on token type
    warn_resume_availability(&meta).await;

    // Generate a T-No code for this transfer
    let token = crate::token::Token::generate(None, false);
    crate::token_store::store_token(&token).await?;
    println!(
        "
T-No: {}",
        token.code
    );
    println!(
        "Share this code with the receiver.
"
    );
    println!(
        "Waiting for receiver...
"
    );

    // Signal via server — share file metadata including Iroh NodeAddr
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &token.code))
        .await?;
    let cancellation = context.cancellation_token();
    tokio::select! {
        _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
        result = client.wait_for_peer() => result?,
    }
    crate::token_store::check_and_consume(&token.code).await?;
    client.send_transfer_meta(&meta).await?;

    // Serve chunks over Iroh QUIC — direct or relay, automatic
    crate::transfer::run_sender_with_context(&path, endpoint, &meta, context.clone()).await?;
    drop(context);
    let _ = progress.await;

    Ok(())
}

/// Handle `punch receive <code> --dest <path>`
pub async fn receive(server: String, code: String, dest: String) -> anyhow::Result<()> {
    let dest_dir = std::path::PathBuf::from(&dest);
    if !dest_dir.exists() {
        tokio::fs::create_dir_all(&dest_dir).await?;
    }

    let (context, progress) = progress_context();
    println!("Connecting with code: {}\n", code);

    // Connect and get file metadata from sender
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &code))
        .await?;
    let cancellation = context.cancellation_token();
    let meta = tokio::select! {
        _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
        result = client.wait_for_transfer_meta() => result?,
    };

    println!(
        "📁 Incoming: {} ({} MB)",
        meta.filename,
        meta.total_size / (1024 * 1024)
    );
    println!(
        "{} chunks × {}MB, {} parallel streams\n",
        meta.chunk_count,
        meta.chunk_size / (1024 * 1024),
        meta.parallel_streams
    );

    let consent = crate::safety::TransferConsent::build(
        &meta.filename,
        meta.total_size,
        &meta.file_checksum,
        &meta.node_addr,
    );
    let accepted = prompt_transfer_consent(&consent).await?;
    crate::safety::log_acceptance(
        &consent,
        meta.total_size,
        accepted,
        dest_dir.to_str().unwrap_or("."),
    )
    .await?;
    if !accepted {
        println!("Transfer rejected.");
        drop(context);
        let _ = progress.await;
        return Ok(());
    }

    crate::transfer::run_receiver_with_context(&meta, &dest_dir, context.clone()).await?;
    drop(context);
    let _ = progress.await;

    Ok(())
}

fn display_sender_info(filename: &str, total_size: u64, checksum: &str) {
    let risk = crate::safety::classify(filename);
    let fingerprint = crate::safety::session_fingerprint(checksum);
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
    if risk == crate::safety::RiskLevel::High {
        println!("\n  ⚠️  You are sending a HIGH RISK file type.");
        println!("  The receiver will see a strong warning before accepting.");
    }
    println!();
}

async fn prompt_transfer_consent(consent: &crate::safety::TransferConsent) -> anyhow::Result<bool> {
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
    if consent.risk == crate::safety::RiskLevel::High {
        println!("\n  ⚠️  WARNING: This file type can execute code on your system.");
        println!("  Only accept from people you fully trust.");
        println!("  Punch cannot verify the contents of this file.");
    } else if consent.risk == crate::safety::RiskLevel::Medium {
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

/// Warn the user about resume availability based on active token state.
/// T-No = no resume possible at all.
/// Q-No with 1 use = last chance, no resume if it drops.
/// Q-No with 2+ uses = resume costs another use.
/// P-No = unlimited resume, no warning needed.
async fn warn_resume_availability(meta: &crate::transfer::TransferMeta) {
    use crate::token_store::{list_tokens, StoredTokenType};

    // Large file threshold — warn more aggressively above 500MB
    let size_mb = meta.total_size / (1024 * 1024);
    let is_large = size_mb > 500;

    let tokens = list_tokens().await;

    // T-No or no stored token
    if tokens.is_empty() {
        println!("⚠️  T-No token — no resume possible if transfer drops.");
        if is_large {
            println!(
                "   ⚠️  File is {}MB. Consider using Q-No or P-No for large transfers:",
                size_mb
            );
            println!("   punch send {} --uses 3", meta.filename);
        }
        println!();
        return;
    }

    // Check Q-No remaining uses
    for token in &tokens {
        match &token.token_type {
            StoredTokenType::QNo { remaining } => {
                if *remaining == 1 {
                    println!("⚠️  This is your LAST use of Q-No token {}.", token.code);
                    println!("   If the transfer drops mid-way, you cannot resume.");
                    println!("   The token will be consumed whether transfer completes or not.");
                    if is_large {
                        println!("   ⚠️  File is {}MB — consider generating a P-No token for reliable large transfers.", size_mb);
                    }
                    println!();
                } else if *remaining <= 3 {
                    println!("ℹ️  Q-No token: {} uses remaining.", remaining);
                    println!("   Resume will cost 1 additional use if transfer drops.");
                    println!();
                }
            }
            StoredTokenType::PNo { verified } => {
                if !verified {
                    println!("⚠️  P-No token not verified — connection will be rejected.");
                    println!("   Run: punch verify <code>");
                    println!();
                }
                // Verified P-No = safest, no warning needed
            }
            StoredTokenType::TNo => {
                println!("⚠️  T-No token — no resume possible if transfer drops.");
                if is_large {
                    println!(
                        "   ⚠️  File is {}MB. T-No is risky for large files.",
                        size_mb
                    );
                }
                println!();
            }
        }
    }
}

/// Handle `punch forward expose <port>`
pub async fn forward_expose(
    server: String,
    port: u16,
    udp: bool,
    token_uses: Option<u32>,
    permanent: bool,
) -> anyhow::Result<()> {
    use crate::forward::{run_exposer, ForwardProtocol};
    use std::sync::atomic::AtomicU32;
    use std::sync::Arc;

    let protocol = if udp {
        ForwardProtocol::Both
    } else {
        ForwardProtocol::Tcp
    };
    let context = ctrl_c_context();

    // Generate token
    let token = crate::token::Token::generate(token_uses, permanent);
    crate::token_store::store_token(&token).await?;

    println!("\n{}: {}", token.display_label(), token.code);
    println!("Type:      {}", token.token_type);
    println!("Protocol:  {}", protocol);
    println!("Port:      {}\n", port);

    if token.token_type == crate::token::TokenType::PNo {
        println!("⚠️  Run: punch verify {} before first use\n", token.code);
    }

    // Prepare Iroh endpoint — handles STUN, hole punch, relay automatically
    let (handshake, iroh_endpoint) = crate::forward::prepare_exposer_with_context(
        port,
        protocol,
        token.display_label(),
        context.clone(),
    )
    .await?;

    println!("\nWaiting for connector...\n");

    // Signal via server — send full handshake including EndpointAddr
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &token.code))
        .await?;
    context.cancellable(client.wait_for_peer()).await?;

    // Enforce token policy
    match crate::token_store::check_and_consume(&token.code).await {
        Ok(_) => {}
        Err(e) => {
            println!("❌ Connection rejected: {}", e);
            return Ok(());
        }
    }

    // Send full handshake — includes EndpointAddr, no separate quinn_addr needed
    client.send_forward_handshake(&handshake).await?;

    let active_streams = Arc::new(AtomicU32::new(0));
    run_exposer(iroh_endpoint, &handshake, active_streams, context).await?;

    Ok(())
}

/// Handle `punch forward connect <code>`
pub async fn forward_connect(
    server: String,
    code: String,
    local_port: Option<u16>,
    _udp: bool,
) -> anyhow::Result<()> {
    use crate::forward::run_connector;
    use std::io::Write;

    let context = ctrl_c_context();
    println!("Connecting with code: {}\n", code);

    let mut client = context
        .cancellable(SignalingClient::connect(&server, &code))
        .await?;

    // Get full handshake from exposer — contains EndpointAddr
    let handshake = context
        .cancellable(client.wait_for_forward_handshake())
        .await?;

    // Show consent prompt
    println!("─────────────────────────────────────────");
    println!("  🔀 Incoming port forward request");
    println!("─────────────────────────────────────────");
    println!(
        "  Remote port:  {} ({})",
        handshake.allowed_port, handshake.protocol
    );
    println!("  Token type:   {}", handshake.token_type);
    println!("  Fingerprint:  {}", handshake.session_fingerprint);
    println!("─────────────────────────────────────────");
    println!();
    println!("  Verify fingerprint with exposer before accepting.");
    print!("  Connect? (yes/no): ");
    std::io::stdout().flush()?;

    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    if input.trim().to_lowercase() != "yes" {
        crate::forward::write_forward_log(crate::forward::ForwardAuditEntry {
            timestamp: chrono::Utc::now(),
            role: "connector_rejected".to_string(),
            port: handshake.allowed_port,
            protocol: handshake.protocol.to_string(),
            token_type: handshake.token_type.clone(),
            fingerprint: handshake.session_fingerprint.clone(),
            streams_opened: 0,
            bytes_forwarded: 0,
            ended_at: chrono::Utc::now(),
        })
        .await?;
        println!("Cancelled.");
        return Ok(());
    }

    // Auto-assign local port if not specified
    let local = match local_port {
        Some(p) => p,
        None => find_free_port().await?,
    };

    println!();

    // Connect via Iroh — direct or relay, automatic, no STUN needed
    run_connector(&handshake, local, context).await?;

    Ok(())
}

fn ctrl_c_context() -> punch_core::OperationContext {
    let context = punch_core::OperationContext::default();
    let cancellation = context.cancellation_token();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancellation.cancel();
        }
    });
    context
}

fn progress_context() -> (punch_core::OperationContext, tokio::task::JoinHandle<()>) {
    let context = punch_core::OperationContext::default();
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
            if let punch_core::SessionEvent::TransferProgress(progress) = event {
                let percent = if progress.total == 0 {
                    100
                } else {
                    progress.transferred.saturating_mul(100) / progress.total
                };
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

fn session_context() -> (punch_core::OperationContext, tokio::task::JoinHandle<()>) {
    let context = ctrl_c_context();
    let mut events = context.subscribe();
    let mut consent_requests = context.subscribe_consent();
    let consent_responder = context.consent_responder();
    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    Ok(punch_core::SessionEvent::ConnectionEstablished { connection }) => match connection {
                        punch_core::ConnectionKind::Direct => {
                            println!("Punched! Direct connection established.\n");
                        }
                        punch_core::ConnectionKind::Relay => {
                            println!("Connected via encrypted relay.\n");
                        }
                    },
                    Ok(punch_core::SessionEvent::PeerMessage { direction, text })
                        if direction == "sent" =>
                    {
                        println!("> {}", text);
                    }
                    Ok(punch_core::SessionEvent::Warning { message }) => eprintln!("{}", message),
                    Ok(_) => {}
                    Err(_) => break,
                },
                request = consent_requests.recv() => match request {
                    Ok(request) => {
                        let summary = request.summary.clone();
                        let decision = tokio::task::spawn_blocking(move || {
                            use std::io::Write;
                            println!("\n⚠️  {}", summary);
                            print!("Allow? (yes/no): ");
                            let _ = std::io::stdout().flush();
                            let mut input = String::new();
                            if std::io::stdin().read_line(&mut input).is_ok()
                                && input.trim().eq_ignore_ascii_case("yes")
                            {
                                punch_core::ConsentDecision::Accept
                            } else {
                                punch_core::ConsentDecision::Reject
                            }
                        })
                        .await
                        .unwrap_or(punch_core::ConsentDecision::Reject);
                        let _ = consent_responder.provide(&request.request_id, decision);
                    }
                    Err(_) => break,
                },
            }
        }
    });
    (context, task)
}

/// Find a free local port for auto-assignment.
async fn find_free_port() -> anyhow::Result<u16> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    Ok(listener.local_addr()?.port())
}

/// Handle `punch shell` — host side (Device B)
pub async fn shell_host(
    server: String,
    token_uses: Option<u32>,
    permanent: bool,
) -> anyhow::Result<()> {
    use crate::shell::run_host;

    let token = crate::token::Token::generate(token_uses, permanent);
    crate::token_store::store_token(&token).await?;

    println!("\n{}: {}", token.display_label(), token.code);
    println!("Type: {}", token.token_type);
    println!("Share this code with the client.\n");

    if token.token_type == crate::token::TokenType::PNo {
        println!("⚠️  Run: punch verify {} before first use\n", token.code);
    }

    let (context, events) = session_context();
    let (handshake, endpoint) =
        crate::shell::prepare_host_with_context(token.display_label(), context.clone()).await?;

    println!("\nWaiting for client...\n");

    let mut client = context
        .cancellable(SignalingClient::connect(&server, &token.code))
        .await?;
    context.cancellable(client.wait_for_peer()).await?;

    match crate::token_store::check_and_consume(&token.code).await {
        Ok(_) => {}
        Err(e) => {
            println!("❌ Connection rejected: {}", e);
            drop(context);
            let _ = events.await;
            return Ok(());
        }
    }

    client.send_shell_handshake(&handshake).await?;
    use std::io::Write;
    print!("   Allow shell access? (yes/no): ");
    std::io::stdout().flush()?;
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let consent = if input.trim().eq_ignore_ascii_case("yes") {
        punch_core::ConsentDecision::Accept
    } else {
        punch_core::ConsentDecision::Reject
    };
    let default_persist = crate::shell_config::ShellConfig::load()
        .await
        .persist_on_disconnect;
    print!(
        "   Keep shell alive if client disconnects? (yes/no) [default: {}]: ",
        if default_persist { "yes" } else { "no" }
    );
    std::io::stdout().flush()?;
    let mut persist = String::new();
    std::io::stdin().read_line(&mut persist)?;
    let persist = match persist.trim().to_ascii_lowercase().as_str() {
        "yes" | "y" => true,
        "no" | "n" => false,
        _ => default_persist,
    };
    run_host(endpoint, &handshake, consent, persist, context.clone()).await?;
    drop(context);
    let _ = events.await;

    Ok(())
}

/// Handle `punch shell connect <code>` — client side (Device A)
pub async fn shell_connect(server: String, code: String) -> anyhow::Result<()> {
    use crate::shell::run_client;

    println!("Connecting with code: {}\n", code);

    let (context, events) = session_context();
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &code))
        .await?;
    let handshake = context
        .cancellable(client.wait_for_shell_handshake())
        .await?;

    println!("🔐 Fingerprint: {}", handshake.session_fingerprint);
    println!("   Verify this with the host before proceeding.\n");

    punch_core::cli_terminal::terminal::enable_raw_mode()?;
    let raw_mode = RawModeGuard;
    let result = run_client(&handshake, shell_stdin(), shell_stdout(), context.clone()).await;
    drop(context);
    let _ = events.await;
    drop(raw_mode);
    result?;

    Ok(())
}

struct RawModeGuard;

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = punch_core::cli_terminal::terminal::disable_raw_mode();
    }
}

fn shell_stdin() -> tokio::io::DuplexStream {
    use std::io::Read;
    use tokio::io::AsyncWriteExt;

    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut buffer = vec![0; 4096];
        while let Ok(size) = stdin.read(&mut buffer) {
            if size == 0 || tx.send(buffer[..size].to_vec()).is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        while let Some(chunk) = rx.recv().await {
            if writer.write_all(&chunk).await.is_err() {
                break;
            }
        }
    });
    reader
}

fn shell_stdout() -> tokio::io::DuplexStream {
    use std::io::Write;
    use tokio::io::AsyncReadExt;

    let (writer, mut reader) = tokio::io::duplex(64 * 1024);
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut stdout = std::io::stdout();
        while let Ok(chunk) = rx.recv() {
            if stdout.write_all(&chunk).is_err() || stdout.flush().is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut buffer = vec![0; 4096];
        loop {
            match reader.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(size) if tx.send(buffer[..size].to_vec()).is_err() => break,
                Ok(_) => {}
            }
        }
    });
    writer
}

/// Handle `punch pipe send` — sender side (reads from stdin)
pub async fn pipe_send(server: String) -> anyhow::Result<()> {
    use crate::pipe::run_pipe_sender;

    let token = crate::token::Token::generate(None, false);
    crate::token_store::store_token(&token).await?;
    println!("\nT-No: {}", token.code);
    println!("Share this code with the receiver.\n");

    let context = ctrl_c_context();
    let (handshake, endpoint) = crate::pipe::prepare_pipe_with_context(context.clone()).await?;

    let mut client = context
        .cancellable(SignalingClient::connect(&server, &token.code))
        .await?;
    context.cancellable(client.wait_for_peer()).await?;
    crate::token_store::check_and_consume(&token.code).await?;
    client.send_pipe_handshake(&handshake).await?;

    run_pipe_sender(endpoint, tokio::io::stdin(), context).await?;
    Ok(())
}

/// Handle `punch pipe receive <code>` — receiver side (writes to stdout)
pub async fn pipe_recv(server: String, code: String) -> anyhow::Result<()> {
    use crate::pipe::run_pipe_receiver;

    let context = ctrl_c_context();
    let mut client = context
        .cancellable(SignalingClient::connect(&server, &code))
        .await?;
    let handshake = context
        .cancellable(client.wait_for_pipe_handshake())
        .await?;

    run_pipe_receiver(&handshake, tokio::io::stdout(), context).await?;
    Ok(())
}
