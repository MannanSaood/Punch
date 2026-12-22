mod cli;

use punch_core::{
    dashboard_server, forward, punch, safety, shell, shell_config, signaling, token, token_store,
    transfer,
};

use clap::{Parser, Subcommand};
use punch_sidecar::{BoundSidecar, SidecarConfig, DEFAULT_PORT, DEFAULT_SERVER};

const STARTUP_NOTE: &str =
    "Note: Punch works best on WiFi. Mobile/corporate networks may fall back to relay.";

#[derive(Parser)]
#[command(
    name = "punch",
    about = "Punches through networks to connect two devices directly",
    version,
    author = "Syed Mannan Saood"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    #[arg(long, global = true, default_value = DEFAULT_SERVER)]
    server: String,

    #[arg(long, global = true, short = 'v')]
    verbose: bool,

    #[arg(long, global = true)]
    log: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate a new connection code and wait for a peer
    Generate {
        /// Number of uses before token expires (Q-No mode)
        #[arg(long)]
        uses: Option<u32>,

        /// Create a permanent access token (P-No mode)
        #[arg(long)]
        permanent: bool,
    },

    /// Wait for a peer on an existing token code (no use consumed until peer connects)
    Listen {
        /// Existing token code to listen on
        code: String,
    },

    /// Connect to a waiting peer using their code
    Connect {
        /// The connection code from the other device
        code: String,
    },

    /// Verify a permanent (P-No) token before first use
    Verify {
        /// The token code to verify
        code: String,
    },

    /// Revoke a token so it can no longer be used
    Revoke {
        /// The token code to revoke
        code: String,
    },

    /// Port forwarding (expose a port, or connect to a peer's port)
    Forward {
        #[command(subcommand)]
        action: ForwardAction,
    },

    /// Remote terminal access
    Shell {
        #[command(subcommand)]
        action: ShellAction,
    },

    /// Stream stdin to a remote peer, or receive stdout
    Pipe {
        #[command(subcommand)]
        action: PipeAction,
    },

    /// Send a file to a peer
    Send {
        /// Path to the file to send
        file: String,
        /// How many receivers can fetch the file with this code
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
        uses: u32,
    },

    /// Receive a file from a peer
    Receive {
        /// The connection code from the sender
        code: String,
        /// Destination directory (default: current directory)
        #[arg(long, short, default_value = ".")]
        dest: String,
    },

    /// List all active tokens and their status
    Tokens,

    /// Open the local session dashboard
    Dashboard,

    /// Run the local HTTP sidecar
    Sidecar {
        /// Local HTTP port to listen on
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
    },
}

#[derive(Subcommand)]
enum ForwardAction {
    /// Expose a local port to a peer (run where the service listens)
    Expose {
        /// Local port to expose
        port: u16,
        /// Enable UDP forwarding in addition to TCP
        #[arg(long)]
        udp: bool,
        /// Number of uses before token expires (Q-No)
        #[arg(long)]
        uses: Option<u32>,
        /// Create a permanent access token (P-No)
        #[arg(long)]
        permanent: bool,
    },
    /// Connect to a peer's forwarded port (run on the client machine)
    Connect {
        /// Connection code from the exposer
        code: String,
        /// Local port to listen on (auto-assigned if omitted)
        #[arg(long, short)]
        local: Option<u16>,
        /// Enable UDP (must match exposer)
        #[arg(long)]
        udp: bool,
    },
}

#[derive(Subcommand)]
enum ShellAction {
    /// Allow a remote client to access a shell on this machine (run on Device B)
    Host {
        /// Number of uses before token expires (Q-No)
        #[arg(long)]
        uses: Option<u32>,
        /// Create a permanent access token (P-No)
        #[arg(long)]
        permanent: bool,
    },
    /// Connect to a remote shell (run on Device A)
    Connect {
        /// Connection code from the host
        code: String,
    },
}

#[derive(Subcommand)]
enum PipeAction {
    /// Send stdin to a peer
    Send,
    /// Receive stdout from a peer
    Receive {
        /// Connection code from the sender
        code: String,
    },
}

#[tokio::main]
async fn main() {
    let result = run(Cli::parse()).await;
    if let Err(error) = &result {
        eprintln!("Error: {error:#}");
    }
    // Returning would wait for any read of standard input to finish, which can
    // take forever: `tail -f log | punch pipe send` would hang after a failure.
    std::process::exit(i32::from(result.is_err()));
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    // The network library warns about conditions it handles by itself.
    let level = if cli.verbose {
        "debug"
    } else {
        "error,punch=info,punch_core=info,punch_sidecar=info"
    };
    tracing_subscriber::fmt()
        .with_env_filter(level)
        .without_time()
        // Standard output belongs to the data of `punch pipe receive`.
        .with_writer(std::io::stderr)
        .init();

    match &cli.command {
        Commands::Generate { .. } | Commands::Connect { .. } | Commands::Listen { .. } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
        }
        _ => {}
    }

    match cli.command {
        Commands::Generate { uses, permanent } => {
            cli::generate(cli.server, uses, permanent, cli.log).await?;
        }
        Commands::Listen { code } => {
            cli::listen(cli.server, code, cli.log).await?;
        }
        Commands::Connect { code } => {
            cli::connect(cli.server, code, cli.log).await?;
        }
        Commands::Verify { code } => {
            cli::verify(code).await?;
        }
        Commands::Revoke { code } => {
            cli::revoke(code).await?;
        }
        Commands::Forward { action } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            match action {
                ForwardAction::Expose {
                    port,
                    udp,
                    uses,
                    permanent,
                } => {
                    cli::forward_expose(cli.server, port, udp, uses, permanent).await?;
                }
                ForwardAction::Connect { code, local, udp } => {
                    cli::forward_connect(cli.server, code.clone(), local, udp).await?;
                }
            }
        }
        Commands::Shell { action } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            match action {
                ShellAction::Host { uses, permanent } => {
                    cli::shell_host(cli.server, uses, permanent).await?;
                }
                ShellAction::Connect { code } => {
                    cli::shell_connect(cli.server, code.clone()).await?;
                }
            }
        }
        Commands::Pipe { action } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            match action {
                PipeAction::Send => {
                    cli::pipe_send(cli.server).await?;
                }
                PipeAction::Receive { code } => {
                    cli::pipe_recv(cli.server, code.clone()).await?;
                }
            }
        }
        Commands::Send { file, uses } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            cli::send(cli.server, file, uses).await?;
        }
        Commands::Receive { code, dest } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            cli::receive(cli.server, code.clone(), dest.clone()).await?;
        }
        Commands::Tokens => {
            cli::tokens().await?;
        }
        Commands::Dashboard => {
            cli::dashboard().await?;
        }
        Commands::Sidecar { port } => {
            let sidecar = BoundSidecar::bind(SidecarConfig {
                port,
                server: cli.server,
            })
            .await?;
            println!(
                "punch sidecar listening on http://{}",
                sidecar.local_address()
            );
            println!("native client bearer token: {}", sidecar.api_token());
            sidecar
                .serve(async move {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sidecar_defaults_and_custom_values() {
        let defaults = Cli::try_parse_from(["punch", "sidecar"]).unwrap();
        assert_eq!(defaults.server, DEFAULT_SERVER);
        assert!(matches!(
            defaults.command,
            Commands::Sidecar { port: DEFAULT_PORT }
        ));

        let custom = Cli::try_parse_from([
            "punch",
            "sidecar",
            "--port",
            "9000",
            "--server",
            "wss://example.com",
        ])
        .unwrap();
        assert_eq!(custom.server, "wss://example.com");
        assert!(matches!(custom.command, Commands::Sidecar { port: 9000 }));
    }

    #[test]
    fn parses_every_pre_existing_command() {
        let commands: &[&[&str]] = &[
            &["punch", "generate"],
            &["punch", "generate", "--uses", "2"],
            &["punch", "generate", "--permanent"],
            &["punch", "listen", "4829"],
            &["punch", "connect", "4829"],
            &["punch", "verify", "4829"],
            &["punch", "revoke", "4829"],
            &["punch", "forward", "expose", "8080"],
            &["punch", "forward", "connect", "4829"],
            &["punch", "shell", "host"],
            &["punch", "shell", "connect", "4829"],
            &["punch", "pipe", "send"],
            &["punch", "pipe", "receive", "7421-K7M-Q2X"],
            &["punch", "send", "file.txt"],
            &["punch", "send", "file.txt", "--uses", "3"],
            &["punch", "receive", "7421-K7M-Q2X"],
            &["punch", "tokens"],
            &["punch", "dashboard"],
        ];

        for command in commands {
            assert!(
                Cli::try_parse_from(*command).is_ok(),
                "failed to parse {command:?}"
            );
        }
    }

    #[test]
    fn global_server_is_accepted_before_or_after_sidecar() {
        for command in [
            ["punch", "--server", "wss://example.com", "sidecar"],
            ["punch", "sidecar", "--server", "wss://example.com"],
        ] {
            let cli = Cli::try_parse_from(command).unwrap();
            assert_eq!(cli.server, "wss://example.com");
        }
    }
}
