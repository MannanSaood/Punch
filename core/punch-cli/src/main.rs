mod cli;
mod doctor;

use clap::{Parser, Subcommand};
use punch_sidecar::{BoundSidecar, SidecarConfig, DEFAULT_PORT, DEFAULT_SERVER};

const STARTUP_NOTE: &str =
    "Note: some mobile and corporate networks need the slower, encrypted relay.";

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

    /// Never send data through a relay: connect directly or not at all
    #[arg(long, global = true)]
    direct_only: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Make a code and chat with the device that enters it
    Generate {
        /// How many devices can use the code, one after another
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
        uses: u32,
    },

    /// Chat with the device that made the code
    Connect {
        /// The code shown on the other device
        code: String,
    },

    /// Port forwarding (expose a port, or connect to a peer's port)
    Forward {
        #[command(subcommand)]
        action: ForwardAction,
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

    /// Check how well this network allows direct connections
    Doctor,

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
        /// How many sessions the code allows, one after another
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
        uses: u32,
    },
    /// Connect to a peer's forwarded port (run on the client machine)
    Connect {
        /// Connection code from the exposer
        code: String,
        /// Local port to listen on (auto-assigned if omitted)
        #[arg(long, short)]
        local: Option<u16>,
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

fn main() {
    let cli = Cli::parse();
    if cli.direct_only {
        // Before there are any threads that could be reading it.
        std::env::set_var(punch_core::DIRECT_ONLY_VARIABLE, "1");
    }
    start(cli);
}

#[tokio::main]
async fn start(cli: Cli) {
    let result = run(cli).await;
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
        Commands::Generate { .. } | Commands::Connect { .. } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
        }
        _ => {}
    }

    match cli.command {
        Commands::Generate { uses } => {
            cli::generate(cli.server, uses, cli.log).await?;
        }
        Commands::Connect { code } => {
            cli::connect(cli.server, code, cli.log).await?;
        }
        Commands::Forward { action } => {
            eprintln!("\n{}\n", STARTUP_NOTE);
            match action {
                ForwardAction::Expose { port, udp, uses } => {
                    cli::forward_expose(cli.server, port, udp, uses).await?;
                }
                ForwardAction::Connect { code, local } => {
                    cli::forward_connect(cli.server, code, local).await?;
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
        Commands::Doctor => {
            doctor::run().await?;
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
    fn parses_every_command() {
        let commands: &[&[&str]] = &[
            &["punch", "generate"],
            &["punch", "generate", "--uses", "2"],
            &["punch", "connect", "7421-K7M-Q2X"],
            &["punch", "forward", "expose", "8080"],
            &["punch", "forward", "expose", "8080", "--udp", "--uses", "5"],
            &["punch", "forward", "connect", "7421-K7M-Q2X"],
            &["punch", "forward", "connect", "7421-K7M-Q2X", "-l", "9000"],
            &["punch", "pipe", "send"],
            &["punch", "pipe", "receive", "7421-K7M-Q2X"],
            &["punch", "send", "file.txt"],
            &["punch", "send", "file.txt", "--uses", "3"],
            &["punch", "receive", "7421-K7M-Q2X"],
            &["punch", "doctor"],
            &["punch", "--direct-only", "send", "file.txt"],
            &["punch", "generate", "--direct-only"],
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
